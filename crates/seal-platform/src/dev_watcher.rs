use std::collections::HashMap;
use std::ffi::OsString;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use seal_core::dev::{
    clamp_poll_ms, clean_text, diff_status, parse_log, parse_status, DevEvent, DevEventKind,
    RepoState, DEFAULT_POLL_MS as CORE_DEFAULT_POLL_MS, LIMITS, MAX_POLL_MS as CORE_MAX_POLL_MS,
    MIN_POLL_MS as CORE_MIN_POLL_MS,
};

pub const DEFAULT_POLL_MS: u64 = CORE_DEFAULT_POLL_MS;
pub const GIT_TIMEOUT_MS: u64 = 8000;
pub const MIN_POLL_MS: u64 = CORE_MIN_POLL_MS;
pub const MAX_POLL_MS: u64 = CORE_MAX_POLL_MS;
const MAX_GIT_BUFFER: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitOutput {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
    pub error: Option<String>,
}

pub trait GitRunner: Send + Sync {
    fn run(&self, repo: &str, args: &[&str], timeout: Duration) -> GitOutput;
}

pub trait Clock: Send + Sync {
    fn now_ms(&self) -> u64;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64
    }
}

impl<F> Clock for F
where
    F: Fn() -> u64 + Send + Sync,
{
    fn now_ms(&self) -> u64 {
        (self)()
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemGitRunner;

fn read_capped<R: Read>(mut reader: R, cap: usize) -> (String, bool) {
    let mut buf = Vec::new();
    let mut chunk = [0_u8; 8192];
    let mut overflow = false;
    loop {
        match reader.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if buf.len() < cap {
                    let take = (cap - buf.len()).min(n);
                    buf.extend_from_slice(&chunk[..take]);
                    if take < n {
                        overflow = true;
                    }
                } else {
                    overflow = true;
                }
            }
        }
    }
    (String::from_utf8_lossy(&buf).into_owned(), overflow)
}

impl GitRunner for SystemGitRunner {
    fn run(&self, repo: &str, args: &[&str], timeout: Duration) -> GitOutput {
        let git_bin = std::env::var_os("FOK_GIT")
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| OsString::from("git"));

        let mut cmd = Command::new(git_bin);
        cmd.arg("-C")
            .arg(repo)
            .arg("-c")
            .arg("core.quotepath=false")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = match cmd.spawn() {
            Ok(child) => child,
            Err(err) => {
                return GitOutput {
                    ok: false,
                    stdout: String::new(),
                    stderr: String::new(),
                    error: Some(clean_text(&err.to_string(), LIMITS.error)),
                };
            }
        };

        let stdout_pipe = child.stdout.take();
        let stderr_pipe = child.stderr.take();

        let out_handle = thread::spawn(move || {
            stdout_pipe
                .map(|r| read_capped(r, MAX_GIT_BUFFER))
                .unwrap_or_default()
        });
        let err_handle = thread::spawn(move || {
            stderr_pipe
                .map(|r| read_capped(r, MAX_GIT_BUFFER))
                .unwrap_or_default()
        });

        let deadline = Instant::now() + timeout;
        let mut timed_out = false;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => {
                    let now = Instant::now();
                    if now >= deadline {
                        timed_out = true;
                        let _ = child.kill();
                        break child.wait().ok();
                    }
                    thread::sleep((deadline - now).min(Duration::from_millis(10)));
                }
                Err(_) => break None,
            }
        };

        let (stdout, out_overflow) = out_handle.join().unwrap_or_default();
        let (stderr, _) = err_handle.join().unwrap_or_default();

        if timed_out {
            return GitOutput {
                ok: false,
                stdout,
                stderr,
                error: Some("git zaman aşımı".to_owned()),
            };
        }

        if out_overflow {
            return GitOutput {
                ok: false,
                stdout,
                stderr,
                error: Some("git çıktısı çok büyük".to_owned()),
            };
        }

        let success = status.is_some_and(|s| s.success());
        let error = if success {
            None
        } else {
            let msg = status
                .and_then(|s| s.code())
                .map(|c| format!("git çıkış kodu: {c}"))
                .unwrap_or_else(|| "git hatası".to_owned());
            Some(clean_text(&msg, LIMITS.error))
        };

        GitOutput {
            ok: success,
            stdout,
            stderr,
            error,
        }
    }
}

pub fn probe_repo(repo: &str, git: &dyn GitRunner, timeout: Duration) -> Result<(), String> {
    if repo.is_empty() {
        return Err("repo seçilmedi".to_owned());
    }

    let result = git.run(repo, &["rev-parse", "--is-inside-work-tree"], timeout);
    if !result.ok {
        let msg = if !result.stderr.is_empty() {
            result.stderr.as_str()
        } else {
            result.error.as_deref().unwrap_or("git hatası")
        };
        return Err(clean_text(msg, LIMITS.error));
    }

    if clean_text(&result.stdout, 10) == "true" {
        Ok(())
    } else {
        Err("bu klasör bir git deposu değil".to_owned())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cooldowns {
    pub commit: u64,
    pub branch: u64,
    pub upstream: u64,
    pub push: u64,
    pub dirty: u64,
    pub clean: u64,
    pub unpushed: u64,
}

impl Default for Cooldowns {
    fn default() -> Self {
        Self {
            commit: 0,
            branch: 0,
            upstream: 0,
            push: 0,
            dirty: 15000,
            clean: 4000,
            unpushed: 20000,
        }
    }
}

impl Cooldowns {
    pub fn for_kind(&self, kind: DevEventKind) -> u64 {
        match kind {
            DevEventKind::Commit => self.commit,
            DevEventKind::Branch => self.branch,
            DevEventKind::Upstream => self.upstream,
            DevEventKind::Push => self.push,
            DevEventKind::Dirty => self.dirty,
            DevEventKind::Clean => self.clean,
            DevEventKind::Unpushed => self.unpushed,
            DevEventKind::Build
            | DevEventKind::Test
            | DevEventKind::Deploy
            | DevEventKind::Note => 0,
        }
    }
}

pub type UpdateCallback = Arc<dyn Fn(&RepoState) + Send + Sync>;
pub type EventCallback = Arc<dyn Fn(&DevEvent) + Send + Sync>;

pub struct DevWatcherConfig {
    pub repo: String,
    pub poll_ms: u64,
    pub git_timeout: Duration,
    pub git_runner: Arc<dyn GitRunner>,
    pub clock: Arc<dyn Clock>,
    pub cooldowns: Cooldowns,
    pub on_update: Option<UpdateCallback>,
    pub on_event: Option<EventCallback>,
}

impl Default for DevWatcherConfig {
    fn default() -> Self {
        Self {
            repo: String::new(),
            poll_ms: DEFAULT_POLL_MS,
            git_timeout: Duration::from_millis(GIT_TIMEOUT_MS),
            git_runner: Arc::new(SystemGitRunner),
            clock: Arc::new(SystemClock),
            cooldowns: Cooldowns::default(),
            on_update: None,
            on_event: None,
        }
    }
}

struct WatcherState {
    repo: String,
    poll_ms: u64,
    state: Option<RepoState>,
    prev: Option<RepoState>,
    running: bool,
    busy: bool,
    generation: u64,
    last_event_at: HashMap<DevEventKind, u64>,
}

struct WatcherInner {
    data: Mutex<WatcherState>,
    wake_mu: Mutex<bool>,
    wake_cv: Condvar,
    git_timeout: Duration,
    git_runner: Arc<dyn GitRunner>,
    clock: Arc<dyn Clock>,
    cooldowns: Cooldowns,
    on_update: Option<UpdateCallback>,
    on_event: Option<EventCallback>,
}

pub struct DevWatcher {
    inner: Arc<WatcherInner>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl DevWatcher {
    pub fn new(config: DevWatcherConfig) -> Self {
        let poll_ms = clamp_poll_ms(config.poll_ms);
        let inner = Arc::new(WatcherInner {
            data: Mutex::new(WatcherState {
                repo: config.repo,
                poll_ms,
                state: None,
                prev: None,
                running: false,
                busy: false,
                generation: 0,
                last_event_at: HashMap::new(),
            }),
            wake_mu: Mutex::new(false),
            wake_cv: Condvar::new(),
            git_timeout: config.git_timeout,
            git_runner: config.git_runner,
            clock: config.clock,
            cooldowns: config.cooldowns,
            on_update: config.on_update,
            on_event: config.on_event,
        });
        Self {
            inner,
            worker: Mutex::new(None),
        }
    }

    pub fn state(&self) -> Option<RepoState> {
        self.inner
            .data
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .state
            .clone()
    }

    pub fn repo(&self) -> String {
        self.inner
            .data
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .repo
            .clone()
    }

    pub fn poll_ms(&self) -> u64 {
        self.inner
            .data
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .poll_ms
    }

    pub fn is_running(&self) -> bool {
        self.inner
            .data
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .running
    }

    pub fn set_repo(&self, repo: impl Into<String>) {
        let running = {
            let mut st = self.inner.data.lock().unwrap_or_else(|e| e.into_inner());
            st.repo = repo.into();
            st.prev = None;
            st.state = None;
            st.last_event_at.clear();
            st.generation = st.generation.wrapping_add(1);
            st.running
        };
        if running {
            self.refresh();
        }
    }

    pub fn refresh(&self) -> RepoState {
        refresh_inner(&self.inner)
    }

    pub fn start(&self) {
        let mut worker = self.worker.lock().unwrap_or_else(|e| e.into_inner());
        let poll_ms = {
            let mut st = self.inner.data.lock().unwrap_or_else(|e| e.into_inner());
            if st.running {
                return;
            }
            st.running = true;
            st.poll_ms
        };
        {
            let mut stop_flag = self.inner.wake_mu.lock().unwrap_or_else(|e| e.into_inner());
            *stop_flag = false;
        }

        let inner = Arc::clone(&self.inner);
        let handle = thread::Builder::new()
            .name("seal-dev-watcher".to_owned())
            .spawn(move || {
                refresh_inner(&inner);
                let interval = Duration::from_millis(poll_ms);
                loop {
                    let guard = inner.wake_mu.lock().unwrap_or_else(|e| e.into_inner());
                    if *guard {
                        break;
                    }
                    let (guard, _) = inner
                        .wake_cv
                        .wait_timeout(guard, interval)
                        .unwrap_or_else(|e| e.into_inner());
                    if *guard {
                        break;
                    }
                    drop(guard);
                    refresh_inner(&inner);
                }
            })
            .expect("failed to spawn dev watcher thread");
        *worker = Some(handle);
    }

    pub fn stop(&self) {
        {
            let mut st = self.inner.data.lock().unwrap_or_else(|e| e.into_inner());
            st.running = false;
        }
        {
            let mut stop_flag = self.inner.wake_mu.lock().unwrap_or_else(|e| e.into_inner());
            *stop_flag = true;
            self.inner.wake_cv.notify_all();
        }
        let handle = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

impl Drop for DevWatcher {
    fn drop(&mut self) {
        self.stop();
    }
}

fn fail_inner(inner: &WatcherInner, repo: String, message: &str, generation: u64) -> RepoState {
    let checked_at = inner.clock.now_ms();
    let state = RepoState::err(repo, message, checked_at);
    {
        let mut st = inner.data.lock().unwrap_or_else(|e| e.into_inner());
        st.busy = false;
        if st.generation != generation {
            return st.state.clone().unwrap_or(state);
        }
        st.state = Some(state.clone());
    }
    if let Some(cb) = &inner.on_update {
        cb(&state);
    }
    state
}

fn should_emit(
    last_event_at: &mut HashMap<DevEventKind, u64>,
    cooldowns: &Cooldowns,
    kind: DevEventKind,
    now_ms: u64,
) -> bool {
    let cooldown = cooldowns.for_kind(kind);
    if let Some(&last) = last_event_at.get(&kind) {
        if now_ms.saturating_sub(last) < cooldown {
            return false;
        }
    }
    last_event_at.insert(kind, now_ms);
    true
}

fn refresh_inner(inner: &WatcherInner) -> RepoState {
    let (repo, generation) = {
        let mut st = inner.data.lock().unwrap_or_else(|e| e.into_inner());
        if st.busy {
            let fallback_repo = st.repo.clone();
            return st
                .state
                .clone()
                .unwrap_or_else(|| RepoState::err(fallback_repo, "meşgul", inner.clock.now_ms()));
        }
        if st.repo.is_empty() {
            let gen = st.generation;
            drop(st);
            return fail_inner(inner, String::new(), "repo seçilmedi", gen);
        }
        st.busy = true;
        (st.repo.clone(), st.generation)
    };

    if let Err(err) = probe_repo(&repo, inner.git_runner.as_ref(), inner.git_timeout) {
        return fail_inner(inner, repo, &err, generation);
    }

    let status_result = inner.git_runner.run(
        &repo,
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "--untracked-files=normal",
        ],
        inner.git_timeout,
    );
    let log_result = inner.git_runner.run(
        &repo,
        &["log", "-1", "--pretty=format:%h%x1f%an%x1f%ar%x1f%s"],
        inner.git_timeout,
    );

    if !status_result.ok {
        let msg = if !status_result.stderr.is_empty() {
            status_result.stderr.as_str()
        } else {
            status_result
                .error
                .as_deref()
                .unwrap_or("git status başarısız")
        };
        return fail_inner(inner, repo, msg, generation);
    }

    let parsed = parse_status(&status_result.stdout);
    let commit = if log_result.ok {
        parse_log(&log_result.stdout)
    } else {
        None
    };
    let checked_at = inner.clock.now_ms();
    let next = RepoState::ok(repo, parsed, commit, checked_at);

    let emit_events = {
        let mut st = inner.data.lock().unwrap_or_else(|e| e.into_inner());
        st.busy = false;
        if st.generation != generation {
            return st.state.clone().unwrap_or(next);
        }
        let raw_events = diff_status(st.prev.as_ref(), &next);
        st.prev = Some(next.clone());
        st.state = Some(next.clone());

        let mut allowed = Vec::new();
        for event in raw_events {
            let now_ms = inner.clock.now_ms();
            if should_emit(
                &mut st.last_event_at,
                &inner.cooldowns,
                event.kind(),
                now_ms,
            ) {
                allowed.push(event);
            }
        }
        allowed
    };

    if let Some(cb) = &inner.on_update {
        cb(&next);
    }
    if let Some(cb) = &inner.on_event {
        for event in &emit_events {
            cb(event);
        }
    }

    next
}
