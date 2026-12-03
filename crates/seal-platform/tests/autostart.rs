use std::iter;
use std::path::Path;

use seal_platform::{
    app_data_dir, dev_config_path, is_autostart_enabled, local_time_hms, save_path, set_autostart,
    AUTOSTART_SUBKEY, AUTOSTART_VALUE,
};
use windows::core::PCWSTR;
use windows::Win32::System::Registry::{RegDeleteTreeW, HKEY_CURRENT_USER};

const TEST_ROOT_SUBKEY: &str = "Software\\SealPetRsTest";
const TEST_SUBKEY: &str = "Software\\SealPetRsTest\\Autostart";
const TEST_VALUE: &str = "FokTest";

struct TestKeyCleanup;

impl Drop for TestKeyCleanup {
    fn drop(&mut self) {
        let wide: Vec<u16> = TEST_ROOT_SUBKEY
            .encode_utf16()
            .chain(iter::once(0))
            .collect();
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(wide.as_ptr()));
        }
    }
}

#[test]
fn autostart_registry_roundtrip_and_removal() {
    let _cleanup = TestKeyCleanup;

    assert_eq!(
        AUTOSTART_SUBKEY,
        "Software\\Microsoft\\Windows\\CurrentVersion\\Run"
    );
    assert_eq!(AUTOSTART_VALUE, "Fok");

    assert!(!is_autostart_enabled(TEST_SUBKEY, TEST_VALUE));

    let fake_exe = Path::new("C:\\Program Files\\Fok\\fok.exe");
    set_autostart(TEST_SUBKEY, TEST_VALUE, fake_exe, true).expect("enable autostart");
    assert!(is_autostart_enabled(TEST_SUBKEY, TEST_VALUE));

    set_autostart(TEST_SUBKEY, TEST_VALUE, fake_exe, false).expect("disable autostart");
    assert!(!is_autostart_enabled(TEST_SUBKEY, TEST_VALUE));

    // Disabling an already-absent value must remain idempotent.
    set_autostart(TEST_SUBKEY, TEST_VALUE, fake_exe, false).expect("idempotent disable");
    assert!(!is_autostart_enabled(TEST_SUBKEY, TEST_VALUE));
}

#[test]
fn app_data_paths_resolve_seal_pet_dir_and_hms_formats() {
    let dir = app_data_dir();
    assert_eq!(dir.file_name().and_then(|s| s.to_str()), Some("seal-pet"));
    assert!(save_path().ends_with("save.json"));
    assert!(!dev_config_path().as_os_str().is_empty());

    let hms = local_time_hms();
    assert_eq!(hms.len(), 8);
    assert_eq!(&hms[2..3], ":");
    assert_eq!(&hms[5..6], ":");
}
