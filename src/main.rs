#![windows_subsystem = "windows"]

mod app;
mod calendar;
mod collector;
mod drawing;
mod metrics;
mod mixer;
mod models;
mod monitor;
mod panels;
mod prefs;
mod ryzen;
mod startup;
mod system;
mod temperature;
#[cfg(test)]
mod tests;
mod ui;
mod wireless;

use app::App;
use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};
const TRAY: u32 = WM_APP + 2;
const SHOW: u32 = WM_APP + 3;
const CLASS: *const u16 = w!("Rustland.Island.8313D74E");
thread_local! {
    static STATE:RefCell<Option<App>>=const{RefCell::new(None)};
    static RESTART:Cell<u32>=const{Cell::new(0)};
}
fn tray(hwnd: HWND, action: u32) -> bool {
    tray_text(
        hwnd,
        action,
        "Rustland  ·  Click to show or hide. Right-click for options.",
    )
}
fn tray_text(hwnd: HWND, action: u32, tip: &str) -> bool {
    unsafe {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as _,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
            uCallbackMessage: TRAY,
            hIcon: LoadIconW(GetModuleHandleW(null()), 1usize as _),
            ..Default::default()
        };
        for (out, ch) in data.szTip.iter_mut().zip(tip.encode_utf16().take(127)) {
            *out = ch;
        }
        Shell_NotifyIconW(action, &data) != 0
    }
}
unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_DESTROY => {
            tray(hwnd, NIM_DELETE);
            unsafe {
                PostQuitMessage(0);
            }
            return 0;
        }
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as _,
        WM_NCHITTEST => {
            let outside = STATE.with(|state| {
                state
                    .try_borrow()
                    .is_ok_and(|s| s.as_ref().is_some_and(App::outside))
            });
            return if outside {
                HTTRANSPARENT
            } else {
                HTCLIENT as i32
            } as _;
        }
        _ if msg != 0 && msg == RESTART.get() => {
            tray(hwnd, NIM_ADD);
            return 0;
        }
        _ => (),
    }
    // Window operations may synchronously reenter this procedure.
    let handled = STATE.with(|state| {
        state
            .try_borrow_mut()
            .is_ok_and(|mut s| s.as_mut().is_some_and(|a| a.handle(msg, w, l)))
    });
    if handled {
        0
    } else {
        unsafe { DefWindowProcW(hwnd, msg, w, l) }
    }
}
fn main() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--ryzen-sensor")) {
        std::process::exit(ryzen::run());
    }
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let old = FindWindowW(CLASS, null());
        if !old.is_null() {
            PostMessageW(old, SHOW, 0, 0);
            return;
        }
        let _engine = drawing::Engine::start();
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_HAND),
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return;
        }
        RESTART.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            CLASS,
            w!("Rustland"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        STATE.set(Some(App::new(hwnd)));
        tray(hwnd, NIM_ADD);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        STATE.set(None);
    }
}
