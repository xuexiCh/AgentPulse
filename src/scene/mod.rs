mod charts;
mod menus;
mod table;
use crate::{
    draw::{Align::*, Canvas, Point, Rect, pt, rect},
    model::*,
    theme::{Color, Theme},
    view::{Action, Filter, Page, Pop, Row, Sort, View},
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
    alerts: usize,
    hover: Option<Action>,
    query: String,
    searching: bool,
}
struct Shell {
    key: ShellKey,
    zones: Vec<(Rect, Action)>,
    clock: Rect,
}

#[derive(Default)]
pub struct Hits {
    zones: Vec<(Rect, Action)>,
    pub plot: Rect,
    pub table: Rect,
    pub max_scroll: usize,
    pub popup: Option<Rect>,
    pub bar: f32,
    pub thumb: Rect,
}
impl Hits {
    #[cfg(feature = "capture")]
    pub fn center(&self, action: Action) -> Option<Point> {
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
        view.selected = rows.first().map(|r| r.sel)
    }
    let compact = view.compact_nav || w < 1190.;
    let nav = if compact {
        66.
    } else {
        (w * 0.139).clamp(if view.zh() { 186. } else { 216. }, 232.)
    };
    let mut s = Scene {
        g,
        v: view,
        t: view.theme(),
        hits: Hits {
            bar: BAR,
            ..Hits::default()
        },
        hover,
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
        alerts: view.frame().map_or(0, |f| f.alerts),
        hover,
        query: view.search.clone(),
        searching: view.searching,
    };
    if view.pop.is_none()
        && let Some(shell) = &s.cache.shell
        && shell.key == key
    {
        s.hits.zones.clone_from(&shell.zones);
        let clock = shell.clock;
        // Clear into the margins so antialiased card edges cannot accumulate.
        s.g.fill(rect(x - 5., y - 5., width + 10., h - y + 5.), 0., s.t.bg);
        s.g.fill(clock.inset(-2.), 0., s.t.bg);
        s.clock(clock);
    } else {
        s.g.clear(s.t.bg);
        let clock = s.header();
        s.sidebar();
        s.cache.shell = view.pop.is_none().then(|| Shell {
            key,
            zones: s.hits.zones.clone(),
            clock,
        });
    }
    let content = h - y - 82.;
    let upper = (content * 0.44).round().max(213.);
    let rhs = (w * 0.25).clamp(285., 445.);
    let lhs = width - rhs - GAP;
    let bottom = rect(x, y + upper + GAP, width, content - upper - GAP);
    s.cache.prepare(view);
    s.timeline(rect(x, y, lhs, upper));
    s.memory(rect(x + lhs + GAP, y, rhs, upper));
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
    s.footer(rect(x, h - 64., width, 46.));
    if let Some(pop) = view.pop {
        s.popup(pop)
    }
    let hits = s.hits;
    view.scroll = view.scroll.min(hits.max_scroll);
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
        let label_w = label
            .chars()
            .map(|ch| if ch.is_ascii() { 8.1 } else { 16. })
            .sum::<f32>();
        let left = (r.cx() - (label_w + 25.) * 0.5).max(r.x + 6.);
        self.g.glyph(rect(left, r.y, 20., r.h), ico, 15., c);
        self.g.text(
            rect(left + 24., r.y, r.r() - left - 28., r.h),
            label,
            16.,
            solid,
            c,
            Left,
        );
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
        let wave = [
            (0., 4.),
            (6., 4.),
            (11., -10.),
            (20., 10.),
            (25., -3.),
            (32., -3.),
        ];
        let pts = wave.map(|(x, y)| pt(x + 22., y + 27.));
        self.g.path(&pts, t.accent, 4.);
        for p in pts {
            self.g.circle(p.x, p.y, 2., t.accent)
        }
        self.g.text(
            rect(64., 0., 151., BAR),
            "AgentPulse",
            23.,
            true,
            t.text,
            Left,
        );
        let search = rect(w * 0.32, 9., w * 0.34, BAR - 18.);
        self.g.fill(search, 10., t.surface);
        self.g.border(
            search,
            10.,
            if self.v.searching {
                t.accent
            } else {
                t.line.mix(t.text, 0.12)
            },
        );
        self.zone(search, Action::Search);
        self.g.glyph(
            rect(search.x + 8., search.y, 28., search.h),
            '\u{e721}',
            15.,
            t.muted,
        );
        let no_text = self.v.search.is_empty();
        let label = if self.v.searching {
            format!("{}│", self.v.search)
        } else if no_text {
            self.tr("搜索进程、PID 或项目", "Search processes, PID or project")
                .into()
        } else {
            self.v.search.clone()
        };
        self.g.label(
            rect(search.x + 42., search.y, search.w - 110., search.h),
            &label,
            15.,
            if no_text { t.dim } else { t.text },
        );
        if no_text {
            let k = rect(search.r() - 62., search.y + 6., 53., search.h - 12.);
            self.g.border(k, 5., t.line);
            self.g.text(k, "Ctrl K", 13., false, t.muted, Center);
        } else {
            self.ic(
                rect(search.r() - 35., search.y + 2., 32., 32.),
                '\u{e711}',
                Action::Clear,
            )
        }
        let demo = self.v.demo.is_some();
        let mode = rect(w - 335., 10., 112., 34.);
        self.zone(mode, Action::Demo);
        self.over(mode, Action::Demo);
        let c = if demo { t.warning } else { t.success };
        self.g.circle(mode.x + 14., mode.cy(), 4., c);
        self.g.text(
            rect(mode.x + 25., mode.y, mode.w - 26., mode.h),
            if demo {
                self.tr("演示模式", "Demo mode")
            } else {
                self.tr("本机监控", "Local mode")
            },
            14.,
            true,
            c,
            Left,
        );
        self.ic(
            rect(w - 220., 8., 36., 38.),
            '\u{e897}',
            Action::Popup(Pop::Help),
        );
        self.ic(rect(w - 180., 8., 36., 38.), '\u{e896}', Action::Tray);
        for (i, (a, ic)) in [
            (Action::Minimize, '\u{e921}'),
            (Action::Maximize, '\u{e922}'),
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
        let tw = if zh {
            title.chars().count() as f32 * 32. + 10.
        } else {
            match self.v.page {
                Page::Overview | Page::Processes => 155.,
                Page::History => 138.,
                Page::Mcp => 196.,
                Page::Diagnostics => 184.,
            }
        };
        self.g
            .text(rect(x + 2., BAR, tw, 78.), title, 31., true, t.text, Left);
        let clock = rect(x + tw + 6., BAR + 23., 124., 32.);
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
        let range = rect(b.x - 301., b.y, 285., b.h);
        self.g.fill(range, 21., t.surface);
        self.g.border(range, 21., t.line);
        for (i, (s, cn, en)) in [
            (60_000, "1 分钟", "1 min"),
            (900_000, "15 分钟", "15 min"),
            (3_600_000, "1 小时", "1 hour"),
        ]
        .iter()
        .enumerate()
        {
            let rr = rect(
                range.x + 5. + i as f32 * 92.,
                range.y + 4.,
                91.,
                range.h - 8.,
            );
            let active = self.v.span == *s;
            self.zone(rr, Action::Range(*s));
            if active {
                self.g.fill(rr, 18., t.accent)
            } else if self.hover == Some(Action::Range(*s)) {
                self.g.fill(rr, 18., t.raised)
            }
            self.g.text(
                rr,
                self.tr(cn, en),
                15.,
                active,
                if active { t.on_accent } else { t.muted },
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
        self.g.fill(clock, 16., t.raised);
        self.g
            .arc(pt(clock.x + 20., clock.cy()), 7.6, 0., 1., t.muted, 1.4);
        self.g.path(
            &[
                pt(clock.x + 20., clock.cy() - 4.),
                pt(clock.x + 20., clock.cy()),
                pt(clock.x + 23.5, clock.cy() + 2.),
            ],
            t.muted,
            1.4,
        );
        self.g.text(
            rect(clock.x + 38., clock.y, 84., clock.h),
            &at,
            16.,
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
            Action::CollapseNav,
        );
        let bh = (self.h * 0.051).clamp(41., 54.);
        for (i, (page, ch)) in [
            (Page::Overview, '\u{e80f}'),
            (Page::Processes, '\u{e81e}'),
            (Page::Mcp, '\u{e74c}'),
            (Page::History, '\u{e81c}'),
            (Page::Diagnostics, '\u{e9d9}'),
        ]
        .into_iter()
        .enumerate()
        {
            let a = Action::Page(page);
            let active = self.v.page == page;
            let r = rect(9., BAR + 64. + (bh + 8.) * i as f32, self.nav - 18., bh);
            self.zone(r, a);
            if active {
                self.g.fill(r, 10., t.selected(t.sidebar));
                self.g.fill(rect(r.x, r.y + 7., 4., bh - 14.), 2., t.accent);
            } else {
                self.over(r, a)
            }
            let c = if active { t.accent } else { t.muted };
            self.g.glyph(rect(13., r.y, 40., r.h), ch, 20., c);
            if !self.compact {
                self.g.text(
                    rect(60., r.y, self.nav - 74., r.h),
                    page.label(self.v.zh()),
                    17.,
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
                    self.g.circle(x, y, 11., t.warning);
                    self.g.text(
                        rect(x - 11., y - 10., 22., 20.),
                        &(n.min(99)).to_string(),
                        12.,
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
                    .label(rect(59., r.y, self.nav - 121., r.h), label, 16., t.text);
                if i == 0 {
                    self.g
                        .fill(rect(r.r() - 51., r.cy() - 8., 16., 16.), 5., t.accent);
                    self.g
                        .glyph(rect(r.r() - 31., r.y, 28., r.h), '\u{e70d}', 12., t.text)
                }
            }
        }
    }
    fn footer(&mut self, r: Rect) {
        let t = self.t;
        let f = self.v.frame();
        self.g.fill(r, 12., t.surface);
        self.g.border(r, 12., t.line);
        let n = f.map_or(0, |f| f.alerts);
        let mut c = t.warning;
        let txt = if self.v.save_error {
            self.tr("设置未能保存", "Could not save preferences")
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
        } else if n > 0 {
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
        self.g.glyph(
            rect(r.x + 12., r.y, 28., r.h),
            if c == t.success {
                '\u{e73e}'
            } else {
                '\u{e7ba}'
            },
            16.,
            c,
        );
        self.g
            .label(rect(r.x + 48., r.y, r.w - 340., r.h), &txt, 15., t.text);
        if n > 0 && txt.starts_with(|c: char| c.is_ascii_digit()) {
            let action = Action::Page(Page::Diagnostics);
            let b = rect(r.x + 224., r.y + 5., 118., r.h - 10.);
            self.zone(b, action);
            self.over(b, action);
            self.g.text(
                b,
                self.tr("查看详情  ↗", "Details  ↗"),
                15.,
                true,
                t.accent,
                Center,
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
