use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
};

pub fn diagnose(message: &str) {
    use std::{fs::OpenOptions, io::Write, time::SystemTime};
    let Some(root) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let path = std::path::PathBuf::from(root).join("qDock.log");
    if let Ok(mut log) = OpenOptions::new().create(true).append(true).open(path) {
        let timestamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let _ = writeln!(log, "{timestamp} [{}] {message}", std::process::id());
    }
}

pub const BAR: i32 = 28;
pub const CLIP: u32 = WM_APP + 2;
pub const LOCK: PCWSTR = w!("Local\\qDockAlpha");
pub const GUARD: PCWSTR = w!("qDockReservation");
pub const TASKBAR: PCWSTR = w!("Shell_TrayWnd");
pub const OVERFLOW: PCWSTR = w!("TopLevelWindowForOverflowXamlIsland");
pub const BOTTOM: PCWSTR = w!("qDockSavedBottom");
pub const HIDDEN: PCWSTR = w!("qDockHidden");
pub const READY: PCWSTR = w!("qDockReady");

pub fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}
pub fn primary_dpi() -> u32 {
    unsafe {
        let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let (mut x, mut y) = (0, 0);
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y).is_ok() && x > 0 {
            x
        } else {
            GetDpiForSystem()
        }
    }
}
pub fn bar_height() -> i32 {
    (BAR * primary_dpi() as i32 + 48) / 96
}
pub fn find(class: PCWSTR) -> HWND {
    unsafe { FindWindowW(class, None).unwrap_or_default() }
}
pub fn screen() -> RECT {
    unsafe {
        rect(
            0,
            0,
            GetSystemMetrics(SM_CXSCREEN),
            GetSystemMetrics(SM_CYSCREEN),
        )
    }
}
pub fn owner(hwnd: HWND) -> u32 {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        pid
    }
}

// A resolution change invalidates the old work area. Never undo another app's reservation.
pub fn saved_area(height: i32, bottom: i32) -> HANDLE {
    HANDLE((((height as usize) << 32) | bottom as usize) as _)
}
fn restore_bottom(saved: HANDLE, height: i32, current: i32) -> Option<i32> {
    let value = saved.0 as usize;
    let bottom = value as i32;
    (height == current && (value >> 32) as i32 == height && (1..height).contains(&bottom))
        .then_some(bottom)
}
#[test]
fn restore_only_our_reservation() {
    let saved = saved_area(1080, 1032);
    assert_eq!(restore_bottom(saved, 1080, 1080), Some(1032));
    assert_eq!(restore_bottom(saved, 1440, 1440), None);
    assert_eq!(restore_bottom(saved, 1080, 1020), None);
    assert_eq!(restore_bottom(HANDLE::default(), 1080, 1080), None);
}

/// Restore only the taskbar and work area recorded by this session.
///
/// # Safety
/// `host` must be a live qDock or guard window owned by the caller.
pub unsafe fn restore(host: HWND) {
    let hidden = HWND(GetPropW(host, HIDDEN).0);
    if !hidden.is_invalid() && find(TASKBAR) == hidden {
        let _ = ShowWindowAsync(hidden, SW_SHOWNA);
        for _ in 0..20 {
            if IsWindowVisible(hidden).as_bool() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if !IsWindowVisible(hidden).as_bool() {
            diagnose("Taskbar still hidden after restore");
        }
    }
    let saved = GetPropW(host, BOTTOM);
    let mut work = RECT::default();
    if let Err(e) = SystemParametersInfoW(
        SPI_GETWORKAREA,
        0,
        Some((&mut work as *mut RECT).cast()),
        Default::default(),
    ) {
        diagnose(&format!("SPI_GETWORKAREA: {e}"));
        return;
    }
    if let Some(bottom) = restore_bottom(saved, screen().bottom, work.bottom) {
        work.bottom = bottom;
        if let Err(e) = SystemParametersInfoW(
            SPI_SETWORKAREA,
            0,
            Some((&mut work as *mut RECT).cast()),
            SPIF_SENDCHANGE,
        ) {
            diagnose(&format!("Restore SPI_SETWORKAREA: {e}"));
        }
    }
}
