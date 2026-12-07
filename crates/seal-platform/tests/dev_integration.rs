use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use seal_core::dev::{DevEvent, GitStatus, RepoState};
use seal_platform::dev_server::route_loopback_guard;
use seal_platform::{
    Clock, DevServer, DevServerOptions, DevWatcher, DevWatcherConfig, GitOutput, GitRunner,
};
use serde_json::{json, Value};

const CLEAN_STATUS: &str = "\
# branch.oid aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
# branch.head main
# branch.upstream origin/main
# branch.ab +0 -0";

struct MockResponses {
    status: String,
    log: String,
}

struct MockGitRunner {
    responses: Arc<Mutex<MockResponses>>,
}

impl GitRunner for MockGitRunner {
    fn run(&self, _repo: &str, args: &[&str], _timeout: Duration) -> GitOutput {
        let resp = self.responses.lock().unwrap();
        match args.first().copied() {
            Some("rev-parse") => GitOutput {
                ok: true,
                stdout: "true\n".into(),
                stderr: String::new(),
                error: None,
            },
            Some("status") => GitOutput {
                ok: true,
                stdout: resp.status.clone(),
                stderr: String::new(),
                error: None,
            },
            Some("log") => GitOutput {
                ok: true,
                stdout: resp.log.clone(),
                stderr: String::new(),
                error: None,
            },
            _ => GitOutput {
                ok: false,
                stdout: String::new(),
                stderr: "bilinmeyen komut".into(),
                error: Some("bilinmeyen komut".into()),
            },
        }
    }
}

struct FailingGitRunner(&'static str);

impl GitRunner for FailingGitRunner {
    fn run(&self, _repo: &str, _args: &[&str], _timeout: Duration) -> GitOutput {
        GitOutput {
            ok: false,
            stdout: String::new(),
            stderr: self.0.into(),
            error: Some(self.0.into()),
        }
    }
}

struct VirtualClock(Arc<AtomicU64>);

impl Clock for VirtualClock {
    fn now_ms(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

fn http_request(port: u16, method: &str, path: &str, body: Option<&str>) -> (u16, String, Value) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(3)))
        .unwrap();

    let req = match body {
        Some(payload) => format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        ),
        None => format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
        ),
    };
    stream.write_all(req.as_bytes()).unwrap();
    stream.flush().unwrap();

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("missing http header separator");
    let head = std::str::from_utf8(&raw[..split]).unwrap().to_owned();
    let status = head
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse::<u16>()
        .unwrap();
    let body_bytes = &raw[split + 4..];
    let json = if body_bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(body_bytes).unwrap_or(Value::Null)
    };
    (status, head, json)
}

fn find_fok_notify_bin() -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "fok-notify.exe"
    } else {
        "fok-notify"
    };
    if let Ok(exe) = std::env::current_exe() {
        for dir in exe.ancestors().skip(1) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let fallback = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/debug")
        .join(name);
    fallback.is_file().then_some(fallback)
}

#[test]
fn dev_watcher_turns_status_transitions_into_events_and_applies_cooldowns() {
    let clock = Arc::new(AtomicU64::new(0));
    let responses = Arc::new(Mutex::new(MockResponses {
        status: CLEAN_STATUS.into(),
        log: "aaaaaaa\x1fAda\x1f1 gün önce\x1filk commit".into(),
    }));
    let events = Arc::new(Mutex::new(Vec::<DevEvent>::new()));
    let events_cb = Arc::clone(&events);

    let watcher = DevWatcher::new(DevWatcherConfig {
        repo: "C:/repo".into(),
        git_runner: Arc::new(MockGitRunner {
            responses: Arc::clone(&responses),
        }),
        clock: Arc::new(VirtualClock(Arc::clone(&clock))),
        on_event: Some(Arc::new(move |ev| {
            events_cb.lock().unwrap().push(ev.clone());
        })),
        ..DevWatcherConfig::default()
    });

    let initial = watcher.refresh();
    assert!(initial.ok);
    assert_eq!(initial.status.branch, "main");
    assert!(events.lock().unwrap().is_empty());

    clock.store(20_000, Ordering::SeqCst);
    responses.lock().unwrap().status = format!("{CLEAN_STATUS}\n? yeni.txt");
    watcher.refresh();
    assert_eq!(events.lock().unwrap().len(), 1);
    assert!(matches!(events.lock().unwrap()[0], DevEvent::Dirty { .. }));

    // Rapid clean -> dirty within 15s dirty cooldown must suppress second dirty
    clock.store(25_000, Ordering::SeqCst);
    responses.lock().unwrap().status = CLEAN_STATUS.into();
    watcher.refresh();
    assert_eq!(events.lock().unwrap().len(), 2);
    assert!(matches!(events.lock().unwrap()[1], DevEvent::Clean));

    clock.store(26_000, Ordering::SeqCst);
    responses.lock().unwrap().status = format!("{CLEAN_STATUS}\n? tekrar.txt");
    watcher.refresh();
    assert_eq!(events.lock().unwrap().len(), 2);

    clock.store(40_000, Ordering::SeqCst);
    {
        let mut resp = responses.lock().unwrap();
        resp.status = CLEAN_STATUS
            .replace("+0 -0", "+1 -0")
            .replace("aaaaaaaa", "bbbbbbbb");
        resp.log = "bbbbbbb\x1fAda\x1fşimdi\x1fözel commit".into();
    }
    watcher.refresh();
    {
        let evs = events.lock().unwrap();
        assert_eq!(evs.len(), 3);
        assert!(matches!(
            &evs[2],
            DevEvent::Commit { subject, .. } if subject == "özel commit"
        ));
    }

    clock.store(60_000, Ordering::SeqCst);
    responses.lock().unwrap().status = CLEAN_STATUS.replace("aaaaaaaa", "bbbbbbbb");
    watcher.refresh();
    {
        let evs = events.lock().unwrap();
        assert_eq!(evs.len(), 4);
        assert!(matches!(&evs[3], DevEvent::Push { count: 1, ahead: 0 }));
    }
}

#[test]
fn dev_watcher_records_git_error_in_state() {
    let watcher = DevWatcher::new(DevWatcherConfig {
        repo: "C:/yok".into(),
        git_runner: Arc::new(FailingGitRunner("not a git repository")),
        ..DevWatcherConfig::default()
    });

    let state = watcher.refresh();
    assert!(!state.ok);
    assert!(state.error.as_deref().unwrap().contains("git repository"));

    watcher.set_repo("");
    let empty_repo_state = watcher.refresh();
    assert!(!empty_repo_state.ok);
    assert_eq!(empty_repo_state.error.as_deref(), Some("repo seçilmedi"));
}

#[test]
fn dev_watcher_background_thread_starts_polls_and_stops_cleanly() {
    let responses = Arc::new(Mutex::new(MockResponses {
        status: CLEAN_STATUS.into(),
        log: "aaaaaaa\x1fAda\x1fşimdi\x1filk".into(),
    }));
    let (tx, rx) = std::sync::mpsc::channel();
    let watcher = DevWatcher::new(DevWatcherConfig {
        repo: "C:/repo".into(),
        poll_ms: 3000,
        git_runner: Arc::new(MockGitRunner { responses }),
        on_update: Some(Arc::new(move |st| {
            let _ = tx.send(st.clone());
        })),
        ..DevWatcherConfig::default()
    });

    watcher.start();
    assert!(watcher.is_running());
    let first = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(first.ok);
    assert_eq!(first.status.branch, "main");
    watcher.stop();
    assert!(!watcher.is_running());
}

#[test]
fn dev_server_validates_routes_and_payload_limits_on_live_port_0() {
    let events = Arc::new(Mutex::new(Vec::<DevEvent>::new()));
    let events_cb = Arc::clone(&events);

    let mut server = DevServer::start(DevServerOptions {
        port: 0,
        on_event: Some(Arc::new(move |ev| {
            events_cb.lock().unwrap().push(ev);
        })),
        on_status: Some(Arc::new(|| {
            Some(RepoState::ok(
                "C:/repo",
                GitStatus {
                    branch: "main".into(),
                    ..GitStatus::default()
                },
                None,
                100,
            ))
        })),
        ..DevServerOptions::default()
    })
    .unwrap();

    let port = server.port();
    assert!(port > 0);

    let (status, _, health) = http_request(port, "GET", "/health", None);
    assert_eq!(status, 200);
    assert_eq!(health["app"], "fok-dev");
    assert_eq!(health["port"], port);

    let (status, _, repo_status) = http_request(port, "GET", "/status", None);
    assert_eq!(status, 200);
    assert_eq!(repo_status["state"]["branch"], "main");

    let valid_body = json!({ "type": "build", "ok": false, "label": "tsc" }).to_string();
    let (status, _, accepted) = http_request(port, "POST", "/event", Some(&valid_body));
    assert_eq!(status, 202);
    assert_eq!(accepted["ok"], true);
    assert_eq!(
        *events.lock().unwrap(),
        vec![DevEvent::Build {
            ok: false,
            label: "tsc".into(),
            detail: None,
        }]
    );

    let (status, _, _) = http_request(port, "POST", "/event", Some("{bozuk"));
    assert_eq!(status, 400);

    let bad_type = json!({ "type": "exec", "ok": true }).to_string();
    let (status, _, _) = http_request(port, "POST", "/event", Some(&bad_type));
    assert_eq!(status, 400);
    assert_eq!(events.lock().unwrap().len(), 1);

    let too_large = json!({ "type": "note", "text": "x".repeat(9000) }).to_string();
    let (status, _, _) = http_request(port, "POST", "/event", Some(&too_large));
    assert_eq!(status, 413);
    assert_eq!(events.lock().unwrap().len(), 1);

    let (status, head, _) = http_request(port, "OPTIONS", "/event", None);
    assert_eq!(status, 204);
    assert!(head.contains("Allow: GET, POST, OPTIONS"));

    let (status, _, _) = http_request(port, "GET", "/yok", None);
    assert_eq!(status, 404);

    assert_eq!(route_loopback_guard("127.0.0.1"), None);
    assert_eq!(
        route_loopback_guard("192.168.1.50").map(|r| r.status),
        Some(403)
    );

    server.stop();
}

#[test]
fn fok_notify_roundtrip_against_live_dev_server() {
    let events = Arc::new(Mutex::new(Vec::<DevEvent>::new()));
    let events_cb = Arc::clone(&events);

    let mut server = DevServer::start(DevServerOptions {
        port: 0,
        on_event: Some(Arc::new(move |ev| {
            events_cb.lock().unwrap().push(ev);
        })),
        ..DevServerOptions::default()
    })
    .unwrap();
    let port = server.port();

    let payload = json!({ "type": "test", "ok": true, "label": "vitest" }).to_string();
    let (status, _, body) = http_request(port, "POST", "/event", Some(&payload));
    assert_eq!(status, 202);
    assert_eq!(body["ok"], true);

    if let Some(bin) = find_fok_notify_bin() {
        let out = Command::new(&bin)
            .env("FOK_HOST", "127.0.0.1")
            .env("FOK_PORT", port.to_string())
            .args(["note", "kahve molası"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "fok-notify failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(stdout.contains("kahve molası"));
        assert!(events.lock().unwrap().contains(&DevEvent::Note {
            text: "kahve molası".into(),
        }));

        server.stop();
        let closed = Command::new(&bin)
            .env("FOK_HOST", "127.0.0.1")
            .env("FOK_PORT", port.to_string())
            .args(["build", "pass", "cargo"])
            .output()
            .unwrap();
        assert_eq!(closed.status.code(), Some(1));
    } else {
        server.stop();
    }
}
