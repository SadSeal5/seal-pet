use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use crate::pet::SaveData;
use crate::CoreError;

static SAVE_LOCK: RwLock<()> = RwLock::new(());

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

pub fn read_save(path: impl AsRef<Path>) -> Option<SaveData> {
    let _guard = SAVE_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let primary = path.as_ref();
    let backup = append_suffix(primary, ".bak");

    for candidate in [primary, backup.as_path()] {
        let Ok(text) = fs::read_to_string(candidate) else {
            continue;
        };
        let clean = text.strip_prefix('\u{FEFF}').unwrap_or(&text);
        if let Ok(data) = serde_json::from_str::<SaveData>(clean) {
            return Some(data);
        }
    }
    None
}

pub fn write_save(path: impl AsRef<Path>, data: &SaveData) -> Result<(), CoreError> {
    let _guard = SAVE_LOCK.write().unwrap_or_else(|e| e.into_inner());
    let target = path.as_ref();

    if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }

    let json = serde_json::to_string_pretty(data)?;
    let tmp = append_suffix(target, ".tmp");
    let bak = append_suffix(target, ".bak");

    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(json.as_bytes())?;
        file.sync_all()?;
    }

    if fs::read_to_string(target)
        .ok()
        .and_then(|existing| {
            let clean = existing.strip_prefix('\u{FEFF}').unwrap_or(&existing);
            serde_json::from_str::<SaveData>(clean).ok()
        })
        .is_some()
    {
        let _ = fs::copy(target, &bak);
    }

    fs::rename(&tmp, target)?;
    Ok(())
}
