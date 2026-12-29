//! The UI only receives completed frames. At most four are pending during a
//! window move, a modal menu or a slow paint. A source change invalidates all
//! queued and in-flight work, including a WMI call that finishes late.
use crate::{model::Frame, sampler::Sampler};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::{PostMessageW, WM_APP},
};

pub const SAMPLE: u32 = WM_APP + 1;

#[derive(Default)]
struct Inbox {
    generation: u64,
    frames: VecDeque<Frame>,
}
impl Inbox {
    fn submit(&mut self, generation: u64, f: Frame) -> bool {
        if generation != self.generation {
            return false;
        }
        if self.frames.len() >= 4 {
            self.frames.pop_front();
        }
        self.frames.push_back(f);
        self.frames.len() == 1
    }
    fn reset(&mut self) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        self.frames.clear();
        self.generation
    }
}
pub struct Worker {
    next: mpsc::Sender<(u64, Option<bool>)>,
    inbox: Arc<Mutex<Inbox>>,
}
impl Worker {
    pub fn new(window: HWND) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel::<(u64, Option<bool>)>();
        let inbox = Arc::new(Mutex::new(Inbox::default()));
        let out = inbox.clone();
        let address = window.0;
        std::thread::Builder::new()
            .name("sampling".into())
            .spawn(move || {
                let mut command = rx.recv().ok();
                'source: while let Some((generation, labels)) = command {
                    let Some(labels) = labels else {
                        command = rx.recv().ok();
                        continue;
                    };
                    let mut s = Sampler::new();
                    loop {
                        let start = Instant::now();
                        let f = s.sample(labels);
                        let notify = out.lock().unwrap().submit(generation, f);
                        // SAFETY: Posts a value-only notification, no pointers.
                        // Destroying the window disconnects the receiver.
                        if notify
                            && unsafe { PostMessageW(HWND(address), SAMPLE, WPARAM(0), LPARAM(0)) }
                                .is_err()
                        {
                            return;
                        }
                        let delay = Duration::from_secs(1)
                            .saturating_sub(start.elapsed())
                            .max(Duration::from_millis(20));
                        match rx.recv_timeout(delay) {
                            Ok(config) => {
                                command = Some(config);
                                continue 'source;
                            }
                            Err(mpsc::RecvTimeoutError::Disconnected) => return,
                            Err(mpsc::RecvTimeoutError::Timeout) => {}
                        }
                    }
                }
            })?;
        Ok(Self { next: tx, inbox })
    }
    pub fn configure(&self, labels: Option<bool>) {
        let generation = self.inbox.lock().unwrap().reset();
        let _ = self.next.send((generation, labels));
    }
    pub fn drain(&self) -> VecDeque<Frame> {
        std::mem::take(&mut self.inbox.lock().unwrap().frames)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn backlog_and_obsolete_work() {
        let mut q = Inbox::default();
        for i in 0..100 {
            assert_eq!(q.submit(0, Frame::new(i, 0, vec![])), i == 0)
        }
        assert_eq!(q.frames.len(), 4);
        assert_eq!(q.frames[0].tick, 96);
        let gen2 = q.reset();
        assert!(!q.submit(0, Frame::new(101, 0, vec![])));
        assert!(q.frames.is_empty());
        assert!(q.submit(gen2, Frame::new(0, 0, vec![])))
    }
}
