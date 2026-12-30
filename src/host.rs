//! Native message loop. The sampling thread never touches the HWND contents.
//! Synchronous Win32 calls that can dispatch another message happen outside
//! the state borrow. Nested non-client callbacks may arrive before creation.
use crate::{
    controller::Effect,
    draw::Point,
    surface::Surface,
    theme::{self, Preferences},
    tray::{self, TRAY_EVENT, Tray},
    view::{Action, Motion, Notice, Pop, View},
    worker::{SAMPLE, Worker},
};
use std::{cell::RefCell, mem::size_of, time::Instant};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{Com::*, LibraryLoader::GetModuleHandleW},
        UI::{
            Controls::WM_MOUSELEAVE, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*,
        },
    },
    core::{Error, HRESULT, HSTRING, PCWSTR, Result, w},
};

const DEMO_TIMER: usize = 1;
const MOTION_TIMER: usize = 2;
const NOTICE_TIMER: usize = 3;
const HINT_TIMER: usize = 4;
mod clipboard;
mod feedback;
const GRAPHICS_ERROR: u32 = WM_APP + 3;
const CLASS: PCWSTR = w!("AgentPulse.Window");
const TITLE: PCWSTR = w!("AgentPulse");
#[derive(Clone, Copy)]
enum Drag {
    Timeline,
    Scroll(f32),
    Text,
}

struct App {
    view: View,
    surface: Surface,
    worker: Worker,
    tray: Tray,
    drag: Option<Drag>,
    wheel: i32,
    plot_wheel: i32,
    motion_start: Option<Instant>,
    animations: bool,
    surrogate: Option<u16>,
    tracking: bool,
    menu_cursor: Option<Action>,
    suspended: bool,
    graphics_failure: Option<HRESULT>,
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
        self.menu_cursor = None;
        self.view.notice = None;
        self.view.peek = None;
        self.view.hint_ready = false;
        self.view.pressed = None;
        let hits = &self.surface.hits;
        self.surface.hover = hits.at(p);
        let Some(a) = self.surface.hover else {
            self.view.searching = false;
            return Effect::None;
        };
        if self.no_labels && a == Action::Labels {
            return Effect::None;
        }
        match a {
            Action::Pin => {
                self.drag = Some(Drag::Timeline);
                self.view.apply(a, hits.scrub(p), hits.max_scroll)
            }
            Action::Thumb => {
                self.drag = Some(Drag::Scroll(p.y - hits.thumb.y));
                Effect::Scrub
            }
            Action::Search => {
                self.view.start_search(false);
                if let Some(i) = hits.text_index(p.x)
                    && self.view.search.is_char_boundary(i)
                {
                    self.view.edit.move_to(i, false)
                }
                self.drag = Some(Drag::Text);
                Effect::Scrub
            }
            _ => {
                // Commit a click on release, so a drag away cancels even Quit.
                self.view.pressed = Some(a);
                Effect::Scrub
            }
        }
    }
    fn release(&mut self, p: Point) -> Effect {
        if self.drag.take().is_some() {
            return Effect::None;
        }
        let Some(action) = self.view.pressed.take() else {
            return Effect::None;
        };
        let h = &self.surface.hits;
        self.surface.hover = None;
        if h.at(p) != Some(action) {
            return Effect::None;
        }
        self.view.apply(action, h.scrub(p), h.max_scroll)
    }
    fn moving(&mut self, p: Point) -> bool {
        self.menu_cursor = None;
        let h = &self.surface.hits;
        match self.drag {
            Some(Drag::Text) => {
                if let Some(i) = h.text_index(p.x)
                    && self.view.search.is_char_boundary(i)
                    && i != self.view.edit.caret
                {
                    self.view.edit.move_to(i, true);
                    return true;
                }
                false
            }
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
                let over = h
                    .at(p)
                    .filter(|a| self.view.pressed.is_none_or(|armed| armed == *a));
                if over == Some(Action::Pin) {
                    let fraction = h.scrub(p);
                    let before = self
                        .view
                        .peek
                        .and_then(|r| self.view.at_ratio(r))
                        .map(|f| f.tick);
                    self.view.peek = Some(fraction);
                    if before != self.view.at_ratio(fraction).map(|f| f.tick) {
                        self.surface.hover = over;
                        return true;
                    }
                } else {
                    self.view.peek = None;
                }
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
        let p = self.surface.point(x, y);
        if self.view.pop.is_some() || self.drag.is_some() || self.view.pressed.is_some() {
            return false;
        }
        if h.plot.contains(p) {
            self.plot_wheel += delta;
            let n = self.plot_wheel / 120;
            self.plot_wheel %= 120;
            return n != 0 && self.view.zoom_at(n, h.scrub(p));
        }
        if !h.table.contains(p) {
            return false;
        }
        self.wheel += delta;
        let n = self.wheel / 120;
        self.wheel %= 120;
        let old = self.view.scroll;
        self.view.scroll_by(-3 * n, h.max_scroll);
        if old != self.view.scroll {
            self.view.hint_ready = false;
            self.surface.hover = None;
            self.view.reveal = false;
            return true;
        }
        false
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
        self.menu_cursor = None;
        self.suspended = true;
        self.view.peek = None;
        self.view.pressed = None;
        self.view.motion = None;
        self.motion_start = None;
        self.view.notice = None;
        self.view.hint_ready = false;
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
                feedback::stop(hwnd);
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
            Effect::CopyPid(_) | Effect::CopySearch | Effect::Paste => {
                feedback::clipboard_action(hwnd, e)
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
                feedback::stop(hwnd);
                state(App::suspend);
            } else {
                state(|a| {
                    a.suspended = a.tray.active;
                    a.view.maximized = w.0 as u32 == SIZE_MAXIMIZED;
                    a.view.peek = None;
                });
                repaint(hwnd)
            }
        }
        WM_PAINT => unsafe {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            let failed = state(|a| {
                if !a.suspended
                    && let Err(err) = a.surface.present(hwnd, &mut a.view)
                {
                    // Surface already retried with fresh resources and software rendering.
                    a.graphics_failure = Some(err.code());
                    a.suspend();
                    return true;
                }
                false
            })
            .unwrap_or(false);
            let _ = EndPaint(hwnd, &ps);
            if failed && PostMessageW(hwnd, GRAPHICS_ERROR, WPARAM(0), LPARAM(0)).is_err() {
                PostQuitMessage(1);
            }
        },
        GRAPHICS_ERROR => unsafe {
            if state(|a| a.graphics_failure.is_some()) == Some(true) && DestroyWindow(hwnd).is_err()
            {
                PostQuitMessage(1);
            }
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
        WM_SETTINGCHANGE => {
            let on = feedback::animations_enabled();
            state(|a| a.animations = on && !a.testing);
            if !on {
                feedback::stop(hwnd);
                repaint(hwnd)
            }
            return None;
        }
        WM_TIMER if matches!(w.0, MOTION_TIMER | NOTICE_TIMER | HINT_TIMER) => {
            feedback::tick(hwnd, w.0)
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
            unsafe {
                let _ = KillTimer(hwnd, HINT_TIMER);
            }
            feedback::command(hwnd, |a| a.press(a.surface.point(p.x, p.y)));
        }
        WM_MOUSEMOVE => {
            let p = xy(l);
            let result = state(|a| {
                let track = !a.tracking;
                a.tracking = true;
                let prior = a.surface.hover;
                let dirty = a.moving(a.surface.point(p.x, p.y));
                (track, dirty, prior != a.surface.hover)
            });
            if let Some((track, dirty, changed)) = result {
                if changed {
                    feedback::hover(hwnd)
                }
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
            unsafe {
                let _ = KillTimer(hwnd, HINT_TIMER);
            }
            if state(|a| {
                a.view.hint_ready = false;
                a.tracking = false;
                a.view.peek = None;
                a.surface.hover.take().is_some()
            }) == Some(true)
            {
                repaint(hwnd)
            }
        }
        WM_LBUTTONUP => {
            let p = xy(l);
            if state(|a| a.drag.is_some() || a.view.pressed.is_some()) == Some(true) {
                feedback::command(hwnd, |a| a.release(a.surface.point(p.x, p.y)));
                unsafe {
                    if GetCapture() == hwnd {
                        let _ = ReleaseCapture();
                    }
                }
            }
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            if state(|a| {
                a.drag = None;
                a.view.pressed.take().is_some()
            }) == Some(true)
            {
                repaint(hwnd)
            }
            if msg == WM_CANCELMODE {
                return None;
            }
        }
        WM_SETCURSOR if l.0 as u16 == HTCLIENT as u16 && cursor(hwnd) => return Some(LRESULT(1)),
        WM_MOUSEWHEEL => {
            let mut p = xy(l);
            unsafe {
                let _ = ScreenToClient(hwnd, &mut p);
            }
            feedback::command_if(hwnd, |a| {
                a.scroll(p.x, p.y, (w.0 >> 16) as i16 as i32)
                    .then_some(Effect::None)
            });
        }
        WM_KEYDOWN => {
            let k = w.0 as u16;
            if l.0 & (1 << 30) != 0 && !matches!(k, 0x21 | 0x22 | 0x25..=0x28 | 0x2e | 8) {
                return Some(LRESULT(0));
            }
            let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
            let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
            feedback::command(hwnd, |a| {
                if k == 27 && (a.view.pressed.take().is_some() || a.drag.take().is_some()) {
                    return Effect::None;
                }
                if a.view.pressed.is_some() || a.drag.is_some() {
                    return Effect::None;
                }
                let menu = a.view.pop;
                if !ctrl && matches!(menu, Some(Pop::Theme | Pop::Filter | Pop::Settings)) {
                    if matches!(k, 0x26 | 0x28 | 9) {
                        let dir = if k == 0x26 || k == 9 && shift { -1 } else { 1 };
                        let current = a.menu_cursor.or(a.surface.hover).or(match menu {
                            Some(Pop::Theme) => Some(Action::Theme(a.view.current)),
                            Some(Pop::Filter) => Some(Action::Filter(a.view.filter)),
                            _ => None,
                        });
                        a.menu_cursor = a.surface.hits.menu_step(current, dir);
                        a.surface.hover = a.menu_cursor;
                        return Effect::None;
                    }
                    if matches!(k, 13 | 0x20)
                        && let Some(action) = a.menu_cursor.take()
                    {
                        a.surface.hover = None;
                        return a.view.apply(action, 0., a.surface.hits.max_scroll);
                    }
                }
                if !matches!(k, 0x10 | 0x11) {
                    a.menu_cursor = None;
                    a.surface.hover = None;
                    a.view.hint_ready = false;
                }
                if shift {
                    a.view.key_mod(k, ctrl, true, a.surface.hits.max_scroll)
                } else {
                    a.view.key(k, ctrl, a.surface.hits.max_scroll)
                }
            });
            if k == 27 {
                unsafe {
                    if GetCapture() == hwnd {
                        let _ = ReleaseCapture();
                    }
                }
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
            feedback::stop(hwnd);
            state(|a| {
                a.menu_cursor = None;
                a.drag = None;
                a.view.pressed = None;
                a.view.peek = None;
                a.surface.hover = None;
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
        plot_wheel: 0,
        motion_start: None,
        animations: !opt.testing && feedback::animations_enabled(),
        surrogate: None,
        tracking: false,
        menu_cursor: None,
        suspended: false,
        graphics_failure: None,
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
    finish_loop(state(|a| a.graphics_failure).flatten())
}
fn finish_loop(failure: Option<HRESULT>) -> Result<()> {
    match failure {
        Some(code) => Err(Error::new(
            code,
            HSTRING::from(
                "Direct2D could not draw the window after retrying. Check the display driver.",
            ),
        )),
        None => Ok(()),
    }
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

#[test]
fn fatal_graphics_error_survives_window_shutdown() {
    assert!(finish_loop(None).is_ok());
    assert_eq!(finish_loop(Some(E_FAIL)).unwrap_err().code(), E_FAIL);
}
