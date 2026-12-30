use super::*;

/// Fractions start at twelve o'clock and run clockwise, just as the arcs do.
pub(super) struct Ring {
    center: Point,
    inner: f32,
    outer: f32,
    ends: [f32; 4],
}
impl Ring {
    #[cfg(feature = "capture")]
    pub(super) fn midpoint(&self, agent: Agent) -> Option<Point> {
        let index = agent as usize;
        let start = if index == 0 { 0. } else { self.ends[index - 1] };
        let end = self.ends[index];
        let (sin, cos) = ((start + end) * std::f32::consts::PI).sin_cos();
        let r = (self.inner + self.outer) * 0.5;
        (end > start).then(|| pt(self.center.x + r * sin, self.center.y - r * cos))
    }
    pub(super) fn agent_at(&self, p: Point) -> Option<Agent> {
        let x = p.x - self.center.x;
        let y = p.y - self.center.y;
        let r2 = x * x + y * y;
        if r2 < self.inner * self.inner || r2 > self.outer * self.outer {
            return None;
        }
        let a = (x.atan2(-y) / std::f32::consts::TAU).rem_euclid(1.);
        self.ends.iter().position(|v| a < *v).map(|i| AGENTS[i])
    }
}

#[derive(Default)]
pub struct TraceCache {
    pub(super) shell: Option<Shell>,
    key: Option<(u64, u64, u64, bool)>,
    // One None between measured runs keeps a missing reading distinct from 0%.
    timeline: Vec<Option<(u64, u32)>>,
    pub tracks: [Vec<(f32, f32, f32)>; 4],
    pub ceiling: u32,
    mean: Option<f32>,
    peak: Option<Usage>,
    layer: Option<crate::draw::PlotLayer>,
    sparks: HashMap<Selection, Vec<(f32, f32)>>,
    spark_layers: Vec<(Selection, Option<crate::draw::PlotLayer>)>,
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
        self.spark_layers.clear();
        for t in &mut self.tracks {
            t.clear()
        }
        self.ceiling = 400;
        self.peak = None;
        let (mut total, mut complete) = (0u64, 0u32);
        let duration = (b - a).max(1) as f32;
        let mut open: [Option<(f32, u32)>; 4] = [None; 4];
        let shade = |cpu: u32| 0.66 + 0.34 * ((cpu as f32 / 630.).sqrt().min(1.));
        let mut prior = 0;
        for n in v.history.range(a, b) {
            let f = v.history.get(n);
            if f.total.cpu_count > 0 && !f.error {
                if self.peak.is_none_or(|u| u.cpu <= f.total.cpu) {
                    self.peak = Some(f.total);
                }
                self.timeline.push(Some((f.tick, f.total.cpu)));
                self.ceiling = self.ceiling.max(f.total.cpu);
                if f.total.cpu_count == f.total.count {
                    total += u64::from(f.total.cpu);
                    complete += 1;
                }
            } else if self.timeline.last().is_some_and(Option::is_some) {
                self.timeline.push(None);
            }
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
                    && let Some((left, peak)) = open[i].take()
                {
                    self.tracks[i].push((
                        left,
                        ((prior + 900 - a) as f32 / duration).min(1.),
                        shade(peak),
                    ))
                }
                if active {
                    let entry = open[i].get_or_insert((x, 0));
                    entry.1 = entry.1.max(group.cpu);
                }
            }
            prior = f.tick;
        }
        self.mean = (complete > 1).then(|| total as f32 / complete as f32 / 100.);
        for (i, start) in open.into_iter().enumerate() {
            if let Some((left, peak)) = start {
                self.tracks[i].push((left, 1., shade(peak)))
            }
        }
    }
    /// Bound the bitmap memory by screen slots, even when scrolling thousands
    /// of processes. Changing the row identity invalidates its bitmap.
    pub(super) fn spark_layer(
        &mut self,
        slot: usize,
        id: Selection,
    ) -> Option<&mut Option<crate::draw::PlotLayer>> {
        if slot >= 12 {
            return None;
        }
        if slot >= self.spark_layers.len() {
            self.spark_layers.resize_with(slot + 1, || (id, None));
        }
        let entry = &mut self.spark_layers[slot];
        if entry.0 != id {
            *entry = (id, None)
        }
        Some(&mut entry.1)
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
        let t = self.t;
        self.g.wash(
            r,
            R,
            t.surface.mix(t.accent, if t.light { 0.038 } else { 0.045 }),
            t.surface,
        );
        self.g.border(r, R, t.line);
        let frame = self.v.frame();
        let inner = r.inset(19.);
        let label = if r.w < 625. {
            111.
        } else if r.w < 735. {
            125.
        } else {
            (r.w * 0.184).clamp(135., 166.)
        };
        let track = (r.h * 0.079).clamp(18., 32.);
        let y0 = r.b() - 13. - track * 4.;
        let plot = rect(
            inner.x + label,
            r.y + 9.,
            inner.w - label,
            (y0 - r.y - 39.).max(60.),
        );
        let interact = rect(plot.x, r.y + 5., plot.w, r.h - 12.);
        self.hits.plot = interact;
        if self.v.history.len() > 1 {
            self.zone(interact, Action::Pin);
        }
        let mid = frame.map(|f| f.total).unwrap_or_default();
        let title_y = r.y + if r.h < 245. { 10. } else { 14. };
        self.g.glyph(
            rect(inner.x - 1., title_y, 22., 26.),
            '\u{e950}',
            18.,
            t.accent,
        );
        self.g.text(
            rect(inner.x + 27., title_y, label - 25., 26.),
            self.tr("CPU 占用", "CPU"),
            18.,
            true,
            t.text,
            Left,
        );
        let text = mid.cpu_text();
        let value = text.trim_end_matches('%');
        let base = if r.h < 245. {
            35.
        } else {
            (r.w * 0.063).clamp(37., 52.)
        };
        let nominal =
            self.g.width(value, base, true) + if text.ends_with('%') { base * 0.57 } else { 0. };
        let font = (base * ((label - 9.) / nominal.max(1.)).min(1.) * 2.).floor() / 2.;
        let val_width = self.g.width(value, font, true);
        let number_y = title_y + if r.h < 245. { 21. } else { 24. };
        self.g.text(
            rect(inner.x - 1.5, number_y, val_width + 4., font * 1.24),
            value,
            font,
            true,
            t.text,
            Left,
        );
        if text.ends_with('%') {
            self.g.text(
                rect(
                    inner.x + val_width + 1.,
                    number_y + font * 0.275,
                    font * 0.63,
                    font * 0.84,
                ),
                "%",
                font * 0.6,
                true,
                t.text,
                Left,
            );
        }
        let mean_y = number_y + base * 1.24 + 1.;
        let has_mean = self.cache.mean.is_some() && y0 > mean_y + 53.;
        if let Some(mean) = self.cache.mean
            && has_mean
        {
            let msg = if self.v.zh() {
                format!("区间均值  {mean:.1}%")
            } else {
                format!("Avg  {mean:.1}%")
            };
            self.g.label(
                rect(inner.x + 1., number_y + base * 1.24 + 2., label - 7., 22.),
                &msg,
                13.,
                t.muted,
            );
        }
        if let Some(peak) = self.cache.peak {
            let msg = format!("{}  {}", self.tr("峰值", "Peak"), peak.cpu_text());
            let w = (self.g.width(&msg, 13., true) + 34.).min(label - 6.);
            let b = rect(
                inner.x,
                (mean_y + if has_mean { 26. } else { 2. }).min(y0 - 29.),
                w,
                25.,
            );
            let on = self.hover == Some(Action::TotalPeak);
            self.zone(b, Action::TotalPeak);
            self.g
                .fill(b, 7., t.surface.mix(t.accent, if on { 0.21 } else { 0.09 }));
            self.g.text(
                rect(b.x + 7., b.y, b.w - 25., b.h),
                &msg,
                13.,
                true,
                t.accent,
                Left,
            );
            let x = b.r() - 12.;
            let y = b.cy();
            self.g
                .path(&[pt(x - 4., y + 3.), pt(x + 3., y - 4.)], t.accent, 1.3);
            self.g.path(
                &[pt(x - 3.5, y - 4.), pt(x + 3., y - 4.), pt(x + 3., y + 2.5)],
                t.accent,
                1.3,
            );
        }
        let (a, b) = self.v.domain();
        let duration = (b - a).max(1) as f32;
        let coord =
            |tick: u64| plot.x + plot.w * (tick.saturating_sub(a) as f32 / duration).min(1.);
        let top = plot.y + 38.;
        let ceiling = self.cache.ceiling.max(1) as f32;
        let y = |cpu: u32| plot.b() - 3. - cpu as f32 / ceiling * (plot.b() - top - 3.);
        let cols = (plot.w / 12.).round().max(1.) as usize;
        for i in 0..=cols {
            let x = (plot.x + i as f32 * plot.w / cols as f32).floor() + 0.5;
            self.g
                .line(x, top, x, plot.b(), t.surface.mix(t.line, 0.38), 0.85)
        }
        self.g
            .line(plot.x, plot.b(), plot.r(), plot.b(), t.line, 1.);
        let data = &self.cache.timeline;
        if data.is_empty() {
            let msg = if frame.is_some_and(|f| f.error) {
                self.tr("采样暂不可用", "Sampling unavailable")
            } else if self.v.pinned.is_some() {
                self.tr("此时段没有 CPU 数据", "No CPU data in this range")
            } else if frame.is_some_and(|f| f.total.count == 0) {
                self.tr("启动 Agent 后显示曲线", "Start an agent to see CPU usage")
            } else {
                self.tr("等待 CPU 采样", "Waiting for CPU samples")
            };
            self.g.text(
                rect(plot.x, top, plot.w, plot.b() - top),
                msg,
                14.,
                false,
                t.muted,
                Center,
            );
        } else {
            self.g.trace(
                || {
                    let mut lines = vec![];
                    let mut series = Vec::with_capacity(data.len());
                    let mut prev = a;
                    for &sample in data {
                        if !series.is_empty() && sample.is_none_or(|(tick, _)| tick > prev + 2500) {
                            lines.push(std::mem::take(&mut series));
                        }
                        if let Some((tick, value)) = sample {
                            series.push(pt(coord(tick), y(value)));
                            prev = tick;
                        }
                    }
                    if !series.is_empty() {
                        lines.push(series);
                    }
                    lines
                },
                rect(plot.x, top, plot.w, plot.b() - top),
                t.accent,
                2.55,
                (self.v.pinned.is_some() || self.hover == Some(Action::Pin))
                    .then_some(&mut self.cache.layer),
            );
        }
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
                self.zone(bl, Action::Inspect(*agent));
                self.over(bl, Action::Inspect(*agent))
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
            let h = (track * 0.4).clamp(6., 12.);
            self.g.fill(
                rect(plot.x, bl.cy() - h / 2., plot.w, h),
                2.,
                t.surface.mix(t.text, 0.035),
            );
            for &(l, u, intensity) in &self.cache.tracks[i] {
                self.g.fill(
                    rect(
                        plot.x + l * plot.w,
                        bl.cy() - h / 2.,
                        ((u - l) * plot.w - 1.).max(1.5),
                        h,
                    ),
                    2.,
                    t.surface.mix(
                        c,
                        if self.hover == Some(Action::Inspect(*agent)) {
                            1.
                        } else {
                            intensity
                        },
                    ),
                )
            }
        }
        if let Some(current) = frame {
            let preview = self
                .v
                .peek
                .filter(|_| self.hover == Some(Action::Pin))
                .and_then(|ratio| self.v.at_ratio(ratio));
            let hot = preview.unwrap_or(current);
            let x = coord(hot.tick);
            let measured = hot.total.cpu_count > 0 && !hot.error;
            let yy = if measured { y(hot.total.cpu) } else { top };
            let pinned = self.v.pinned.is_some();
            if hot.tick != current.tick && pinned && current.total.cpu_count > 0 {
                let px = coord(current.tick);
                let py = y(current.total.cpu);
                self.g
                    .line(px, py, px, plot.b(), t.accent.mix(t.surface, 0.4), 1.);
                self.g.circle(px, py, 4.5, t.accent);
                self.g.circle(px, py, 2.4, t.surface);
            }
            if measured || pinned || preview.is_some() {
                let readout = pinned || preview.is_some();
                if readout {
                    let mut dash = yy;
                    while dash < y0 + 4. * track {
                        if dash < plot.b() - 3. || dash >= y0 {
                            self.g.line(x, dash, x, dash + 3., t.muted, 1.2)
                        }
                        dash += 6.;
                    }
                }
                let ink = if preview.is_some() { t.text } else { t.accent };
                if readout {
                    if measured {
                        self.g.circle(x, yy, 6.8, t.surface);
                        self.g.circle(x, yy, 5.5, t.text);
                        self.g.circle(x, yy, 3.6, t.surface);
                    }
                    let time = clock_string(hot.clock, true);
                    let msg = if !measured {
                        format!("{}   ·   —", time)
                    } else if preview.is_some() {
                        format!("{}   ·   {}", time, hot.total.cpu_text())
                    } else {
                        time
                    };
                    let tw = (self.g.width(&msg, 13.5, true) + 22.).min(plot.w);
                    let left = (x - tw / 2.).clamp(plot.x - 5., plot.r() - tw + 5.);
                    let pin = rect(left, (yy - 38.).max(r.y + 6.), tw, 24.);
                    let tip = x.clamp(pin.x + 9., pin.r() - 9.);
                    self.g.fill(pin, 6., ink);
                    self.g.polygon(
                        &[
                            pt(tip - 5., pin.b() - 1.),
                            pt(tip + 5., pin.b() - 1.),
                            pt(x, pin.b() + 4.),
                        ],
                        ink,
                    );
                    self.g.text(
                        pin,
                        &msg,
                        13.5,
                        true,
                        if preview.is_some() { t.bg } else { t.on_accent },
                        Center,
                    );
                } else {
                    self.g.circle(x, yy, 7.2, t.surface.mix(t.accent, 0.19));
                    self.g.circle(x, yy, 4.8, t.surface);
                    self.g.circle(x, yy, 3.4, t.accent);
                }
                if measured
                    && readout
                    && let Some((i, usage)) =
                        hot.groups.iter().enumerate().max_by_key(|(_, u)| u.cpu)
                    && usage.cpu > 0
                {
                    self.g.fill(
                        rect(x - 4., y0 + track * (i as f32 + 0.5) - 7., 8., 14.),
                        2.5,
                        t.warning,
                    )
                }
            }
        }
    }
    pub(super) fn memory(&mut self, r: Rect, rows: &[Row]) {
        self.panel(r);
        let t = self.t;
        self.g.text(
            rect(
                r.x + PAD,
                r.y + if r.h < 245. { 8. } else { 12. },
                r.w - PAD * 2.,
                30.,
            ),
            self.tr("内存分布", "Memory"),
            19.,
            true,
            t.text,
            Left,
        );
        let small = r.h < 245.;
        let c = pt(r.cx(), r.cy() + if small { 0. } else { 2. });
        let radius = ((r.h - if small { 75. } else { 86. }).min(r.w - 56.) * 0.50).max(48.);
        let thick = (radius * 0.204).clamp(10., 32.);
        let frame = self.v.frame();
        let total = frame.map_or(Usage::default(), |f| f.total);
        let focus = if let Some(Action::Inspect(agent)) = self.hover {
            frame
                .and_then(|f| f.usage(Selection::Group(agent)))
                .filter(|u| u.mem > 0)
                .map(|u| (agent, u))
        } else {
            None
        };
        self.g.arc(
            c,
            radius - thick / 2.,
            0.,
            1.,
            t.surface.mix(t.text, 0.047),
            thick,
        );
        if let Some(f) = frame
            && total.mem > 0
        {
            let mut ring = Ring {
                center: c,
                inner: radius - thick - 3.,
                outer: radius + 3.,
                ends: [0.; 4],
            };
            let mut at = 0.;
            for (i, u) in f.groups.iter().enumerate() {
                let portion = u.mem as f32 / total.mem as f32;
                let gap = if portion >= 0.9999 {
                    0.
                } else {
                    (0.0032f32).min(portion * 0.12)
                };
                let highlight = focus.is_some_and(|(a, _)| a as usize == i);
                if portion > 0. {
                    let color = if focus.is_none() || highlight {
                        t.palette[i]
                    } else {
                        t.surface.mix(t.palette[i], 0.29)
                    };
                    self.g.arc(
                        c,
                        radius - thick / 2.,
                        at + gap,
                        at + portion - gap,
                        color,
                        if highlight { thick + 4. } else { thick },
                    );
                }
                at += portion;
                ring.ends[i] = at;
            }
            self.hits.ring = Some(ring)
        }
        let selected = focus.map_or(total, |(_, u)| u);
        let text = selected.mem_text();
        let (val, unit) = text.split_once(' ').unwrap_or((&text, ""));
        let target = (radius - thick) * 1.72;
        let mut size = (radius * 0.42).clamp(23., 51.);
        let mut unit_size = (size * 0.50).clamp(12., 22.);
        let gap = if unit.is_empty() { 0. } else { 5. };
        let natural = self.g.width(val, size, true) + gap + self.g.width(unit, unit_size, true);
        let scale = (target / natural.max(1.)).min(1.);
        size = (size * scale * 2.).floor() / 2.;
        unit_size = (unit_size * scale * 2.).floor() / 2.;
        let (number, units) = (
            self.g.width(val, size, true),
            self.g.width(unit, unit_size, true),
        );
        let x = c.x - (number + gap + units) * 0.5;
        self.g.text(
            rect(x, c.y - size * 0.69, number + 3., size * 1.3),
            val,
            size,
            true,
            t.text,
            Left,
        );
        self.g.text(
            rect(
                x + number + gap,
                c.y - unit_size * 0.65 + (size - unit_size) * 0.30,
                units + 4.,
                unit_size * 1.4,
            ),
            unit,
            unit_size,
            true,
            t.muted,
            Left,
        );
        if let Some((agent, u)) = focus {
            let offset = (radius * 0.36).clamp(21., 40.);
            self.g.text(
                rect(c.x - target / 2., c.y - offset - 9., target, 18.),
                agent.name(),
                if small { 11.5 } else { 14. },
                true,
                t.palette[agent as usize],
                Center,
            );
            let share = format!("{:.1}%", 100. * u.mem as f64 / total.mem as f64);
            self.g.text(
                rect(c.x - target / 2., c.y + offset - 10., target, 20.),
                &share,
                if small { 12. } else { 15. },
                true,
                t.muted,
                Center,
            )
        }
        let n = frame.map_or(0, |f| f.agents());
        let left = if self.v.zh() {
            format!("{n} 个 Agent")
        } else if n == 1 {
            "1 agent".into()
        } else {
            format!("{n} agents")
        };
        let right = if self.v.zh() {
            format!("{} 个进程", total.count)
        } else if total.count == 1 {
            "1 process".into()
        } else {
            format!("{} processes", total.count)
        };
        let size = if small { 13.5 } else { 15. };
        let (l, rr) = (
            self.g.width(&left, size, false),
            self.g.width(&right, size, false),
        );
        let mid = c.x + (l - rr) / 2.;
        let y = r.b() - if small { 33. } else { 38. };
        if let Some(Action::Inspect(agent)) = self.hover {
            let visible = rows.iter().any(|row| row.agent == agent);
            let msg = if visible {
                self.tr("点击定位进程组", "Click to view group")
            } else {
                self.tr(
                    "点击清除筛选并查看进程组",
                    "Click to clear filters and show group",
                )
            };
            self.g.text(
                rect(r.x + 9., y, r.w - 18., 25.),
                msg,
                13.5,
                true,
                t.muted,
                Center,
            );
            return;
        }
        self.g.text(
            rect(mid - l - 14., y, l + 3., 25.),
            &left,
            size,
            false,
            t.muted,
            Left,
        );
        self.g.circle(mid, y + 13., 1.7, t.dim);
        self.g.text(
            rect(mid + 14., y, rr + 3., 25.),
            &right,
            size,
            false,
            t.muted,
            Left,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_cpu_breaks_the_curve_and_real_zero_is_counted() {
        let mut view = View::new(
            crate::theme::Preferences::default(),
            crate::theme::load_themes(false),
            false,
        );
        let mut cache = TraceCache::default();
        view.push(Frame::new(1000, 0, vec![]));
        cache.prepare(&view);
        assert!(cache.timeline.is_empty());
        for (i, cpu) in [Some(100), None, None, Some(0)].into_iter().enumerate() {
            let mut f = Frame::new(2000 + i as u64 * 1000, 0, vec![]);
            f.total.count = 1;
            f.total.cpu_count = u32::from(cpu.is_some());
            f.total.cpu = cpu.unwrap_or(0);
            view.push(f);
        }
        cache.prepare(&view);
        assert_eq!(
            cache.timeline,
            vec![Some((2000, 100)), None, Some((5000, 0))]
        );
        assert_eq!(cache.mean, Some(0.5));
    }
    #[test]
    fn memory_ring_interaction_tracks_the_segments() {
        let ring = Ring {
            center: pt(100., 100.),
            inner: 50.,
            outer: 80.,
            ends: [0.5, 0.75, 0.75, 1.],
        };
        assert_eq!(ring.agent_at(pt(167., 100.)), Some(Agent::Codex));
        assert_eq!(ring.agent_at(pt(62., 144.)), Some(Agent::Claude));
        assert_eq!(ring.agent_at(pt(63., 52.)), Some(Agent::OpenCode));
        assert_eq!(ring.agent_at(pt(100., 100.)), None);
        assert_eq!(ring.agent_at(pt(9., 9.)), None);
    }
}
