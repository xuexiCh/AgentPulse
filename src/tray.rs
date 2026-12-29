//! Keep a restore path whenever the main window is hidden.
use std::mem::size_of;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, WPARAM},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

pub const TRAY_EVENT: u32 = WM_APP + 2;
pub struct Tray {
    data: NOTIFYICONDATAW,
    pub active: bool,
    pub restart: u32,
}
impl Tray {
    pub fn new(hwnd: HWND, icon: HICON) -> Self {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
            uCallbackMessage: TRAY_EVENT,
            hIcon: icon,
            ..Default::default()
        };
        for (to, from) in data.szTip.iter_mut().zip("AgentPulse".encode_utf16()) {
            *to = from
        }
        Self {
            data,
            active: false,
            restart: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
        }
    }
    pub fn add(&mut self) -> bool {
        self.active = unsafe { Shell_NotifyIconW(NIM_ADD, &self.data) }.as_bool();
        self.active
    }
    pub fn remove(&mut self) {
        if self.active {
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &self.data);
            }
            self.active = false
        }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        self.remove()
    }
}
pub fn menu(hwnd: HWND, zh: bool) -> i32 {
    // SAFETY: this menu is owned and destroyed on the UI thread. The popup
    // may call back into the window procedure, so no app borrow is held here.
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return 1;
        };
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            1,
            if zh {
                w!("打开 AgentPulse")
            } else {
                w!("Open AgentPulse")
            },
        );
        let _ = AppendMenuW(menu, MF_STRING, 2, if zh { w!("退出") } else { w!("Quit") });
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            hwnd,
            None,
        );
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        cmd.0
    }
}
