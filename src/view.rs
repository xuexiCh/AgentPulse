//! Window-independent navigation and process tree. Selections are stable IDs,
//! never row indices, and the history cursor is a capture time, not a pixel.
mod interaction;
use crate::{
    demo::{Demo, PEAK},
    history::History,
    model::*,
    theme::{Preferences, Theme},
};
pub use interaction::{Edit, Jump, Motion, Notice, Position};
use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Overview,
    Processes,
    Mcp,
    History,
    Diagnostics,
}
impl Page {
    pub fn label(self, zh: bool) -> &'static str {
        let a = match self {
            Self::Overview => ("概览", "Overview"),
            Self::Processes => ("进程", "Processes"),
            Self::Mcp => ("MCP 服务", "MCP servers"),
            Self::History => ("性能回溯", "Timeline"),
            Self::Diagnostics => ("诊断", "Diagnostics"),
        };
        if zh { a.0 } else { a.1 }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pop {
    Theme,
    Filter,
    Settings,
    Help,
    ConfirmLabels,
    ConfirmDemo,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sort {
    Name,
    Cpu,
    Memory,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    All,
    Mcp,
    Heavy,
    Lost,
}
impl Filter {
    pub fn label(self, zh: bool) -> &'static str {
        let a = match self {
            Self::All => ("全部进程", "All processes"),
            Self::Mcp => ("MCP 服务", "MCP servers"),
            Self::Heavy => ("CPU ≥ 5%", "CPU ≥ 5%"),
            Self::Lost => ("疑似残留", "Detached"),
        };
        if zh { a.0 } else { a.1 }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Page(Page),
    Popup(Pop),
    ClosePopup,
    Range(u64),
    Live,
    Pin,
    Tray,
    Minimize,
    Maximize,
    Close,
    Theme(usize),
    Language,
    Labels,
    MinTray,
    Compact,
    CollapseNav(bool),
    Inspect(Agent),
    Search,
    Clear,
    Sort(Sort),
    Filter(Filter),
    Toggle(Selection),
    AllBranches,
    Select(Selection),
    ClosePanel,
    Peak,
    RowPeak(Selection),
    TotalPeak,
    Back,
    Step(i32),
    CopyPid(Key),
    Demo,
    Scroll(i32),
    Thumb,
    ResetFilters,
    Quit,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub sel: Selection,
    pub agent: Agent,
    pub depth: u8,
    pub branches: bool,
    pub expanded: bool,
    /// Bit i records a continuing sibling at depth i+1. Carry it with each
    /// row so tree lines stay connected when ancestors scroll out of view.
    pub guides: u8,
    pub usage: Usage,
}

pub struct View {
    pub prefs: Preferences,
    pub themes: Vec<Theme>,
    pub current: usize,
    pub page: Page,
    pub pop: Option<Pop>,
    pub compact_nav: Option<bool>,
    pub maximized: bool,
    /// Hovering the chart previews a value without altering the selected frame.
    pub peek: Option<f32>,
    pub show_details: bool,
    pub search: String,
    pub searching: bool,
    pub edit: Edit,
    pub pressed: Option<Action>,
    pub hint_ready: bool,
    pub notice: Option<Notice>,
    pub motion: Option<Motion>,
    pub back: Option<Box<Position>>,
    pub reveal: bool,
    pub expanded: HashSet<Selection>,
    pub sort: Sort,
    pub desc: bool,
    pub filter: Filter,
    pub selected: Option<Selection>,
    pub scroll: usize,
    pub history: History,
    pub demo: Option<Demo>,
    pub span: u64,
    pub pinned: Option<(u64, u64)>,
    pub limited: bool,
    pub save_error: bool,
    pub labels_locked: bool,
}

impl View {
    pub fn new(mut prefs: Preferences, themes: Vec<Theme>, simulated: bool) -> Self {
        let current = themes.iter().position(|t| t.id == prefs.theme).unwrap_or(0);
        prefs.theme = themes[current].id.clone();
        let mut s = Self {
            prefs,
            themes,
            current,
            page: Page::Processes,
            pop: None,
            compact_nav: None,
            maximized: false,
            peek: None,
            show_details: true,
            search: String::new(),
            searching: false,
            edit: Edit::default(),
            pressed: None,
            hint_ready: false,
            notice: None,
            motion: None,
            back: None,
            reveal: false,
            expanded: HashSet::from([Selection::Group(Agent::Codex)]),
            sort: Sort::Cpu,
            desc: true,
            filter: Filter::All,
            selected: None,
            scroll: 0,
            history: History::default(),
            demo: None,
            span: 900_000,
            pinned: None,
            limited: false,
            save_error: false,
            labels_locked: false,
        };
        if simulated {
            s.switch_source()
        }
        s
    }
    pub fn theme(&self) -> &Theme {
        &self.themes[self.current]
    }
    pub fn zh(&self) -> bool {
        self.prefs.chinese
    }
    pub fn tr<'a>(&self, zh: &'a str, en: &'a str) -> &'a str {
        if self.zh() { zh } else { en }
    }
    pub fn switch_source(&mut self) {
        self.notice = None;
        self.pressed = None;
        self.motion = None;
        self.reveal = false;
        self.peek = None;
        self.history = History::default();
        self.pinned = None;
        self.selected = None;
        self.filtered_reset();
        self.span = 900_000;
        self.expanded = HashSet::from([Selection::Group(Agent::Codex)]);
        self.sort = Sort::Cpu;
        self.desc = true;
        self.show_details = true;
        if self.demo.take().is_some() {
            self.page = Page::Processes;
        } else {
            let d = Demo::new();
            self.history = d.history();
            self.demo = Some(d);
            self.page = Page::History;
            self.pinned = Some((PEAK, self.history.latest_tick()));
            self.selected = Some(Selection::Pid(Demo::play()));
        }
    }
    /// The visible interval can change even when the cursor is pinned, e.g.
    /// after an old sample is evicted or detailed readings are compacted.
    pub fn trace_key(&self) -> (u64, u64, u64, bool) {
        let (a, b) = self.domain();
        (
            a,
            b,
            self.history.detail_floor().clamp(a, b.saturating_add(1)),
            self.demo.is_some(),
        )
    }
    /// Keep collecting in the background. Return whether new data affects
    /// the displayed frame or an on-screen chart.
    pub fn push(&mut self, frame: Frame) -> bool {
        let before = self.pinned.map(|_| self.trace_key());
        if self.page == Page::Processes
            && self.pinned.is_none()
            && self
                .history
                .last()
                .is_none_or(|previous| previous.total.count == 0)
            && let Some(a) = AGENTS
                .into_iter()
                .find(|a| frame.groups[*a as usize].count > 0)
        {
            self.expanded = HashSet::from([Selection::Group(a)]);
        }
        self.history.push(frame);
        if let Some((t, _)) = self.pinned
            && t < self.history.get(0).tick
        {
            let first = self.history.get(0).tick;
            self.pinned = Some((first, (first + self.span).min(self.history.latest_tick())));
            self.limited = true;
        }
        if self.pinned.is_none()
            && let Some(f) = self.history.last()
        {
            self.expanded
                .retain(|s| matches!(s, Selection::Group(_)) || f.usage(*s).is_some());
        }
        before.is_none_or(|key| key != self.trace_key())
    }
    pub fn frame(&self) -> Option<&Frame> {
        if self.history.len() == 0 {
            return None;
        }
        if let Some((t, _)) = self.pinned {
            Some(self.history.get(self.history.nearest(t)))
        } else {
            self.history.last()
        }
    }
    pub fn domain(&self) -> (u64, u64) {
        let last = self.history.latest_tick();
        let end = self.pinned.map_or(last, |(_, t)| t.min(last));
        let first = if self.history.len() > 0 {
            self.history.get(0).tick
        } else {
            0
        };
        // Grow the live axis until the requested span is available.
        (end.saturating_sub(self.span).max(first).min(end), end)
    }
    pub fn at_ratio(&self, ratio: f32) -> Option<&Frame> {
        if self.history.len() == 0 {
            return None;
        }
        let (a, b) = self.domain();
        let t = a + ((b - a) as f64 * ratio.clamp(0., 1.) as f64).round() as u64;
        Some(self.history.get(self.history.nearest(t)))
    }
    pub fn pin_at(&mut self, ratio: f32) {
        self.peek = None;
        let Some(tick) = self.at_ratio(ratio).map(|f| f.tick) else {
            return;
        };
        let (_, b) = self.domain();
        self.pinned = Some((tick, b));
        self.limited = false;
        if matches!(self.page, Page::Overview | Page::Processes) {
            self.page = Page::History
        }
    }
    pub fn shift(&mut self, delta: i32) {
        if self.history.len() == 0 {
            return;
        }
        let i = self.history.nearest(self.frame().unwrap().tick);
        let n = (i as i64 + delta as i64).clamp(0, self.history.len() as i64 - 1) as usize;
        let t = self.history.get(n).tick;
        let (a, b) = self.domain();
        let end = if t < a || t > b {
            (t + self.span / 4).min(self.history.latest_tick())
        } else {
            b
        };
        self.pinned = Some((t, end));
        self.limited = false;
        if matches!(self.page, Page::Overview | Page::Processes) {
            self.page = Page::History
        }
    }
    pub fn range(&mut self, span: u64) {
        self.span = span;
        if let Some((t, _)) = self.pinned {
            self.pinned = Some((t, (t + span * 3 / 10).min(self.history.latest_tick())))
        }
    }
    fn filtered_reset(&mut self) {
        self.back = None;
        self.edit = Edit::default();
        self.search.clear();
        self.searching = false;
        self.scroll = 0;
        self.filter = Filter::All;
        self.limited = false;
    }
    pub fn navigate(&mut self, page: Page) {
        self.page = page;
        self.filtered_reset();
        match page {
            Page::History => {
                if self.pinned.is_none() {
                    self.pin_at(1.)
                }
            }
            Page::Mcp => self.filter = Filter::Mcp,
            Page::Diagnostics => self.filter = Filter::Lost,
            Page::Overview | Page::Processes => {
                self.pinned = None;
                self.expanded.clear();
                if page == Page::Processes {
                    let a = self
                        .frame()
                        .and_then(|f| AGENTS.iter().find(|a| f.groups[**a as usize].count > 0))
                        .copied()
                        .unwrap_or(Agent::Codex);
                    self.expanded.insert(Selection::Group(a));
                }
            }
        }
        self.selected = None;
    }
    pub fn toggle(&mut self, s: Selection) {
        if self.search.is_empty() && self.filter == Filter::All && !self.expanded.remove(&s) {
            self.expanded.insert(s);
        }
    }
    pub fn toggle_all(&mut self) {
        if AGENTS
            .iter()
            .all(|a| self.expanded.contains(&Selection::Group(*a)))
        {
            self.expanded.clear();
        } else {
            let mut open: HashSet<_> = AGENTS.into_iter().map(Selection::Group).collect();
            if let Some(f) = self.frame() {
                open.extend(
                    f.rows
                        .iter()
                        .filter_map(|p| p.meta.parent.map(Selection::Pid)),
                );
            }
            self.expanded = open;
        }
        self.scroll = 0;
    }
    pub fn sort_by(&mut self, s: Sort) {
        if self.sort == s {
            self.desc = !self.desc
        } else {
            self.sort = s;
            self.desc = s != Sort::Name
        }
        self.scroll = 0;
    }
    fn compare(&self, x: Usage, y: Usage, xname: &str, yname: &str) -> Ordering {
        let ord = match self.sort {
            Sort::Cpu => x.cpu.cmp(&y.cpu),
            Sort::Memory => x.mem.cmp(&y.mem),
            Sort::Name => xname.cmp(yname),
        };
        if self.desc { ord.reverse() } else { ord }
    }
    pub fn rows<'x>(&'x self) -> Vec<Row> {
        let Some(f) = self.frame() else { return vec![] };
        let query = self.search.trim().to_lowercase();
        let filtered = !query.is_empty() || self.filter != Filter::All;
        let mut agents = AGENTS;
        agents.sort_by(|a, b| {
            self.compare(
                f.groups[*a as usize],
                f.groups[*b as usize],
                a.name(),
                b.name(),
            )
        });
        let mut rows = Vec::new();
        for a in agents {
            let u = f.groups[a as usize];
            if u.count == 0 {
                continue;
            }
            let sel = Selection::Group(a);
            let matches = |p: &&Reading| {
                let m = &p.meta;
                if a != m.agent {
                    return false;
                }
                if !query.is_empty()
                    && !a.name().to_lowercase().contains(&query)
                    && !m.name.to_lowercase().contains(&query)
                    && !m.key.pid.to_string().contains(&query)
                    && !m
                        .project
                        .as_ref()
                        .is_some_and(|s| s.to_lowercase().contains(&query))
                {
                    return false;
                }
                match self.filter {
                    Filter::All => true,
                    Filter::Heavy => p.cpu.is_some_and(|c| c >= 500),
                    Filter::Lost => p.suspect(f.tick),
                    Filter::Mcp => m.mcp,
                }
            };
            let group_rows: Vec<_> = f.rows.iter().filter(matches).collect();
            if filtered && group_rows.is_empty() {
                continue;
            }
            let open = filtered || self.expanded.contains(&sel);
            rows.push(Row {
                sel,
                agent: a,
                usage: u,
                depth: 0,
                branches: !filtered && !group_rows.is_empty(),
                expanded: open,
                guides: 0,
            });
            if !open {
                continue;
            }
            let mut children: HashMap<Option<Key>, Vec<&Reading>> = HashMap::new();
            for &p in &group_rows {
                let parent = if filtered || p.meta.root || p.link == Link::Detached {
                    None
                } else {
                    p.meta.parent.filter(|k| {
                        f.find(*k)
                            .is_some_and(|pr| pr.meta.agent == a && !pr.meta.root)
                    })
                };
                children.entry(parent).or_default().push(p);
            }
            let mut stack = vec![];
            let push =
                |list: &mut Vec<&'x Reading>, stack: &mut Vec<(&'x Reading, u8)>, depth: u8| {
                    list.sort_by(|x, y| {
                        self.compare(Usage::of(x), Usage::of(y), &x.meta.name, &y.meta.name)
                            .then_with(|| x.meta.key.cmp(&y.meta.key))
                    });
                    stack.extend(list.iter().rev().map(|r| (*r, depth)));
                };
            if let Some(kids) = children.get_mut(&None) {
                push(kids, &mut stack, 1)
            }
            let mut guides = 0u8;
            while let Some((p, depth)) = stack.pop() {
                if depth <= 8 {
                    let bit = 1u8 << (depth - 1);
                    guides &= bit - 1;
                    if stack.last().is_some_and(|(_, next)| *next == depth) {
                        guides |= bit
                    }
                }
                let sel = Selection::Pid(p.meta.key);
                let expanded = self.expanded.contains(&sel);
                let sub = children.remove(&Some(p.meta.key));
                rows.push(Row {
                    sel,
                    agent: a,
                    depth,
                    usage: Usage::of(p),
                    branches: sub.is_some(),
                    expanded,
                    guides,
                });
                if expanded && let Some(mut sub) = sub {
                    push(&mut sub, &mut stack, depth.saturating_add(1))
                }
            }
        }
        rows
    }
}
