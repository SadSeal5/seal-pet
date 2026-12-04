pub mod autostart;
pub mod dev_server;
pub mod dev_watcher;
pub mod single_instance;
pub mod win32_ambient;
pub mod win32_layered;
pub mod win32_window;

pub use autostart::{
    app_data_dir, dev_config_path, is_autostart_enabled, open_folder, save_path, set_autostart,
    APP_DATA_DIR_NAME, AUTOSTART_SUBKEY, AUTOSTART_VALUE,
};
pub use dev_server::{
    DevServer, DevServerError, DevServerOptions, DEFAULT_HOST, DEFAULT_PORT, MAX_BODY,
};
pub use dev_watcher::{
    probe_repo, Clock, Cooldowns, DevWatcher, DevWatcherConfig, GitOutput, GitRunner, SystemClock,
    SystemGitRunner, DEFAULT_POLL_MS, GIT_TIMEOUT_MS, MAX_POLL_MS, MIN_POLL_MS,
};
pub use single_instance::SingleInstance;
pub use win32_ambient::{ambient_snapshot, local_time_hms};
pub use win32_layered::{HiddenLayeredWindow, LayeredSurface};
pub use win32_window::{
    configure_overlay_window, cursor_pos_relative, hwnd_from_window, set_always_on_top,
    set_click_through, set_layered_style, set_overlay_visible, work_area, RectPx,
};
pub use windows::Win32::Foundation::HWND;
