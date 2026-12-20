#![windows_subsystem = "windows"]
use qdock::*;
use std::{
    cell::Cell,
    time::{Duration, Instant},
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::*, Threading::*},
        UI::{HiDpi::*, Shell::*, WindowsAndMessaging::*},
    },
};

struct Clip {
    host: HWND,
    saved: HRGN,
    until: Instant,
}
thread_local! {
    static REGION: Cell<Option<Clip>> = const { Cell::new(None) };
    static POSITION: Cell<bool> = const { Cell::new(true) };
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
    static CREATED: Cell<u32> = const { Cell::new(0) };
}
impl Drop for Clip {
    fn drop(&mut self) {
        unsafe {
            if self.host == find(OVERFLOW) {
                let _ = ShowWindow(self.host, SW_HIDE);
                if SetWindowRgn(self.host, Some(self.saved), true) != 0 {
                    return;
                }
            }
            if !self.saved.is_invalid() {
                let _ = DeleteObject(self.saved.into());
            }
        }
    }
}
unsafe fn clip(host: HWND) -> bool {
    if host.is_invalid()
        || host != find(OVERFLOW)
        || IsWindowVisible(host).as_bool()
        || owner(host) == 0
        || owner(host) != owner(GetShellWindow())
    {
        return false;
    }
    let mut saved = CreateRectRgn(0, 0, 0, 0);
    if saved.is_invalid() {
        return false;
    }
    let kind = GetWindowRgn(host, saved);
    if kind == NULLREGION || kind.0 == 0 {
        let _ = DeleteObject(saved.into());
        if kind == NULLREGION {
            return false;
        }
        saved = HRGN::default();
    }
    let empty = CreateRectRgn(0, 0, 0, 0);
    if empty.is_invalid() || SetWindowRgn(host, Some(empty), true) == 0 {
        let _ = DeleteObject(empty.into());
        let _ = DeleteObject(saved.into());
        return false;
    }
    REGION.set(Some(Clip {
        host,
        saved,
        until: Instant::now() + Duration::from_secs(4),
    }));
    true
}
unsafe extern "system" fn proxy(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_CLOSE {
        // Keep the window properties alive until restore() has read them.
        PostQuitMessage(0);
        return LRESULT(0);
    }
    if msg == CLIP {
        let host = HWND(lp.0 as _);
        if let Some(active) = REGION.take() {
            if wp.0 == 0 && active.host == host {
                return LRESULT(1);
            }
            REGION.set(Some(active));
            return LRESULT(0);
        }
        return LRESULT((wp.0 == 1 && clip(host)) as _);
    }
    if msg != 0 && CREATED.get() == msg {
        REGISTERED.set(false);
        POSITION.set(true);
    }
    if matches!(msg, WM_DPICHANGED | WM_DISPLAYCHANGE | WM_POWERBROADCAST)
        || (msg == WM_APP + 1 && wp.0 == ABN_POSCHANGED as usize)
    {
        POSITION.set(true);
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

unsafe fn position(data: &mut APPBARDATA) -> bool {
    if !REGISTERED.get() {
        if SHAppBarMessage(ABM_NEW, data) == 0 {
            return false;
        }
        REGISTERED.set(true)
    }
    POSITION.set(false);
    data.rc = rect(0, 0, screen().right, bar_height());
    if SHAppBarMessage(ABM_QUERYPOS, data) == 0 {
        return false;
    }
    data.rc.bottom = data.rc.top + bar_height();
    if SHAppBarMessage(ABM_SETPOS, data) == 0 {
        return false;
    }
    SetWindowPos(
        data.hWnd,
        None,
        data.rc.left,
        data.rc.top,
        data.rc.right - data.rc.left,
        bar_height(),
        SWP_NOZORDER | SWP_NOACTIVATE,
    )
    .is_ok()
}
unsafe fn hide(local: HWND, dock: HWND) {
    let bar = find(TASKBAR);
    if bar.is_invalid() {
        return;
    }
    let visible = IsWindowVisible(bar).as_bool();
    if !visible && GetPropW(local, HIDDEN).0 != bar.0 {
        return;
    }
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as _,
        ..Default::default()
    };
    if !GetMonitorInfoW(MonitorFromWindow(bar, MONITOR_DEFAULTTOPRIMARY), &mut info).as_bool()
        || info.rcMonitor != screen()
    {
        return;
    }
    let mut tray = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as _,
        hWnd: bar,
        ..Default::default()
    };
    let mut work = info.rcWork;
    if work.bottom != info.rcMonitor.bottom
        && SHAppBarMessage(ABM_GETTASKBARPOS, &mut tray) != 0
        && tray.uEdge == ABE_BOTTOM
        && (work.bottom - tray.rc.top).abs() <= 2
        && (info.rcMonitor.bottom - tray.rc.bottom).abs() <= 2
    {
        for h in [local, dock] {
            if SetPropW(
                h,
                BOTTOM,
                Some(saved_area(info.rcMonitor.bottom, work.bottom)),
            )
            .is_err()
            {
                return;
            }
        }
        work.bottom = info.rcMonitor.bottom;
        let _ = SystemParametersInfoW(
            SPI_SETWORKAREA,
            0,
            Some((&mut work as *mut RECT).cast()),
            SPIF_SENDCHANGE,
        );
    }
    if visible {
        for h in [local, dock] {
            if SetPropW(h, HIDDEN, Some(HANDLE(bar.0))).is_err() {
                return;
            }
        }
        let _ = ShowWindowAsync(bar, SW_HIDE);
    }
}
unsafe fn run() -> Result<()> {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
    let pid = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let dock = find(w!("qDock"));
    if pid == 0 || owner(dock) != pid {
        return Err(E_INVALIDARG.into());
    }
    let parent = OpenProcess(PROCESS_SYNCHRONIZE, false, pid)?;
    let _lock = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, LOCK)?;
    let instance = HINSTANCE(GetModuleHandleW(None)?.0);
    CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(proxy),
        hInstance: instance,
        lpszClassName: GUARD,
        ..Default::default()
    });
    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        GUARD,
        None,
        WS_POPUP,
        0,
        0,
        screen().right,
        bar_height(),
        None,
        None,
        Some(instance),
        None,
    )?;
    let mut data = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as _,
        hWnd: hwnd,
        uCallbackMessage: WM_APP + 1,
        uEdge: ABE_TOP,
        ..Default::default()
    };
    if !position(&mut data) || SetPropW(dock, READY, Some(HANDLE(hwnd.0))).is_err() {
        if REGISTERED.get() {
            SHAppBarMessage(ABM_REMOVE, &mut data);
        }
        return Err(E_FAIL.into());
    }

    let mut next = Instant::now();
    let mut retrying = false;
    'running: while WaitForSingleObject(parent, 0) == WAIT_TIMEOUT && IsWindow(Some(dock)).as_bool()
    {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            if msg.message == WM_QUIT {
                break 'running;
            }
            DispatchMessageW(&msg);
        }
        if Instant::now() >= next {
            if let Some(active) = REGION.take() {
                if Instant::now() < active.until {
                    REGION.set(Some(active))
                }
            }
            if POSITION.get() && !position(&mut data) {
                if !retrying {
                    diagnose("qDockGuard: retrying AppBar reservation");
                }
                retrying = true;
                POSITION.set(true);
            } else {
                retrying = false;
                hide(hwnd, dock);
            }
            next = Instant::now() + Duration::from_millis(250);
        }
        if MsgWaitForMultipleObjects(Some(&[parent]), false, 250, QS_ALLINPUT) == WAIT_FAILED {
            diagnose(&format!(
                "qDockGuard: wait failed: {}",
                Error::from_thread()
            ));
            break;
        }
    }
    drop(REGION.take());
    if REGISTERED.get() {
        SHAppBarMessage(ABM_REMOVE, &mut data);
    }
    restore(hwnd);
    DestroyWindow(hwnd)
}
#[test]
fn display_and_shell_changes_renew_reservation() {
    CREATED.set(WM_APP + 10);
    for msg in [
        WM_DPICHANGED,
        WM_DISPLAYCHANGE,
        WM_POWERBROADCAST,
        CREATED.get(),
    ] {
        REGISTERED.set(true);
        POSITION.set(false);
        unsafe {
            proxy(HWND::default(), msg, WPARAM(0), LPARAM(0));
        }
        assert!(POSITION.get());
        assert_eq!(REGISTERED.get(), msg != CREATED.get());
    }
}
#[test]
fn close_requests_cleanup_before_destroying_window() {
    unsafe {
        let mut msg = MSG::default();
        proxy(HWND::default(), WM_CLOSE, WPARAM(0), LPARAM(0));
        assert!(PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool());
        assert_eq!(msg.message, WM_QUIT);
    }
}
fn main() {
    if let Err(e) = unsafe { run() } {
        diagnose(&format!("qDockGuard: {e}"));
        std::process::exit(1)
    }
}
