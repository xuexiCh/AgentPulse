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
}

impl View {
    pub fn scroll_by(&mut self, delta: i32, max: usize) {
        self.scroll = self.scroll.saturating_add_signed(delta as isize).min(max);
    }
    pub fn apply(&mut self, a: Action, ratio: f32, max_scroll: usize) -> Effect {
        let prev = self.pop.take();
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
            Action::CollapseNav => self.compact_nav = !self.compact_nav,
            Action::Search => self.searching = true,
            Action::Clear => {
                self.search.clear();
                self.scroll = 0;
            }
            Action::ResetFilters => {
                self.search.clear();
                self.scroll = 0;
                self.filter = Filter::All;
                if matches!(self.page, Page::Mcp | Page::Diagnostics) {
                    self.page = if self.pinned.is_some() {
                        Page::History
                    } else {
                        Page::Processes
                    };
                }
            }
            Action::Thumb => return Effect::Scrub,
            Action::Sort(s) => self.sort_by(s),
            Action::Filter(f) => {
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
            Action::Peak => self.select_peak(),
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
            self.search.pop();
        } else if !c.is_control() && self.search.chars().count() < 80 {
            self.search.push(c)
        }
        self.scroll = 0;
    }
    pub fn key(&mut self, k: u16, ctrl: bool, max_scroll: usize) -> Effect {
        let act = match (ctrl, k) {
            (_, 27) => {
                if self.pop.take().is_none() {
                    self.search.clear();
                    self.searching = false;
                    self.scroll = 0;
                }
                return Effect::None;
            }
            (_, 13) if self.pop == Some(Pop::ConfirmDemo) => Action::Demo,
            (_, 13) if self.pop == Some(Pop::ConfirmLabels) => Action::Labels,
            (_, 13) => {
                self.searching = false;
                return Effect::None;
            }
            (true, 0x4b) => Action::Search,
            (true, 0x54) => Action::Popup(Pop::Theme),
            (true, 0x44) => Action::Demo,
            (true, 0x4c) => Action::Language,
            (true, 0x41) if self.searching => {
                self.search.clear();
                self.scroll = 0;
                return Effect::None;
            }
            _ if self.pop.is_some() || self.searching => return Effect::None,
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
