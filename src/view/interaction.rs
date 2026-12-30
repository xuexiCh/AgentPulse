//! Short-lived UI state. Navigation stores identities and times, never copies
//! of the samples. A source change invalidates every return point.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Jump {
    Total,
    Process,
    Search,
    Agent,
    Zoom,
}

pub struct Position {
    pub kind: Jump,
    page: Page,
    pinned: Option<(u64, u64)>,
    span: u64,
    selected: Option<Selection>,
    expanded: HashSet<Selection>,
    filter: Filter,
    search: String,
    edit: Edit,
    searching: bool,
    sort: Sort,
    desc: bool,
    details: bool,
    scroll: usize,
    limited: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Notice {
    CopiedPid(u32),
    Peak { total: bool },
    CopiedText,
    ClipboardFailed,
    NoReading,
    NoMatch,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub from_page: f32,
    pub from_range: f32,
    pub progress: f32,
}
impl Motion {
    pub fn value(self, from: f32, to: f32) -> f32 {
        to + (from - to) * (1. - self.progress.clamp(0., 1.)).powi(3)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Edit {
    // UTF-8 byte offsets are always character boundaries.
    pub caret: usize,
    pub anchor: usize,
}
impl Edit {
    pub fn range(self) -> std::ops::Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }
    pub fn move_to(&mut self, pos: usize, extend: bool) {
        self.caret = pos;
        if !extend {
            self.anchor = pos
        }
    }
}

impl View {
    pub fn slider_positions(&self) -> (f32, f32) {
        let page = self.page as u8 as f32;
        let range = match self.span {
            60_000 => 0.,
            900_000 => 1.,
            _ => 2.,
        };
        if let Some(m) = self.motion {
            (m.value(m.from_page, page), m.value(m.from_range, range))
        } else {
            (page, range)
        }
    }
    fn remember(&mut self, kind: Jump) {
        if kind == Jump::Zoom && self.back.as_ref().is_some_and(|b| b.kind == kind) {
            return;
        }
        self.back = Some(Box::new(Position {
            kind,
            page: self.page,
            pinned: self.pinned,
            span: self.span,
            selected: self.selected,
            expanded: self.expanded.clone(),
            filter: self.filter,
            search: self.search.clone(),
            edit: self.edit,
            searching: self.searching,
            sort: self.sort,
            desc: self.desc,
            details: self.show_details,
            scroll: self.scroll,
            limited: self.limited,
        }));
    }
    pub fn go_back(&mut self) {
        let Some(old) = self.back.take() else { return };
        self.page = old.page;
        self.pinned = old.pinned;
        self.span = old.span;
        self.selected = old.selected;
        self.expanded = old.expanded;
        self.filter = old.filter;
        self.search = old.search;
        self.edit = old.edit;
        self.searching = old.searching;
        self.sort = old.sort;
        self.desc = old.desc;
        self.scroll = old.scroll;
        self.show_details = old.details;
        self.limited = old.limited;
        self.reveal = false;
        if let Some((t, _)) = self.pinned
            && self.history.len() > 0
            && t < self.history.get(0).tick
        {
            let first = self.history.get(0).tick;
            self.pinned = Some((first, (first + self.span).min(self.history.latest_tick())));
            self.limited = true;
        }
    }
    pub fn clear_filters(&mut self) {
        self.search.clear();
        self.edit = Edit::default();
        self.searching = false;
        self.scroll = 0;
        self.filter = Filter::All;
        if matches!(self.page, Page::Diagnostics | Page::Mcp) {
            self.page = if self.pinned.is_some() {
                Page::History
            } else {
                Page::Processes
            };
        }
    }
    // Expand only the selected process's ancestors. The creation time in Key
    // prevents a reused PID from linking unrelated processes.
    fn open_path(&mut self, s: Selection) {
        let Selection::Pid(mut key) = s else { return };
        let Some(f) = self.frame() else { return };
        let Some(first) = f.find(key) else { return };
        let agent = first.meta.agent;
        let mut path = vec![Selection::Group(agent)];
        for _ in 0..f.rows.len() {
            let Some(row) = f.find(key) else { break };
            if row.meta.root || row.link == Link::Detached {
                break;
            }
            let Some(parent) = row.meta.parent.and_then(|k| f.find(k)) else {
                break;
            };
            if parent.meta.root || parent.meta.agent != agent {
                break;
            }
            key = parent.meta.key;
            if key == first.meta.key || path.contains(&Selection::Pid(key)) {
                break;
            }
            path.push(Selection::Pid(key));
        }
        self.expanded.extend(path);
    }
    fn focus_target(&mut self, s: Selection) {
        self.open_path(s);
        if (!self.search.is_empty() || self.filter != Filter::All)
            && !self.rows().iter().any(|r| r.sel == s)
        {
            self.clear_filters();
        }
        self.show_details = true;
        self.selected = Some(s);
        self.reveal = true;
    }
    pub fn inspect(&mut self, agent: Agent) {
        let group = Selection::Group(agent);
        if !self.frame().is_some_and(|f| f.usage(group).is_some()) {
            return;
        }
        self.remember(Jump::Agent);
        self.focus_target(group);
        self.scroll = self.rows().iter().position(|r| r.sel == group).unwrap_or(0);
    }
    pub fn jump_peak(&mut self, target: Option<Selection>) {
        let (a, b) = self.domain();
        let Some(tick) = self.history.peak(target, a, b) else {
            self.notice = Some(Notice::NoReading);
            return;
        };
        self.remember(if target.is_some() {
            Jump::Process
        } else {
            Jump::Total
        });
        self.pinned = Some((tick, b));
        self.limited = false;
        if matches!(self.page, Page::Overview | Page::Processes) {
            self.page = Page::History
        }
        let selected = target.or_else(|| {
            let f = self.frame()?;
            f.rows
                .iter()
                .filter_map(|r| r.cpu.map(|cpu| (cpu, r.meta.key)))
                .max_by_key(|(cpu, _)| *cpu)
                .map(|(_, k)| Selection::Pid(k))
                .or_else(|| {
                    AGENTS
                        .into_iter()
                        .filter(|a| f.groups[*a as usize].cpu_count > 0)
                        .max_by_key(|a| f.groups[*a as usize].cpu)
                        .map(Selection::Group)
                })
        });
        if let Some(s) = selected {
            self.focus_target(s);
            self.notice = Some(Notice::Peak {
                total: target.is_none(),
            });
        }
    }
    pub fn zoom_at(&mut self, direction: i32, ratio: f32) -> bool {
        let span = match (self.span, direction.signum()) {
            (3_600_000, 1) | (60_000, -1) => 900_000,
            (900_000, 1) => 60_000,
            (900_000, -1) => 3_600_000,
            _ => return false,
        };
        if self.history.len() < 2 {
            return false;
        }
        let ratio = ratio.clamp(0., 1.);
        let Some(t) = self.at_ratio(ratio).map(|f| f.tick) else {
            return false;
        };
        self.remember(Jump::Zoom);
        self.notice = None;
        let first = self.history.get(0).tick;
        let last = self.history.latest_tick();
        let right = t + ((1. - ratio) as f64 * span as f64).round() as u64;
        let end = right.max(first + span).min(last);
        self.span = span;
        self.pinned = Some((t, end));
        self.limited = false;
        self.peek = None;
        if matches!(self.page, Page::Overview | Page::Processes) {
            self.page = Page::History
        }
        true
    }

    pub fn move_row(&mut self, delta: i32) {
        let rows = self.rows();
        let candidates: Vec<_> = rows
            .iter()
            .filter(|r| self.search.is_empty() || matches!(r.sel, Selection::Pid(_)))
            .map(|r| r.sel)
            .collect();
        if candidates.is_empty() {
            return;
        }
        let next = candidates
            .iter()
            .position(|s| Some(*s) == self.selected)
            .map_or(0, |i| {
                i.saturating_add_signed(delta as isize)
                    .min(candidates.len() - 1)
            });
        self.selected = Some(candidates[next]);
        self.show_details = true;
        self.reveal = true;
    }
    pub fn locate_result(&mut self) {
        if self.search.trim().is_empty() {
            self.searching = false;
            return;
        }
        let rows = self.rows();
        let mut results = rows.iter().filter(|r| matches!(r.sel, Selection::Pid(_)));
        let selected = results
            .clone()
            .find(|r| Some(r.sel) == self.selected)
            .or_else(|| results.next())
            .map(|r| r.sel);
        let Some(s) = selected else {
            self.notice = Some(Notice::NoMatch);
            return;
        };
        self.remember(Jump::Search);
        self.clear_filters();
        self.focus_target(s);
    }
    pub fn start_search(&mut self, select: bool) {
        self.searching = true;
        self.edit = Edit {
            anchor: if select { 0 } else { self.search.len() },
            caret: self.search.len(),
        };
    }
    pub fn edit_key(&mut self, k: u16, shift: bool) -> bool {
        let r = self.edit.range();
        let pos = self.edit.caret;
        let before = || {
            self.search[..pos]
                .char_indices()
                .next_back()
                .map_or(0, |(i, _)| i)
        };
        let after = || pos + self.search[pos..].chars().next().map_or(0, char::len_utf8);
        let end = match k {
            0x25 if !shift && !r.is_empty() => r.start,
            0x27 if !shift && !r.is_empty() => r.end,
            0x25 => before(),
            0x27 => after(),
            0x24 => 0,
            0x23 => self.search.len(),
            8 | 0x2e => {
                if r.is_empty() {
                    self.edit.anchor = if k == 8 { before() } else { after() };
                }
                self.replace_search("");
                return true;
            }
            _ => return false,
        };
        self.edit.move_to(end, shift);
        true
    }
    pub fn replace_search(&mut self, text: &str) {
        if !self.searching {
            return;
        }
        let range = self.edit.range();
        if range.is_empty() && text.is_empty() {
            return;
        }
        let available = 80usize.saturating_sub(
            self.search.chars().count() - self.search[range.clone()].chars().count(),
        );
        let insert: String = text
            .chars()
            .filter(|c| !c.is_control())
            .take(available)
            .collect();
        if !text.is_empty() && insert.is_empty() {
            return;
        }
        let end = range.start + insert.len();
        self.search.replace_range(range, &insert);
        self.edit.move_to(end, false);
        self.back = None;
        self.scroll = 0;
        self.reveal = true;
        self.notice = None;
        let result = self
            .rows()
            .into_iter()
            .find(|r| matches!(r.sel, Selection::Pid(_)));
        self.selected = result.map(|r| r.sel);
        if self.selected.is_some() {
            self.show_details = true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{controller::Effect, theme::load_themes};
    fn demo_view() -> View {
        View::new(Preferences::default(), load_themes(false), true)
    }
    #[test]
    fn peak_finds_top_pid_then_restores_the_diagnostic_context() {
        let mut v = demo_view();
        v.apply(Action::Page(Page::Diagnostics), 0., 0);
        v.sort_by(Sort::Name);
        v.scroll = 1;
        v.show_details = false;
        v.shift(-22);
        let old = (
            v.page,
            v.pinned,
            v.filter,
            v.selected,
            v.sort,
            v.scroll,
            v.show_details,
        );
        v.apply(Action::TotalPeak, 0., 0);
        assert_eq!(v.frame().unwrap().tick, PEAK);
        assert_eq!(v.selected, Some(Selection::Pid(Demo::play())));
        assert!(v.show_details && v.rows().iter().any(|r| Some(r.sel) == v.selected));
        v.key(27, false, 0);
        assert_eq!(
            (
                v.page,
                v.pinned,
                v.filter,
                v.selected,
                v.sort,
                v.scroll,
                v.show_details
            ),
            old
        );
        assert!(v.back.is_none())
    }
    #[test]
    fn edit_utf8_with_keyboard_and_select_all_without_deleting() {
        let mut v = demo_view();
        v.key(0x46, true, 0);
        v.replace_search("代码😀MCP");
        let time = v.pinned;
        v.key(0x24, false, 0);
        v.key_mod(0x27, false, true, 0);
        assert_eq!(&v.search[v.edit.range()], "代");
        v.input('源');
        assert_eq!(v.search, "源码😀MCP");
        v.key(0x27, false, 0);
        v.key(0x2e, false, 0);
        assert_eq!(v.search, "源码MCP");
        v.input('\u{8}');
        assert_eq!(v.search, "源MCP");
        v.key(0x41, true, 0);
        assert_eq!(&v.search[v.edit.range()], "源MCP");
        assert_eq!(v.key(0x43, true, 0), Effect::CopySearch);
        assert_eq!(v.key(0x56, true, 0), Effect::Paste);
        v.replace_search("18420");
        assert_eq!(v.search, "18420");
        assert_eq!(v.selected, Some(Selection::Pid(Demo::play())));
        assert_eq!(v.pinned, time);
        v.key(13, false, 0);
        assert!(v.search.is_empty() && !v.searching);
        assert_eq!(v.key(0x43, true, 0), Effect::CopyPid(18420));
        v.key(27, false, 0);
        assert_eq!(v.search, "18420");
        assert!(v.searching);
        v.key(0x41, true, 0);
        v.replace_search(&"文".repeat(150));
        assert_eq!(v.search.chars().count(), 80);
        v.key(13, false, 0);
        assert_eq!(v.notice, Some(Notice::NoMatch));
        assert!(v.searching);
    }
    #[test]
    fn search_enter_expands_only_the_path_to_a_nested_result() {
        let mut v = demo_view();
        v.expanded.clear();
        v.start_search(false);
        v.replace_search("chromium");
        let first = v.selected;
        v.move_row(1);
        assert_ne!(v.selected, first);
        let second = v.selected;
        v.locate_result();
        assert_eq!(v.expanded.len(), 2);
        assert!(
            v.rows()
                .iter()
                .any(|r| r.depth == 2 && Some(r.sel) == second)
        );
        v.go_back();
        assert_eq!(v.selected, second);
        assert!(v.expanded.is_empty() && v.searching);
    }
    #[test]
    fn wheel_keeps_the_chosen_sample_and_back_undoes_the_whole_zoom() {
        let mut v = demo_view();
        let original = (v.pinned, v.span, v.page);
        let at = v.at_ratio(0.35).unwrap().tick;
        assert!(v.zoom_at(1, 0.35));
        assert_eq!(v.span, 60_000);
        assert_eq!(v.frame().unwrap().tick, at);
        assert_eq!(v.at_ratio(0.35).unwrap().tick, at);
        assert!(!v.zoom_at(1, 0.35));
        assert!(v.zoom_at(-1, 0.35));
        assert!(v.zoom_at(-1, 0.35));
        assert_eq!(v.span, 3_600_000);
        assert_eq!(v.frame().unwrap().tick, at);
        v.go_back();
        assert_eq!((v.pinned, v.span, v.page), original);
        v.apply(Action::Live, 0., 0);
        assert!(v.zoom_at(1, 1.));
        v.go_back();
        assert!(v.pinned.is_none());
    }
    #[test]
    fn no_history_does_not_create_a_fake_peak_or_navigation_record() {
        let mut v = View::new(Preferences::default(), load_themes(false), false);
        v.apply(Action::TotalPeak, 0., 0);
        assert_eq!(v.notice, Some(Notice::NoReading));
        assert!(!v.zoom_at(1, 0.3));
        assert!(v.back.is_none() && v.pinned.is_none());
        v.switch_source();
        v.jump_peak(None);
        assert!(v.back.is_some());
        v.switch_source();
        assert!(v.back.is_none());
    }
    #[test]
    fn expired_position_is_clamped_and_marked_on_return() {
        let mut v = demo_view();
        v.pin_at(0.);
        v.jump_peak(None);
        v.push(Demo::new().frame(7_100_000));
        v.go_back();
        assert!(v.limited);
        assert_eq!(v.frame().unwrap().tick, v.history.get(0).tick);
    }
}
