//! Opt-in local stage timings. No PID, executable, command or path is emitted.
use super::*;
use std::hint::black_box;

#[test]
#[ignore = "compares real Windows process snapshots"]
fn parity() {
    // Compare only rows present on both sides of the fast call. Processes
    // may start or exit between snapshots. Emit counts, never names.
    fn index(rows: Vec<Basic>) -> HashMap<u32, (u32, String)> {
        rows.into_iter()
            .filter(|p| p.pid != 0)
            .map(|p| (p.pid, (p.parent, p.exe)))
            .collect()
    }
    let mut compact = discovery::Directory::new();
    let mut old = index(list().unwrap());
    let mut total = 0;
    let mut roots = 0;
    let mut mismatch = 0;
    for _ in 0..5 {
        let new = index(compact.list().unwrap());
        let after = index(list().unwrap());
        for (id, item) in &old {
            if after.get(id) != Some(item) {
                continue;
            }
            total += 1;
            if detect::root(&item.1).is_some() {
                roots += 1
            }
            if new.get(id) != Some(item) {
                mismatch += 1
            }
        }
        old = after;
    }
    println!(
        "stable rows={total}, agent roots={roots}, mismatched parent or executable={mismatch}"
    );
    assert!(total > 0);
    assert_eq!(mismatch, 0);
}

fn cost<T>(label: &str, repeats: usize, mut task: impl FnMut() -> T) {
    let counter = || times(unsafe { GetCurrentProcess() }).unwrap().1;
    black_box(task());
    let cpu = counter();
    let t = Instant::now();
    for _ in 0..repeats {
        black_box(task());
    }
    let elapsed = t.elapsed();
    println!(
        "{label:<28} wall={:8.3} ms   cpu={:8.3} ms/iteration ({repeats} runs)",
        elapsed.as_secs_f64() * 1000. / repeats as f64,
        (counter() - cpu) as f64 / 10000. / repeats as f64
    );
}

#[test]
#[ignore = "timings require the real Windows process table"]
fn stages() {
    let mut sampler = Sampler::new();
    let frame = sampler.sample(false);
    let ids: Vec<_> = frame.rows.iter().map(|r| r.meta.key.pid).collect();
    let open = || {
        ids.iter()
            .filter_map(|&pid| {
                unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
                    .ok()
                    .map(Owned)
            })
            .collect::<Vec<_>>()
    };
    let handles = open();
    println!(
        "{} processes, {} tracked, {} readable",
        list().unwrap().len(),
        ids.len(),
        handles.len()
    );
    cost("ToolHelp snapshot only", 18, || {
        Owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.unwrap())
    });
    cost("ToolHelp snapshot + walk", 24, || list().unwrap());
    let mut d = discovery::Directory::new();
    cost("selected snapshot + walk", 40, || d.list().unwrap());
    cost("Open and close all", 60, open);
    cost("GetProcessTimes all", 120, || {
        for h in &handles {
            black_box(times(h.0));
        }
    });
    cost("GetProcessMemoryInfo all", 120, || {
        for h in &handles {
            black_box(memory(h.0));
        }
    });
    cost("warm sample (no labels)", 24, || sampler.sample(false));
    let mut labeled = Sampler::new();
    let mut last = labeled.sample(true);
    for _ in 0..3 {
        last = labeled.sample(true);
    }
    println!(
        "{} labeled, {} MCP, {} pending",
        labeled.labels.len(),
        last.mcp_count,
        labeled.unavailable.len()
    );
    cost("warm sample (with labels)", 24, || labeled.sample(true));
}

/// Side-by-side test of two uninstrumented binaries. Usage is measured from the
/// outside, with both notification icons active over the exact same interval.
#[test]
#[ignore = "requires two explicit executable paths and the Windows desktop"]
fn tray_pair() {
    use std::{
        env,
        os::windows::io::AsRawHandle,
        process::{Child, Command},
        thread,
        time::Duration,
    };
    use windows::Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::WindowsAndMessaging::*,
    };
    let (Ok(old), Ok(new)) = (
        env::var("AGENTPULSE_BASELINE"),
        env::var("AGENTPULSE_CANDIDATE"),
    ) else {
        return;
    };
    let seconds = env::var("AGENTPULSE_SECONDS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(120)
        .clamp(10, 900);
    let logical = unsafe { GetActiveProcessorCount(0xffff) }.max(1) as f64;
    struct Run(Child);
    impl Run {
        fn window(&self) -> Option<HWND> {
            let mut hwnd = HWND(0);
            loop {
                // SAFETY: only accept AgentPulse windows owned by this test child.
                hwnd =
                    unsafe { FindWindowExW(None, hwnd, w!("AgentPulse.Window"), w!("AgentPulse")) };
                if hwnd.0 == 0 {
                    return None;
                }
                let mut owner = 0;
                unsafe {
                    GetWindowThreadProcessId(hwnd, Some(&mut owner));
                }
                if owner == self.0.id() {
                    return Some(hwnd);
                }
            }
        }
        fn read(&mut self) -> (u64, u32, u64) {
            assert!(self.0.try_wait().unwrap().is_none());
            assert!(
                !unsafe { IsWindowVisible(self.window().expect("missing main window")) }.as_bool()
            );
            let h = HANDLE(self.0.as_raw_handle() as isize);
            let (ws, commit) = memory(h);
            (
                times(h).unwrap().1,
                ws.expect("private working set"),
                commit,
            )
        }
    }
    impl Drop for Run {
        fn drop(&mut self) {
            if self.0.try_wait().ok().flatten().is_none()
                && let Some(hwnd) = self.window()
            {
                unsafe {
                    let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                for _ in 0..60 {
                    if self.0.try_wait().ok().flatten().is_some() {
                        return;
                    }
                    thread::sleep(Duration::from_millis(50));
                }
                eprintln!("test child did not confirm shutdown");
            }
        }
    }
    let scratch = env::current_dir()
        .unwrap()
        .join("target")
        .join(format!("ab-{}", std::process::id()));
    let mut runs = [old, new].map(|exe| {
        Run(Command::new(exe)
            .env("LOCALAPPDATA", &scratch)
            .args(["--tray", "--lang", "zh"])
            .spawn()
            .unwrap())
    });
    thread::sleep(Duration::from_secs(6));
    let before = runs.each_mut().map(Run::read);
    let start = Instant::now();
    let mut rss = [0u64; 2];
    let mut prev = before;
    let mut prev_t = 0.;
    for i in 1..=seconds {
        thread::sleep(Duration::from_secs(i).saturating_sub(start.elapsed()));
        let now = runs.each_mut().map(Run::read);
        let dt = start.elapsed().as_secs_f64();
        for n in 0..2 {
            rss[n] += u64::from(now[n].1);
            if i % 30 == 0 || i == seconds {
                let cpu = (now[n].0 - before[n].0) as f64 / 100000. / logical / dt;
                let segment = (now[n].0 - prev[n].0) as f64 / 100000. / logical / (dt - prev_t);
                println!(
                    "{} t={dt:.3} avg_cpu={cpu:.5}% segment={segment:.5}% ms={:.3} private_ws_mean={:.2} MiB last={:.2} MiB commit={:.2} MiB",
                    ["original", "candidate"][n],
                    (now[n].0 - before[n].0) as f64 / 10000.,
                    rss[n] as f64 / i as f64 / 1024.,
                    now[n].1 as f64 / 1024.,
                    now[n].2 as f64 / 1024.
                );
            }
        }
        if i % 30 == 0 {
            prev = now;
            prev_t = dt;
        }
    }
}
