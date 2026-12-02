use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rand::rngs::StdRng;
use rand::SeedableRng;
use seal_core::dev::{
    clamp_poll_ms, clean_path, clean_text, describe_event, diff_status, is_loopback,
    load_dev_config, normalize_config, parse_log, parse_status, reaction_for,
    reaction_for_with_rng, resolve_dev_config_path_with, sanitize_event, save_dev_config,
    summarize_state, CommitInfo, DevConfig, DevEvent, DevLinkQueue, DevStore, GitStatus, RepoState,
    DEV_PACE_MS, DEV_QUEUE_CAP, MAX_STATUS_FILES,
};
use seal_core::{Atlas, AtlasClip, Pet};
use serde_json::json;

static ENV_LOCK: Mutex<()> = Mutex::new(());

const CLEAN_STATUS: &str = "\
# branch.oid aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
# branch.head main
# branch.upstream origin/main
# branch.ab +0 -0";

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "seal_dev_test_{}_{}_{}",
            label,
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn minimal_atlas() -> Atlas {
    let clips = [
        ("idle", 4, 4.0, true),
        ("sleep", 4, 3.0, true),
        ("wake", 3, 8.0, false),
        ("sad", 3, 4.0, true),
        ("bubble", 6, 10.0, false),
        ("celebrate", 8, 12.0, false),
        ("clap", 4, 12.0, false),
        ("spin", 6, 14.0, false),
        ("happy", 6, 12.0, false),
        ("annoyed", 3, 8.0, false),
        ("dizzy", 4, 8.0, false),
        ("look_left", 2, 6.0, false),
        ("look_right", 2, 6.0, false),
    ]
    .into_iter()
    .map(|(name, frames, fps, looped)| {
        (
            name.to_owned(),
            AtlasClip {
                file: format!("{name}.png"),
                frame_w: 48,
                frame_h: 48,
                frames,
                fps,
                looped,
            },
        )
    })
    .collect();
    Atlas::new(clips)
}

#[test]
fn parse_status_reads_branch_upstream_ab_and_file_codes() {
    let input = "\
# branch.oid aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
# branch.head main
# branch.upstream origin/main
# branch.ab +2 -1
1 M. N... 100644 100644 100644 h1 h2 src/a.js
1 .M N... 100644 100644 100644 h1 h2 src/b.js
? yeni dosya.txt
u UU N... 100644 100644 100644 100644 h1 h2 h3 cakisma.js
2 R. N... 100644 100644 100644 h1 h2 R100 yeni.js\teski.js
! ignored.tmp";

    let status = parse_status(input);
    assert_eq!(status.branch, "main");
    assert_eq!(status.upstream, "origin/main");
    assert_eq!(status.ahead, 2);
    assert_eq!(status.behind, 1);
    assert!(!status.detached);
    assert_eq!(status.staged, 2);
    assert_eq!(status.unstaged, 1);
    assert_eq!(status.untracked, 1);
    assert_eq!(status.conflicts, 1);
    assert_eq!(status.changes, 5);
    assert_eq!(status.files.len(), 5);
    assert!(!status.truncated);
    assert!(status.files.iter().any(|f| f.path == "yeni dosya.txt"));
    assert!(status.files.iter().any(|f| f.path == "yeni.js"));
}

#[test]
fn parse_status_caps_at_50_files_and_sets_truncated() {
    let mut lines = String::from(CLEAN_STATUS);
    for i in 0..60 {
        lines.push_str(&format!("\n? file_{i:02}.txt"));
    }
    let status = parse_status(&lines);
    assert_eq!(status.changes, 60);
    assert_eq!(status.files.len(), MAX_STATUS_FILES);
    assert!(status.truncated);
}

#[test]
fn parse_status_handles_detached_initial_and_empty() {
    let detached = parse_status("# branch.oid (initial)\n# branch.head (detached)");
    assert!(detached.initial);
    assert!(detached.detached);
    assert_eq!(detached.branch, "");
    assert_eq!(detached.changes, 0);

    let empty = parse_status("");
    assert_eq!(empty.branch, "");
    assert!(empty.files.is_empty());

    assert_eq!(clean_text("  merhaba\n\t dünya  ", 10), "merhaba dü");
    assert_eq!(
        clean_path("  klasör adı\x07/dosya.rs  "),
        "klasör adı/dosya.rs"
    );
}

#[test]
fn parse_log_cleans_fields_and_returns_none_on_empty() {
    assert_eq!(
        parse_log("abc1234\x1fAda\x1f2 gün önce\x1fbalık sayacı\n"),
        Some(CommitInfo {
            hash: "abc1234".into(),
            author: "Ada".into(),
            when: "2 gün önce".into(),
            subject: "balık sayacı".into(),
        })
    );
    assert_eq!(parse_log("   "), None);
}

#[test]
fn diff_status_emits_only_meaningful_transitions() {
    let base = RepoState::ok(
        "C:/repo",
        GitStatus {
            branch: "main".into(),
            head: "aaa".into(),
            upstream: "origin/main".into(),
            ahead: 0,
            behind: 0,
            changes: 0,
            ..GitStatus::default()
        },
        None,
        0,
    );

    assert!(diff_status(None, &base).is_empty());

    let mut dirty_state = base.clone();
    dirty_state.status.changes = 2;
    dirty_state.status.files = vec![
        seal_core::dev::FileChange {
            path: "a.js".into(),
            code: "??".into(),
        },
        seal_core::dev::FileChange {
            path: "b.js".into(),
            code: "??".into(),
        },
    ];
    let dirty = diff_status(Some(&base), &dirty_state);
    assert_eq!(dirty.len(), 1);
    assert!(matches!(
        &dirty[0],
        DevEvent::Dirty { count: 2, files } if files == &vec!["a.js".to_string(), "b.js".to_string()]
    ));

    let mut commit_state = base.clone();
    commit_state.status.head = "bbb".into();
    commit_state.status.ahead = 1;
    commit_state.commit = Some(CommitInfo {
        hash: "bbb".into(),
        subject: "özellik".into(),
        author: "Ada".into(),
        when: "şimdi".into(),
    });
    let commit = diff_status(Some(&base), &commit_state);
    assert_eq!(commit.len(), 1);
    assert!(matches!(commit[0], DevEvent::Commit { .. }));

    let mut ahead_only = base.clone();
    ahead_only.status.ahead = 2;
    let unpushed = diff_status(Some(&base), &ahead_only);
    assert_eq!(unpushed, vec![DevEvent::Unpushed { count: 2 }]);

    let push = diff_status(Some(&ahead_only), &base);
    assert_eq!(push, vec![DevEvent::Push { count: 2, ahead: 0 }]);

    let mut one_change = base.clone();
    one_change.status.changes = 1;
    let clean = diff_status(Some(&one_change), &base);
    assert_eq!(clean, vec![DevEvent::Clean]);

    let mut branch_state = base.clone();
    branch_state.status.branch = "dene".into();
    let branch = diff_status(Some(&base), &branch_state);
    assert_eq!(
        branch,
        vec![DevEvent::Branch {
            from: "main".into(),
            to: "dene".into(),
        }]
    );
}

#[test]
fn sanitize_event_accepts_only_allowed_events_and_validates_loopback() {
    assert_eq!(
        sanitize_event(&json!({ "type": "build", "ok": false, "label": "tsc" })),
        Some(DevEvent::Build {
            ok: false,
            label: "tsc".into(),
            detail: None,
        })
    );

    assert_eq!(
        sanitize_event(&json!({ "type": "note", "text": "  kahve  molası " })),
        Some(DevEvent::Note {
            text: "kahve molası".into(),
        })
    );

    assert_eq!(
        sanitize_event(&json!({ "type": "note", "message": "yedek mesaj" })),
        Some(DevEvent::Note {
            text: "yedek mesaj".into(),
        })
    );

    assert_eq!(sanitize_event(&json!({ "type": "exec", "ok": true })), None);
    assert_eq!(
        sanitize_event(&json!({ "type": "build", "ok": "yes" })),
        None
    );
    assert_eq!(
        sanitize_event(&json!({ "type": "note", "text": "   " })),
        None
    );
    assert_eq!(sanitize_event(&serde_json::Value::Null), None);

    let long_label = "x".repeat(500);
    let long = sanitize_event(&json!({ "type": "test", "ok": true, "label": long_label })).unwrap();
    match long {
        DevEvent::Test { label, .. } => assert_eq!(label.chars().count(), 60),
        other => panic!("unexpected event: {other:?}"),
    }

    assert!(is_loopback("127.0.0.1"));
    assert!(is_loopback("127.0.0.42"));
    assert!(is_loopback("::1"));
    assert!(is_loopback("::ffff:127.0.0.1"));
    assert!(is_loopback("localhost"));
    assert!(!is_loopback("192.168.1.50"));
}

#[test]
fn summarize_state_produces_short_readable_line() {
    assert_eq!(summarize_state(None), "bekliyor");
    let err_state = RepoState::err("C:/repo", "yok", 0);
    assert_eq!(summarize_state(Some(&err_state)), "repo okunamadı");

    let clean_ahead = RepoState::ok(
        "C:/repo",
        GitStatus {
            branch: "main".into(),
            changes: 0,
            ahead: 1,
            behind: 0,
            ..GitStatus::default()
        },
        None,
        0,
    );
    assert_eq!(summarize_state(Some(&clean_ahead)), "main · temiz · ↑1");

    let dirty_behind = RepoState::ok(
        "C:/repo",
        GitStatus {
            branch: "dev".into(),
            changes: 3,
            ahead: 0,
            behind: 2,
            ..GitStatus::default()
        },
        None,
        0,
    );
    assert_eq!(
        summarize_state(Some(&dirty_behind)),
        "dev · 3 değişiklik · ↓2"
    );
}

#[test]
fn normalize_config_falls_back_to_safe_defaults() {
    assert_eq!(
        normalize_config(
            Some(&json!({ "enabled": 1, "repo": "   ", "port": 80, "pollMs": 5 })),
            "D:/repo",
        ),
        DevConfig {
            enabled: false,
            repo: "D:/repo".into(),
            port: 47654,
            poll_ms: 8000,
        }
    );

    assert_eq!(
        normalize_config(
            Some(
                &json!({ "enabled": true, "repo": " C:/work/app ", "port": 50000, "pollMs": 12000 })
            ),
            "D:/repo",
        ),
        DevConfig {
            enabled: true,
            repo: "C:/work/app".into(),
            port: 50000,
            poll_ms: 12000,
        }
    );

    assert_eq!(clamp_poll_ms(0), 8000);
    assert_eq!(clamp_poll_ms(100), 3000);
    assert_eq!(clamp_poll_ms(120_000), 60000);
}

#[test]
fn dev_store_reads_bom_json_and_writes_atomically_and_honors_env_override() {
    let _guard = ENV_LOCK.lock().unwrap();
    let dir = TempDir::new("store");
    let file = dir.path().join("dev.json");

    let bom_payload = format!(
        "\u{FEFF}{}",
        json!({ "enabled": true, "repo": " C:/repo ", "port": 50001, "pollMs": 9000 })
    );
    fs::write(&file, bom_payload).unwrap();

    let mut store = DevStore::new(&file, "D:/varsayilan");
    assert_eq!(
        store.load(),
        DevConfig {
            enabled: true,
            repo: "C:/repo".into(),
            port: 50001,
            poll_ms: 9000,
        }
    );

    store.set(&json!({ "enabled": false })).unwrap();
    let mut reloaded = DevStore::new(&file, "D:/varsayilan");
    let cfg = reloaded.load();
    assert!(!cfg.enabled);
    assert_eq!(cfg.repo, "C:/repo");
    assert_eq!(cfg.port, 50001);
    assert!(!dir.path().join("dev.json.tmp").exists());

    let override_file = dir.path().join("custom.json");
    assert_eq!(
        resolve_dev_config_path_with(&file, Some(override_file.as_os_str())),
        override_file
    );

    std::env::set_var("FOK_DEV_CONFIG", &override_file);
    let save_res = save_dev_config(
        &file,
        &DevConfig {
            enabled: true,
            repo: "E:/overridden".into(),
            port: 49000,
            poll_ms: 5000,
        },
    );
    let loaded_override = load_dev_config(&file, "D:/varsayilan");
    std::env::remove_var("FOK_DEV_CONFIG");

    save_res.unwrap();
    assert_eq!(loaded_override.repo, "E:/overridden");
    assert_eq!(loaded_override.port, 49000);
    assert!(override_file.exists());
}

#[test]
fn reaction_for_maps_events_to_clip_toast_and_rewards() {
    let mut rng = StdRng::seed_from_u64(42);
    let commit = reaction_for_with_rng(
        Some(&DevEvent::Commit {
            hash: "abc1234".into(),
            subject: "balık sayacı".into(),
            author: "Ada".into(),
        }),
        &mut rng,
    );
    assert_eq!(commit.clip, "celebrate");
    assert!(commit.toast.contains("balık sayacı"));
    assert!(commit.happiness > 0);
    assert!(commit.xp > 0);

    let failed_build = reaction_for(Some(&DevEvent::Build {
        ok: false,
        label: "tsc".into(),
        detail: None,
    }));
    assert_eq!(failed_build.clip, "sad");
    assert!(failed_build.happiness < 0);
    assert!(failed_build.toast.contains("tsc"));

    let passed_test = reaction_for(Some(&DevEvent::Test {
        ok: true,
        label: "vitest".into(),
        detail: None,
    }));
    assert_eq!(passed_test.clip, "clap");
    assert!(passed_test.toast.contains("vitest"));

    let note = reaction_for(Some(&DevEvent::Note {
        text: "kahve molası".into(),
    }));
    assert_eq!(note.clip, "bubble");
    assert_eq!(note.toast, "kahve molası");

    assert_eq!(reaction_for(None).clip, "bubble");
}

#[test]
fn describe_event_produces_short_panel_label() {
    assert_eq!(
        describe_event(Some(&DevEvent::Test {
            ok: true,
            label: "vitest".into(),
            detail: None,
        })),
        "test geçti · vitest"
    );
    assert_eq!(
        describe_event(Some(&DevEvent::Dirty {
            count: 3,
            files: vec![],
        })),
        "3 dosya değişti"
    );
    assert_eq!(
        describe_event(Some(&DevEvent::Note {
            text: "selam".into(),
        })),
        "selam"
    );
    assert_eq!(describe_event(None), "—");
}

#[test]
fn dev_link_queue_enforces_cap_pacing_disabled_filter_and_pet_rewards() {
    let mut pet = Pet::new(minimal_atlas());
    pet.needs.happiness = 97.0;
    pet.sleep();
    assert!(pet.sleeping);

    let mut queue = DevLinkQueue::new();

    assert!(!queue.enqueue(
        DevEvent::Build {
            ok: true,
            label: "cargo".into(),
            detail: None,
        },
        false
    ));
    assert!(queue.enqueue(
        DevEvent::Note {
            text: "her zaman kabul".into(),
        },
        false
    ));
    assert_eq!(queue.len(), 1);

    for i in 0..25 {
        assert!(queue.enqueue(
            DevEvent::Note {
                text: format!("n-{i}"),
            },
            true
        ));
    }
    assert_eq!(queue.len(), DEV_QUEUE_CAP);

    let first = queue.pump(1000, &mut pet).unwrap();
    assert_eq!(first.event, DevEvent::Note { text: "n-5".into() });
    assert!(!pet.sleeping);
    assert_eq!(pet.state, "bubble");

    assert!(queue.pump(1000 + DEV_PACE_MS - 1, &mut pet).is_none());

    let mut drain_time = 1000 + DEV_PACE_MS;
    while queue.pump(drain_time, &mut pet).is_some() {
        drain_time += DEV_PACE_MS;
    }

    let start_xp = pet.xp;
    let start_coins = pet.coins;
    assert!(queue.enqueue(
        DevEvent::Deploy {
            ok: true,
            label: "prod".into(),
            detail: None,
        },
        true
    ));
    let deployed = queue.pump(drain_time + DEV_PACE_MS, &mut pet).unwrap();
    assert_eq!(deployed.reaction.clip, "celebrate");
    assert_eq!(pet.state, "celebrate");
    assert_eq!(pet.xp, start_xp + 4);
    assert_eq!(pet.coins, start_coins + 3);
    assert_eq!(pet.needs.happiness, 100.0);
}
