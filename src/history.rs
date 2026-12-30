use crate::model::{Frame, Selection};
use std::collections::VecDeque;

const HOUR: u64 = 3_600_000;
const DETAIL_BUDGET: usize = 16 * 1024 * 1024;
const FRAME_LIMIT: usize = 3602;

/// One measured frame per tick. Pressure first drops old PID detail, never the
/// agent totals or their timestamps. The inspector selects frames by time.
#[derive(Default)]
pub struct History {
    series: VecDeque<Frame>,
    bytes: usize,
    reduced: usize,
}
impl History {
    pub fn last(&self) -> Option<&Frame> {
        self.series.back()
    }
    pub fn len(&self) -> usize {
        self.series.len()
    }
    #[cfg(any(test, feature = "capture"))]
    pub fn details_bytes(&self) -> usize {
        self.bytes
    }
    pub fn get(&self, index: usize) -> &Frame {
        &self.series[index]
    }
    pub fn latest_tick(&self) -> u64 {
        self.last().map_or(0, |f| f.tick)
    }
    /// Details before this tick have been dropped to respect the memory cap.
    pub fn detail_floor(&self) -> u64 {
        self.series.get(self.reduced).map_or(0, |f| f.tick)
    }
    fn charge(f: &Frame) -> usize {
        // Include per-sample slack for shared metadata and strings.
        f.rows.capacity() * (std::mem::size_of::<crate::model::Reading>() + 24)
    }
    pub fn push(&mut self, f: Frame) {
        if self.last().is_some_and(|last| last.tick >= f.tick) {
            return;
        }
        let cutoff = f.tick.saturating_sub(HOUR);
        while self.series.len() >= FRAME_LIMIT
            || self.series.front().is_some_and(|v| v.tick < cutoff)
        {
            let old = self.series.pop_front().unwrap();
            self.bytes -= Self::charge(&old);
            self.reduced = self.reduced.saturating_sub(1);
        }
        self.bytes += Self::charge(&f);
        self.series.push_back(f);
        while self.bytes > DETAIL_BUDGET && self.reduced + 1 < self.series.len() {
            let old = &mut self.series[self.reduced];
            self.bytes -= Self::charge(old);
            old.rows = Vec::new();
            self.reduced += 1;
        }
    }
    pub fn nearest(&self, t: u64) -> usize {
        let i = self.series.partition_point(|f| f.tick < t);
        if i == 0 {
            return 0;
        }
        if i == self.len() || t - self.series[i - 1].tick <= self.series[i].tick - t {
            i - 1
        } else {
            i
        }
    }
    pub fn range(&self, from: u64, to: u64) -> std::ops::Range<usize> {
        let a = self.series.partition_point(|f| f.tick < from);
        let b = self.series.partition_point(|f| f.tick <= to);
        a..b.max(a)
    }
    pub fn peak(&self, sel: Option<Selection>, from: u64, to: u64) -> Option<u64> {
        self.range(from, to)
            .filter_map(|i| {
                let f = self.get(i);
                let v = match sel {
                    Some(s) => f.usage(s)?,
                    None => f.total,
                };
                (v.cpu_count > 0 && !f.error).then_some((v.cpu, f.tick))
            })
            .max()
            .map(|(_, t)| t)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;
    use std::sync::Arc;
    #[test]
    fn irregular_intervals() {
        let mut h = History::default();
        for tick in [0, 900, 3100, 3100, 7860] {
            h.push(Frame::new(tick, 0, vec![]))
        }
        assert_eq!(h.len(), 4);
        assert_eq!(h.nearest(1900), 1);
        assert_eq!(h.nearest(2650), 2);
        assert_eq!(h.range(900, 3100), 1..3);
        assert_eq!(h.nearest(99999), 3);
        h.push(Frame::new(HOUR + 950, 0, vec![]));
        assert_eq!(h.get(0).tick, 3100);
    }
    #[test]
    fn full_day_of_seconds_keeps_one_hour() {
        let mut h = History::default();
        let rows = crate::demo::Demo::new().frame(0).rows;
        for s in 0..=86_400 {
            h.push(Frame::new(s * 1000, (s % 86_400) as u32, rows.clone()));
            assert!(h.len() <= 3601);
            assert!(h.details_bytes() <= DETAIL_BUDGET);
        }
        assert_eq!(h.len(), 3601);
        assert_eq!(h.get(0).tick, 82_800_000);
        assert_eq!(h.last().unwrap().clock, 0);
        assert_eq!(h.last().unwrap().total.count, 28);
    }
    #[test]
    fn pressure_preserves_the_spike() {
        let mut h = History::default();
        let r = Reading {
            meta: Arc::new(Meta {
                key: Key::default(),
                parent: None,
                agent: Agent::Codex,
                name: "codex".into(),
                project: None,
                root: true,
                mcp: false,
            }),
            cpu: Some(1),
            private_kib: Some(2),
            link: Link::Root,
            since_lost: None,
        };
        for i in 0..800 {
            let mut rows = vec![r.clone(); 500];
            rows[0].cpu = Some(if i == 17 { 4800 } else { 10 });
            h.push(Frame::new(i * 1000, 0, rows))
        }
        assert!(h.details_bytes() <= DETAIL_BUDGET);
        assert!(h.get(0).rows.is_empty());
        assert_eq!(h.last().unwrap().total.count, 500);
        assert_eq!(
            h.peak(Some(Selection::Group(Agent::Codex)), 0, HOUR),
            Some(17000)
        )
    }
}
