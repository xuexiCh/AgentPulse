use super::*;

impl Scene<'_, '_> {
    fn item(&mut self, r: Rect, a: Action, s: &str, selected: bool) {
        let t = self.t;
        self.zone(r, a);
        if selected {
            self.g.fill(r, 8., t.selected(t.raised))
        } else if self.hover == Some(a) {
            self.g.fill(r, 8., t.raised.mix(t.text, 0.09))
        }
        let c = if selected { t.accent } else { t.text };
        self.g.text(
            rect(
                r.x + 13.,
                r.y,
                r.w - if matches!(a, Action::Theme(_)) {
                    136.
                } else {
                    50.
                },
                r.h,
            ),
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
    pub(super) fn popup(&mut self, p: Pop) {
        let t = self.t;
        let (title, r) = match p {
            Pop::Theme => {
                let h = 52. + self.v.themes.len() as f32 * 45.;
                (
                    self.tr("主题", "Theme"),
                    rect(13., self.h - h - 121., 288., h),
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
                rect(self.w - 540., BAR + 10., 389., 328.),
            ),
        };
        self.hits.zones.clear();
        self.hits.popup = Some(r);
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
        let item = |i: usize| rect(r.x + 7., r.y + 44. + i as f32 * 45., r.w - 14., 42.);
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
                    for (k, c) in theme.palette.iter().enumerate() {
                        self.g.fill(
                            rect(b.r() - 116. + k as f32 * 17., b.cy() - 8., 14., 16.),
                            3.,
                            *c,
                        );
                    }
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
                    } else {
                        self.item(item(i), a, s, on)
                    }
                }
            }
            Pop::Help => {
                for (i, (s, key)) in [
                    (self.tr("搜索进程", "Search"), "Ctrl + K"),
                    (self.tr("进入回溯或返回实时", "Pause or go live"), "Space"),
                    (self.tr("前后移动一个采样点", "Step one sample"), "←   →"),
                    (self.tr("定位进程峰值", "Jump to peak"), "P"),
                    (self.tr("切换主题", "Themes"), "Ctrl + T"),
                    (self.tr("切换中英文", "Language"), "Ctrl + L"),
                    (self.tr("显示或隐藏演示模式", "Toggle demo"), "Ctrl + D"),
                ]
                .iter()
                .enumerate()
                {
                    let b = rect(r.x + 20., r.y + 43. + i as f32 * 36., r.w - 40., 34.);
                    self.g.label(b, s, 15., t.text);
                    self.g.text(b, key, 14., true, t.accent, Right)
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
