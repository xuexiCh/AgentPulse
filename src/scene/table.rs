use super::*;

impl Scene<'_, '_> {
    fn logo(&mut self, r: Rect, a: Agent) {
        let x = r.cx();
        let y = r.cy();
        let t = self.t;
        let k = r.w.min(r.h) / 22.;
        match a {
            Agent::Codex => {
                let c = if t.light {
                    Color(0x116acc)
                } else {
                    Color(0x6eb9ff)
                };
                self.g
                    .border(rect(x - 10. * k, y - 8. * k, 20. * k, 16. * k), 4. * k, c);
                self.g.path(
                    &[
                        pt(x - 5. * k, y - 3. * k),
                        pt(x - 2. * k, y),
                        pt(x - 5. * k, y + 3. * k),
                    ],
                    c,
                    1.6 * k,
                );
                self.g
                    .line(x, y + 3. * k, x + 5. * k, y + 3. * k, c, 1.6 * k);
            }
            Agent::Claude => {
                for i in 0..6 {
                    let deg = (i as f32 + 0.1) * std::f32::consts::PI / 6.;
                    let (xd, yd) = (deg.cos() * 10. * k, deg.sin() * 10. * k);
                    self.g
                        .line(x - xd, y - yd, x + xd, y + yd, Color(0xec8f67), 2.6 * k)
                }
            }
            Agent::Cursor => {
                let top = pt(x, y - 10. * k);
                let left = pt(x - 9. * k, y - 5. * k);
                let right = pt(x + 9. * k, y - 5. * k);
                let bot = pt(x, y + 10. * k);
                self.g.path(
                    &[
                        top,
                        right,
                        pt(right.x, right.y + 10. * k),
                        bot,
                        pt(left.x, left.y + 10. * k),
                        left,
                        top,
                    ],
                    t.text,
                    1.5 * k,
                );
                self.g.path(&[left, pt(x, y), right], t.text, 1.5 * k);
                self.g.line(x, y, x, bot.y, t.text, 1.5 * k)
            }
            Agent::OpenCode => {
                self.g
                    .fill(rect(x - 8. * k, y - 9. * k, 16. * k, 18. * k), 1., t.text);
                self.g
                    .fill(rect(x - 4. * k, y - 5. * k, 8. * k, 10. * k), 0., t.surface);
            }
        }
    }
    pub(super) fn processes(&mut self, r: Rect, rows: &[Row]) {
        self.panel(r);
        let t = self.t;
        let f = self.v.frame();
        let top = if r.h < 360. { 44. } else { 54. };
        let heading = match self.v.page {
            Page::Diagnostics => self.tr("疑似残留", "Detached processes"),
            Page::Mcp => self.tr("MCP 服务归属", "MCP ownership"),
            _ if self.v.pinned.is_some() => self.tr("进程快照", "Process snapshot"),
            _ => self.tr("进程列表", "Processes"),
        };
        self.g.text(
            rect(r.x + PAD, r.y, r.w - 235., top),
            heading,
            21.,
            true,
            t.text,
            Left,
        );
        let filtered = self.v.filter != Filter::All;
        let btn = rect(
            r.r() - PAD - if filtered { 145. } else { 97. },
            r.y + (top - 32.) / 2.,
            if filtered { 145. } else { 97. },
            32.,
        );
        let act = Action::Popup(Pop::Filter);
        self.zone(btn, act);
        self.over(btn, act);
        self.g
            .border(btn, 8., if filtered { t.accent } else { t.line });
        self.g.glyph(
            rect(btn.x + 6., btn.y, 24., btn.h),
            '\u{e71c}',
            14.,
            t.muted,
        );
        self.g.text(
            rect(btn.x + 30., btn.y, btn.w - 54., btn.h),
            if filtered {
                self.v.filter.label(self.v.zh())
            } else {
                self.tr("筛选", "Filter")
            },
            14.,
            false,
            if filtered { t.accent } else { t.text },
            Center,
        );
        self.g.glyph(
            rect(btn.r() - 24., btn.y, 20., btn.h),
            '\u{e70d}',
            11.,
            t.muted,
        );
        if !filtered && self.v.search.is_empty() {
            self.ic(
                rect(btn.x - 45., btn.y, 35., btn.h),
                '\u{e8a9}',
                Action::AllBranches,
            )
        }
        let inner = r.inset(14.);
        let y = r.y + top;
        let head = if r.h < 360. { 29. } else { 35. };
        let spark = if r.w > 670. {
            (r.w * 0.242).min(360.)
        } else {
            0.
        };
        let mem_end = inner.r() - spark - 12.;
        let cpu_end = mem_end - (inner.w * 0.18).clamp(111., 172.);
        let name_x = inner.x + 8.;
        for (key, title, b, align) in [
            (
                Sort::Name,
                self.tr("名称", "Name"),
                rect(name_x, y, cpu_end - name_x - 90., head),
                Left,
            ),
            (Sort::Cpu, "CPU", rect(cpu_end - 85., y, 85., head), Right),
            (
                Sort::Memory,
                self.tr("内存", "Memory"),
                rect(mem_end - 104., y, 104., head),
                Right,
            ),
        ] {
            let action = Action::Sort(key);
            self.zone(b, action);
            let hot = self.hover == Some(action);
            let label = if self.v.sort == key {
                format!("{} {}", title, if self.v.desc { "↓" } else { "↑" })
            } else {
                title.to_string()
            };
            self.g.text(
                b,
                &label,
                14.,
                true,
                if hot { t.accent } else { t.muted },
                align,
            )
        }
        if spark > 0. {
            self.g.text(
                rect(mem_end + 27., y, spark - 27., head),
                self.tr("CPU 趋势", "CPU trend"),
                13.,
                false,
                t.dim,
                Right,
            )
        }
        self.g
            .line(inner.x, y + head, inner.r(), y + head, t.line, 1.);
        let list = rect(inner.x, y + head + 2., inner.w, r.b() - y - head - 12.);
        self.hits.table = list;
        if rows.is_empty() {
            let (title, msg) = match f {
                None => (
                    self.tr("正在采集进程", "Reading process data"),
                    self.tr("首次采样需要一点时间", "Waiting for the first sample"),
                ),
                Some(f) if f.error => (
                    self.tr("采样暂不可用", "Sampling unavailable"),
                    self.tr("正在重试", "Retrying automatically"),
                ),
                Some(f) if f.total.count == 0 => (
                    self.tr("未发现支持的 Agent", "No supported agents detected"),
                    "Codex   ·   Claude Code   ·   Cursor   ·   OpenCode",
                ),
                Some(f) if !f.command_labels && self.v.page == Page::Mcp => (
                    self.tr("识别信息不足", "Limited identification"),
                    self.tr(
                        "在设置里启用标签识别，或检查本机 WMI",
                        "Check local WMI or enable labels in Settings",
                    ),
                ),
                _ if self.v.page == Page::Diagnostics => (
                    self.tr("未发现疑似残留进程", "No detached processes"),
                    self.tr(
                        "仅提示原父进程已退出至少 10 秒的候选项",
                        "Only children detached for at least 10 seconds are flagged",
                    ),
                ),
                _ => (
                    self.tr("没有匹配的进程", "No matches"),
                    self.tr("尝试更换时间点或筛选条件", "Try another time or filter"),
                ),
            };
            self.g.text(
                rect(list.x, list.cy() - 55., list.w, 32.),
                title,
                19.,
                true,
                t.text,
                Center,
            );
            self.g.text(
                rect(list.x, list.cy() - 19., list.w, 28.),
                msg,
                15.,
                false,
                t.muted,
                Center,
            );
            if let Some(frame) = f
                && frame.total.count == 0
                && !frame.error
            {
                self.button(
                    rect(list.cx() - 85., list.cy() + 25., 170., 36.),
                    self.tr("查看演示", "Try demo"),
                    '\u{e768}',
                    Action::Demo,
                    false,
                )
            } else if self.v.filter != Filter::All || !self.v.search.is_empty() {
                self.button(
                    rect(list.cx() - 97., list.cy() + 25., 194., 36.),
                    self.tr("清除筛选", "Clear filters"),
                    '\u{e711}',
                    Action::ResetFilters,
                    false,
                )
            }
            return;
        }
        let Some(f) = f else { return };
        let base = if self.v.prefs.compact {
            27.
        } else {
            (list.h / 8.).clamp(30., 50.)
        };
        let slots = ((list.h + 0.1) / base).floor().max(1.) as usize;
        let rh = if rows.len() <= slots && rows.len() <= 4 {
            (list.h / rows.len() as f32).min(57.)
        } else {
            (list.h / slots as f32).min(52.)
        };
        self.hits.max_scroll = rows.len().saturating_sub(slots);
        let pos = self.v.scroll.min(self.hits.max_scroll);
        let font = if rh < 32. { 14. } else { 16. };
        for (i, row) in rows.iter().skip(pos).take(slots).enumerate() {
            let row_r = rect(list.x, list.y + i as f32 * rh, list.w - 4., rh);
            let active = self.v.selected == Some(row.sel) && self.v.show_details;
            let sel = Action::Select(row.sel);
            self.zone(row_r, sel);
            if active {
                self.g.fill(row_r, 7., t.selected(t.surface));
                self.g
                    .fill(rect(row_r.x, row_r.y + 1., 4., rh - 2.), 2., t.accent)
            } else {
                self.over(row_r, sel)
            }
            let group = row.depth == 0;
            if group && i > 0 {
                self.g
                    .line(row_r.x, row_r.y, row_r.r(), row_r.y, t.line, 0.8)
            }
            let depth = (row.depth as f32).min(3.);
            let icon_x = name_x + 23. + depth * 20.;
            let mut name = row.agent.name().to_owned();
            let mut warn = false;
            if let Selection::Pid(k) = row.sel
                && let Some(p) = f.find(k)
            {
                name = p.meta.name.clone();
                warn = p.suspect(f.tick);
                let l = icon_x - 26.;
                self.g
                    .line(l, row_r.y, l, row_r.b(), t.line.mix(t.dim, 0.35), 1.);
                self.g.line(
                    l,
                    row_r.cy(),
                    icon_x - 17.,
                    row_r.cy(),
                    t.line.mix(t.dim, 0.35),
                    1.,
                );
                self.g.glyph(
                    rect(icon_x, row_r.y, 21., rh),
                    if warn {
                        '\u{e7ba}'
                    } else if p.meta.mcp {
                        '\u{e74c}'
                    } else {
                        '\u{e756}'
                    },
                    16.,
                    if warn { t.warning } else { t.muted },
                );
            } else {
                self.logo(rect(icon_x, row_r.cy() - 11., 22., 22.), row.agent)
            }
            if row.branches {
                let expand = rect(icon_x - 22., row_r.y, 21., rh);
                self.zone(expand, Action::Toggle(row.sel));
                self.g.glyph(
                    expand,
                    if row.expanded { '\u{e70d}' } else { '\u{e76c}' },
                    12.,
                    if self.hover == Some(Action::Toggle(row.sel)) {
                        t.accent
                    } else {
                        t.muted
                    },
                );
            }
            let c = if warn {
                t.warning
            } else if group || active {
                t.text
            } else {
                t.muted
            };
            let x = icon_x + 30.;
            let colw = cpu_end - 84. - x;
            self.g.text(
                rect(x, row_r.y, colw, rh),
                &name,
                font,
                group || active,
                c,
                Left,
            );
            self.g.text(
                rect(cpu_end - 85., row_r.y, 85., rh),
                &row.usage.cpu_text(),
                font,
                group || active,
                c,
                Right,
            );
            self.g.text(
                rect(cpu_end + 4., row_r.y, mem_end - cpu_end - 4., rh),
                &row.usage.mem_text(),
                font,
                group || active,
                c,
                Right,
            );
            if spark > 0. {
                let g = rect(mem_end + 28., row_r.y + rh * 0.2, spark - 30., rh * 0.62);
                let p = self.cache.spark(self.v, row.sel);
                let points = p
                    .iter()
                    .map(|(a, b)| pt(g.x + a * g.w, g.b() - b * g.h * 0.92))
                    .collect::<Vec<_>>();
                if points.len() > 1 {
                    self.g
                        .graph(&points, g, t.palette[row.agent as usize], 1.65)
                } else if !points.is_empty() {
                    self.g
                        .circle(g.r() - 3., g.cy(), 2., t.palette[row.agent as usize])
                }
            }
        }
        if self.hits.max_scroll > 0 {
            let h = (list.h * slots as f32 / rows.len() as f32).max(22.);
            let track = rect(list.r() - 1., list.y, 12., list.h);
            let thumb_y = list.y + (list.h - h) * pos as f32 / self.hits.max_scroll as f32;
            self.g.fill(rect(track.x + 2., thumb_y, 4., h), 2., t.dim);
            self.hits.thumb = rect(track.x, thumb_y, track.w, h);
            self.zone(self.hits.thumb, Action::Thumb);
            self.zone(
                rect(track.x, list.y, track.w, thumb_y - list.y),
                Action::Scroll(-(slots as i32)),
            );
            self.zone(
                rect(track.x, thumb_y + h, track.w, list.b() - thumb_y - h),
                Action::Scroll(slots as i32),
            );
        }
    }
    pub(super) fn details(&mut self, r: Rect) {
        let t = self.t;
        let Some(f) = self.v.frame() else { return };
        let Some(sel) = self.v.selected else { return };
        let Some(u) = f.usage(sel) else { return };
        let small = r.h < 345.;
        let mini = r.h < 270.;
        self.panel(r);
        let x = r.x + PAD;
        let width = r.w - PAD * 2.;
        let head = if mini {
            34.
        } else if small {
            43.
        } else {
            58.
        };
        self.g.text(
            rect(x, r.y, width - 40., head),
            self.tr("进程详情", "Details"),
            20.,
            true,
            t.text,
            Left,
        );
        self.ic(
            rect(r.r() - 50., r.y + (head - 32.) / 2., 34., 32.),
            '\u{e711}',
            Action::ClosePanel,
        );
        let band = rect(
            x,
            r.y + head,
            width,
            if mini {
                41.
            } else if small {
                47.
            } else {
                66.
            },
        );
        let mut state = self.tr("运行中", "Running");
        let mut warn = false;
        let mut values = Vec::new();
        let icon = rect(x, band.cy() - 20., 40., 40.);
        let name;
        match sel {
            Selection::Group(a) => {
                self.logo(icon, a);
                name = a.name();
                state = self.tr("进程组汇总", "Group total");
                values.push((self.tr("进程数", "Processes"), u.count.to_string()));
                values.push((
                    self.tr("MCP 候选", "MCP matches"),
                    if f.rows.is_empty() {
                        "—".into()
                    } else {
                        f.rows
                            .iter()
                            .filter(|p| p.meta.agent == a && p.meta.mcp)
                            .count()
                            .to_string()
                    },
                ));
                values.push((
                    self.tr("采样时刻", "Sample time"),
                    clock_string(f.clock, true),
                ));
            }
            Selection::Pid(k) => {
                let p = f.find(k).unwrap();
                name = &p.meta.name;
                self.g.glyph(
                    icon,
                    if p.meta.mcp { '\u{e756}' } else { '\u{e8a7}' },
                    33.,
                    t.text,
                );
                if p.suspect(f.tick) {
                    state = self.tr("原父进程已退出", "Parent exited");
                    warn = true
                } else if p.link == Link::Detached {
                    state = self.tr("正在确认归属", "Checking parent");
                    warn = true
                } else if p.meta.mcp {
                    state = self.tr("MCP 候选", "MCP candidate")
                }
                values.push((
                    self.tr("所属 Agent", "Agent"),
                    p.meta.agent.name().to_string(),
                ));
                if let Some(project) = &p.meta.project {
                    values.push((self.tr("项目", "Project"), project.clone()))
                } else {
                    values.push((
                        self.tr("父进程 ID", "Parent PID"),
                        p.meta.parent.map_or("—".into(), |k| k.pid.to_string()),
                    ))
                }
                values.push(("PID", k.pid.to_string()));
            }
        }
        self.g.text(
            rect(x + 52., band.y, width - 52., band.h * 0.54),
            name,
            if width < 295. { 17. } else { 20. },
            true,
            t.text,
            Left,
        );
        self.g.circle(
            x + 57.,
            band.y + band.h * 0.755,
            4.,
            if warn { t.warning } else { t.success },
        );
        self.g.label(
            rect(x + 70., band.y + band.h * 0.54, width - 70., band.h * 0.43),
            state,
            14.,
            t.muted,
        );
        let line = band.b() + if small { 4. } else { 12. };
        self.g.line(x, line, r.r() - PAD, line, t.line, 1.);
        values.push((
            if matches!(sel, Selection::Group(_)) {
                "CPU"
            } else {
                self.tr("自身 CPU", "Own CPU")
            },
            u.cpu_text(),
        ));
        values.push((self.tr("专用工作集", "Private WS"), u.mem_text()));
        let action = rect(
            x,
            r.b()
                - if mini {
                    38.
                } else if small {
                    46.
                } else {
                    61.
                },
            width,
            if mini {
                29.
            } else if small {
                33.
            } else {
                42.
            },
        );
        if mini {
            values.remove(1);
        }
        let row_h = (action.y - line - 12.) / values.len() as f32;
        for (i, (k, val)) in values.iter().enumerate() {
            let y = line + 5. + i as f32 * row_h;
            self.g
                .label(rect(x, y, width * 0.46, row_h), k, 15., t.muted);
            self.g.text(
                rect(x + width * 0.465, y, width * 0.535, row_h),
                val,
                15.,
                true,
                t.text,
                Left,
            );
        }
        self.button(
            action,
            self.tr("定位峰值", "Jump to peak"),
            '\u{e81d}',
            Action::Peak,
            false,
        );
    }
}
