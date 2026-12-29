//! Native message loop. The sampling thread never touches the HWND contents.
//! Synchronous Win32 calls that can dispatch another message happen outside
//! the state borrow. Nested non-client callbacks may arrive before creation.
use crate::{
    controller::Effect,
    draw::Point,
    surface::Surface,
    theme::{self, Preferences},
    tray::{self, TRAY_EVENT, Tray},
    view::{Action, View},
    worker::{SAMPLE, Worker},
};
use std::{cell::RefCell, mem::size_of};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{Com::*, LibraryLoader::GetModuleHandleW},
        UI::{
            Controls::WM_MOUSELEAVE, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*,
        },
    },
    core::{Error, PCWSTR, Result, w},
};

const DEMO_TIMER: usize = 1;
const GRAPHICS_ERROR: u32 = WM_APP + 3;
const CLASS: PCWSTR = w!("AgentPulse.Window");
const TITLE: PCWSTR = w!("AgentPulse");
#[derive(Clone, Copy)]
enum Drag {
    Timeline,
    Scroll(f32),
}

struct App {
    view: View,
    surface: Surface,
    worker: Worker,
    tray: Tray,
    drag: Option<Drag>,
    wheel: i32,
    surrogate: Option<u16>,
    tracking: bool,
    suspended: bool,
    no_labels: bool,
    testing: bool,
}
thread_local! {static APP:RefCell<Option<App>>=const {RefCell::new(None)};}
fn state<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|v| v.try_borrow_mut().ok()?.as_mut().map(f))
}
fn repaint(hwnd: HWND) {
    if state(|a| !a.suspended).unwrap_or(false) {
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}
fn xy(l: LPARAM) -> POINT {
    POINT {
        x: l.0 as i16 as i32,
        y: (l.0 >> 16) as i16 as i32,
    }
}
impl App {
    fn configure(&mut self, hwnd: HWND) {
        self.surface.release();
        self.drag = None;
        if self.view.demo.is_some() {
            self.worker.configure(None);
            unsafe {
                SetTimer(hwnd, DEMO_TIMER, 1000, None);
            }
        } else {
            unsafe {
                let _ = KillTimer(hwnd, DEMO_TIMER);
            }
            self.worker
                .configure(Some(self.view.prefs.labels && !self.no_labels));
        }
    }
    fn press(&mut self, p: Point) -> Effect {
        let hits = &self.surface.hits;
        let Some(a) = hits.at(p) else {
            self.view.searching = false;
            return Effect::None;
        };
        if self.no_labels && a == Action::Labels {
            return Effect::None;
        }
        if a == Action::Pin {
            self.drag = Some(Drag::Timeline)
        }
        if a == Action::Thumb {
            self.drag = Some(Drag::Scroll(p.y - hits.thumb.y))
        }
        self.view.apply(a, hits.scrub(p), hits.max_scroll)
    }
    fn moving(&mut self, p: Point) -> bool {
        let h = &self.surface.hits;
        match self.drag {
            Some(Drag::Timeline) => {
                let before = self.view.pinned;
                self.view.pin_at(h.scrub(p));
                before != self.view.pinned
            }
            Some(Drag::Scroll(offset)) => {
                let pos =
                    ((p.y - h.table.y - offset) / (h.table.h - h.thumb.h).max(1.)).clamp(0., 1.);
                let before = self.view.scroll;
                self.view.scroll = (pos * h.max_scroll as f32).round() as usize;
                before != self.view.scroll
            }
            None => {
                let over = h.at(p);
                if self.surface.hover == over {
                    return false;
                }
                self.surface.hover = over;
                true
            }
        }
    }
    fn scroll(&mut self, x: i32, y: i32, delta: i32) -> bool {
        let h = &self.surface.hits;
        if self.view.pop.is_some() || !h.table.contains(self.surface.point(x, y)) {
            return false;
        }
        self.wheel += delta;
        let n = self.wheel / 120;
        self.wheel %= 120;
        self.view.scroll_by(-3 * n, h.max_scroll);
        n != 0
    }
    fn input(&mut self, k: u16) {
        if !self.view.searching {
            return;
        }
        if (0xd800..=0xdbff).contains(&k) {
            self.surrogate = Some(k);
            return;
        }
        let n = match self.surrogate.take() {
            Some(hi) if (0xdc00..=0xdfff).contains(&k) => {
                0x10000 + ((hi as u32 - 0xd800) << 10) + k as u32 - 0xdc00
            }
            _ => k as u32,
        };
        if let Some(c) = char::from_u32(n) {
            self.view.input(c)
        }
    }
    fn suspend(&mut self) {
        self.suspended = true;
        self.drag = None;
        self.surface.release();
    }
    fn save(&mut self) {
        if self.testing {
            return;
        }
        let mut p = self.view.prefs.clone();
        // A process-level privacy flag must survive unrelated settings edits
        // without overwriting the user's stored label preference.
        if self.no_labels {
            p.labels = Preferences::load().labels
        }
        self.view.save_error = p.save().is_err();
    }
}

fn restore(hwnd: HWND) {
    state(|a| {
        a.tray.remove();
        a.suspended = false;
    });
    unsafe {
        let _ = ShowWindow(
            hwnd,
            if IsIconic(hwnd).as_bool() {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        let _ = SetForegroundWindow(hwnd);
    }
    repaint(hwnd)
}
fn perform(hwnd: HWND, e: Effect) {
    // SAFETY: the message target belongs to this thread. All potentially
    // re-entrant actions run with the APP RefCell unborrowed.
    unsafe {
        match e {
            Effect::Quit => {
                let _ = DestroyWindow(hwnd);
                return;
            }
            Effect::Tray => {
                let ok = state(|a| {
                    let ok = a.tray.active || a.tray.add();
                    a.suspend();
                    ok
                })
                .unwrap_or(false);
                let _ = ShowWindow(hwnd, if ok { SW_HIDE } else { SW_MINIMIZE });
                return;
            }
            Effect::Minimize => {
                let _ = ShowWindow(hwnd, SW_MINIMIZE);
                return;
            }
            Effect::Maximize => {
                let _ = ShowWindow(
                    hwnd,
                    if IsZoomed(hwnd).as_bool() {
                        SW_RESTORE
                    } else {
                        SW_MAXIMIZE
                    },
                );
            }
            Effect::Scrub => {
                SetCapture(hwnd);
            }
            Effect::Save => {
                state(App::save);
            }
            Effect::Restart | Effect::ToggleSource => {
                state(|a| {
                    if e == Effect::Restart {
                        a.save()
                    }
                    a.configure(hwnd)
                });
            }
            Effect::None => {}
        }
    }
    repaint(hwnd)
}
fn hit_test(hwnd: HWND, mut p: POINT) -> u32 {
    let mut r = RECT::default();
    unsafe {
        if !ScreenToClient(hwnd, &mut p).as_bool() || GetClientRect(hwnd, &mut r).is_err() {
            return HTCLIENT;
        }
        if !IsZoomed(hwnd).as_bool() {
            let grip = (GetDpiForWindow(hwnd) as i32 / 16).max(5);
            let left = p.x < grip;
            let right = p.x >= r.right - grip;
            if p.y < grip {
                return if left {
                    HTTOPLEFT
                } else if right {
                    HTTOPRIGHT
                } else {
                    HTTOP
                };
            }
            if p.y >= r.bottom - grip {
                return if left {
                    HTBOTTOMLEFT
                } else if right {
                    HTBOTTOMRIGHT
                } else {
                    HTBOTTOM
                };
            }
            if left {
                return HTLEFT;
            }
            if right {
                return HTRIGHT;
            }
        }
    }
    state(|a| {
        let p = a.surface.point(p.x, p.y);
        let h = &a.surface.hits;
        if p.y < h.bar && h.at(p).is_none() {
            HTCAPTION
        } else {
            HTCLIENT
        }
    })
    .unwrap_or(HTCLIENT)
}
fn cursor(hwnd: HWND) -> bool {
    let mut p = POINT::default();
    unsafe {
        if GetCursorPos(&mut p).is_err() || !ScreenToClient(hwnd, &mut p).as_bool() {
            return false;
        }
        let action = state(|a| a.surface.hits.at(a.surface.point(p.x, p.y))).flatten();
        let icon = match action {
            Some(Action::Search) => IDC_IBEAM,
            Some(Action::Pin) => IDC_SIZEWE,
            None | Some(Action::ClosePopup) => IDC_ARROW,
            _ => IDC_HAND,
        };
        if let Ok(c) = LoadCursorW(None, icon) {
            SetCursor(c);
            return true;
        }
    }
    false
}
fn dispatch(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    if msg > 0
        && state(|a| msg == a.tray.restart && a.tray.active && !a.tray.add()).unwrap_or(false)
    {
        restore(hwnd);
        return Some(LRESULT(0));
    }
    match msg {
        WM_NCCALCSIZE => {
            if w.0 != 0 && l.0 != 0 && unsafe { IsZoomed(hwnd).as_bool() } {
                // SAFETY: WM_NCCALCSIZE with wParam=TRUE supplies a writable
                // NCCALCSIZE_PARAMS. Keep maximized content clear of the taskbar.
                unsafe {
                    let mut info = MONITORINFO {
                        cbSize: size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info)
                        .as_bool()
                    {
                        (*(l.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0] = info.rcWork;
                    }
                }
            }
        }
        WM_NCHITTEST => return Some(LRESULT(hit_test(hwnd, xy(l)) as isize)),
        WM_GETMINMAXINFO if l.0 != 0 => unsafe {
            // SAFETY: the window manager supplies this writable MINMAXINFO.
            let min = &mut (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize;
            min.x = 850;
            min.y = 540;
        },
        WM_DPICHANGED if l.0 != 0 => unsafe {
            // SAFETY: lParam points to the suggested rectangle for this message.
            let r = *(l.0 as *const RECT);
            let _ = SetWindowPos(
                hwnd,
                None,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            repaint(hwnd)
        },
        WM_ERASEBKGND => return Some(LRESULT(1)),
        WM_SIZE => {
            if w.0 as u32 == SIZE_MINIMIZED {
                state(App::suspend);
            } else {
                state(|a| a.suspended = a.tray.active);
                repaint(hwnd)
            }
        }
        WM_PAINT => unsafe {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            let failed = state(|a| !a.suspended && a.surface.present(hwnd, &mut a.view).is_err())
                .unwrap_or(false);
            let _ = EndPaint(hwnd, &ps);
            if failed {
                let _ = PostMessageW(hwnd, GRAPHICS_ERROR, WPARAM(0), LPARAM(0));
            }
        },
        GRAPHICS_ERROR => unsafe {
            state(App::suspend);
            if !state(|a| a.testing).unwrap_or(false) {
                MessageBoxW(
                    hwnd,
                    w!("Direct2D could not initialize. Check your display driver."),
                    TITLE,
                    MB_ICONERROR,
                );
            }
            let _ = DestroyWindow(hwnd);
        },
        SAMPLE => {
            let redraw = state(|a| {
                let frames = a.worker.drain();
                if a.view.demo.is_some() {
                    return false;
                }
                let mut dirty = false;
                for f in frames {
                    dirty |= a.view.push(f);
                }
                dirty
            });
            if redraw == Some(true) {
                repaint(hwnd)
            }
        }
        WM_TIMER if w.0 == DEMO_TIMER => {
            let redraw = state(|a| {
                if let Some(d) = &a.view.demo {
                    let f = d.frame(a.view.history.latest_tick() + 1000);
                    return a.view.push(f);
                }
                false
            });
            if redraw == Some(true) {
                repaint(hwnd);
            }
        }
        WM_LBUTTONDOWN => {
            let p = xy(l);
            if let Some(e) = state(|a| a.press(a.surface.point(p.x, p.y))) {
                perform(hwnd, e)
            }
        }
        WM_MOUSEMOVE => {
            let p = xy(l);
            let result = state(|a| {
                let track = !a.tracking;
                a.tracking = true;
                (track, a.moving(a.surface.point(p.x, p.y)))
            });
            if let Some((track, dirty)) = result {
                if track {
                    unsafe {
                        let mut t = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            ..Default::default()
                        };
                        let _ = TrackMouseEvent(&mut t);
                    }
                }
                if dirty {
                    repaint(hwnd)
                }
            }
        }
        WM_MOUSELEAVE => {
            if state(|a| {
                a.tracking = false;
                a.surface.hover.take().is_some()
            }) == Some(true)
            {
                repaint(hwnd)
            }
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            if state(|a| a.drag.take().is_some()) == Some(true) && msg == WM_LBUTTONUP {
                unsafe {
                    let _ = ReleaseCapture();
                }
            }
        }
        WM_SETCURSOR if l.0 as u16 == HTCLIENT as u16 && cursor(hwnd) => return Some(LRESULT(1)),
        WM_MOUSEWHEEL => {
            let mut p = xy(l);
            unsafe {
                let _ = ScreenToClient(hwnd, &mut p);
            }
            if state(|a| a.scroll(p.x, p.y, (w.0 >> 16) as i16 as i32)) == Some(true) {
                repaint(hwnd)
            }
        }
        WM_KEYDOWN => {
            let k = w.0 as u16;
            if l.0 & (1 << 30) != 0 && !matches!(k, 0x21 | 0x22 | 0x25 | 0x27 | 8) {
                return Some(LRESULT(0));
            }
            let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
            if let Some(e) = state(|a| a.view.key(k, ctrl, a.surface.hits.max_scroll)) {
                perform(hwnd, e)
            }
        }
        WM_CHAR => {
            if state(|a| {
                a.input(w.0 as u16);
                a.view.searching
            }) == Some(true)
            {
                repaint(hwnd)
            }
        }
        WM_KILLFOCUS => {
            state(|a| {
                a.view.searching = false;
                a.view.pop = None;
                a.surrogate = None;
            });
            repaint(hwnd)
        }
        WM_SYSCOMMAND
            if (w.0 as u32 & 0xfff0) == SC_MINIMIZE
                && state(|a| a.view.prefs.minimize_to_tray) == Some(true) =>
        {
            perform(hwnd, Effect::Tray)
        }
        TRAY_EVENT => match l.0 as u32 {
            WM_LBUTTONUP | WM_LBUTTONDBLCLK => restore(hwnd),
            WM_RBUTTONUP => {
                let zh = state(|a| a.view.zh()).unwrap_or(false);
                match tray::menu(hwnd, zh) {
                    1 => restore(hwnd),
                    2 => perform(hwnd, Effect::Quit),
                    _ => {}
                }
            }
            _ => {}
        },
        WM_CLOSE => perform(hwnd, Effect::Quit),
        WM_DESTROY => {
            state(|a| {
                a.tray.remove();
                a.suspend();
            });
            unsafe { PostQuitMessage(0) }
        }
        _ => return None,
    }
    Some(LRESULT(0))
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    dispatch(hwnd, msg, w, l).unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, w, l) })
}

#[derive(Default)]
struct Options {
    demo: bool,
    tray: bool,
    software: bool,
    no_labels: bool,
    lang: Option<bool>,
    testing: bool,
}
impl Options {
    fn read() -> Self {
        let mut opt = Self {
            software: true,
            ..Default::default()
        };
        let mut args = std::env::args().skip(1);
        while let Some(s) = args.next() {
            match s.as_str() {
                "--demo" => opt.demo = true,
                "--tray" => opt.tray = true,
                "--software" => opt.software = true,
                "--gpu" => opt.software = false,
                "--no-labels" => opt.no_labels = true,
                "--lang" => {
                    opt.lang = match args.next().as_deref() {
                        Some("zh") => Some(true),
                        Some("en") => Some(false),
                        _ => None,
                    }
                }
                #[cfg(feature = "capture")]
                "--verify" => opt.testing = true,
                _ => {}
            }
        }
        opt
    }
}
fn window() -> Result<(HWND, HICON)> {
    unsafe {
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        // Win32 MAKEINTRESOURCEW, icon group 1 in app.rc.
        let icon = LoadIconW(instance, PCWSTR(std::ptr::without_provenance(1)))
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))?;
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(proc),
            hInstance: instance,
            hIcon: icon,
            hIconSm: icon,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            return Err(Error::from_win32());
        }
        let mut area = RECT::default();
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut area as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )?;
        let d = GetDpiForSystem() as f32 / 96.;
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let w = (width * 9 / 10).min((1540. * d) as i32).max(850).min(width);
        let h = (height * 9 / 10)
            .min((960. * d) as i32)
            .max(540)
            .min(height);
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            CLASS,
            TITLE,
            WS_OVERLAPPEDWINDOW,
            area.left + (width - w) / 2,
            area.top + (height - h) / 2,
            w,
            h,
            None,
            None,
            instance,
            None,
        );
        if hwnd.0 == 0 {
            return Err(Error::from_win32());
        }
        let style = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&style as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        Ok((hwnd, icon))
    }
}
fn launch() -> Result<()> {
    let opt = Options::read();
    let (hwnd, icon) = window()?;
    let mut prefs = if opt.testing {
        Preferences::default()
    } else {
        Preferences::load()
    };
    if let Some(zh) = opt.lang {
        prefs.chinese = zh
    }
    if opt.no_labels {
        prefs.labels = false
    }
    let mut app = App {
        view: View::new(prefs, theme::load_themes(!opt.testing), opt.demo),
        surface: Surface::new(opt.software),
        worker: Worker::new(hwnd).map_err(|_| Error::from_win32())?,
        tray: Tray::new(hwnd, icon),
        drag: None,
        wheel: 0,
        surrogate: None,
        tracking: false,
        suspended: false,
        no_labels: opt.no_labels,
        testing: opt.testing,
    };
    app.view.labels_locked = opt.no_labels;
    app.configure(hwnd);
    APP.with(|a| *a.borrow_mut() = Some(app));
    if opt.tray {
        perform(hwnd, Effect::Tray)
    } else if !opt.testing {
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = UpdateWindow(hwnd);
        }
    }
    #[cfg(feature = "capture")]
    if opt.testing {
        return verify::run(hwnd);
    }
    let mut msg = MSG::default();
    unsafe {
        loop {
            match GetMessageW(&mut msg, None, 0, 0).0 {
                -1 => return Err(Error::from_win32()),
                0 => break,
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
    Ok(())
}
pub fn run() -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED)? }
    let result = launch();
    APP.with(|a| a.borrow_mut().take());
    unsafe { CoUninitialize() }
    result
}

#[cfg(feature = "capture")]
mod verify;
