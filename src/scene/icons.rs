//! Small glyphs use the same 24-unit grid at every display scale.
use super::*;

impl Scene<'_, '_> {
    pub(super) fn nav_icon(&self, r: Rect, page: Page, c: Color) {
        let g = &self.g;
        let p = |x: f32, y: f32| pt(r.cx() + x - 12., r.cy() + y - 12.);
        let line = |a: Point, b: Point| g.line(a.x, a.y, b.x, b.y, c, 1.7);
        match page {
            Page::Overview => {
                for (x, y) in [(3., 3.), (13.5, 3.), (3., 13.5), (13.5, 13.5)] {
                    let at = p(x, y);
                    g.border_stroke(rect(at.x, at.y, 7.5, 7.5), 2., c, 1.6);
                }
            }
            Page::Processes => {
                g.path(
                    &[
                        p(2.5, 7.),
                        p(12., 2.5),
                        p(21.5, 7.),
                        p(12., 11.5),
                        p(2.5, 7.),
                    ],
                    c,
                    1.65,
                );
                for y in [12., 17.] {
                    g.path(&[p(2.5, y), p(12., y + 4.5), p(21.5, y)], c, 1.7)
                }
            }
            Page::Mcp => {
                line(p(12., 8.), p(12., 12.));
                g.path(&[p(5., 16.), p(5., 12.), p(19., 12.), p(19., 16.)], c, 1.6);
                for (x, y) in [(12., 5.), (5., 19.), (19., 19.)] {
                    g.arc(p(x, y), 3., 0., 1., c, 1.65)
                }
            }
            Page::History => {
                g.arc(p(12., 12.), 9., -0.13, 0.7, c, 1.7);
                g.path(&[p(4., 2.5), p(4., 7.), p(8.5, 7.)], c, 1.7);
                g.path(&[p(12., 6.5), p(12., 12.), p(16., 14.5)], c, 1.65);
            }
            Page::Diagnostics => {
                g.path(
                    &[
                        p(1.5, 12.),
                        p(6.5, 12.),
                        p(10., 4.),
                        p(14., 20.),
                        p(17.8, 12.),
                        p(22.5, 12.),
                    ],
                    c,
                    1.7,
                );
            }
        }
    }

    pub(super) fn app_mark(&self, r: Rect, agent: Agent) {
        let g = &self.g;
        let t = self.t;
        let k = r.w.min(r.h) / 24.;
        let p = |x: f32, y: f32| pt(r.cx() + x * k, r.cy() + y * k);
        match agent {
            Agent::Codex => {
                let c = if t.light {
                    Color(0x116acc)
                } else {
                    Color(0x72bdff)
                };
                let path = [
                    (-6., 7.),
                    (-8.5, 6.4),
                    (-10., 4.7),
                    (-10.5, 2.3),
                    (-9.7, 0.),
                    (-7.7, -1.4),
                    (-6.4, -1.6),
                    (-5.8, -4.4),
                    (-4., -6.5),
                    (-1., -7.9),
                    (2., -7.7),
                    (4.3, -6.6),
                    (6.1, -4.4),
                    (6.6, -2.6),
                    (9., -1.),
                    (10.2, 1.),
                    (10.3, 3.4),
                    (9.1, 5.5),
                    (7., 6.8),
                    (5., 7.),
                    (-6., 7.),
                ];
                g.path(&path.map(|(x, y)| p(x, y)), c, 1.7 * k);
                g.path(&[p(-4., -2.), p(-1.4, 0.7), p(-4., 3.4)], c, 1.5 * k);
                g.path(&[p(0., 3.), p(4.5, 3.)], c, 1.6 * k);
            }
            Agent::Claude => {
                for i in 0..6 {
                    let angle = i as f32 * std::f32::consts::PI / 6. + 0.1;
                    let (y, x) = angle.sin_cos();
                    let (a, b) = (p(-9.6 * x, -9.6 * y), p(9.6 * x, 9.6 * y));
                    let c = if t.light {
                        Color(0xbd532e)
                    } else {
                        Color(0xf28e61)
                    };
                    g.line(a.x, a.y, b.x, b.y, c, 2.55 * k);
                    for end in [a, b] {
                        g.circle(end.x, end.y, 1.25 * k, c)
                    }
                }
            }
            Agent::Cursor => {
                let l = p(-9., -5.);
                let h = p(0., -10.3);
                let rr = p(9., -5.);
                let m = p(0., 0.2);
                let bot = p(0., 10.4);
                g.polygon(&[l, h, rr, m], t.text);
                g.polygon(&[l, m, bot, p(-9., 5.)], t.text.mix(t.surface, 0.37));
                g.polygon(&[m, rr, p(9., 5.), bot], t.text.mix(t.surface, 0.78));
                g.path(&[h, rr, p(9., 5.), bot, p(-9., 5.), l, h], t.text, 1.35 * k);
            }
            Agent::OpenCode => {
                let a = p(-8.5, -9.5);
                g.fill(rect(a.x, a.y, 17. * k, 19. * k), k, t.text);
                let a = p(-4.5, -5.5);
                g.fill(rect(a.x, a.y, 9. * k, 11. * k), 0., t.surface);
                g.fill(rect(a.x, a.y, 9. * k, 3.5 * k), 0., t.dim);
            }
        }
    }

    pub(super) fn process_mark(&self, r: Rect, terminal: bool, c: Color) {
        let k = r.w.min(r.h) / 24.;
        let (x, y) = (r.cx(), r.cy());
        let p = |dx: f32, dy: f32| pt(x + k * dx, y + k * dy);
        self.g.border_stroke(
            rect(x - 10. * k, y - 8. * k, 20. * k, 16. * k),
            3. * k,
            c,
            (1.6 * k).max(1.25),
        );
        if terminal {
            self.g
                .path(&[p(-6., -3.5), p(-2., 0.), p(-6., 3.5)], c, 1.75 * k);
            self.g
                .line(x, y + 3. * k, x + 6. * k, y + 3. * k, c, 1.75 * k)
        } else {
            self.g
                .line(x - 9. * k, y - 3.5 * k, x + 9. * k, y - 3.5 * k, c, 1.5 * k);
            for dx in [-6., -3.] {
                self.g.circle(x + dx * k, y - 5.8 * k, k * 0.8, c);
            }
        }
    }
}
