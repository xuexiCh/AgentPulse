//! Developer-only integration checks for the real HWND and sampler. The window
//! remains hidden. No command line, path, PID or process name goes in the report.
use super::*;
use crate::{
    sampler,
    view::{Page, Pop, Sort},
};
use std::{
    fmt::Write,
    fs,
    time::{Duration, Instant},
};
use windows::{
    Win32::System::Threading::{GetActiveProcessorCount, GetCurrentProcess},
    core::HSTRING,
};

fn require(b: bool, msg: &str) -> Result<()> {
    if b {
        Ok(())
    } else {
        Err(Error::new(E_FAIL, HSTRING::from(msg)))
    }
}
fn paint(hwnd: HWND) -> Result<()> {
    state(|a| a.surface.present(hwnd, &mut a.view)).unwrap()
}
fn position(x: f32, y: f32, scale: f32) -> LPARAM {
    LPARAM((((y * scale).round() as isize) << 16) | ((x * scale).round() as isize & 0xffff))
}
fn click(hwnd: HWND, a: Action) -> Result<()> {
    let pos = state(|app| {
        app.surface
            .hits
            .center(a)
            .map(|p| position(p.x, p.y, app.surface.scale))
    })
    .flatten();
    let Some(l) = pos else {
        return Err(Error::new(
            E_FAIL,
            HSTRING::from(format!("Missing button {a:?}")),
        ));
    };
    dispatch(hwnd, WM_LBUTTONDOWN, WPARAM(1), l);
    dispatch(hwnd, WM_LBUTTONUP, WPARAM(0), l);
    paint(hwnd)
}
fn interactions(hwnd: HWND, report: &mut String) -> Result<()> {
    paint(hwnd)?;
    for (w, h) in [(880, 550), (1360, 838), (1584, 990)] {
        unsafe {
            SetWindowPos(
                hwnd,
                None,
                0,
                0,
                w,
                h,
                SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOZORDER,
            )?
        };
        paint(hwnd)?;
        click(hwnd, Action::Popup(Pop::Theme))?;
        click(hwnd, Action::Theme(1))?;
        require(state(|a| a.view.current) == Some(1), "theme hit testing")?;
        click(hwnd, Action::Page(Page::Mcp))?;
        require(state(|a| a.view.page) == Some(Page::Mcp), "navigation")?;
        click(hwnd, Action::Page(Page::Processes))?;
        click(hwnd, Action::Sort(Sort::Memory))?;
        require(state(|a| a.view.sort) == Some(Sort::Memory), "sort")?;
        click(hwnd, Action::Search)?;
        for c in "MCP".encode_utf16() {
            dispatch(hwnd, WM_CHAR, WPARAM(c as usize), LPARAM(0));
        }
        paint(hwnd)?;
        require(state(|a| a.view.search == "MCP") == Some(true), "search")?;
        click(hwnd, Action::Clear)?;
        click(hwnd, Action::Range(3_600_000))?;
        click(hwnd, Action::Pin)?;
        require(state(|a| a.view.pinned.is_some()) == Some(true), "pin")?;
        click(hwnd, Action::Live)?;
        require(state(|a| a.view.pinned.is_none()) == Some(true), "resume")?;
        click(hwnd, Action::Popup(Pop::Settings))?;
        click(hwnd, Action::Language)?;
        click(hwnd, Action::ClosePopup)?;
        writeln!(report, "{w}x{h} controls ok").unwrap();
    }
    let (r, scale) = state(|a| (a.surface.hits.plot, a.surface.scale)).unwrap();
    let mut us = Vec::new();
    let at = |n: f32| position(r.x + n * r.w, r.cy(), scale);
    dispatch(hwnd, WM_LBUTTONDOWN, WPARAM(1), at(0.01));
    for i in 0..120 {
        let t = Instant::now();
        dispatch(hwnd, WM_MOUSEMOVE, WPARAM(1), at(i as f32 / 121.));
        paint(hwnd)?;
        us.push(t.elapsed().as_micros());
    }
    dispatch(hwnd, WM_LBUTTONUP, WPARAM(0), at(0.99));
    require(
        state(|a| a.view.pinned.is_some_and(|(t, _)| t > 3_420_000)) == Some(true),
        "scrub",
    )?;
    us.sort_unstable();
    writeln!(
        report,
        "120 hidden drag + present calls, us p50={} p95={} max={} software_requested={}",
        us[59],
        us[113],
        us[119],
        state(|a| a.surface.software).unwrap()
    )
    .unwrap();
    click(hwnd, Action::Peak)?;
    click(hwnd, Action::Live)?;
    click(hwnd, Action::AllBranches)?;
    if state(|a| a.surface.hits.max_scroll > 0) == Some(true) {
        let (p, scale) = state(|a| (a.surface.hits.thumb, a.surface.scale)).unwrap();
        dispatch(
            hwnd,
            WM_LBUTTONDOWN,
            WPARAM(1),
            position(p.cx(), p.cy(), scale),
        );
        dispatch(
            hwnd,
            WM_MOUSEMOVE,
            WPARAM(1),
            position(p.cx(), p.cy() + 200., scale),
        );
        dispatch(
            hwnd,
            WM_LBUTTONUP,
            WPARAM(0),
            position(p.cx(), p.cy() + 200., scale),
        );
        require(state(|a| a.view.scroll > 0) == Some(true), "scrollbar")?;
    }
    writeln!(report, "drag and peak ok").unwrap();
    Ok(())
}
fn own() -> (u64, u32, u64) {
    let h = unsafe { GetCurrentProcess() };
    let (ws, commit) = sampler::memory(h);
    (sampler::times(h).unwrap().1, ws.unwrap_or(0), commit)
}
fn run_for(hwnd: HWND, secs: u64, paint_view: bool, report: &mut String) -> Result<()> {
    let start = Instant::now();
    let before = own().0;
    let end = start + Duration::from_secs(secs);
    let mut ticks = 0;
    let logical = unsafe { GetActiveProcessorCount(0xffff) }.max(1);
    while Instant::now() < end {
        let mut msg = MSG::default();
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            if msg.message == WM_QUIT {
                return Err(Error::new(E_FAIL, HSTRING::from("unexpected quit")));
            }
            unsafe {
                DispatchMessageW(&msg);
            }
            if msg.message == SAMPLE {
                ticks += 1;
                if paint_view {
                    paint(hwnd)?
                }
            }
        }
        let wait = end
            .saturating_duration_since(Instant::now())
            .as_millis()
            .min(1000) as u32;
        unsafe {
            let _ = MsgWaitForMultipleObjects(None, false, wait, QS_ALLINPUT);
        }
    }
    let (after, private, commit) = own();
    let cpu = (after - before) as f64 / 100000. / start.elapsed().as_secs_f64() / logical as f64;
    let (agents, count, mcp) = state(|a| {
        a.view
            .frame()
            .map_or((0, 0, 0), |f| (f.agents(), f.total.count, f.mcp_count))
    })
    .unwrap();
    writeln!(report,"draw={paint_view} elapsed={:.2}s ticks={ticks} agents={agents} rows={count} mcp={mcp} privateWS={private}KiB commit={commit}KiB cpu_ms={:.1} normalized={cpu:.4}%",start.elapsed().as_secs_f64(),(after-before)as f64/10000.).unwrap();
    require(ticks >= secs.saturating_sub(2), "sampler stalled")
}
fn check(hwnd: HWND, report: &mut String) -> Result<()> {
    let tray = std::env::args().any(|s| s == "--check-tray");
    let secs = std::env::var("AGENTPULSE_VERIFY_SECONDS")
        .ok()
        .and_then(|n| n.parse::<u64>().ok())
        .unwrap_or(15)
        .clamp(15, 600);
    let start = Instant::now();
    paint(hwnd)?;
    writeln!(
        report,
        "hidden HWND first draw {} ms",
        start.elapsed().as_millis()
    )
    .unwrap();
    if state(|a| a.view.demo.is_some()) == Some(true) {
        interactions(hwnd, report)?;
        if tray {
            require(state(|a| a.tray.add()) == Some(true), "tray registration")?;
            state(|a| a.tray.remove());
            writeln!(report, "tray registration ok").unwrap();
        }
    } else {
        run_for(hwnd, 3, true, report)?;
        run_for(hwnd, secs, true, report)?;
        let at = state(|a| a.view.history.latest_tick()).unwrap();
        if tray {
            perform(hwnd, Effect::Tray);
            require(
                state(|a| a.suspended && a.tray.active) == Some(true),
                "tray transition",
            )?;
        } else {
            state(App::suspend);
        }
        run_for(hwnd, secs, false, report)?;
        state(|a| {
            a.tray.remove();
            a.suspended = false;
        });
        paint(hwnd)?;
        let elapsed = state(|a| a.view.history.latest_tick().saturating_sub(at)).unwrap();
        writeln!(
            report,
            "tray={tray} history advanced {elapsed} ms, rendering resumed"
        )
        .unwrap();
        require(elapsed >= (secs - 2) * 1000, "sampling paused while hidden")?;
        require(
            state(|a| a.view.history.len() >= (secs * 2 - 2) as usize) == Some(true),
            "history across suspend",
        )?;
        require(
            state(|a| a.view.frame().is_some_and(|f| !f.error)) == Some(true),
            "process snapshot",
        )?;
    }
    let bytes = state(|a| a.view.history.details_bytes()).unwrap();
    writeln!(report, "history detail budget used: {bytes} bytes").unwrap();
    Ok(())
}
pub(super) fn run(hwnd: HWND) -> Result<()> {
    let mut report = String::new();
    let result = check(hwnd, &mut report);
    unsafe { DestroyWindow(hwnd)? }
    writeln!(report, "{result:?}").unwrap();
    let _ = fs::create_dir_all("target");
    let name = if std::env::args().any(|s| s == "--demo") {
        "target/verify-demo.txt"
    } else {
        "target/verify-live.txt"
    };
    fs::write(name, &report).map_err(|_| Error::from_win32())?;
    result
}
