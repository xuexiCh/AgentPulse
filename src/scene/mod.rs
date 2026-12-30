mod charts;
mod icons;
mod interaction;
mod menus;
mod table;
use crate::{
    draw::{Align::*, Canvas, Point, Rect, pt, rect},
    model::*,
    theme::{Color, Theme},
    view::{Action, Edit, Filter, Jump, Notice, Page, Pop, Row, Sort, View},
};
pub use charts::TraceCache;
use std::collections::HashMap;

pub const BAR: f32 = 54.;
const PAD: f32 = 19.;
const GAP: f32 = 15.;
const R: f32 = 17.;

/// The title bar and navigation survive a present. Reuse them only when all
/// of their inputs match. A popup invalidates the underlying area on close.
#[derive(PartialEq)]
struct ShellKey {
    size: (f32, f32),
    theme: usize,
    zh: bool,
    compact: bool,
    demo: bool,
    page: Page,
    selected_range: u64,
    live: bool,
    maximized: bool,
    alerts: usize,
    hover: Option<Action>,
    query: String,
    searching: bool,
    edit: Edit,
    back: bool,
    has_samples: bool,
}
struct Shell {
    key: ShellKey,
    zones: Vec<(Rect, Action)>,
    clock: Rect,
    text_stops: Vec<(f32, usize)>,
}

#[derive(Default)]
pub struct Hits {
    zones: Vec<(Rect, Action)>,
    pub plot: Rect,
    pub table: Rect,
    pub max_scroll: usize,
    scroll: usize,
    text_stops: Vec<(f32, usize)>,
    pub popup: Option<Rect>,
    pub bar: f32,
    pub thumb: Rect,
    ring: Option<charts::Ring>,
}
impl Hits {
    pub fn menu_step(&self, current: Option<Action>, dir: i32) -> Option<Action> {
        let items: Vec<_> = self
            .zones
            .iter()
            .filter_map(|(_, a)| (*a != Action::ClosePopup).then_some(*a))
            .collect();
        if self.popup.is_none() || items.is_empty() {
            return None;
        }
        let index = items
            .iter()
            .position(|a| Some(*a) == current)
            .map_or(if dir < 0 { items.len() - 1 } else { 0 }, |i| {
                (i as i32 + dir).rem_euclid(items.len() as i32) as usize
            });
        Some(items[index])
    }
    pub fn text_index(&self, x: f32) -> Option<usize> {
        self.text_stops
            .iter()
            .min_by(|a, b| (x - a.0).abs().total_cmp(&(x - b.0).abs()))
            .map(|p| p.1)
    }
    #[cfg(feature = "capture")]
    pub fn center(&self, action: Action) -> Option<Point> {
        if self.popup.is_none()
            && let Action::Inspect(agent) = action
            && let Some(p) = self.ring.as_ref().and_then(|r| r.midpoint(agent))
        {
            return Some(p);
        }
        self.zones
            .iter()
            .rev()
            .find(|(_, a)| *a == action)
            .map(|(r, _)| pt(r.cx(), r.cy()))
    }
    pub fn at(&self, p: Point) -> Option<Action> {
        if self.popup.is_some_and(|r| !r.contains(p)) {
            return Some(Action::ClosePopup);
        }
        if self.popup.is_none()
            && let Some(agent) = self.ring.as_ref().and_then(|r| r.agent_at(p))
        {
            return Some(Action::Inspect(agent));
        }
        self.zones
            .iter()
            .rev()
            .find(|(r, _)| r.contains(p))
            .map(|(_, a)| *a)
    }
    pub fn scrub(&self, p: Point) -> f32 {
        ((p.x - self.plot.x) / self.plot.w.max(1.)).clamp(0., 1.)
    }
}

struct Scene<'c, 'a> {
    g: &'c mut Canvas<'a>,
    v: &'c View,
    t: &'c Theme,
    hits: Hits,
    hover: Option<Action>,
    clipped_name: Option<(Rect, &'c str)>,
    w: f32,
    h: f32,
    nav: f32,
    compact: bool,
    cache: &'c mut TraceCache,
}

pub fn draw(
    g: &mut Canvas<'_>,
    view: &mut View,
    size: (f32, f32),
    hover: Option<Action>,
    cache: &mut TraceCache,
) -> Hits {
    let (w, h) = size;
    let rows = view.rows();
    if !rows.iter().any(|r| Some(r.sel) == view.selected) {
        view.selected = rows
            .iter()
            .find(|r| view.search.is_empty() || matches!(r.sel, Selection::Pid(_)))
            .map(|r| r.sel)
    }
    let compact = view.compact_nav.unwrap_or(w < 1190.);
    let nav = if compact {
        66.
    } else {
        (w * 0.139).clamp(if view.zh() { 186. } else { 216. }, 232.)
    };
    let mut s = Scene {
        g,
        v: view,
        t: match (view.pop, hover) {
            (Some(Pop::Theme), Some(Action::Theme(i))) => {
                view.themes.get(i).unwrap_or_else(|| view.theme())
            }
            _ => view.theme(),
        },
        hits: Hits {
            bar: BAR,
            ..Hits::default()
        },
        hover,
        clipped_name: None,
        w,
        h,
        nav,
        compact,
        cache,
    };
    let x = nav + PAD;
    let y = BAR + 78.;
    let width = w - x - PAD;
    let key = ShellKey {
        size,
        theme: view.current,
        zh: view.zh(),
        compact,
        demo: view.demo.is_some(),
        page: view.page,
        selected_range: view.span,
        live: view.pinned.is_none(),
        maximized: view.maximized,
        alerts: view.frame().map_or(0, |f| f.alerts),
        hover,
        query: view.search.clone(),
        searching: view.searching,
        edit: view.edit,
        back: view.back.is_some(),
        has_samples: view.history.len() > 1,
    };
    let retain = view.pop.is_none() && view.motion.is_none() && view.pressed.is_none();
    if retain
        && let Some(shell) = &s.cache.shell
        && shell.key == key
    {
        s.hits.zones.clone_from(&shell.zones);
        s.hits.text_stops.clone_from(&shell.text_stops);
        let clock = shell.clock;
        // Clear into the margins so antialiased card edges cannot accumulate.
        s.g.fill(rect(x - 5., y - 5., width + 10., h - y + 5.), 0., s.t.bg);
        s.g.fill(clock.inset(-2.), 0., s.t.bg);
        s.clock(clock);
    } else {
        s.g.clear(s.t.bg);
        let clock = s.header();
        s.sidebar();
        s.cache.shell = retain.then(|| Shell {
            key,
            zones: s.hits.zones.clone(),
            clock,
            text_stops: s.hits.text_stops.clone(),
        });
    }
    let content = h - y - 82.;
    let upper = (content * 0.44).round().max(213.);
    let rhs = (w * 0.25).clamp(285., 445.);
    let lhs = width - rhs - GAP;
    let bottom = rect(x, y + upper + GAP, width, content - upper - GAP);
    s.cache.prepare(view);
    s.timeline(rect(x, y, lhs, upper));
    s.memory(rect(x + lhs + GAP, y, rhs, upper), &rows);
    let detail = view.show_details && view.selected.is_some();
    s.processes(
        Rect {
            w: if detail { lhs } else { width },
            ..bottom
        },
        &rows,
    );
    if detail {
        s.details(Rect {
            x: x + lhs + GAP,
            w: rhs,
            ..bottom
        })
    }
    s.footer(rect(x, h - 64., width, 46.), &rows);
    if let Some(pop) = view.pop {
        s.t = view.theme();
        s.popup(pop)
    } else if view.hint_ready && view.pressed.is_none() {
        s.hint(y)
    }
    if let Some(action) = view.pressed
        && Some(action) == hover
        && let Some((b, _)) = s.hits.zones.iter().find(|(_, a)| *a == action)
    {
        s.g.border_stroke(b.inset(1.), 7., s.t.accent.mix(s.t.text, 0.18), 1.45);
    }
    let hits = s.hits;
    view.scroll = hits.scroll;
    view.reveal = false;
    hits
}

impl Scene<'_, '_> {
    fn tr<'s>(&self, z: &'s str, e: &'s str) -> &'s str {
        self.v.tr(z, e)
    }
    fn panel(&self, r: Rect) {
        self.g.fill(r, R, self.t.surface);
        self.g.border(r, R, self.t.line)
    }
    fn zone(&mut self, r: Rect, a: Action) {
        self.hits.zones.push((r, a))
    }
    fn over(&self, r: Rect, a: Action) {
        if self.hover == Some(a) {
            self.g.fill(r, 8., self.t.surface.mix(self.t.text, 0.09))
        }
    }
    fn ic(&mut self, r: Rect, ch: char, a: Action) {
        self.zone(r, a);
        self.over(r, a);
        self.g.glyph(r, ch, 17., self.t.muted)
    }
    fn keycap(&mut self, r: Rect, key: &str) {
        let t = self.t;
        self.g.fill(r, 5., t.surface.mix(t.text, 0.055));
        self.g.border(r, 5., t.line.mix(t.text, 0.065));
        self.g.text(r, key, 12.5, true, t.muted, Center);
    }
    fn button(&mut self, r: Rect, label: &str, ico: char, a: Action, solid: bool) {
        let t = self.t;
        let on = self.hover == Some(a);
        self.zone(r, a);
        let c = if solid {
            t.on_accent
        } else if on {
            t.accent
        } else {
            t.text
        };
        if solid {
            self.g.fill(
                r,
                10.,
                if on {
                    t.accent.mix(t.text, 0.13)
                } else {
                    t.accent
                },
            )
        } else {
            self.over(r, a);
            self.g.border(
                r,
                9.,
                if on {
                    t.accent
                } else {
                    t.line.mix(t.text, 0.22)
                },
            )
        }
        let size = if r.h < 34. { 14.5 } else { 15.5 };
        let label_w = self.g.width(label, size, true);
        let left = (r.cx() - (label_w + 25.) * 0.5).max(r.x + 5.);
        let cx = left + 8.;
        let cy = r.cy();
        match a {
            Action::Live if self.v.pinned.is_some() => self.g.polygon(
                &[pt(cx - 4., cy - 7.), pt(cx + 7., cy), pt(cx - 4., cy + 7.)],
                c,
            ),
            Action::Live => {
                for dx in [-4.5, 1.5] {
                    self.g.fill(rect(cx + dx, cy - 6., 3., 12.), 0.8, c)
                }
            }
            Action::Peak => {
                self.g.arc(pt(cx, cy), 6., 0., 1., c, 1.45);
                self.g.circle(cx, cy, 2.5, c);
                for d in [-1., 1.] {
                    self.g.line(cx + d * 5.6, cy, cx + d * 9., cy, c, 1.35);
                    self.g.line(cx, cy + d * 5.6, cx, cy + d * 9., c, 1.35)
                }
            }
            _ => self.g.glyph(rect(left, r.y, 18., r.h), ico, 14., c),
        }
        self.g.text(
            rect(left + 24., r.y - 0.5, r.r() - left - 27., r.h),
            label,
            size,
            true,
            c,
            Left,
        );
        if a == Action::Peak && r.w > label_w + 124. {
            self.keycap(rect(r.r() - 33., r.cy() - 10., 22., 20.), "P");
        }
    }
    fn header(&mut self) -> Rect {
        let t = self.t;
        let w = self.w;
        self.g.fade(
            rect(0., 0., w * 0.48, BAR),
            t.sidebar,
            t.sidebar.mix(t.accent, 0.078),
        );
        self.g.fade(
            rect(w * 0.48, 0., w * 0.52, BAR),
            t.sidebar.mix(t.accent, 0.078),
            t.sidebar,
        );
        self.g.line(0., BAR - 0.5, w, BAR - 0.5, t.line, 1.);
        let pts = [
            (0., 3.),
            (6., 3.),
            (11.5, -9.),
            (20., 9.),
            (25.5, -3.),
            (31., -3.),
        ]
        .map(|(x, y)| pt(21. + x, 27. + y));
        for pair in pts.windows(2) {
            self.g
                .line(pair[0].x, pair[0].y, pair[1].x, pair[1].y, t.accent, 4.25);
        }
        for p in pts {
            self.g.circle(p.x, p.y, 2.125, t.accent)
        }
        self.g.text(
            rect(62., -1., 149., BAR),
            "AgentPulse",
            23.,
            true,
            t.text,
            Left,
        );
        let sw = (w * 0.35).min(612.);
        let search = rect(((w - sw) * 0.5).min(w - sw - 365.), 9., sw, BAR - 18.);
        if self.v.searching {
            self.g
                .fill(search.inset(-2.), 12., t.sidebar.mix(t.accent, 0.16));
        }
        self.g.fill(search, 10., t.surface);
        self.g.border(
            search,
            10.,
            if self.v.searching {
                t.accent
            } else {
                t.line.mix(
                    t.text,
                    if self.hover == Some(Action::Search) {
                        0.32
                    } else {
                        0.075
                    },
                )
            },
        );
        self.zone(search, Action::Search);
        self.g.glyph(
            rect(search.x + 8., search.y, 28., search.h),
            '\u{e721}',
            15.,
            t.muted,
        );
        let empty = self.v.search.is_empty();
        let search_label = rect(
            search.x + 39.,
            search.y,
            search.w - if empty { 113. } else { 82. },
            search.h,
        );
        if empty {
            self.g.label(
                search_label,
                self.tr("搜索进程、PID 或项目", "Search processes, PID or project"),
                14.5,
                if self.v.searching { t.dim } else { t.muted },
            );
            let key = rect(search.r() - 61., search.y + 7., 51., search.h - 14.);
            self.keycap(key, "Ctrl K");
        } else {
            self.search_text(search_label);
            self.ic(
                rect(search.r() - 35., search.y + 2., 32., 32.),
                '\u{e711}',
                Action::Clear,
            );
        }
        if empty && self.v.searching {
            self.g.line(
                search_label.x - 2.,
                search.cy() - 8.,
                search_label.x - 2.,
                search.cy() + 8.,
                t.accent,
                1.25,
            )
        }
        let demo = self.v.demo.is_some();
        let c = if demo { t.warning } else { t.success };
        let label = if demo {
            self.tr("演示模式", "Demo mode")
        } else {
            self.tr("本机监控", "Local mode")
        };
        let mw = self.g.width(label, 13.5, true) + 36.;
        let mode = rect(w - 232. - mw, 13., mw, 28.);
        self.zone(mode, Action::Demo);
        self.g.fill(
            mode,
            14.,
            t.sidebar.mix(
                c,
                if self.hover == Some(Action::Demo) {
                    0.18
                } else {
                    0.082
                },
            ),
        );
        self.g.circle(mode.x + 15., mode.cy(), 3.4, c);
        self.g.text(
            rect(mode.x + 24., mode.y - 0.5, mode.w - 28., mode.h),
            label,
            13.5,
            true,
            c,
            Left,
        );
        self.g
            .line(w - 142.5, 17., w - 142.5, BAR - 17., t.line, 1.);
        self.ic(
            rect(w - 220., 8., 36., 38.),
            '\u{e897}',
            Action::Popup(Pop::Help),
        );
        self.ic(rect(w - 180., 8., 36., 38.), '\u{e896}', Action::Tray);
        for (i, (a, ic)) in [
            (Action::Minimize, '\u{e921}'),
            (
                Action::Maximize,
                if self.v.maximized {
                    '\u{e923}'
                } else {
                    '\u{e922}'
                },
            ),
            (Action::Close, '\u{e8bb}'),
        ]
        .into_iter()
        .enumerate()
        {
            let r = rect(w - 138. + 46. * i as f32, 0., 46., BAR - 1.);
            self.zone(r, a);
            let hot = self.hover == Some(a);
            if hot {
                self.g
                    .fill(r, 0., if i == 2 { Color(0xc42b1c) } else { t.line })
            }
            self.g.glyph(
                r,
                ic,
                12.,
                if hot && i == 2 {
                    Color(0xffffff)
                } else {
                    t.text
                },
            )
        }
        let x = self.nav + PAD;
        let zh = self.v.zh();
        let title = self.v.page.label(zh);
        let tw = self.g.width(title, 29., true) + 3.;
        self.g.text(
            rect(x + 1., BAR - 1., tw, 78.),
            title,
            29.,
            true,
            t.text,
            Left,
        );
        let clock = rect(x + tw + 14., BAR + 24., 110., 30.);
        self.clock(clock);
        let live = self.v.pinned.is_none();
        let b = rect(w - PAD - 143., BAR + 19., 143., 40.);
        self.button(
            b,
            if live {
                self.tr("暂停查看", "Pause")
            } else {
                self.tr("返回实时", "Go live")
            },
            if live { '\u{e769}' } else { '\u{e768}' },
            Action::Live,
            true,
        );
        let range = rect(b.x - 277., b.y, 262., b.h);
        self.time_controls(clock, range.x - 8.);
        self.g.fill(range, 21., t.surface);
        self.g.border(range, 21., t.line);
        let (_, range_position) = self.v.slider_positions();
        let thumb = rect(
            range.x + 4. + 85. * range_position,
            range.y + 4.,
            84.,
            range.h - 8.,
        );
        self.g.fill(
            thumb,
            17.,
            t.selected(t.surface)
                .mix(t.accent, if t.light { 0.04 } else { 0.045 }),
        );
        for (i, (s, cn, en)) in [
            (60_000, "1 分钟", "1 min"),
            (900_000, "15 分钟", "15 min"),
            (3_600_000, "1 小时", "1 hour"),
        ]
        .iter()
        .enumerate()
        {
            let rr = rect(
                range.x + 4. + i as f32 * 85.,
                range.y + 4.,
                84.,
                range.h - 8.,
            );
            let active = self.v.span == *s;
            self.zone(rr, Action::Range(*s));
            if !active && self.hover == Some(Action::Range(*s)) && self.v.motion.is_none() {
                self.g.fill(rr, 18., t.raised)
            }
            self.g.text(
                rr,
                self.tr(cn, en),
                15.,
                active,
                if active { t.accent } else { t.muted },
                Center,
            )
        }
        clock
    }
    fn clock(&mut self, clock: Rect) {
        let t = self.t;
        let at = self
            .v
            .frame()
            .map(|f| clock_string(f.clock, true))
            .unwrap_or_else(|| "—".into());
        self.g.fill(clock, 15., t.surface);
        self.g.border(clock, 15., t.line);
        self.g
            .arc(pt(clock.x + 22., clock.cy()), 7.6, 0., 1., t.muted, 1.4);
        self.g.path(
            &[
                pt(clock.x + 22., clock.cy() - 4.),
                pt(clock.x + 22., clock.cy()),
                pt(clock.x + 25.5, clock.cy() + 2.),
            ],
            t.muted,
            1.4,
        );
        self.g.text(
            rect(clock.x + 37., clock.y - 0.5, 70., clock.h),
            &at,
            14.5,
            true,
            t.text,
            Left,
        );
    }
    fn sidebar(&mut self) {
        let t = self.t;
        self.g
            .fill(rect(0., BAR, self.nav, self.h - BAR), 0., t.sidebar);
        self.g
            .line(self.nav - 0.5, BAR, self.nav - 0.5, self.h, t.line, 1.);
        self.ic(
            rect(14., BAR + 12., 38., 35.),
            '\u{e700}',
            Action::CollapseNav(!self.compact),
        );
        let bh = (self.h * 0.051).clamp(41., 54.);
        let (nav_position, _) = self.v.slider_positions();
        let highlight = rect(9., BAR + 64. + (bh + 8.) * nav_position, self.nav - 18., bh);
        self.g.fill(highlight, 10., t.selected(t.sidebar));
        self.g.fill(
            rect(highlight.x, highlight.y + 7., 4., bh - 14.),
            2.,
            t.accent,
        );
        for (i, page) in [
            Page::Overview,
            Page::Processes,
            Page::Mcp,
            Page::History,
            Page::Diagnostics,
        ]
        .into_iter()
        .enumerate()
        {
            let a = Action::Page(page);
            let active = self.v.page == page;
            let r = rect(9., BAR + 64. + (bh + 8.) * i as f32, self.nav - 18., bh);
            self.zone(r, a);
            if !active && self.v.motion.is_none() {
                self.over(r, a)
            }
            let c = if active { t.accent } else { t.muted };
            self.nav_icon(rect(13., r.y, 40., r.h), page, c);
            if !self.compact {
                self.g.text(
                    rect(57., r.y, self.nav - 84., r.h),
                    page.label(self.v.zh()),
                    16.,
                    active,
                    c,
                    Left,
                )
            }
            if page == Page::Diagnostics {
                let n = self.v.frame().map_or(0, |f| f.alerts);
                if n > 0 {
                    let x = if self.compact {
                        self.nav - 13.
                    } else {
                        self.nav - 34.
                    };
                    let y = if self.compact { r.y + 9. } else { r.cy() };
                    self.g
                        .circle(x, y, if self.compact { 8.5 } else { 10. }, t.warning);
                    self.g.text(
                        rect(x - 11., y - 10., 22., 20.),
                        &(n.min(99)).to_string(),
                        if self.compact { 10.5 } else { 12. },
                        true,
                        t.bg,
                        Center,
                    )
                }
            }
        }
        self.g.line(
            13.,
            self.h - 128.,
            self.nav - 13.,
            self.h - 128.,
            t.line,
            1.,
        );
        for (i, (p, ic, label)) in [
            (Pop::Theme, '\u{e790}', t.name(self.v.zh())),
            (Pop::Settings, '\u{e713}', self.tr("设置", "Settings")),
        ]
        .into_iter()
        .enumerate()
        {
            let r = rect(8., self.h - 116. + i as f32 * 55., self.nav - 16., 49.);
            let a = Action::Popup(p);
            self.zone(r, a);
            self.over(r, a);
            self.g.glyph(
                rect(13., r.y, 40., r.h),
                ic,
                20.,
                if self.compact && i == 0 {
                    t.accent
                } else {
                    t.muted
                },
            );
            if !self.compact {
                self.g
                    .label(rect(57., r.y, self.nav - 116., r.h), label, 16., t.text);
                if i == 0 {
                    self.g
                        .fill(rect(r.r() - 46., r.cy() - 7., 14., 14.), 4., t.accent);
                    self.g
                        .glyph(rect(r.r() - 31., r.y, 28., r.h), '\u{e70d}', 12., t.text)
                }
            }
        }
    }
    fn footer(&mut self, r: Rect, rows: &[Row]) {
        let t = self.t;
        let f = self.v.frame();
        self.g.fill(r, 12., t.surface);
        self.g.border(r, 12., t.line);
        let n = f.map_or(0, |f| f.alerts);
        let mut c = t.warning;
        let mut show_alerts = false;
        let txt = if self.v.save_error {
            self.tr("设置未能保存", "Could not save preferences")
                .to_owned()
        } else if f.is_none() {
            c = t.accent;
            self.tr("等待首次采样", "Waiting for the first sample")
                .to_owned()
        } else if f.is_some_and(|f| f.error) {
            self.tr("暂时无法读取进程列表", "Could not read process list")
                .to_owned()
        } else if self.v.limited {
            self.tr(
                "所选历史已过期，显示最早可用快照",
                "Showing earliest available sample",
            )
            .to_owned()
        } else if f.is_some_and(|f| f.total.count > 0 && f.rows.is_empty()) {
            self.tr(
                "为限制内存，当前快照仅保留 Agent 汇总",
                "Only per-agent totals retained at this time",
            )
            .to_owned()
        } else if let Some((message, color)) = self.context_message(rows) {
            c = color;
            message
        } else if n > 0 {
            show_alerts = self.v.page != Page::Diagnostics;
            if self.v.zh() {
                format!("{n} 个疑似残留进程")
            } else {
                format!("{n} possibly detached")
            }
        } else if let Some(f) = f
            && f.incomplete > 0
        {
            if self.v.zh() {
                format!("{} 个进程暂不可读", f.incomplete)
            } else {
                format!("{} processes inaccessible", f.incomplete)
            }
        } else if self.v.demo.is_none() && !self.v.prefs.labels {
            c = t.accent;
            self.tr("仅按进程名识别", "Executable names only")
                .to_owned()
        } else if f.is_some_and(|f| !f.command_labels) {
            self.tr("部分进程标签不可用", "Limited process labels")
                .to_owned()
        } else {
            c = t.success;
            self.tr("未发现疑似残留进程", "No detached processes detected")
                .to_owned()
        };
        let icon = rect(r.x + 14., r.cy() - 12., 24., 24.);
        self.g.fill(icon, 12., t.surface.mix(c, 0.1));
        self.g.glyph(
            icon,
            if c == t.success {
                '\u{e73e}'
            } else if c == t.warning {
                '\u{e7ba}'
            } else {
                '\u{e946}'
            },
            14.,
            c,
        );
        let status = rect(r.x + 48., r.y, r.w - 340., r.h);
        self.g.label(status, &txt, 15., t.text);
        if show_alerts {
            let action = Action::Page(Page::Diagnostics);
            let label = self.tr("查看详情", "Details");
            let left = status.x + self.g.width(&txt, 15., false) + 9.;
            let b = rect(
                left,
                r.cy() - 15.,
                self.g.width(label, 14.5, true) + 38.,
                30.,
            );
            self.zone(b, action);
            self.over(b, action);
            self.g.text(
                rect(b.x + 10., b.y, b.w - 22., b.h),
                label,
                14.5,
                true,
                t.accent,
                Left,
            );
            let x = b.r() - 13.;
            let y = b.cy();
            self.g.path(
                &[pt(x - 2., y - 4.), pt(x + 2., y), pt(x - 2., y + 4.)],
                t.accent,
                1.5,
            );
        }
        let count = f.map_or(0, |f| f.mcp_count);
        let suffix = if self.v.demo.is_some() {
            self.tr("模拟数据", "Simulated")
        } else {
            self.tr("仅本机", "Local only")
        };
        let label = if self.v.zh() {
            format!("{count} 个 MCP   ·   {suffix}   ·   采样间隔 1 s")
        } else {
            format!("{count} MCP   ·   {suffix}   ·   1 s samples")
        };
        self.g.text(
            rect(r.r() - 350., r.y, 330., r.h),
            &label,
            14.,
            false,
            t.muted,
            Right,
        )
    }
}
