use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::CoreError;

use super::core::truncate_chars;

pub const DEFAULT_DEV_PORT: u16 = 47654;
pub const DEFAULT_POLL_MS: u64 = 8000;
pub const MIN_POLL_MS: u64 = 3000;
pub const MAX_POLL_MS: u64 = 60000;
pub const MIN_DEV_PORT: u16 = 1024;
pub const MAX_DEV_PORT: u16 = 65535;
pub const MAX_REPO_LEN: usize = 400;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DevConfig {
    pub enabled: bool,
    pub repo: String,
    pub port: u16,
    pub poll_ms: u64,
}

impl Default for DevConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            repo: String::new(),
            port: DEFAULT_DEV_PORT,
            poll_ms: DEFAULT_POLL_MS,
        }
    }
}

pub fn clamp_poll_ms(ms: u64) -> u64 {
    if ms == 0 {
        DEFAULT_POLL_MS
    } else {
        ms.clamp(MIN_POLL_MS, MAX_POLL_MS)
    }
}

fn parse_int_in_range(val: Option<&Value>, min: i64, max: i64) -> Option<i64> {
    let v = val?;
    let n = match v {
        Value::Number(num) => {
            if let Some(i) = num.as_i64() {
                i
            } else if let Some(u) = num.as_u64() {
                i64::try_from(u).ok()?
            } else {
                let f = num.as_f64()?;
                if f.is_finite() && f.fract() == 0.0 && f >= min as f64 && f <= max as f64 {
                    f as i64
                } else {
                    return None;
                }
            }
        }
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return None;
            }
            trimmed.parse::<i64>().ok()?
        }
        _ => return None,
    };
    (n >= min && n <= max).then_some(n)
}

pub fn normalize_config(raw: Option<&Value>, default_repo: &str) -> DevConfig {
    let Some(obj) = raw.and_then(Value::as_object) else {
        return DevConfig {
            repo: default_repo.to_owned(),
            ..DevConfig::default()
        };
    };

    let enabled = obj.get("enabled").and_then(Value::as_bool) == Some(true);
    let repo = obj
        .get("repo")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| truncate_chars(s, MAX_REPO_LEN))
        .unwrap_or_else(|| default_repo.to_owned());

    let port = parse_int_in_range(obj.get("port"), MIN_DEV_PORT as i64, MAX_DEV_PORT as i64)
        .map(|v| v as u16)
        .unwrap_or(DEFAULT_DEV_PORT);

    let poll_val = obj.get("pollMs").or_else(|| obj.get("poll_ms"));
    let poll_ms = parse_int_in_range(poll_val, MIN_POLL_MS as i64, MAX_POLL_MS as i64)
        .map(|v| v as u64)
        .unwrap_or(DEFAULT_POLL_MS);

    DevConfig {
        enabled,
        repo,
        port,
        poll_ms,
    }
}

pub fn resolve_dev_config_path_with(
    default_path: impl AsRef<Path>,
    override_path: Option<&OsStr>,
) -> PathBuf {
    if let Some(raw) = override_path {
        let non_empty = raw
            .to_str()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(!raw.is_empty());
        if non_empty {
            return PathBuf::from(raw);
        }
    }
    default_path.as_ref().to_path_buf()
}

pub fn resolve_dev_config_path(default_path: impl AsRef<Path>) -> PathBuf {
    resolve_dev_config_path_with(default_path, std::env::var_os("FOK_DEV_CONFIG").as_deref())
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

pub fn load_dev_config(default_path: impl AsRef<Path>, default_repo: &str) -> DevConfig {
    let target = resolve_dev_config_path(default_path);
    let Ok(raw) = fs::read_to_string(&target) else {
        return normalize_config(None, default_repo);
    };
    let clean = raw.strip_prefix('\u{FEFF}').unwrap_or(&raw);
    let parsed = serde_json::from_str::<Value>(clean).ok();
    normalize_config(parsed.as_ref(), default_repo)
}

pub fn save_dev_config(
    default_path: impl AsRef<Path>,
    config: &DevConfig,
) -> Result<(), CoreError> {
    let target = resolve_dev_config_path(default_path);
    if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }

    let json = serde_json::to_string_pretty(config)?;
    let tmp = append_suffix(&target, ".tmp");
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(json.as_bytes())?;
        file.sync_all()?;
    }
    fs::rename(&tmp, &target)?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct DevStore {
    file: PathBuf,
    default_repo: String,
    config: DevConfig,
}

impl DevStore {
    pub fn new(file: impl AsRef<Path>, default_repo: impl Into<String>) -> Self {
        let default_repo = default_repo.into();
        let config = normalize_config(None, &default_repo);
        Self {
            file: file.as_ref().to_path_buf(),
            default_repo,
            config,
        }
    }

    pub fn load(&mut self) -> DevConfig {
        self.config = load_dev_config(&self.file, &self.default_repo);
        self.config.clone()
    }

    pub fn get(&self) -> DevConfig {
        self.config.clone()
    }

    pub fn set(&mut self, patch: &Value) -> Result<DevConfig, CoreError> {
        let mut base =
            serde_json::to_value(&self.config).unwrap_or(Value::Object(Default::default()));
        if let (Some(base_map), Some(patch_map)) = (base.as_object_mut(), patch.as_object()) {
            for (k, v) in patch_map {
                base_map.insert(k.clone(), v.clone());
            }
        }
        self.config = normalize_config(Some(&base), &self.default_repo);
        save_dev_config(&self.file, &self.config)?;
        Ok(self.config.clone())
    }
}
