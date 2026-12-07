use std::io;
use std::iter;
use std::path::{Path, PathBuf};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE,
};

pub const AUTOSTART_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
pub const AUTOSTART_VALUE: &str = "Fok";
pub const APP_DATA_DIR_NAME: &str = "seal-pet";

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(iter::once(0)).collect()
}

fn win32_result(err: WIN32_ERROR) -> io::Result<()> {
    if err == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(err.0 as i32))
    }
}

pub fn app_data_dir() -> PathBuf {
    for var in ["APPDATA", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(var).filter(|v| !v.is_empty()) {
            return PathBuf::from(base).join(APP_DATA_DIR_NAME);
        }
    }
    PathBuf::from(APP_DATA_DIR_NAME)
}

pub fn save_path() -> PathBuf {
    if let Ok(custom) = std::env::var("FOK_SAVE_PATH") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    app_data_dir().join("save.json")
}

pub fn dev_config_path() -> PathBuf {
    seal_core::dev::resolve_dev_config_path(app_data_dir().join("dev.json"))
}

pub fn open_folder(path: &Path) -> io::Result<()> {
    std::process::Command::new("explorer.exe")
        .arg(path)
        .spawn()
        .map(|_| ())
}

pub fn is_autostart_enabled(subkey: &str, value_name: &str) -> bool {
    let subkey_w = to_wide_null(subkey);
    let val_w = to_wide_null(value_name);

    let mut hkey = HKEY::default();
    let open_err = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
    };
    if open_err != ERROR_SUCCESS {
        return false;
    }

    let mut val_type = REG_VALUE_TYPE::default();
    let mut byte_len: u32 = 0;
    let size_err = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut val_type),
            None,
            Some(&mut byte_len),
        )
    };
    if size_err != ERROR_SUCCESS || val_type != REG_SZ || byte_len < 2 {
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        return false;
    }

    let mut buf = vec![0_u8; byte_len as usize];
    let read_err = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut byte_len),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if read_err != ERROR_SUCCESS || val_type != REG_SZ {
        return false;
    }

    let used = (byte_len as usize).min(buf.len());
    let units: Vec<u16> = buf[..used]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .take_while(|&u| u != 0)
        .collect();
    !String::from_utf16_lossy(&units).trim().is_empty()
}

pub fn set_autostart(
    subkey: &str,
    value_name: &str,
    exe_path: &Path,
    enabled: bool,
) -> io::Result<()> {
    let subkey_w = to_wide_null(subkey);
    let val_w = to_wide_null(value_name);

    if !enabled {
        let mut hkey = HKEY::default();
        let open_err = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey_w.as_ptr()),
                0,
                KEY_WRITE,
                &mut hkey,
            )
        };
        if open_err == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        win32_result(open_err)?;
        let del_err = unsafe { RegDeleteValueW(hkey, PCWSTR(val_w.as_ptr())) };
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        if del_err == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        return win32_result(del_err);
    }

    let mut hkey = HKEY::default();
    let create_err = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
    };
    win32_result(create_err)?;

    let command = format!("\"{}\"", exe_path.display());
    let wide = to_wide_null(&command);
    let mut bytes = Vec::with_capacity(wide.len() * 2);
    for unit in wide {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }

    let set_err = unsafe { RegSetValueExW(hkey, PCWSTR(val_w.as_ptr()), 0, REG_SZ, Some(&bytes)) };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    win32_result(set_err)
}
