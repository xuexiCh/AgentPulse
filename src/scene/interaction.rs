use super::*;

impl Scene<'_, '_> {
    pub(super) fn search_text(&mut self, area: Rect) {
        let t = self.t;
        let text = &self.v.search;
        let caret = if self.v.searching {
            self.v.edit.caret
        } else {
            0
        };
        let limit = area.w - 5.;
        // Use the same DirectWrite advances for selection, clicks and drawing.
        let stops: Vec<_> = text
            .char_indices()
            .map(|(i, _)| i)
            .chain([text.len()])
            .collect();
        let start = stops
            .partition_point(|&i| i < caret && self.g.width(&text[i..caret], 15., false) > limit);
        let start = stops[start];
        let mut right = start;
        for &idx in stops.iter().filter(|&&i| i >= start) {
            let x = self.g.width(&text[start..idx], 15., false);
            if x > limit {
                break;
            }
            self.hits.text_stops.push((area.x + x, idx));
            right = idx;
        }
        if self.v.searching {
            let start_x = |offset: usize| {
                self.hits
                    .text_stops
                    .iter()
                    .find(|(_, i)| *i == offset)
                    .map_or(area.x, |(x, _)| *x)
            };
            let selection = self.v.edit.range();
            let lo = start_x(selection.start.clamp(start, right));
            let hi = start_x(selection.end.clamp(start, right));
            if hi > lo {
                self.g.fill(
                    rect(lo, area.cy() - 10., hi - lo, 21.),
                    3.,
                    t.surface.mix(t.accent, 0.28),
                );
            }
            let x = start_x(caret) + 0.5;
            self.g
                .line(x, area.cy() - 9., x, area.cy() + 9., t.accent, 1.3);
            self.g.label(area, &text[start..right], 15., t.text);
        } else {
            self.g.label(area, text, 15., t.text);
        }
    }

    pub(super) fn time_controls(&mut self, clock: Rect, limit: f32) {
        let t = self.t;
        let mut x = clock.r() + 7.;
        let top = clock.y - 1.;
        let back = self.v.back.is_some();
        if self.v.pinned.is_some()
            && self.v.history.len() > 1
            && x + 68. + if back { 42. } else { 0. } <= limit
        {
            let pair = rect(x, top, 68., 32.);
            self.g.fill(pair, 10., t.surface);
            self.g.border(pair, 10., t.line);
            self.g
                .line(pair.cx(), top + 8., pair.cx(), top + 24., t.line, 1.);
            for delta in [-1, 1] {
                let b = rect(x + if delta > 0 { 34. } else { 0. }, top, 34., 32.);
                let act = Action::Step(delta);
                self.zone(b, act);
                self.over(b.inset(2.), act);
                let d = delta as f32 * 2.4;
                self.g.path(
                    &[
                        pt(b.cx() - d, b.cy() - 5.),
                        pt(b.cx() + d, b.cy()),
                        pt(b.cx() - d, b.cy() + 5.),
                    ],
                    if self.hover == Some(act) {
                        t.accent
                    } else {
                        t.muted
                    },
                    1.6,
                );
            }
            x += 76.;
        }
        if back {
            let wide = x + 86. <= limit;
            let b = rect(x, top, if wide { 85. } else { 32. }, 32.);
            self.zone(b, Action::Back);
            self.g.fill(
                b,
                9.,
                if self.hover == Some(Action::Back) {
                    t.surface.mix(t.accent, 0.20)
                } else {
                    t.selected(t.surface)
                },
            );
            self.g
                .glyph(rect(b.x + 2., b.y, 28., b.h), '\u{e7a7}', 14., t.accent);
            if wide {
                self.g.text(
                    rect(b.x + 30., b.y, 49., b.h),
                    self.tr("返回", "Back"),
                    14.,
                    true,
                    t.accent,
                    Center,
                )
            }
        }
    }

    pub(super) fn context_message(&self, rows: &[Row]) -> Option<(String, Color)> {
        let t = self.t;
        if let Some(n) = self.v.notice {
            return Some(match n {
                Notice::Peak { total } => {
                    let f = self.v.frame()?;
                    let sel = self.v.selected?;
                    let name = match sel {
                        Selection::Pid(k) => f.find(k)?.meta.name.as_str(),
                        Selection::Group(agent) => agent.name(),
                    };
                    let at = clock_string(f.clock, true);
                    let usage = f.usage(sel)?.cpu_text();
                    let message = if total {
                        let peak = f.total.cpu_text();
                        if self.v.zh() {
                            format!("{at}   总峰值 {peak}   ·   占用最高  {name}  {usage}")
                        } else {
                            format!("{at}   Total peak {peak}   ·   Top  {name}  {usage}")
                        }
                    } else if self.v.zh() {
                        format!("{at}   {name}  的 CPU 峰值为 {usage}")
                    } else {
                        format!("{at}   {name}  peaked at {usage}")
                    };
                    (message, t.success)
                }
                Notice::CopiedPid(pid) => (
                    if self.v.zh() {
                        format!("已复制 PID  {pid}")
                    } else {
                        format!("Copied PID  {pid}")
                    },
                    t.success,
                ),
                Notice::CopiedText => (
                    self.tr("已复制所选文字", "Selection copied").into(),
                    t.success,
                ),
                Notice::ClipboardFailed => (
                    self.tr("剪贴板不可用，请重试", "Clipboard unavailable. Try again.")
                        .into(),
                    t.warning,
                ),
                Notice::NoReading => (
                    self.tr(
                        "当前时段没有可用的 CPU 读数",
                        "No CPU samples in this range",
                    )
                    .into(),
                    t.warning,
                ),
                Notice::NoMatch => (
                    self.tr(
                        "没有匹配的进程，请修改关键词",
                        "No matching processes. Edit your search.",
                    )
                    .into(),
                    t.warning,
                ),
            });
        }
        if self.v.searching {
            let matches = rows
                .iter()
                .filter(|r| matches!(r.sel, Selection::Pid(_)))
                .count();
            let hint = if self.v.search.trim().is_empty() {
                self.tr(
                    "可粘贴 PID 或进程名   ·   Esc 退出搜索",
                    "Paste a PID or name   ·   Esc to cancel",
                )
                .to_owned()
            } else if matches == 0 {
                self.tr(
                    "没有匹配的进程   ·   Esc 清空搜索",
                    "No results   ·   Esc to clear",
                )
                .to_owned()
            } else if self.v.zh() {
                format!("{matches} 个匹配进程   ·   ↑ ↓ 选择   ·   Enter 在树中定位")
            } else {
                format!("{matches} found   ·   ↑ ↓ Select   ·   Enter to reveal in tree")
            };
            return Some((hint, t.accent));
        }
        let hint = match self.hover {
            Some(Action::Pin) => self.tr(
                "拖动查看快照   ·   滚轮缩放   ·   空格暂停或继续",
                "Drag to inspect   ·   Wheel to zoom   ·   Space to pause or resume",
            ),
            Some(Action::RowPeak(_)) => self.tr(
                "点击趋势图，跳到这一行的 CPU 峰值",
                "Click a trend to jump to this row’s CPU peak",
            ),
            Some(Action::TotalPeak) => self.tr(
                "查看总 CPU 峰值时，占用最高的进程",
                "Find the top process at the overall CPU peak",
            ),
            _ => return None,
        };
        Some((hint.to_owned(), t.accent))
    }
}
