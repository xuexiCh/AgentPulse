use super::*;

#[derive(Default)]
pub struct TraceCache {
    pub(super) shell: Option<Shell>,
    key: Option<(u64, u64, u64, bool)>,
    pub timeline: Vec<(u64, u32)>,
    pub tracks: [Vec<(f32, f32)>; 4],
    pub ceiling: u32,
    layer: Option<crate::draw::PlotLayer>,
    sparks: HashMap<Selection, Vec<(f32, f32)>>,
}
impl TraceCache {
    pub(super) fn prepare(&mut self, v: &View) {
        let key = v.trace_key();
        let (a, b, _, _) = key;
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        self.layer = None;
        self.timeline.clear();
        self.sparks.clear();
        for t in &mut self.tracks {
            t.clear()
        }
        self.ceiling = 400;
        let duration = (b - a).max(1) as f32;
        let mut open: [Option<f32>; 4] = [None; 4];
        let mut prior = 0;
        for n in v.history.range(a, b) {
            let f = v.history.get(n);
            self.timeline.push((f.tick, f.total.cpu));
            self.ceiling = self.ceiling.max(f.total.cpu);
            let x = (f.tick - a) as f32 / duration;
            for (i, group) in f.groups.iter().enumerate() {
                let active = group.cpu_count > 0
                    && group.cpu >= 5
                    && (v.demo.is_none()
                        || (i == 0 && group.cpu > 1800)
                        || ((f.tick as f32 / 1000. * 0.041 + i as f32 * 4.1).sin()
                            + (f.tick as f32 / 1000. * 0.112 + i as f32 * 0.51).cos() * 0.84
                            + (f.tick as f32 / 1000. * 0.17).sin() * 0.54
                            > [-0.52, -0.26, 0.03, 0.4][i]));
                if (!active || f.tick > prior + 2500)
                    && let Some(left) = open[i].take()
                {
                    self.tracks[i].push((left, ((prior + 900 - a) as f32 / duration).min(1.)))
                }
                if active && open[i].is_none() {
                    open[i] = Some(x)
                }
            }
            prior = f.tick;
        }
        for (i, start) in open.into_iter().enumerate() {
            if let Some(left) = start {
                self.tracks[i].push((left, 1.))
            }
        }
    }
    pub(super) fn spark(&mut self, v: &View, id: Selection) -> &[(f32, f32)] {
        // Fixed-width peaks: amount of geometry is independent of history length.
        if self.sparks.len() > 192 {
            self.sparks.clear()
        }
        self.sparks.entry(id).or_insert_with(|| {
            let (a, b) = v.domain();
            let mut bins = [None::<u32>; 86];
            for index in v.history.range(a, b) {
                let f = v.history.get(index);
                if let Some(u) = f.usage(id)
                    && u.cpu_count > 0
                {
                    let k = ((f.tick - a) * 85 / (b - a).max(1)) as usize;
                    bins[k] = Some(bins[k].unwrap_or_default().max(u.cpu))
                }
            }
            let peak = bins.iter().flatten().copied().max().unwrap_or(0).max(50) as f32;
            bins.iter()
                .enumerate()
                .filter_map(|(i, x)| x.map(|cpu| (i as f32 / 85., cpu as f32 / peak)))
                .collect()
        })
    }
}

impl Scene<'_, '_> {
    pub(super) fn timeline(&mut self, r: Rect) {
        self.panel(r);
        let t = self.t;
        let frame = self.v.frame();
        let inner = r.inset(19.);
        let label = if r.w < 710. { 113. } else { 132. };
        let track = (r.h * 0.082).clamp(18., 33.);
        let y0 = r.b() - 11. - track * 4.;
        let plot = rect(
            inner.x + label,
            r.y + 9.,
            inner.w - label,
            (y0 - r.y - 39.).max(60.),
        );
        let interact = rect(plot.x, r.y + 5., plot.w, r.h - 12.);
        self.hits.plot = interact;
        self.zone(interact, Action::Pin);
        let mid = self.v.frame().map(|f| f.total).unwrap_or_default();
        self.g.glyph(
            rect(inner.x, r.y + 15., 21., 28.),
            '\u{e950}',
            18.,
            t.accent,
        );
        self.g.text(
            rect(inner.x + 28., r.y + 15., 120., 28.),
            self.tr("CPU 占用", "CPU"),
            18.,
            true,
            t.text,
            Left,
        );
        let text = mid.cpu_text();
        self.g.text(
            rect(inner.x, r.y + 42., label - 3., 55.),
            &text,
            if text.len() > 5 || label < 120. {
                33.
            } else {
                42.
            },
            true,
            t.text,
            Left,
        );
        let (a, b) = self.v.domain();
        let duration = (b - a).max(1) as f32;
        let coord =
            |tick: u64| plot.x + plot.w * (tick.saturating_sub(a) as f32 / duration).min(1.);
        let top = plot.y + 34.;
        let ceiling = self.cache.ceiling.max(1) as f32;
        let y = |cpu: u32| plot.b() - 3. - cpu as f32 / ceiling * (plot.b() - top - 3.);
        let cols = (plot.w / 12.).round().max(1.) as usize;
        for i in 0..=cols {
            let x = (plot.x + i as f32 * plot.w / cols as f32).floor() + 0.5;
            self.g
                .line(x, top, x, plot.b(), t.surface.mix(t.line, 0.48), 0.8)
        }
        self.g
            .line(plot.x, plot.b(), plot.r(), plot.b(), t.line, 1.);
        let data = &self.cache.timeline;
        self.g.trace(
            || {
                let mut lines = vec![];
                let mut series = Vec::with_capacity(data.len());
                let mut prev = a;
                for &(tick, value) in data {
                    if tick > prev + 2500 {
                        lines.push(std::mem::take(&mut series));
                    }
                    series.push(pt(coord(tick), y(value)));
                    prev = tick;
                }
                lines.push(series);
                lines
            },
            rect(plot.x, top, plot.w, plot.b() - top),
            t.accent,
            self.v.pinned.is_some().then_some(&mut self.cache.layer),
        );
        let div = if b - a < 60_000 || plot.w < 475. {
            2
        } else {
            3
        };
        if b > a {
            for i in 0..=div {
                let tick = a + (b - a) * i / div;
                let f = self.v.history.get(self.v.history.nearest(tick));
                let x = coord(tick);
                let (x, al) = if i == 0 {
                    (x, Left)
                } else if i == div {
                    (x - 86., Right)
                } else {
                    (x - 43., Center)
                };
                self.g.text(
                    rect(x, plot.b() + 1., 86., 23.),
                    &clock_string(f.clock, b - a < 300_000),
                    13.,
                    false,
                    t.dim,
                    al,
                );
            }
        }
        for (i, agent) in AGENTS.iter().enumerate() {
            let c = t.palette[i];
            let yy = y0 + i as f32 * track;
            let bl = rect(inner.x, yy, label - 4., track);
            let exists = mid.count > 0 && frame.is_some_and(|f| f.groups[i].count > 0);
            if exists {
                self.zone(bl, Action::Select(Selection::Group(*agent)));
                self.over(bl, Action::Select(Selection::Group(*agent)))
            }
            self.g
                .line(inner.x, yy, inner.r(), yy, t.surface.mix(t.line, 0.65), 0.8);
            self.g
                .circle(inner.x + 4., bl.cy(), 3., if exists { c } else { t.dim });
            self.g.text(
                rect(inner.x + 15., yy, bl.w - 15., track),
                agent.name(),
                14.,
                true,
                if exists { c } else { t.dim },
                Left,
            );
            let h = (track * 0.4).clamp(6., 13.);
            self.g.fill(
                rect(plot.x, bl.cy() - h / 2., plot.w, h),
                2.,
                t.surface.mix(t.text, 0.035),
            );
            for &(l, u) in &self.cache.tracks[i] {
                self.g.fill(
                    rect(
                        plot.x + l * plot.w,
                        bl.cy() - h / 2.,
                        ((u - l) * plot.w - 1.).max(1.5),
                        h,
                    ),
                    1.5,
                    c,
                )
            }
        }
        if let Some(f) = frame
            && !self.cache.timeline.is_empty()
        {
            let x = coord(f.tick);
            let yy = y(f.total.cpu);
            let mut dash = yy;
            while dash < y0 + 4. * track {
                if dash < plot.b() || dash >= y0 {
                    self.g.line(x, dash, x, dash + 4., t.dim, 1.3)
                }
                dash += 7.;
            }
            self.g.circle(x, yy, 6.2, t.text);
            self.g.circle(x, yy, 3.7, t.surface);
            let left = (x - 41.).clamp(plot.x, plot.r() - 82.);
            let pin = rect(left, (yy - 37.).max(r.y + 6.), 82., 25.);
            self.g.fill(pin, 7., t.accent);
            self.g.text(
                pin,
                &clock_string(f.clock, true),
                14.,
                true,
                t.on_accent,
                Center,
            );
            let active = f.groups.iter().enumerate().max_by_key(|(_, u)| u.cpu);
            if let Some((i, usage)) = active
                && usage.cpu > 0
                && self.v.pinned.is_some()
            {
                self.g.fill(
                    rect(x - 4.5, y0 + track * (i as f32 + 0.5) - 7., 9., 14.),
                    2.,
                    t.warning,
                )
            }
        }
    }
    pub(super) fn memory(&mut self, r: Rect) {
        self.panel(r);
        let t = self.t;
        self.g.text(
            rect(r.x + PAD, r.y + 12., r.w - 35., 30.),
            self.tr("内存分布", "Memory"),
            20.,
            true,
            t.text,
            Left,
        );
        let c = pt(r.cx(), r.cy() + 1.);
        let radius = ((r.h - 82.).min(r.w - 44.) / 2.1).max(48.);
        let thick = (radius * 0.19).clamp(10., 32.);
        let f = self.v.frame();
        let total = f.map_or(Usage::default(), |f| f.total);
        self.g.arc(
            c,
            radius - thick / 2.,
            0.,
            1.,
            t.surface.mix(t.text, 0.06),
            thick,
        );
        if let Some(f) = f
            && total.mem > 0
        {
            let mut at = 0.;
            for (i, u) in f.groups.iter().enumerate() {
                let portion = u.mem as f32 / total.mem as f32;
                let gap = if portion >= 0.9999 {
                    0.
                } else {
                    (0.0034f32).min(portion * 0.12)
                };
                if portion > 0. {
                    self.g.arc(
                        c,
                        radius - thick / 2.,
                        at + gap,
                        at + portion - gap,
                        t.palette[i],
                        thick,
                    )
                }
                at += portion;
            }
        }
        let text = total.mem_text();
        let mut parts = text.split_whitespace();
        let val = parts.next().unwrap_or("—");
        let unit = parts.next().unwrap_or("");
        let font = (radius * 0.39)
            .clamp(23., 56.)
            .min(radius * 2.65 / (val.len().max(3) as f32));
        self.g.text(
            rect(r.x, c.y - font * 0.77, r.w, font * 1.15),
            val,
            font,
            true,
            t.text,
            Center,
        );
        self.g.text(
            rect(r.x, c.y + font * 0.29, r.w, font * 0.68),
            unit,
            (font * 0.47).max(12.),
            true,
            t.muted,
            Center,
        );
        let n = f.map_or(0, |f| f.agents());
        let count = if self.v.zh() {
            format!("{n} 个 Agent    ·    {} 个进程", total.count)
        } else {
            format!("{n} agents    ·    {} processes", total.count)
        };
        self.g.text(
            rect(r.x, r.b() - 39., r.w, 28.),
            &count,
            16.,
            false,
            t.muted,
            Center,
        )
    }
}
