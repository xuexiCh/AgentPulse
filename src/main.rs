#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(all(windows, feature = "capture"))]
mod capture;
mod controller;
mod demo;
mod detect;
#[cfg(windows)]
mod draw;
#[cfg(windows)]
mod failure;
mod history;
#[cfg(windows)]
mod host;
mod model;
#[cfg(windows)]
mod sampler;
#[cfg(windows)]
mod scene;
#[cfg(windows)]
mod surface;
mod theme;
#[cfg(windows)]
mod tray;
mod view;
#[cfg(windows)]
mod worker;

fn main() {
    #[cfg(all(windows, feature = "capture"))]
    if std::env::args().nth(1).as_deref() == Some("--render-demo") {
        capture::render().unwrap();
        return;
    }
    #[cfg(windows)]
    failure::install();
    #[cfg(windows)]
    if let Err(err) = host::run() {
        failure::record(failure::Reason::Windows(err.code().0));
        #[cfg(debug_assertions)]
        eprintln!("AgentPulse: {err}");
        #[cfg(not(debug_assertions))]
        {
            use windows::{
                Win32::UI::WindowsAndMessaging::*,
                core::{HSTRING, w},
            };
            if !std::env::args().any(|arg| arg == "--verify") {
                unsafe {
                    MessageBoxW(
                        None,
                        &HSTRING::from(format!("Could not start AgentPulse.\n{err}")),
                        w!("AgentPulse"),
                        MB_ICONERROR,
                    );
                }
            }
        }
        std::process::exit(1);
    }
    #[cfg(not(windows))]
    eprintln!("AgentPulse needs Windows to sample processes and draw its desktop UI.");
}
