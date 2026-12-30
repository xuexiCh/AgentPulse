use super::*;

impl Scene<'_, '_> {
    pub(super) fn hint(&mut self, content_top: f32) {
        if let Some((r, name)) = self.clipped_name {
            let width = (self.g.width(name, 14., false) + 24.).min(self.w - self.nav - PAD * 2.);
            let left = (r.x - 10.).min(self.w - PAD - width);
            let bubble = rect(left, r.y - 35., width, 30.);
            self.g.fill(bubble, 7., self.t.text);
            self.g
                .text(bubble.inset(3.), name, 14., false, self.t.bg, Center);
            return;
        }
        let Some(action) = self.hover else { return };
        let Some((r, _)) = self.hits.zones.iter().find(|(_, a)| *a == action).copied() else {
            return;
        };
        let label = match action {
            Action::Page(page) if self.compact => page.label(self.v.zh()),
            Action::CollapseNav(true) => self.tr("收起侧栏", "Collapse sidebar"),
            Action::CollapseNav(false) => self.tr("展开侧栏", "Expand sidebar"),
            Action::Popup(Pop::Theme) => self.tr("切换主题  ·  Ctrl T", "Themes  ·  Ctrl T"),
            Action::Popup(Pop::Settings) if self.compact => self.tr("设置", "Settings"),
            Action::Popup(Pop::Help) => self.tr("快捷键  ·  F1", "Shortcuts  ·  F1"),
            Action::Demo if self.v.demo.is_some() => self.tr(
                "切换到本机监控  ·  Ctrl D",
                "Monitor local processes  ·  Ctrl D",
            ),
            Action::Demo => self.tr("查看演示  ·  Ctrl D", "Try demo  ·  Ctrl D"),
            Action::Tray => self.tr("收起到托盘", "Hide in tray"),
            Action::Minimize if self.v.prefs.minimize_to_tray => {
                self.tr("最小化到托盘", "Minimize to tray")
            }
            Action::Minimize => self.tr("最小化", "Minimize"),
            Action::Maximize if self.v.maximized => self.tr("还原窗口", "Restore window"),
            Action::Maximize => self.tr("最大化", "Maximize"),
            Action::Close => self.tr("退出 AgentPulse", "Quit AgentPulse"),
            Action::AllBranches
                if AGENTS
                    .iter()
                    .all(|a| self.v.expanded.contains(&Selection::Group(*a))) =>
            {
                self.tr("全部收起", "Collapse all")
            }
            Action::AllBranches => self.tr("全部展开", "Expand all"),
            Action::Peak => self.tr("定位 CPU 峰值  ·  P", "Jump to CPU peak  ·  P"),
            Action::TotalPeak => self.tr("定位总峰值  ·  Ctrl P", "Overall peak  ·  Ctrl P"),
            Action::RowPeak(_) => self.tr("定位这一行的峰值", "Jump to this row’s peak"),
            Action::CopyPid(_) => self.tr("复制 PID  ·  Ctrl C", "Copy PID  ·  Ctrl C"),
            Action::Step(-1) => self.tr("上一个采样点  ·  ←", "Previous sample  ·  ←"),
            Action::Step(_) => self.tr("下一个采样点  ·  →", "Next sample  ·  →"),
            Action::Back => match self.v.back.as_ref().map(|b| b.kind) {
                Some(Jump::Search) => {
                    self.tr("返回搜索结果  ·  Esc", "Back to search results  ·  Esc")
                }
                Some(Jump::Zoom) => self.tr("返回缩放前  ·  Esc", "Undo zoom  ·  Esc"),
                _ => self.tr("返回跳转前的位置  ·  Esc", "Back to previous view  ·  Esc"),
            },
            _ => return,
        };
        let width = self.g.width(label, 13.5, false) + 24.;
        let (x, y) = if r.x < self.nav {
            (self.nav + PAD, r.cy() - 15.)
        } else {
            (
                (r.cx() - width / 2.).clamp(8., self.w - width - 8.),
                if r.y >= content_top {
                    r.y - 38.
                } else if r.y >= BAR {
                    r.b() + 7.
                } else {
                    BAR + 5.
                },
            )
        };
        let bubble = rect(x, y, width, 30.);
        // A hint over the retained header would blend its rounded edge into
        // the preceding paint. Repaint the shell for those hints only.
        if bubble.y < content_top {
            self.cache.shell = None;
        }
        self.g.fill(bubble, 7., self.t.text);
        self.g.text(bubble, label, 13.5, false, self.t.bg, Center);
    }
    fn item(&mut self, r: Rect, a: Action, s: &str, selected: bool) {
        let t = self.t;
        self.zone(r, a);
        if selected {
            self.g.fill(r, 8., t.selected(t.raised))
        } else if self.hover == Some(a) {
            self.g.fill(r, 8., t.raised.mix(t.text, 0.09))
        }
        let c = if selected { t.accent } else { t.text };
        let mut left = r.x + 13.;
        if let Action::Theme(i) = a {
            let palette = &self.v.themes[i];
            let p = rect(r.x + 9., r.cy() - 17., 61., 34.);
            self.g.fill(p, 5., palette.bg);
            self.g.border(p, 5., t.line.mix(t.text, 0.24));
            self.g
                .fill(rect(p.x + 3., p.y + 3., 9., 28.), 2., palette.surface);
            self.g
                .fill(rect(p.x + 5., p.y + 8., 5., 3.), 1., palette.accent);
            self.g
                .fill(rect(p.x + 14., p.y + 3., 28., 17.), 2., palette.surface);
            self.g
                .fill(rect(p.x + 44., p.y + 3., 14., 17.), 2., palette.surface);
            self.g.path(
                &[
                    pt(p.x + 16., p.y + 15.),
                    pt(p.x + 22., p.y + 12.),
                    pt(p.x + 27., p.y + 14.),
                    pt(p.x + 32., p.y + 7.),
                    pt(p.x + 35., p.y + 13.),
                    pt(p.x + 40., p.y + 12.),
                ],
                palette.accent,
                1.35,
            );
            for (j, col) in palette.palette.iter().enumerate() {
                self.g.arc(
                    pt(p.x + 51., p.y + 11.5),
                    4.5,
                    j as f32 * 0.25,
                    j as f32 * 0.25 + 0.235,
                    *col,
                    1.8,
                );
                self.g.fill(
                    rect(p.x + 14. + j as f32 * 11.5, p.y + 23., 9., 6.),
                    1.5,
                    *col,
                );
            }
            left = p.r() + 14.;
        }
        self.g.text(
            rect(left, r.y, r.r() - left - 40., r.h),
            s,
            15.,
            selected,
            c,
            Left,
        );
        if selected {
            self.g
                .glyph(rect(r.r() - 42., r.y, 34., r.h), '\u{e73e}', 15., c)
        }
    }
    fn switch(&mut self, r: Rect, a: Action, text: &str, on: bool) {
        let t = self.t;
        self.zone(r, a);
        self.over(r, a);
        self.g
            .label(rect(r.x + 13., r.y, r.w - 75., r.h), text, 15., t.text);
        let track = rect(r.r() - 50., r.cy() - 10., 36., 20.);
        self.g.fill(
            track,
            10.,
            if on {
                t.accent
            } else {
                t.raised.mix(t.muted, 0.24)
            },
        );
        if !on {
            self.g.border(track, 10., t.raised.mix(t.muted, 0.62))
        }
        self.g.circle(
            if on { track.r() - 10. } else { track.x + 10. },
            track.cy(),
            6.5,
            if on { t.on_accent } else { t.muted },
        );
    }
    pub(super) fn popup(&mut self, p: Pop) {
        let t = self.t;
        let (title, r) = match p {
            Pop::Theme => {
                let h = 52. + self.v.themes.len() as f32 * 56.;
                (
                    self.tr("主题  ·  悬停预览", "Theme  ·  Hover to preview"),
                    rect(13., self.h - h - 121., 314., h),
                )
            }
            Pop::Filter => {
                let b = self
                    .hits
                    .zones
                    .iter()
                    .find(|(_, a)| *a == Action::Popup(p))
                    .map(|(r, _)| *r)
                    .unwrap_or_default();
                (
                    self.tr("筛选进程", "Filter processes"),
                    rect(b.r() - 227., (b.b() + 6.).min(self.h - 246.), 227., 230.),
                )
            }
            Pop::Settings => (
                self.tr("设置", "Settings"),
                rect(14., self.h - 389., 342., 320.),
            ),
            Pop::ConfirmDemo | Pop::ConfirmLabels => (
                self.tr("清除本次记录？", "Clear this session?"),
                rect(self.w / 2. - 226., self.h / 2. - 88., 452., 176.),
            ),
            Pop::Help => (
                self.tr("操作提示", "Quick help"),
                rect(self.w - 578., BAR + 10., 430., 500.),
            ),
        };
        self.hits.zones.clear();
        self.hits.popup = Some(r);
        if matches!(p, Pop::ConfirmDemo | Pop::ConfirmLabels) {
            self.g.dim(rect(0., 0., self.w, self.h));
        }
        self.g.fill(r.inset(-3.), 17., t.bg.mix(t.line, 0.25));
        self.g.fill(r, 14., t.raised);
        self.g.border(r, 14., t.line.mix(t.text, 0.22));
        self.g.text(
            rect(r.x + 19., r.y + 6., r.w - 75., 34.),
            title,
            16.,
            true,
            t.text,
            Left,
        );
        self.ic(
            rect(r.r() - 43., r.y + 6., 31., 31.),
            '\u{e711}',
            Action::ClosePopup,
        );
        let row = if p == Pop::Theme { 56. } else { 45. };
        let item = |i: usize| rect(r.x + 7., r.y + 44. + i as f32 * row, r.w - 14., row - 3.);
        match p {
            Pop::ConfirmDemo | Pop::ConfirmLabels => {
                let demo = p == Pop::ConfirmDemo;
                let line = if demo {
                    self.tr(
                        "进入演示模式将暂停本机采样。",
                        "Demo mode stops live sampling.",
                    )
                } else {
                    self.tr(
                        "更改标签识别将重新开始采样。",
                        "Changing label detection restarts sampling.",
                    )
                };
                let line2 = self.tr(
                    "已有的本机记录将被清空，无法恢复。",
                    "The local timeline will be cleared permanently.",
                );
                self.g.label(
                    rect(r.x + 20., r.y + 46., r.w - 40., 26.),
                    line,
                    15.,
                    t.text,
                );
                self.g.label(
                    rect(r.x + 20., r.y + 76., r.w - 40., 26.),
                    line2,
                    15.,
                    t.muted,
                );
                self.button(
                    rect(r.r() - 281., r.b() - 54., 112., 36.),
                    self.tr("取消", "Cancel"),
                    '\u{e711}',
                    Action::ClosePopup,
                    false,
                );
                self.button(
                    rect(r.r() - 156., r.b() - 54., 137., 36.),
                    self.tr("继续", "Continue"),
                    '\u{e73e}',
                    if demo { Action::Demo } else { Action::Labels },
                    true,
                );
            }
            Pop::Theme => {
                for (i, theme) in self.v.themes.iter().enumerate() {
                    let b = item(i);
                    self.item(
                        b,
                        Action::Theme(i),
                        theme.name(self.v.zh()),
                        i == self.v.current,
                    );
                }
            }
            Pop::Filter => {
                for (i, filter) in [Filter::All, Filter::Mcp, Filter::Heavy, Filter::Lost]
                    .into_iter()
                    .enumerate()
                {
                    self.item(
                        item(i),
                        Action::Filter(filter),
                        filter.label(self.v.zh()),
                        filter == self.v.filter,
                    );
                }
            }
            Pop::Settings => {
                let pref = &self.v.prefs;
                for (i, (s, on, a)) in [
                    (
                        self.tr("界面语言  ·  English", "Language  ·  简体中文"),
                        false,
                        Action::Language,
                    ),
                    (
                        self.tr("识别 MCP 与项目标签", "Identify MCP and projects"),
                        pref.labels,
                        Action::Labels,
                    ),
                    (
                        self.tr("最小化到托盘", "Minimize to tray"),
                        pref.minimize_to_tray,
                        Action::MinTray,
                    ),
                    (
                        self.tr("紧凑进程列表", "Compact rows"),
                        pref.compact,
                        Action::Compact,
                    ),
                    (
                        self.tr("使用模拟数据", "Use demo data"),
                        self.v.demo.is_some(),
                        Action::Demo,
                    ),
                    (
                        self.tr("退出 AgentPulse", "Quit AgentPulse"),
                        false,
                        Action::Quit,
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    if self.v.labels_locked && a == Action::Labels {
                        let b = item(i);
                        self.g.label(
                            rect(b.x + 13., b.y, b.w - 23., b.h),
                            self.tr(
                                "标签已停用  ·  --no-labels",
                                "Labels disabled  ·  --no-labels",
                            ),
                            15.,
                            t.dim,
                        );
                    } else if matches!(
                        a,
                        Action::Labels | Action::MinTray | Action::Compact | Action::Demo
                    ) {
                        self.switch(item(i), a, s, on)
                    } else {
                        let b = item(i);
                        self.item(b, a, s, false);
                        let icon = if a == Action::Quit {
                            '\u{e7e8}'
                        } else {
                            '\u{e774}'
                        };
                        self.g
                            .glyph(rect(b.r() - 49., b.y, 34., b.h), icon, 16., t.muted);
                    }
                }
            }
            Pop::Help => {
                for (i, (s, key)) in [
                    (
                        self.tr("搜索进程或 PID", "Find a process or PID"),
                        "Ctrl + K / Ctrl + F",
                    ),
                    (
                        self.tr("选择进程或搜索结果", "Select row or match"),
                        "↑   ↓",
                    ),
                    (
                        self.tr("定位搜索结果或展开分组", "Reveal result or expand group"),
                        "Enter",
                    ),
                    (
                        self.tr("复制选中进程的 PID", "Copy the selected PID"),
                        "Ctrl + C",
                    ),
                    (self.tr("进入回溯或返回实时", "Pause or go live"), "Space"),
                    (self.tr("前后移动一个采样点", "Step one sample"), "←   →"),
                    (self.tr("定位进程峰值", "Jump to peak"), "P"),
                    (
                        self.tr("定位总峰值与最高占用进程", "Top process at overall peak"),
                        "Ctrl + P",
                    ),
                    (
                        self.tr("在时间轴上缩放", "Zoom over the timeline"),
                        self.tr("滚轮", "Wheel"),
                    ),
                    (
                        self.tr("退出搜索或返回跳转前", "Clear search or go back"),
                        "Esc",
                    ),
                    (self.tr("切换主题", "Themes"), "Ctrl + T"),
                    (self.tr("切换中英文", "Language"), "Ctrl + L"),
                    (self.tr("显示或隐藏演示模式", "Toggle demo"), "Ctrl + D"),
                ]
                .iter()
                .enumerate()
                {
                    let b = rect(r.x + 20., r.y + 43. + i as f32 * 32., r.w - 40., 31.);
                    self.g.label(b, s, 15., t.text);
                    let width = self.g.width(key, 12.5, true) + 18.;
                    self.keycap(rect(b.r() - width, b.cy() - 11., width, 22.), key)
                }
                self.g.label(
                    rect(r.x + 18., r.b() - 32., r.w - 30., 24.),
                    concat!(
                        "AgentPulse   ·   v",
                        env!("CARGO_PKG_VERSION"),
                        "   ·   MIT"
                    ),
                    13.,
                    t.dim,
                );
            }
        }
    }
}
