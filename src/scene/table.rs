use super::*;

fn heading_height(height: f32) -> f32 {
    if height < 270. {
        41.
    } else if height < 360. {
        48.
    } else {
        54.
    }
}

impl Scene<'_, '_> {
    pub(super) fn processes(&mut self, r: Rect, rows: &[Row]) {
        self.panel(r);
        let t = self.t;
        let f = self.v.frame();
        let top = heading_height(r.h);
        let heading = match self.v.page {
            Page::Diagnostics => self.tr("疑似残留", "Detached processes"),
            Page::Mcp => self.tr("MCP 服务归属", "MCP ownership"),
            _ if self.v.pinned.is_some() => self.tr("进程快照", "Process snapshot"),
            _ => self.tr("进程列表", "Processes"),
        };
        self.g.text(
            rect(r.x + PAD, r.y, r.w - 235., top),
            heading,
            19.,
            true,
            t.text,
            Left,
        );
        let filtered = self.v.filter != Filter::All;
        let btn = rect(
            r.r() - PAD - if filtered { 154. } else { 92. },
            r.y + (top - 32.) / 2.,
            if filtered { 154. } else { 92. },
            32.,
        );
        let act = Action::Popup(Pop::Filter);
        self.zone(btn, act);
        self.over(btn, act);
        if filtered {
            self.g.fill(btn, 8., t.selected(t.surface))
        }
        self.g.border(
            btn,
            8.,
            if filtered {
                t.surface.mix(t.accent, 0.48)
            } else {
                t.line.mix(t.text, 0.12)
            },
        );
        let (x, y) = (btn.x + 18., btn.cy());
        self.g.path(
            &[
                pt(x - 7., y - 5.5),
                pt(x + 7., y - 5.5),
                pt(x + 1.7, y + 0.5),
                pt(x + 1.7, y + 6.),
                pt(x - 1.7, y + 4.6),
                pt(x - 1.7, y + 0.5),
                pt(x - 7., y - 5.5),
            ],
            if filtered { t.accent } else { t.muted },
            1.35,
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
        if !filtered && self.v.search.is_empty() && rows.iter().any(|row| row.branches) {
            let collapse = AGENTS
                .iter()
                .all(|a| self.v.expanded.contains(&Selection::Group(*a)));
            let button = rect(btn.x - 46., btn.y, 36., btn.h);
            self.zone(button, Action::AllBranches);
            self.over(button, Action::AllBranches);
            let (x, y) = (button.cx(), button.cy());
            for dir in [-1., 1.] {
                let a = y + dir * (if collapse { 7. } else { 3. });
                let b = y + dir * (if collapse { 3. } else { 7. });
                self.g
                    .path(&[pt(x - 4.7, a), pt(x, b), pt(x + 4.7, a)], t.muted, 1.5)
            }
        }
        let inner = r.inset(14.);
        let y = r.y + top;
        let head = if r.h < 270. {
            26.
        } else if r.h < 360. {
            29.
        } else {
            34.
        };
        let spark = if r.w >= 700. {
            (r.w * 0.238).min(310.)
        } else {
            0.
        };
        let mem_end = inner.r() - spark - 12.;
        let cpu_end = mem_end - (inner.w * 0.15).clamp(98., 154.);
        let pid_end = cpu_end - (inner.w * 0.123).clamp(81., 142.);
        let name_end = pid_end - 75.;
        let name_x = inner.x + 8.;
        self.g.text(
            rect(pid_end - 70., y, 70., head),
            "PID",
            13.,
            true,
            t.dim,
            Right,
        );
        for (key, title, b, align) in [
            (
                Sort::Name,
                self.tr("名称", "Name"),
                rect(name_x, y, name_end - name_x, head),
                Left,
            ),
            (
                Sort::Cpu,
                "CPU",
                rect(pid_end + 6., y, cpu_end - pid_end - 6., head),
                Right,
            ),
            (
                Sort::Memory,
                self.tr("内存", "Memory"),
                rect(cpu_end + 4., y, mem_end - cpu_end - 4., head),
                Right,
            ),
        ] {
            let action = Action::Sort(key);
            self.zone(b, action);
            let hot = self.hover == Some(action);
            let selected = self.v.sort == key;
            let color = if hot {
                t.accent
            } else if selected {
                t.text
            } else {
                t.muted
            };
            let offset = if selected { 18. } else { 0. };
            self.g.text(
                rect(b.x, b.y, b.w - offset, b.h),
                title,
                13.5,
                true,
                color,
                align,
            );
            if selected {
                let x = if key == Sort::Name {
                    b.x + self.g.width(title, 13.5, true) + 10.
                } else {
                    b.r() - 6.
                };
                let y = b.cy();
                let d = if self.v.desc { 1. } else { -1. };
                self.g.line(x, y - d * 5., x, y + d * 5., t.accent, 1.35);
                self.g.path(
                    &[pt(x - 4., y + d), pt(x, y + 5. * d), pt(x + 4., y + d)],
                    t.accent,
                    1.35,
                )
            }
        }
        if spark > 0. {
            let label = match self.v.span {
                60_000 => self.tr("CPU · 近 1 分钟", "CPU · 1 min"),
                900_000 => self.tr("CPU · 近 15 分钟", "CPU · 15 min"),
                _ => self.tr("CPU · 近 1 小时", "CPU · 1 hour"),
            };
            self.g.text(
                rect(mem_end + 22., y, spark - 22., head),
                label,
                13.,
                false,
                t.dim,
                Right,
            );
        }
        self.g
            .line(inner.x, y + head, inner.r(), y + head, t.line, 1.);
        let list = rect(inner.x, y + head + 2., inner.w, r.b() - y - head - 12.);
        self.hits.table = list;
        if rows.is_empty() {
            let idle = f.is_some_and(|f| f.total.count == 0 && !f.error);
            let intro = idle && list.h >= 189.;
            let cy = list.cy() + if intro { 24. } else { 0. };
            if intro {
                for (i, agent) in AGENTS.into_iter().enumerate() {
                    let tile = rect(list.cx() - 85. + i as f32 * 46., cy - 104., 34., 34.);
                    self.g.fill(tile, 9., t.surface.mix(t.text, 0.055));
                    self.g.border(tile, 9., t.line);
                    self.app_mark(tile.inset(5.), agent);
                }
            }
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
                    self.tr("等待 Agent 启动", "Waiting for an agent"),
                    self.tr(
                        "启动 Codex、Claude Code、Cursor 或 OpenCode 后，这里会自动显示进程。",
                        "Launch Codex, Claude Code, Cursor or OpenCode to see its processes here.",
                    ),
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
                rect(list.x, cy - 55., list.w, 32.),
                title,
                19.,
                true,
                t.text,
                Center,
            );
            self.g.text(
                rect(list.x, cy - 19., list.w, 28.),
                msg,
                15.,
                false,
                t.muted,
                Center,
            );
            if idle && self.v.demo.is_none() {
                self.button(
                    rect(list.cx() - 85., cy + 25., 170., 36.),
                    self.tr("查看演示", "Try demo"),
                    '\u{e768}',
                    Action::Demo,
                    false,
                )
            } else if self.v.filter != Filter::All || !self.v.search.is_empty() {
                self.button(
                    rect(list.cx() - 97., cy + 25., 194., 36.),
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
            (list.h / 8.).clamp(28.5, 50.)
        };
        let slots = ((list.h + 0.1) / base).floor().max(1.) as usize;
        let rh = if rows.len() <= slots && rows.len() <= 4 {
            (list.h / rows.len() as f32).min(57.)
        } else {
            (list.h / slots as f32).min(52.)
        };
        self.hits.max_scroll = rows.len().saturating_sub(slots);
        let mut pos = self.v.scroll.min(self.hits.max_scroll);
        if self.v.reveal
            && let Some(i) = rows.iter().position(|row| Some(row.sel) == self.v.selected)
        {
            if i < pos {
                pos = i;
            }
            if i >= pos + slots {
                pos = i + 1 - slots;
            }
        }
        self.hits.scroll = pos;
        let font = if rh < 29. {
            13.5
        } else if rh < 35. {
            14.5
        } else {
            15.5
        };
        for (i, row) in rows.iter().skip(pos).take(slots).enumerate() {
            let row_r = rect(list.x, list.y + i as f32 * rh, list.w - 4., rh);
            let active = self.v.selected == Some(row.sel) && self.v.show_details;
            let sel = Action::Select(row.sel);
            self.zone(row_r, sel);
            if active {
                self.g.fill(row_r, 7., t.selected(t.surface));
                self.g
                    .fill(rect(row_r.x, row_r.y + 1., 4., rh - 2.), 2., t.accent)
            } else if self.hover == Some(Action::RowPeak(row.sel)) {
                self.g.fill(row_r, 7., t.surface.mix(t.text, 0.06));
            } else {
                self.over(row_r, sel)
            }
            let group = row.depth == 0;
            if group && i > 0 {
                self.g
                    .line(row_r.x, row_r.y, row_r.r(), row_r.y, t.line, 0.8)
            }
            let depth = row.depth.min(4);
            let indent = if name_end - name_x < 232. { 20. } else { 24. };
            let axis = name_x + 10.;
            let cx = axis + f32::from(depth) * indent;
            let cy = row_r.cy();
            let icon_x = cx + 12.;
            let mut warning = false;
            let mut caption = row.agent.name();
            if let Selection::Pid(k) = row.sel
                && let Some(p) = f.find(k)
            {
                caption = &p.meta.name;
                warning = p.suspect(f.tick);
                let stroke = t.line.mix(t.muted, 0.24);
                for level in 0..depth {
                    let xx = axis + f32::from(level) * indent;
                    let continued = row.guides & (1 << level) != 0;
                    let leaf = level == depth - 1;
                    if continued || leaf {
                        self.g.line(
                            xx,
                            row_r.y,
                            xx,
                            if continued { row_r.b() } else { cy },
                            stroke,
                            1.,
                        );
                    }
                    if leaf {
                        self.g.line(
                            xx,
                            cy,
                            if row.branches { cx - 9. } else { icon_x - 5. },
                            cy,
                            stroke,
                            1.,
                        );
                    }
                }
                let bounds = rect(icon_x, cy - 10., 20., 20.);
                if warning {
                    self.g.glyph(bounds, '\u{e7ba}', 15., t.warning)
                } else {
                    self.process_mark(bounds, p.meta.mcp, if active { t.text } else { t.muted })
                }
                self.g.text(
                    rect(pid_end - 72., row_r.y, 72., row_r.h),
                    &k.pid.to_string(),
                    font - 1.,
                    false,
                    if active { t.muted } else { t.dim },
                    Right,
                );
            } else {
                self.app_mark(rect(icon_x - 1., cy - 11., 22., 22.), row.agent)
            }
            if row.branches {
                let toggle = Action::Toggle(row.sel);
                let expand = rect(cx - 11., row_r.y, 22., rh);
                self.zone(expand, toggle);
                let hot = self.hover == Some(toggle);
                if hot {
                    self.g
                        .fill(rect(cx - 9., cy - 9., 18., 18.), 4., t.selected(t.surface))
                }
                let pts = if row.expanded {
                    [
                        pt(cx - 4.5, cy - 2.),
                        pt(cx, cy + 2.5),
                        pt(cx + 4.5, cy - 2.),
                    ]
                } else {
                    [
                        pt(cx - 2., cy - 4.5),
                        pt(cx + 2.5, cy),
                        pt(cx - 2., cy + 4.5),
                    ]
                };
                self.g
                    .path(&pts, if hot { t.accent } else { t.muted }, 1.45)
            }
            let c = if warning {
                t.warning
            } else if group || active {
                t.text
            } else {
                t.muted
            };
            let x = icon_x + 29.;
            let colw = name_end - x - 5.;
            if self.hover == Some(sel) && self.g.width(caption, font, group || active) > colw {
                self.clipped_name = Some((rect(x, row_r.y, colw, rh), caption));
            }
            self.g.text(
                rect(x, row_r.y, colw, rh),
                caption,
                font,
                group || active,
                c,
                Left,
            );
            if group {
                let left = x + self.g.width(caption, font, true) + 9.;
                let count = row.usage.count.to_string();
                let chip = rect(left, cy - 9., self.g.width(&count, 12., true) + 13., 18.);
                if chip.r() < name_end - 2. {
                    self.g.fill(chip, 6., t.surface.mix(t.text, 0.075));
                    self.g.text(chip, &count, 12., true, t.muted, Center);
                }
            }
            let number = if group || active { t.text } else { t.muted };
            self.g.text(
                rect(pid_end + 5., row_r.y, cpu_end - pid_end - 5., rh),
                &row.usage.cpu_text(),
                font,
                group || active,
                number,
                Right,
            );
            self.g.text(
                rect(cpu_end + 4., row_r.y, mem_end - cpu_end - 4., rh),
                &row.usage.mem_text(),
                font,
                group || active,
                number,
                Right,
            );
            if spark > 0. {
                let g = rect(mem_end + 28., row_r.y + rh * 0.2, spark - 30., rh * 0.62);
                let p = self.cache.spark(self.v, row.sel);
                let points = p
                    .iter()
                    .map(|(a, b)| pt(g.x + a * g.w, g.b() - b * g.h * 0.92))
                    .collect::<Vec<_>>();
                let color = t.palette[row.agent as usize];
                if points.len() > 1 {
                    let hit = rect(g.x - 8., row_r.y, g.w + 13., rh);
                    let a = Action::RowPeak(row.sel);
                    self.zone(hit, a);
                    if self.hover == Some(a) {
                        self.g.fill(hit.inset(1.), 6., t.surface.mix(color, 0.105));
                        if let Some(peak) = points.iter().max_by(|a, b| b.y.total_cmp(&a.y)) {
                            self.g.circle(peak.x, peak.y, 4.5, t.surface);
                            self.g.circle(peak.x, peak.y, 3., color);
                        }
                    }
                }
                if points.len() > 1 && (self.v.pinned.is_some() || self.hover == Some(Action::Pin))
                {
                    self.g.trace(
                        || vec![points],
                        g,
                        color,
                        1.65,
                        self.cache.spark_layer(i, row.sel),
                    );
                } else {
                    self.g.graph(&points, g, color, 1.65)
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
        let mini = r.h < 270.;
        self.panel(r);
        let x = r.x + PAD;
        let width = r.w - PAD * 2.;
        let head = heading_height(r.h);
        self.g.text(
            rect(x, r.y, width - 40., head),
            self.tr("进程详情", "Details"),
            19.,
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
                36.
            } else if r.h < 360. {
                44.
            } else {
                52.
            },
        );
        let mut state = self.tr("运行中", "Running");
        let mut warn = false;
        let mut values = Vec::new();
        let tile = rect(x, band.y, band.h, band.h);
        let icon = tile.inset(tile.w * 0.16);
        let agent = match sel {
            Selection::Group(a) => a,
            Selection::Pid(k) => f.find(k).unwrap().meta.agent,
        };
        let tint = t.palette[agent as usize];
        self.g.fill(tile, 10., t.surface.mix(tint, 0.09));
        self.g.border(tile, 10., t.surface.mix(tint, 0.19));
        let name;
        match sel {
            Selection::Group(a) => {
                self.app_mark(icon, a);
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
                self.process_mark(icon, p.meta.mcp, tint);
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
        let left = tile.r() + 12.;
        let offset = if mini { 9. } else { 11. };
        self.g.text(
            rect(left, band.cy() - offset - 12., band.r() - left, 24.),
            name,
            if mini || width < 295. { 16.5 } else { 19. },
            true,
            t.text,
            Left,
        );
        let status_y = band.cy() + offset;
        self.g.circle(
            left + 3.5,
            status_y,
            3.5,
            if warn { t.warning } else { t.success },
        );
        self.g.label(
            rect(left + 13., status_y - 10., band.r() - left - 13., 20.),
            state,
            if mini { 13. } else { 14. },
            if warn { t.warning } else { t.muted },
        );
        let line = band.b()
            + if mini {
                6.
            } else if r.h < 360. {
                12.
            } else {
                16.
            };
        self.g.line(x, line, band.r(), line, t.line, 1.);
        values.push((
            if matches!(sel, Selection::Group(_)) {
                "CPU"
            } else {
                self.tr("自身 CPU", "Own CPU")
            },
            u.cpu_text(),
        ));
        values.push((self.tr("专用工作集", "Private WS"), u.mem_text()));
        let height = if mini {
            29.
        } else if r.h < 360. {
            34.
        } else {
            40.
        };
        let action = rect(
            x,
            r.b() - height - if mini { 9. } else { 14. },
            width,
            height,
        );
        if r.h < 245. {
            values.remove(1);
        }
        let pad = if mini { 4. } else { 9. };
        let row_h = (action.y - line - 2. * pad) / values.len() as f32;
        let size = if row_h < 23. { 14. } else { 15. };
        for (i, (k, val)) in values.iter().enumerate() {
            let y = line + pad + i as f32 * row_h;
            let label_w = self.g.width(k, size, false) + 14.;
            if *k == "PID"
                && let Selection::Pid(key) = sel
            {
                let a = Action::CopyPid(key);
                let hit = rect(x - 5., y, width + 10., row_h);
                self.zone(hit, a);
                self.over(hit, a);
                let copied = self.v.notice == Some(Notice::CopiedPid(key.pid));
                let icon_x = band.r() - self.g.width(val, size, true) - 28.;
                self.g.glyph(
                    rect(icon_x, y, 22., row_h),
                    if copied { '\u{e73e}' } else { '\u{e8c8}' },
                    13.,
                    if copied {
                        t.success
                    } else if self.hover == Some(a) {
                        t.accent
                    } else {
                        t.dim
                    },
                );
            }
            self.g.label(rect(x, y, label_w, row_h), k, size, t.muted);
            if i == 0 && matches!(sel, Selection::Pid(_)) {
                let dot = band.r() - self.g.width(val, size, true) - 11.;
                self.g.circle(dot, y + row_h / 2., 3.5, tint);
            }
            self.g.text(
                rect(x + label_w, y, width - label_w, row_h),
                val,
                size,
                true,
                t.text,
                Right,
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
