use std::mem::size_of;

use seal_core::AmbientState;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount64};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

pub fn ambient_snapshot() -> AmbientState {
    let mut lii = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    let idle = if unsafe { GetLastInputInfo(&mut lii) }.as_bool() {
        let now_ms = unsafe { GetTickCount64() } as u32;
        now_ms.wrapping_sub(lii.dwTime) as f64 / 1000.0
    } else {
        0.0
    };

    let mut power = SYSTEM_POWER_STATUS::default();
    let on_battery = unsafe { GetSystemPowerStatus(&mut power) }
        .map(|()| power.ACLineStatus == 0)
        .unwrap_or(false);

    let local_time = unsafe { GetLocalTime() };
    let hour = local_time.wHour.min(23) as u8;

    AmbientState {
        idle,
        on_battery,
        hour,
    }
}

pub fn local_time_hms() -> String {
    let local_time = unsafe { GetLocalTime() };
    format!(
        "{:02}:{:02}:{:02}",
        local_time.wHour, local_time.wMinute, local_time.wSecond
    )
}
