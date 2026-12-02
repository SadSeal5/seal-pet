use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const EVENT_TYPES: [&str; 4] = ["build", "test", "deploy", "note"];
pub const MAX_STATUS_FILES: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub label: usize,
    pub detail: usize,
    pub note: usize,
    pub hash: usize,
    pub author: usize,
    pub when: usize,
    pub subject: usize,
    pub path: usize,
    pub branch: usize,
    pub upstream: usize,
    pub error: usize,
}

pub const LIMITS: Limits = Limits {
    label: 60,
    detail: 240,
    note: 220,
    hash: 40,
    author: 40,
    when: 32,
    subject: 160,
    path: 240,
    branch: 120,
    upstream: 160,
    error: 200,
};

pub fn is_valid_event_type(value: &str) -> bool {
    EVENT_TYPES.contains(&value)
}

fn is_ascii_ctrl(c: char) -> bool {
    matches!(c as u32, 0x00..=0x1f | 0x7f)
}

pub(crate) fn truncate_chars(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}

pub fn clean_text(value: &str, max: usize) -> String {
    let mut out = String::with_capacity(value.len().min(max.saturating_mul(4)));
    let mut prev_space = true;
    for c in value.chars() {
        if is_ascii_ctrl(c) || c.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(c);
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    if out.chars().count() > max {
        truncate_chars(&out, max)
    } else {
        out
    }
}

pub fn clean_path(value: &str) -> String {
    let stripped: String = value.chars().filter(|&c| !is_ascii_ctrl(c)).collect();
    let trimmed = stripped.trim();
    truncate_chars(trimmed, LIMITS.path)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
    pub path: String,
    pub code: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitStatus {
    pub branch: String,
    pub head: String,
    pub upstream: String,
    pub ahead: u32,
    pub behind: u32,
    pub detached: bool,
    pub initial: bool,
    pub staged: u32,
    pub unstaged: u32,
    pub untracked: u32,
    pub conflicts: u32,
    pub changes: u32,
    pub files: Vec<FileChange>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitInfo {
    pub hash: String,
    pub author: String,
    pub when: String,
    pub subject: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoState {
    pub ok: bool,
    #[serde(default)]
    pub repo: String,
    #[serde(flatten)]
    pub status: GitStatus,
    #[serde(default)]
    pub commit: Option<CommitInfo>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub checked_at: u64,
}

impl RepoState {
    pub fn ok(
        repo: impl Into<String>,
        status: GitStatus,
        commit: Option<CommitInfo>,
        checked_at: u64,
    ) -> Self {
        Self {
            ok: true,
            repo: repo.into(),
            status,
            commit,
            error: None,
            checked_at,
        }
    }

    pub fn err(repo: impl Into<String>, message: &str, checked_at: u64) -> Self {
        Self {
            ok: false,
            repo: repo.into(),
            status: GitStatus::default(),
            commit: None,
            error: Some(clean_text(message, LIMITS.error)),
            checked_at,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DevEventKind {
    Commit,
    Branch,
    Upstream,
    Push,
    Dirty,
    Clean,
    Unpushed,
    Build,
    Test,
    Deploy,
    Note,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DevEvent {
    Commit {
        hash: String,
        subject: String,
        author: String,
    },
    Branch {
        from: String,
        to: String,
    },
    Upstream {
        from: String,
        to: String,
    },
    Push {
        count: u32,
        ahead: u32,
    },
    Dirty {
        count: u32,
        files: Vec<String>,
    },
    Clean,
    Unpushed {
        count: u32,
    },
    Build {
        ok: bool,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    Test {
        ok: bool,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    Deploy {
        ok: bool,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    Note {
        text: String,
    },
}

impl DevEvent {
    pub fn kind(&self) -> DevEventKind {
        match self {
            Self::Commit { .. } => DevEventKind::Commit,
            Self::Branch { .. } => DevEventKind::Branch,
            Self::Upstream { .. } => DevEventKind::Upstream,
            Self::Push { .. } => DevEventKind::Push,
            Self::Dirty { .. } => DevEventKind::Dirty,
            Self::Clean => DevEventKind::Clean,
            Self::Unpushed { .. } => DevEventKind::Unpushed,
            Self::Build { .. } => DevEventKind::Build,
            Self::Test { .. } => DevEventKind::Test,
            Self::Deploy { .. } => DevEventKind::Deploy,
            Self::Note { .. } => DevEventKind::Note,
        }
    }
}

fn parse_branch_header(line: &str, out: &mut GitStatus) {
    if let Some(rest) = line.strip_prefix("# branch.oid ") {
        let value = rest.trim();
        if value == "(initial)" {
            out.initial = true;
        } else {
            out.head = clean_text(value, LIMITS.hash);
        }
    } else if let Some(rest) = line.strip_prefix("# branch.head ") {
        let value = rest.trim();
        if value == "(detached)" {
            out.detached = true;
        } else {
            out.branch = clean_text(value, LIMITS.branch);
        }
    } else if let Some(rest) = line.strip_prefix("# branch.upstream ") {
        out.upstream = clean_text(rest, LIMITS.upstream);
    } else if let Some(rest) = line.strip_prefix("# branch.ab ") {
        let trimmed = rest.trim();
        if let Some((a, b)) = trimmed.split_once(char::is_whitespace) {
            let b = b.trim_start();
            if let (Some(a_digits), Some(b_digits)) = (a.strip_prefix('+'), b.strip_prefix('-')) {
                if !a_digits.is_empty()
                    && a_digits.bytes().all(|c| c.is_ascii_digit())
                    && !b_digits.is_empty()
                    && b_digits.bytes().all(|c| c.is_ascii_digit())
                {
                    if let (Ok(ahead), Ok(behind)) =
                        (a_digits.parse::<u32>(), b_digits.parse::<u32>())
                    {
                        out.ahead = ahead;
                        out.behind = behind;
                    }
                }
            }
        }
    }
}

pub fn parse_status(text: &str) -> GitStatus {
    let mut out = GitStatus::default();

    for line in text.lines() {
        if line.is_empty() {
            continue;
        }
        if line.starts_with("# ") {
            parse_branch_header(line, &mut out);
            continue;
        }

        let Some(kind) = line.chars().next() else {
            continue;
        };

        let (code, raw_path) = match kind {
            '1' | '2' => {
                let code_part = line.split(' ').nth(1).unwrap_or("");
                let code = if code_part.is_empty() {
                    ".."
                } else {
                    code_part
                };
                let skip = if kind == '1' { 8 } else { 9 };
                let path_part = line.splitn(skip + 1, ' ').nth(skip).unwrap_or("");
                let primary_path = path_part.split('\t').next().unwrap_or("");
                let mut chars = code.chars();
                if chars.next().is_some_and(|c| c != '.') {
                    out.staged += 1;
                }
                if chars.next().is_some_and(|c| c != '.') {
                    out.unstaged += 1;
                }
                (code.to_owned(), primary_path.to_owned())
            }
            'u' => {
                let code_part = line.split(' ').nth(1).unwrap_or("");
                let code = if code_part.is_empty() {
                    "UU"
                } else {
                    code_part
                };
                let path_part = line.splitn(11, ' ').nth(10).unwrap_or("");
                out.conflicts += 1;
                (code.to_owned(), path_part.to_owned())
            }
            '?' => {
                out.untracked += 1;
                ("??".to_owned(), line.chars().skip(2).collect())
            }
            _ => continue,
        };

        let path = clean_path(&raw_path);
        if path.is_empty() {
            continue;
        }

        out.changes += 1;
        if out.files.len() < MAX_STATUS_FILES {
            out.files.push(FileChange { path, code });
        } else {
            out.truncated = true;
        }
    }

    out
}

pub fn parse_log(text: &str) -> Option<CommitInfo> {
    let raw = text
        .strip_suffix("\r\n")
        .or_else(|| text.strip_suffix('\n'))
        .unwrap_or(text);
    if raw.trim().is_empty() {
        return None;
    }

    let mut parts = raw.split('\x1f');
    let hash_raw = parts.next().unwrap_or("");
    if hash_raw.is_empty() {
        return None;
    }
    let author_raw = parts.next().unwrap_or("");
    let when_raw = parts.next().unwrap_or("");
    let subject_raw = parts.next().unwrap_or("");

    Some(CommitInfo {
        hash: clean_text(hash_raw, LIMITS.hash),
        author: clean_text(author_raw, LIMITS.author),
        when: clean_text(when_raw, LIMITS.when),
        subject: clean_text(subject_raw, LIMITS.subject),
    })
}

pub fn diff_status(prev: Option<&RepoState>, next: &RepoState) -> Vec<DevEvent> {
    let mut events = Vec::new();
    let Some(prev) = prev else {
        return events;
    };
    if !prev.ok || !next.ok {
        return events;
    }

    let mut committed = false;

    if !prev.status.head.is_empty()
        && !next.status.head.is_empty()
        && prev.status.head != next.status.head
    {
        committed = true;
        let hash = next
            .commit
            .as_ref()
            .map(|c| c.hash.as_str())
            .filter(|h| !h.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| truncate_chars(&next.status.head, 7));
        let subject = next
            .commit
            .as_ref()
            .map(|c| c.subject.clone())
            .unwrap_or_default();
        let author = next
            .commit
            .as_ref()
            .map(|c| c.author.clone())
            .unwrap_or_default();
        events.push(DevEvent::Commit {
            hash,
            subject,
            author,
        });
    }

    if (!prev.status.branch.is_empty() || !next.status.branch.is_empty())
        && prev.status.branch != next.status.branch
    {
        events.push(DevEvent::Branch {
            from: prev.status.branch.clone(),
            to: next.status.branch.clone(),
        });
    }

    if !prev.status.upstream.is_empty()
        && !next.status.upstream.is_empty()
        && prev.status.upstream != next.status.upstream
    {
        events.push(DevEvent::Upstream {
            from: prev.status.upstream.clone(),
            to: next.status.upstream.clone(),
        });
    }

    if next.status.ahead < prev.status.ahead {
        events.push(DevEvent::Push {
            count: prev.status.ahead - next.status.ahead,
            ahead: next.status.ahead,
        });
    }

    if prev.status.changes == 0 && next.status.changes > 0 {
        events.push(DevEvent::Dirty {
            count: next.status.changes,
            files: next
                .status
                .files
                .iter()
                .take(3)
                .map(|file| file.path.clone())
                .collect(),
        });
    } else if prev.status.changes > 0 && next.status.changes == 0 && !committed {
        events.push(DevEvent::Clean);
    }

    if !committed && next.status.ahead > prev.status.ahead {
        events.push(DevEvent::Unpushed {
            count: next.status.ahead,
        });
    }

    events
}

pub fn sanitize_event(input: &Value) -> Option<DevEvent> {
    let obj = input.as_object()?;
    let raw_type = obj.get("type").and_then(Value::as_str)?;
    let kind = clean_text(raw_type, 16).to_lowercase();
    if !is_valid_event_type(&kind) {
        return None;
    }

    if kind == "note" {
        let text_val = match obj.get("text") {
            Some(Value::Null) | None => obj.get("message"),
            Some(v) => Some(v),
        };
        let text = text_val
            .and_then(Value::as_str)
            .map(|s| clean_text(s, LIMITS.note))
            .unwrap_or_default();
        return (!text.is_empty()).then_some(DevEvent::Note { text });
    }

    let ok = obj.get("ok").and_then(Value::as_bool)?;
    let label = obj
        .get("label")
        .and_then(Value::as_str)
        .map(|s| clean_text(s, LIMITS.label))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "is".to_owned());
    let detail = obj
        .get("detail")
        .and_then(Value::as_str)
        .map(|s| clean_text(s, LIMITS.detail))
        .filter(|s| !s.is_empty());

    match kind.as_str() {
        "build" => Some(DevEvent::Build { ok, label, detail }),
        "test" => Some(DevEvent::Test { ok, label, detail }),
        "deploy" => Some(DevEvent::Deploy { ok, label, detail }),
        _ => None,
    }
}

pub fn summarize_state(state: Option<&RepoState>) -> String {
    let Some(state) = state else {
        return "bekliyor".to_owned();
    };
    if !state.ok {
        return if state.error.as_deref().is_some_and(|e| !e.is_empty()) {
            "repo okunamadı".to_owned()
        } else {
            "bekliyor".to_owned()
        };
    }

    let mut parts = Vec::with_capacity(4);
    let head_label = if !state.status.branch.is_empty() {
        state.status.branch.as_str()
    } else if state.status.detached {
        "detached"
    } else {
        "repo"
    };
    parts.push(head_label.to_owned());

    if state.status.changes > 0 {
        parts.push(format!("{} değişiklik", state.status.changes));
    } else {
        parts.push("temiz".to_owned());
    }

    if state.status.ahead > 0 {
        parts.push(format!("↑{}", state.status.ahead));
    }
    if state.status.behind > 0 {
        parts.push(format!("↓{}", state.status.behind));
    }

    parts.join(" · ")
}

pub fn is_loopback(address: &str) -> bool {
    address == "127.0.0.1"
        || address == "::1"
        || address == "::ffff:127.0.0.1"
        || address == "localhost"
        || address.starts_with("127.")
}
