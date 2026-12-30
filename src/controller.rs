//! Pure input handling. Native effects are applied after releasing the view borrow.
use crate::view::{Action, Filter, Page, Pop, View};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Effect {
    #[default]
    None,
    Save,
    Restart,
    ToggleSource,
    Tray,
    Minimize,
    Maximize,
    Quit,
    Scrub,
    CopyPid(u32),
    CopySearch,
    Paste,
}

impl View {
    pub fn scroll_by(&mut self, delta: i32, max: usize) {
        self.scroll = self.scroll.saturating_add_signed(delta as isize).min(max);
    }
    pub fn apply(&mut self, a: Action, ratio: f32, max_scroll: usize) -> Effect {
        let prev = self.pop.take();
        self.peek = None;
        self.notice = None;
        self.searching = false;
        match a {
            Action::Page(page) => self.navigate(page),
            Action::Popup(pop) => {
                if prev != Some(pop) {
                    self.pop = Some(pop)
                }
            }
            Action::ClosePopup => {}
            Action::Range(span) => self.range(span),
            Action::Live => {
                self.back = None;
                if self.pinned.take().is_some() {
                    self.limited = false;
                    if self.page == Page::History {
                        self.page = Page::Processes
                    }
                } else {
                    self.pin_at(1.)
                }
            }
            Action::Pin => {
                self.pin_at(ratio);
                return Effect::Scrub;
            }
            Action::Tray => return Effect::Tray,
            Action::Minimize => {
                return if self.prefs.minimize_to_tray {
                    Effect::Tray
                } else {
                    Effect::Minimize
                };
            }
            Action::Maximize => return Effect::Maximize,
            Action::Quit | Action::Close => return Effect::Quit,
            Action::Theme(i) => {
                if let Some(t) = self.themes.get(i) {
                    self.prefs.theme = t.id.clone();
                    self.current = i;
                    return Effect::Save;
                }
            }
            Action::Language => {
                self.prefs.chinese = !self.prefs.chinese;
                self.pop = prev.filter(|&p| p == Pop::Settings);
                return Effect::Save;
            }
            Action::MinTray => {
                self.prefs.minimize_to_tray = !self.prefs.minimize_to_tray;
                self.pop = Some(Pop::Settings);
                return Effect::Save;
            }
            Action::Compact => {
                self.prefs.compact = !self.prefs.compact;
                self.pop = Some(Pop::Settings);
                return Effect::Save;
            }
            Action::Labels => {
                if self.demo.is_none() && self.history.len() > 1 && prev != Some(Pop::ConfirmLabels)
                {
                    self.pop = Some(Pop::ConfirmLabels);
                } else {
                    self.prefs.labels = !self.prefs.labels;
                    self.pop = Some(Pop::Settings);
                    if self.demo.is_none() {
                        self.history = Default::default();
                        self.selected = None;
                        self.navigate(Page::Processes);
                        return Effect::Restart;
                    }
                    return Effect::Save;
                }
            }
            Action::CollapseNav(collapse) => self.compact_nav = Some(collapse),
            Action::Inspect(agent) => self.inspect(agent),
            Action::Search => self.start_search(false),
            Action::Clear => {
                self.search.clear();
                self.start_search(false);
                self.scroll = 0;
                self.back = None;
            }
            Action::ResetFilters => {
                self.clear_filters();
                self.back = None;
            }
            Action::Back => self.go_back(),
            Action::Step(delta) => self.shift(delta),
            Action::CopyPid(key) => {
                if self.frame().is_some_and(|f| f.find(key).is_some()) {
                    return Effect::CopyPid(key.pid);
                }
            }
            Action::Thumb => return Effect::Scrub,
            Action::Sort(s) => self.sort_by(s),
            Action::Filter(f) => {
                self.back = None;
                self.filter = f;
                self.scroll = 0;
                if (self.page == Page::Mcp && f != Filter::Mcp)
                    || (self.page == Page::Diagnostics && f != Filter::Lost)
                {
                    self.page = if self.pinned.is_some() {
                        Page::History
                    } else {
                        Page::Processes
                    };
                }
            }
            Action::Toggle(s) => self.toggle(s),
            Action::AllBranches => self.toggle_all(),
            Action::Select(s) => {
                self.selected = Some(s);
                self.show_details = true
            }
            Action::ClosePanel => self.show_details = false,
            Action::Peak => {
                if let Some(s) = self.selected {
                    self.jump_peak(Some(s))
                } else {
                    self.notice = Some(crate::view::Notice::NoReading)
                }
            }
            Action::RowPeak(s) => self.jump_peak(Some(s)),
            Action::TotalPeak => self.jump_peak(None),
            Action::Demo => {
                if self.demo.is_none() && self.history.len() > 1 && prev != Some(Pop::ConfirmDemo) {
                    self.pop = Some(Pop::ConfirmDemo);
                } else {
                    self.switch_source();
                    return Effect::ToggleSource;
                }
            }
            Action::Scroll(n) => self.scroll_by(n, max_scroll),
        }
        Effect::None
    }
    pub fn input(&mut self, c: char) {
        if !self.searching {
            return;
        }
        if c == '\u{8}' {
            self.edit_key(8, false);
        } else if !c.is_control() {
            self.replace_search(c.encode_utf8(&mut [0; 4]));
        }
    }
    pub fn key(&mut self, k: u16, ctrl: bool, max_scroll: usize) -> Effect {
        self.key_mod(k, ctrl, false, max_scroll)
    }
    pub fn key_mod(&mut self, k: u16, ctrl: bool, shift: bool, max_scroll: usize) -> Effect {
        self.peek = None;
        self.notice = None;
        let act = match (ctrl, k) {
            (_, 27) => {
                if self.pop.take().is_some() {
                    return Effect::None;
                }
                if self.searching || (self.back.is_none() && !self.search.is_empty()) {
                    self.search.clear();
                    self.edit = Default::default();
                    self.searching = false;
                    self.scroll = 0;
                } else if self.back.is_some() {
                    self.go_back()
                } else if self.filter != Filter::All {
                    self.clear_filters()
                } else if self.pinned.is_some() {
                    return self.apply(Action::Live, 0., max_scroll);
                }
                return Effect::None;
            }
            (_, 13) if self.pop == Some(Pop::ConfirmDemo) => Action::Demo,
            (_, 13) if self.pop == Some(Pop::ConfirmLabels) => Action::Labels,
            _ if matches!(self.pop, Some(Pop::ConfirmDemo | Pop::ConfirmLabels)) => {
                return Effect::None;
            }
            (true, 0x4b | 0x46) => {
                self.pop = None;
                self.start_search(true);
                return Effect::None;
            }
            (true, 0x54) => Action::Popup(Pop::Theme),
            (true, 0x44) => Action::Demo,
            (true, 0x4c) => Action::Language,
            _ if self.pop.is_some() => return Effect::None,
            (true, 0x41) if self.searching => {
                self.start_search(true);
                return Effect::None;
            }
            (true, 0x56) if self.searching => return Effect::Paste,
            (true, 0x43) => {
                if self.searching {
                    if !self.edit.range().is_empty() {
                        return Effect::CopySearch;
                    }
                } else if let Some(crate::model::Selection::Pid(k)) = self.selected {
                    return self.apply(Action::CopyPid(k), 0., max_scroll);
                }
                return Effect::None;
            }
            (_, 0x26 | 0x28) => {
                self.move_row(if k == 0x26 { -1 } else { 1 });
                return Effect::None;
            }
            (_, 13) if self.searching => {
                self.locate_result();
                return Effect::None;
            }
            _ if self.searching => {
                // Backspace arrives through WM_CHAR, including key repeats.
                if k != 8 {
                    self.edit_key(k, shift);
                }
                return Effect::None;
            }
            (_, 13) => {
                if let Some(s) = self.selected {
                    self.show_details = true;
                    if self.rows().iter().any(|r| r.sel == s && r.branches) {
                        self.toggle(s);
                    }
                    self.reveal = true;
                }
                return Effect::None;
            }
            (false, 8) => Action::Back,
            (true, 0x50) => Action::TotalPeak,
            (false, 0x20) => Action::Live,
            (false, 0x50) => Action::Peak,
            (_, 0x25 | 0x27) => {
                self.shift(if k == 0x25 { -1 } else { 1 });
                return Effect::None;
            }
            (_, 0x24) => {
                self.pin_at(0.);
                return Effect::None;
            }
            (_, 0x23) => {
                self.back = None;
                self.pinned = None;
                self.limited = false;
                if self.page == Page::History {
                    self.page = Page::Processes
                }
                return Effect::None;
            }
            (_, 0x21) => Action::Scroll(-6),
            (_, 0x22) => Action::Scroll(6),
            (_, 0x70) => Action::Popup(Pop::Help),
            _ => return Effect::None,
        };
        self.apply(act, 0., max_scroll)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        demo::{Demo, PEAK},
        model::*,
        theme::*,
        view::Sort,
    };
    fn demo_view() -> View {
        View::new(Preferences::default(), load_themes(false), true)
    }
    #[test]
    fn inspecting_a_chart_keeps_the_snapshot_and_only_resets_conflicting_filters() {
        let mut v = demo_view();
        let pinned = v.pinned;
        v.search = "playwright".into();
        v.show_details = false;
        v.apply(Action::Inspect(Agent::Codex), 0., 0);
        assert!(v.show_details);
        assert_eq!(v.selected, Some(Selection::Group(Agent::Codex)));
        assert_eq!(v.search, "playwright");
        v.apply(Action::Inspect(Agent::Claude), 0., 0);
        assert!(v.search.is_empty());
        assert_eq!(v.selected, Some(Selection::Group(Agent::Claude)));
        assert_eq!(v.rows()[v.scroll].sel, v.selected.unwrap());
        assert_eq!(v.pinned, pinned);
        v.apply(Action::Page(Page::Diagnostics), 0., 0);
        let missing = AGENTS
            .into_iter()
            .find(|&a| !v.rows().iter().any(|r| r.agent == a))
            .unwrap();
        v.apply(Action::Inspect(missing), 0., 0);
        assert_eq!(v.page, Page::History);
        assert_eq!(v.filter, Filter::All);
        assert_eq!(v.pinned, pinned);
    }
    #[test]
    fn timeline_hover_is_read_only_and_clearable() {
        let mut v = demo_view();
        let old = (v.pinned, v.selected, v.page);
        v.peek = Some(0.37);
        let tick = v.at_ratio(v.peek.unwrap()).unwrap().tick;
        assert_ne!(tick, v.frame().unwrap().tick);
        assert_eq!((v.pinned, v.selected, v.page), old);
        v.apply(Action::Pin, 0.37, 0);
        assert_eq!(v.frame().unwrap().tick, tick);
        assert!(v.peek.is_none());
        v.peek = Some(0.8);
        v.key(0x27, false, 0);
        assert!(v.peek.is_none());
        assert_eq!(v.at_ratio(-1.).unwrap().tick, v.domain().0);
        assert_eq!(v.at_ratio(2.).unwrap().tick, v.domain().1);
        v.switch_source();
        assert!(v.at_ratio(0.5).is_none());
    }
    #[test]
    fn tree_guides_track_ancestors_through_nested_children() {
        let mut v = demo_view();
        v.toggle(Selection::Pid(Demo::play()));
        let rows = v.rows();
        let children = rows.iter().filter(|r| r.depth == 2).collect::<Vec<_>>();
        assert_eq!(children.len(), 8);
        assert_eq!(children[0].guides, 0b11);
        assert_eq!(children.last().unwrap().guides, 0b01);
        assert_eq!(rows.iter().rfind(|r| r.depth == 1).unwrap().guides, 0);
    }
    #[test]
    fn navigation_search_and_peak() {
        let mut v = demo_view();
        assert_eq!(v.rows()[1].sel, Selection::Pid(Demo::play()));
        v.key(0x27, false, 0);
        assert_eq!(v.frame().unwrap().tick, PEAK + 1000);
        v.key(0x50, false, 0);
        assert_eq!(v.frame().unwrap().tick, PEAK);
        v.key(0x4b, true, 5);
        for c in "PLAYWRIGHT".chars() {
            v.input(c)
        }
        assert_eq!(v.rows().len(), 2);
        assert_eq!(v.rows()[1].sel, Selection::Pid(Demo::play()));
        v.key(27, false, 0);
        v.apply(Action::Page(Page::Diagnostics), 0., 0);
        assert_eq!(v.rows().iter().filter(|r| r.depth > 0).count(), 2);
        v.apply(Action::Filter(Filter::All), 0., 0);
        assert_eq!(v.page, Page::History);
        v.apply(Action::Page(Page::Mcp), 0., 0);
        assert_eq!(v.rows().iter().filter(|r| r.depth > 0).count(), 4);
        v.apply(Action::Page(Page::Processes), 0., 0);
        assert!(v.pinned.is_none());
        assert_eq!(v.filter, Filter::All);
        v.apply(Action::Sort(Sort::Name), 0., 0);
        assert_eq!(v.rows()[0].sel, Selection::Group(Agent::Claude));
        v.scroll_by(55, 7);
        assert_eq!(v.scroll, 7);
        v.scroll_by(-50, 7);
        assert_eq!(v.scroll, 0);
    }
    #[test]
    fn switching_cannot_mix_sources_or_silently_erase_history() {
        let mut v = demo_view();
        assert_eq!(v.apply(Action::Demo, 0., 0), Effect::ToggleSource);
        assert!(v.demo.is_none());
        assert!(v.frame().is_none());
        for i in 0..4 {
            assert!(v.push(Frame::new(i * 1000, 0, vec![])));
        }
        v.apply(Action::Demo, 0., 0);
        assert!(v.demo.is_none());
        assert_eq!(v.pop, Some(Pop::ConfirmDemo));
        v.key(27, false, 0);
        assert_eq!(v.history.len(), 4);
        v.apply(Action::Labels, 0., 0);
        assert_eq!(v.pop, Some(Pop::ConfirmLabels));
        assert_eq!(v.key(13, false, 0), Effect::Restart);
        assert!(!v.prefs.labels);
        assert_eq!(v.history.len(), 0);
    }
    #[test]
    fn frozen_axis_stays_fixed_until_sample_expires() {
        let mut v = demo_view();
        let d = Demo::new();
        let old = v.domain();
        let next = v.history.latest_tick() + 1000;
        assert!(!v.push(d.frame(next)));
        assert_eq!(v.history.latest_tick(), next);
        assert_eq!(old, v.domain());
        v.pin_at(0.);
        let tick = v.frame().unwrap().tick;
        assert!(v.push(d.frame(tick + 3_601_000)));
        assert!(v.limited);
        assert_eq!(v.frame().unwrap().tick, v.history.get(0).tick);
        v.apply(Action::Live, 0., 0);
        assert!(!v.limited);
        assert!(v.pinned.is_none())
    }
}
