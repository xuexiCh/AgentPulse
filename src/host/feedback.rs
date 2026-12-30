//! A short transition, a delayed tooltip and a transient status message.
//! No animation loop is kept alive while idle or hidden.
use super::*;

pub(super) fn animations_enabled() -> bool {
    let mut enabled = BOOL(0);
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one Win32 BOOL.
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut enabled as *mut BOOL).cast()),
            Default::default(),
        )
        .is_ok()
            && enabled.as_bool()
    }
}
pub(super) fn clipboard_action(hwnd: HWND, e: Effect) {
    // A clipboard owner may send window messages, so release APP first.
    let note = match e {
        Effect::Paste => {
            if let Some(s) = clipboard::read(hwnd) {
                state(|a| a.view.replace_search(&s));
                return;
            }
            Notice::ClipboardFailed
        }
        Effect::CopyPid(pid) => {
            if clipboard::write(hwnd, &pid.to_string()).is_some() {
                Notice::CopiedPid(pid)
            } else {
                Notice::ClipboardFailed
            }
        }
        Effect::CopySearch => {
            let text =
                state(|a| a.view.search.get(a.view.edit.range()).map(str::to_owned)).flatten();
            if text.is_some_and(|s| clipboard::write(hwnd, &s).is_some()) {
                Notice::CopiedText
            } else {
                Notice::ClipboardFailed
            }
        }
        _ => return,
    };
    state(|a| a.view.notice = Some(note));
}

pub(super) fn command(hwnd: HWND, run: impl FnOnce(&mut App) -> Effect) {
    command_if(hwnd, |a| Some(run(a)));
}
pub(super) fn command_if(hwnd: HWND, run: impl FnOnce(&mut App) -> Option<Effect>) {
    let Some((effect, origin, changed)) = state(|a| {
        let origin = a.view.slider_positions();
        let old = (a.view.page, a.view.span);
        let effect = run(a);
        (effect, origin, (a.view.page, a.view.span) != old)
    }) else {
        return;
    };
    let Some(effect) = effect else { return };
    perform(hwnd, effect);
    if matches!(effect, Effect::Quit | Effect::Tray | Effect::Minimize) {
        return;
    }
    state(|a| {
        if a.suspended {
            return;
        }
        if changed && a.animations {
            a.view.motion = Some(Motion {
                from_page: origin.0,
                from_range: origin.1,
                progress: 0.,
            });
            a.motion_start = Some(Instant::now());
            if unsafe { SetTimer(hwnd, MOTION_TIMER, 16, None) } == 0 {
                a.view.motion = None;
                a.motion_start = None
            }
        }
        if a.view.notice.is_some() && unsafe { SetTimer(hwnd, NOTICE_TIMER, 2000, None) } == 0 {
            a.view.notice = None;
        }
    });
}

pub(super) fn hover(hwnd: HWND) {
    unsafe {
        let _ = KillTimer(hwnd, HINT_TIMER);
    }
    let needs = state(|a| {
        a.view.hint_ready = false;
        !a.suspended
            && a.drag.is_none()
            && a.view.pressed.is_none()
            && a.view.pop.is_none()
            && !matches!(
                a.surface.hover,
                None | Some(
                    Action::Pin
                        | Action::Inspect(_)
                        | Action::Search
                        | Action::Thumb
                        | Action::Scroll(_)
                )
            )
    });
    if needs == Some(true) {
        unsafe {
            SetTimer(hwnd, HINT_TIMER, 370, None);
        }
    }
}
pub(super) fn stop(hwnd: HWND) {
    for id in [MOTION_TIMER, HINT_TIMER, NOTICE_TIMER] {
        unsafe {
            let _ = KillTimer(hwnd, id);
        }
    }
    state(|a| {
        a.view.motion = None;
        a.view.hint_ready = false;
        a.view.notice = None;
        a.motion_start = None;
    });
}
pub(super) fn tick(hwnd: HWND, id: usize) {
    let Some((dirty, again)) = state(|a| {
        if a.suspended {
            return (false, false);
        }
        if id == MOTION_TIMER {
            if let (Some(start), Some(m)) = (a.motion_start, a.view.motion.as_mut()) {
                m.progress = (start.elapsed().as_secs_f32() / 0.145).min(1.);
                if m.progress < 1. {
                    return (true, true);
                }
            }
            a.motion_start = None;
            return (a.view.motion.take().is_some(), false);
        }
        if id == HINT_TIMER {
            a.view.hint_ready =
                a.drag.is_none() && a.view.pressed.is_none() && a.surface.hover.is_some();
            return (a.view.hint_ready, false);
        }
        (a.view.notice.take().is_some(), false)
    }) else {
        return;
    };
    if !again {
        unsafe {
            let _ = KillTimer(hwnd, id);
        }
    }
    if dirty {
        repaint(hwnd)
    }
}
