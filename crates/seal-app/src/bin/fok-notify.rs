use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::process::ExitCode;
use std::time::Duration;

use seal_core::dev::{DevEvent, DEFAULT_DEV_PORT};
use serde_json::Value;

const TIMEOUT_MS: u64 = 2000;
const OK_WORDS: &[&str] = &["pass", "passed", "ok", "success", "true", "1", "yes"];
const FAIL_WORDS: &[&str] = &["fail", "failed", "error", "false", "0", "no"];

fn print_usage(host: &str, port: u16) {
    println!(
        "Kullanım:\n  fok-notify test   pass|fail [etiket]\n  fok-notify build  pass|fail [etiket]\n  fok-notify deploy pass|fail [etiket]\n  fok-notify note   \"mesaj\"\n\nOrtam: FOK_PORT (varsayılan {port}), FOK_HOST (varsayılan {host})"
    );
}

fn resolve_target() -> (String, u16) {
    let host = std::env::var("FOK_HOST")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "127.0.0.1".to_owned());

    let port = std::env::var("FOK_PORT")
        .ok()
        .and_then(|s| s.trim().parse::<u16>().ok())
        .filter(|&p| p > 0)
        .unwrap_or(DEFAULT_DEV_PORT);

    (host, port)
}

fn make_payload(args: &[String]) -> Option<DevEvent> {
    let kind = args
        .first()
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| "note".to_owned());

    if kind == "note" {
        let text = args
            .iter()
            .skip(1)
            .filter(|s| !s.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(" ");
        let trimmed = text.trim().to_owned();
        return (!trimmed.is_empty()).then_some(DevEvent::Note { text: trimmed });
    }

    if !matches!(kind.as_str(), "build" | "test" | "deploy") {
        return None;
    }

    let word = args
        .get(1)
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| "pass".to_owned());

    let ok = if OK_WORDS.contains(&word.as_str()) {
        true
    } else if FAIL_WORDS.contains(&word.as_str()) {
        false
    } else {
        return None;
    };

    let rest = args.iter().skip(2).cloned().collect::<Vec<_>>().join(" ");
    let label_trimmed = rest.trim();
    let label = if label_trimmed.is_empty() {
        kind.clone()
    } else {
        label_trimmed.to_owned()
    };

    match kind.as_str() {
        "build" => Some(DevEvent::Build {
            ok,
            label,
            detail: None,
        }),
        "test" => Some(DevEvent::Test {
            ok,
            label,
            detail: None,
        }),
        "deploy" => Some(DevEvent::Deploy {
            ok,
            label,
            detail: None,
        }),
        _ => None,
    }
}

fn connect_with_timeout(host: &str, port: u16, timeout: Duration) -> io::Result<TcpStream> {
    let addrs: Vec<_> = (host, port).to_socket_addrs()?.collect();
    let mut last_err = io::Error::new(io::ErrorKind::AddrNotAvailable, "adres çözümlenemedi");
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(stream) => {
                stream.set_read_timeout(Some(timeout))?;
                stream.set_write_timeout(Some(timeout))?;
                return Ok(stream);
            }
            Err(err) => last_err = err,
        }
    }
    Err(last_err)
}

fn parse_http_response(raw: &[u8]) -> Option<(u16, Value)> {
    let header_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|pos| (pos, 4))
        .or_else(|| {
            raw.windows(2)
                .position(|w| w == b"\n\n")
                .map(|pos| (pos, 2))
        })?;

    let head = std::str::from_utf8(&raw[..header_end.0]).ok()?;
    let status_line = head.lines().next()?;
    let status = status_line.split_whitespace().nth(1)?.parse::<u16>().ok()?;
    let body_bytes = &raw[header_end.0 + header_end.1..];
    let json = serde_json::from_slice::<Value>(body_bytes).unwrap_or(Value::Null);
    Some((status, json))
}

fn send_event(host: &str, port: u16, payload: &DevEvent) -> Result<(u16, Value), io::Error> {
    let timeout = Duration::from_millis(TIMEOUT_MS);
    let body = serde_json::to_string(payload).map_err(io::Error::other)?;
    let mut stream = connect_with_timeout(host, port, timeout)?;

    let req = format!(
        "POST /event HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(req.as_bytes())?;
    stream.flush()?;

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw)?;
    parse_http_response(&raw)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "geçersiz HTTP yanıtı"))
}

fn run(args: &[String], host: &str, port: u16) -> u8 {
    if let Some(first) = args.first() {
        let lower = first.to_ascii_lowercase();
        if lower == "help" || lower == "-h" || lower == "--help" {
            print_usage(host, port);
            return 0;
        }
    }

    let Some(payload) = make_payload(args) else {
        print_usage(host, port);
        return 1;
    };

    let base = format!("http://{host}:{port}");
    let (status, data) = match send_event(host, port, &payload) {
        Ok(res) => res,
        Err(_) => {
            eprintln!("✖ Fok'a ulaşılamadı ({base}). Fok açık mı ve dev modu etkin mi?");
            return 1;
        }
    };

    if !(200..300).contains(&status) {
        let err = data
            .get("error")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| status.to_string());
        eprintln!("✖ Gönderilemedi: {err}");
        return 1;
    }

    match payload {
        DevEvent::Note { text } => println!("✓ Fok'a not: {text}"),
        DevEvent::Build { ok, label, .. } => println!(
            "✓ Fok'a bildirildi: build {} ({label})",
            if ok { "başarılı" } else { "başarısız" }
        ),
        DevEvent::Test { ok, label, .. } => println!(
            "✓ Fok'a bildirildi: test {} ({label})",
            if ok { "başarılı" } else { "başarısız" }
        ),
        DevEvent::Deploy { ok, label, .. } => println!(
            "✓ Fok'a bildirildi: deploy {} ({label})",
            if ok { "başarılı" } else { "başarısız" }
        ),
        _ => {}
    }

    0
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (host, port) = resolve_target();
    ExitCode::from(run(&args, &host, port))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn parses_cli_variants() {
        assert_eq!(
            make_payload(&["test".into(), "pass".into(), "vitest".into()]),
            Some(DevEvent::Test {
                ok: true,
                label: "vitest".into(),
                detail: None
            })
        );
        assert_eq!(
            make_payload(&["build".into(), "fail".into(), "tsc".into()]),
            Some(DevEvent::Build {
                ok: false,
                label: "tsc".into(),
                detail: None
            })
        );
        assert_eq!(
            make_payload(&["deploy".into(), "ok".into()]),
            Some(DevEvent::Deploy {
                ok: true,
                label: "deploy".into(),
                detail: None
            })
        );
        assert_eq!(
            make_payload(&["note".into(), "kahve".into(), "molası".into()]),
            Some(DevEvent::Note {
                text: "kahve molası".into()
            })
        );
        assert_eq!(make_payload(&[]), None);
        assert_eq!(make_payload(&["exec".into(), "pass".into()]), None);
    }

    #[test]
    fn sends_http_post_and_handles_status() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let srv = thread::spawn(move || {
            for idx in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0_u8; 2048];
                let n = stream.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]);
                assert!(req.starts_with("POST /event HTTP/1.1"));
                let resp = if idx == 0 {
                    "HTTP/1.1 202 Accepted\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}"
                } else {
                    "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: 26\r\nConnection: close\r\n\r\n{\"ok\":false,\"error\":\"hata\"}"
                };
                stream.write_all(resp.as_bytes()).unwrap();
            }
        });

        let ok_code = run(
            &["test".into(), "pass".into(), "cargo".into()],
            "127.0.0.1",
            port,
        );
        assert_eq!(ok_code, 0);

        let err_code = run(&["note".into(), "merhaba".into()], "127.0.0.1", port);
        assert_eq!(err_code, 1);

        srv.join().unwrap();
    }
}
