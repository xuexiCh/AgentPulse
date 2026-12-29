//! Opt-in smoke test. Only the test's own AgentPulse child receives WM_CLOSE.
#![cfg(windows)]
use std::{
    path::PathBuf,
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

fn child_window(child: &Child) -> Option<HWND> {
    let mut current = HWND(0);
    loop {
        // SAFETY: match the dedicated class and window title, then require
        // that this exact child owns the handle before sending any message.
        current =
            unsafe { FindWindowExW(None, current, w!("AgentPulse.Window"), w!("AgentPulse")) };
        if current.0 == 0 {
            return None;
        }
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(current, Some(&mut pid));
        }
        if pid == child.id() {
            return Some(current);
        }
    }
}

#[test]
#[ignore = "requires the Windows desktop and a notification area"]
fn start_in_tray_then_exit() {
    let exe = std::env::var_os("AGENTPULSE_TEST_EXE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_agentpulse")));
    let scratch = std::env::current_dir()
        .unwrap()
        .join("target")
        .join(format!("smoke-{}", std::process::id()));
    let mut app = Command::new(exe)
        .env("LOCALAPPDATA", &scratch)
        .args(["--tray", "--no-labels", "--demo", "--lang", "en"])
        .spawn()
        .unwrap();
    let start = Instant::now();
    let window = loop {
        assert!(
            app.try_wait().unwrap().is_none(),
            "child exited before creating its window"
        );
        if let Some(hwnd) = child_window(&app) {
            break hwnd;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "timed out during startup"
        );
        thread::sleep(Duration::from_millis(40));
    };
    thread::sleep(Duration::from_millis(1400));
    let visible = unsafe { IsWindowVisible(window).as_bool() };
    assert_eq!(child_window(&app), Some(window));
    unsafe { PostMessageW(window, WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap() }
    loop {
        if let Some(status) = app.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "timed out waiting for shutdown"
        );
        thread::sleep(Duration::from_millis(40));
    }
    assert!(!visible, "tray startup should keep the window hidden");
    assert!(
        !scratch.join("AgentPulse").exists(),
        "unchanged settings should not write user files"
    );
}
