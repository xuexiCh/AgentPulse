//! Opt-in synthetic workload. All captures for the public repository use this data.
use crate::{history::History, model::*};
use std::sync::Arc;
pub const PEAK: u64 = 3_332_000;
#[cfg(test)]
pub const NOW: u64 = 3_600_000;

pub struct Demo {
    meta: Vec<Arc<Meta>>,
}
impl Demo {
    pub fn new() -> Self {
        let mut meta = vec![];
        for (i, &a) in AGENTS.iter().enumerate() {
            let project = ["atlas-api", "studio-web", "dashboard", "docs"][i];
            let root = Key {
                pid: [18064, 19236, 21120, 23076][i],
                born: 17,
            };
            for k in 0..[12, 8, 5, 3][i] {
                let (name, mcp) = match (a, k) {
                    (Agent::Codex, 0) => ("codex.exe", false),
                    (Agent::Codex, 1) => ("Playwright MCP", true),
                    (Agent::Codex, 2) => ("Context7 MCP", true),
                    (Agent::Codex, 3) => ("node.exe", false),
                    (Agent::Codex, _) => ("chromium.exe", false),
                    (Agent::Claude, 0) => ("claude.exe", false),
                    (Agent::Claude, 1) => ("Filesystem MCP", true),
                    (Agent::Cursor, 0) => ("Cursor.exe", false),
                    (Agent::OpenCode, 0) => ("opencode.exe", false),
                    (Agent::OpenCode, 1) => ("GitHub MCP", true),
                    _ => ("node.exe", false),
                };
                let mut parent = (k > 0).then_some(root);
                if i == 0 && k >= 4 {
                    parent = Some(Self::play())
                }
                let key = if i == 0 && k == 1 {
                    Self::play()
                } else {
                    Key {
                        pid: root.pid + k * 24,
                        born: root.born + k as u64 * 10,
                    }
                };
                meta.push(Arc::new(Meta {
                    key,
                    parent,
                    agent: a,
                    name: name.to_owned(),
                    mcp,
                    project: Some(project.into()),
                    root: k == 0,
                }));
            }
        }
        Self { meta }
    }
    pub fn play() -> Key {
        Key {
            pid: 18420,
            born: 27,
        }
    }
    pub fn frame(&self, tick: u64) -> Frame {
        let t = tick as f64 / 1000.;
        let delta = t - 3332.;
        let peak = (-(delta / 15.).powi(2)).exp();
        let cap = 1f64.min((delta / 25.).abs()).min(((t - 3600.) / 22.).abs());
        let mut rows = Vec::with_capacity(28);
        for (idx, m) in self.meta.iter().enumerate() {
            let j = m.agent as usize;
            let part = idx - [0, 12, 20, 25][j];
            let wave = (t * 0.043 + j as f64 * 1.4).sin() * 0.29
                + (t * 0.125 + idx as f64).cos() * 0.13
                + (t * 0.305).sin() * 0.05;
            let (cpu, mem) = match idx {
                0 => (280., 1.24),
                1 => (160. + 3580. * peak, 0.86),
                2 => (120., 0.68),
                3 => (80., 0.18),
                4..=11 => (0., 0.03),
                12 => (240., 1.06),
                13..=19 => (20., 0.1),
                20 => (130., 0.64),
                21..=24 => (20., 0.1),
                25 => (30., 0.26),
                _ => (10., 0.08),
            };
            let extra = if idx == 0 {
                880. * (-((t - 3148.) / 19.).powi(2)).exp()
            } else {
                0.
            };
            let scale = 1. + cap * wave;
            let kib = mem
                * 1048576.
                * (1.
                    + cap
                        * (0.05 * (t / 70. + j as f64).sin()
                            - 0.10 * ((3332. - t) / 800.).clamp(0., 1.)));
            let orphan = matches!((j, part), (1, 7) | (3, 2)) && tick >= 3_200_000;
            rows.push(Reading {
                meta: m.clone(),
                cpu: Some((cpu * scale + extra).round() as u16),
                private_kib: Some(kib.round() as u32),
                link: if orphan {
                    Link::Detached
                } else if m.root {
                    Link::Root
                } else {
                    Link::Child
                },
                since_lost: orphan.then_some(3_200_000),
            });
        }
        Frame::new(tick, (47700 + tick / 1000) as u32 % 86400, rows)
    }
    pub fn history(&self) -> History {
        let mut h = History::default();
        for n in 0..=3600 {
            h.push(self.frame(n * 1000))
        }
        h
    }
}
#[test]
fn demo_matches_reference() {
    let d = Demo::new();
    let h = d.history();
    let f = h.get(h.nearest(PEAK));
    assert_eq!(f.total.cpu_text(), "48.6%");
    assert_eq!(f.total.mem_text(), "6.42 GiB");
    assert_eq!(f.total.count, 28);
    assert_eq!(f.groups[0].cpu_text(), "42.2%");
    assert_eq!(f.alerts, 2);
    assert_eq!(h.last().unwrap().total.cpu_text(), "12.8%");
    assert_eq!(h.peak(None, NOW - 900000, NOW), Some(PEAK));
}
