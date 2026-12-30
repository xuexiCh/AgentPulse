//! Direct2D drawing vocabulary shared by the HWND and the synthetic demo capture.
//! Coordinates are device-independent pixels. COM resources stay on the UI thread.
use crate::theme::Color;
use std::{collections::HashMap, f32::consts::TAU};
use windows::{
    Win32::{
        Foundation::HWND,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        },
    },
    core::{ComInterface, Result, w},
};
pub type Point = D2D_POINT_2F;
pub fn pt(x: f32, y: f32) -> Point {
    Point { x, y }
}
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect {
        x,
        y,
        w: w.max(0.),
        h: h.max(0.),
    }
}
impl Rect {
    pub fn r(self) -> f32 {
        self.x + self.w
    }
    pub fn b(self) -> f32 {
        self.y + self.h
    }
    pub fn cx(self) -> f32 {
        self.x + self.w / 2.
    }
    pub fn cy(self) -> f32 {
        self.y + self.h / 2.
    }
    pub fn inset(self, a: f32) -> Self {
        rect(self.x + a, self.y + a, self.w - 2. * a, self.h - 2. * a)
    }
    pub fn contains(self, p: Point) -> bool {
        p.x >= self.x && p.y >= self.y && p.x < self.r() && p.y < self.b()
    }
    fn raw(self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.x,
            top: self.y,
            right: self.r(),
            bottom: self.b(),
        }
    }
    fn rounded(self, r: f32) -> D2D1_ROUNDED_RECT {
        D2D1_ROUNDED_RECT {
            rect: self.raw(),
            radiusX: r,
            radiusY: r,
        }
    }
}
fn rgba(c: Color, a: f32) -> D2D1_COLOR_F {
    let [r, g, b] = c.rgb();
    D2D1_COLOR_F { r, g, b, a }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    Center,
    Right,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Face {
    size: u16,
    bold: bool,
    icon: bool,
    align: Align,
}
#[derive(Hash, PartialEq, Eq)]
struct LayoutId {
    face: Face,
    text: String,
    w: u16,
    h: u16,
}

pub struct Renderer {
    pub factory: ID2D1Factory,
    write: IDWriteFactory,
    formats: HashMap<Face, IDWriteTextFormat>,
    layouts: HashMap<LayoutId, IDWriteTextLayout>,
    previous: HashMap<LayoutId, IDWriteTextLayout>,
}
impl Renderer {
    pub fn new() -> Result<Self> {
        // SAFETY: The owner is the window's COM apartment.
        unsafe {
            Ok(Self {
                factory: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                formats: HashMap::new(),
                layouts: HashMap::new(),
                previous: HashMap::new(),
            })
        }
    }
    pub fn target(
        &self,
        window: HWND,
        width: u32,
        height: u32,
        dpi: f32,
        software: bool,
    ) -> Result<ID2D1HwndRenderTarget> {
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: if software {
                D2D1_RENDER_TARGET_TYPE_SOFTWARE
            } else {
                D2D1_RENDER_TARGET_TYPE_DEFAULT
            },
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpiX: dpi,
            dpiY: dpi,
            ..Default::default()
        };
        let h = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd: window,
            pixelSize: D2D_SIZE_U { width, height },
            presentOptions: D2D1_PRESENT_OPTIONS_RETAIN_CONTENTS,
        };
        unsafe { self.factory.CreateHwndRenderTarget(&props, &h) }
    }
    fn format(&mut self, f: Face) -> Result<IDWriteTextFormat> {
        if let Some(x) = self.formats.get(&f) {
            return Ok(x.clone());
        }
        let family = if f.icon {
            w!("Segoe MDL2 Assets")
        } else {
            w!("Segoe UI")
        };
        let weight = if f.bold {
            DWRITE_FONT_WEIGHT_SEMI_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        unsafe {
            let fmt = self.write.CreateTextFormat(
                family,
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                f.size as f32 / 2.,
                w!("zh-CN"),
            )?;
            fmt.SetTextAlignment(match f.align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            if !f.icon {
                let ellipsis = self.write.CreateEllipsisTrimmingSign(&fmt)?;
                let trim = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                };
                fmt.SetTrimming(&trim, &ellipsis)?;
            }
            self.formats.insert(f, fmt.clone());
            Ok(fmt)
        }
    }
    fn layout(&mut self, s: &str, f: Face, r: Rect) -> Result<IDWriteTextLayout> {
        let id = LayoutId {
            face: f,
            text: s.into(),
            w: r.w.round().max(1.) as u16,
            h: r.h.round().max(1.) as u16,
        };
        if let Some(l) = self.layouts.get(&id) {
            return Ok(l.clone());
        }
        // Keep the same upper bound of 768 layouts but rotate in halves.
        // Constant labels stay hot as live CPU/time strings turn over.
        let layout = if let Some(l) = self.previous.remove(&id) {
            l
        } else {
            let font = self.format(f)?;
            let buf: Vec<_> = s.encode_utf16().collect();
            unsafe {
                self.write
                    .CreateTextLayout(&buf, &font, id.w as f32, id.h as f32)?
            }
        };
        if self.layouts.len() >= 384 {
            self.previous.clear();
            std::mem::swap(&mut self.previous, &mut self.layouts);
        }
        self.layouts.insert(id, layout.clone());
        Ok(layout)
    }
}
/// A single transparent plot layer. The cursor, labels, and per-PID readings
/// remain dynamic. Reuse the layer when pinned or previewing the same samples.
pub struct PlotLayer {
    rect: Rect,
    color: Color,
    dpi: f32,
    image: ID2D1Bitmap,
}
pub struct Canvas<'a> {
    pub target: &'a ID2D1RenderTarget,
    store: &'a mut Renderer,
    solid: ID2D1SolidColorBrush,
}
impl<'a> Canvas<'a> {
    pub fn new(target: &'a ID2D1RenderTarget, store: &'a mut Renderer) -> Result<Self> {
        let solid = unsafe { target.CreateSolidColorBrush(&rgba(Color(0), 1.), None)? };
        Ok(Self {
            target,
            store,
            solid,
        })
    }
    fn brush(&self, c: Color) -> &ID2D1SolidColorBrush {
        unsafe { self.solid.SetColor(&rgba(c, 1.)) };
        &self.solid
    }
    pub fn clear(&self, c: Color) {
        unsafe { self.target.Clear(Some(&rgba(c, 1.))) }
    }
    pub fn dim(&self, r: Rect) {
        // All other primitives reset the shared brush through brush().
        unsafe {
            self.solid.SetColor(&rgba(Color(0), 0.42));
            self.target.FillRectangle(&r.raw(), &self.solid);
        }
    }
    pub fn fill(&self, r: Rect, radius: f32, c: Color) {
        unsafe {
            if radius > 0. {
                self.target
                    .FillRoundedRectangle(&r.rounded(radius), self.brush(c))
            } else {
                self.target.FillRectangle(&r.raw(), self.brush(c))
            }
        }
    }
    pub fn border(&self, r: Rect, radius: f32, c: Color) {
        self.border_stroke(r, radius, c, 1.);
    }
    pub fn border_stroke(&self, r: Rect, radius: f32, c: Color, width: f32) {
        unsafe {
            self.target.DrawRoundedRectangle(
                &r.inset(width / 2.).rounded(radius),
                self.brush(c),
                width,
                None,
            )
        }
    }
    pub fn line(&self, x: f32, y: f32, x2: f32, y2: f32, c: Color, width: f32) {
        unsafe {
            self.target
                .DrawLine(pt(x, y), pt(x2, y2), self.brush(c), width, None)
        }
    }
    pub fn circle(&self, x: f32, y: f32, r: f32, col: Color) {
        unsafe {
            self.target.FillEllipse(
                &D2D1_ELLIPSE {
                    point: pt(x, y),
                    radiusX: r,
                    radiusY: r,
                },
                self.brush(col),
            )
        }
    }
    pub fn arc(&self, center: Point, r: f32, from: f32, to: f32, col: Color, width: f32) {
        if to <= from {
            return;
        }
        let n = ((to - from) * r * 2.8).ceil().max(3.) as usize;
        let p = (0..=n)
            .map(|i| {
                let t = (from + (to - from) * i as f32 / n as f32) * TAU;
                pt(center.x + r * t.sin(), center.y - r * t.cos())
            })
            .collect::<Vec<_>>();
        self.path(&p, col, width);
    }
    pub fn text(&mut self, r: Rect, s: &str, size: f32, bold: bool, c: Color, align: Align) {
        self.typeset(
            r,
            s,
            Face {
                size: (size * 2.).round() as u16,
                bold,
                icon: false,
                align,
            },
            c,
        );
    }
    pub fn label(&mut self, r: Rect, s: &str, size: f32, c: Color) {
        self.text(r, s, size, false, c, Align::Left)
    }
    /// Measure with the same fallback fonts and weight as the final drawing.
    pub fn width(&mut self, s: &str, size: f32, bold: bool) -> f32 {
        let face = Face {
            size: (size * 2.).round() as u16,
            bold,
            icon: false,
            align: Align::Left,
        };
        let mut metrics = DWRITE_TEXT_METRICS::default();
        if let Ok(layout) = self.store.layout(s, face, rect(0., 0., 4096., 80.))
            && unsafe { layout.GetMetrics(&mut metrics) }.is_ok()
        {
            return metrics.widthIncludingTrailingWhitespace.ceil();
        }
        s.chars()
            .map(|c| if c.is_ascii() { size * 0.56 } else { size })
            .sum()
    }
    pub fn glyph(&mut self, r: Rect, glyph: char, size: f32, c: Color) {
        self.typeset(
            r,
            &glyph.to_string(),
            Face {
                size: (size * 2.).round() as u16,
                bold: false,
                icon: true,
                align: Align::Center,
            },
            c,
        )
    }
    fn typeset(&mut self, r: Rect, s: &str, f: Face, c: Color) {
        if s.is_empty() || r.w <= 0. || r.h <= 0. {
            return;
        }
        if let Ok(l) = self.store.layout(s, f, r) {
            unsafe {
                self.target.DrawTextLayout(
                    pt(r.x.round(), r.y.round()),
                    &l,
                    self.brush(c),
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                )
            }
        }
    }
    fn geometry(&self, p: &[Point], closed: bool) -> Result<ID2D1PathGeometry> {
        unsafe {
            let g = self.store.factory.CreatePathGeometry()?;
            let sink = g.Open()?;
            sink.BeginFigure(
                p[0],
                if closed {
                    D2D1_FIGURE_BEGIN_FILLED
                } else {
                    D2D1_FIGURE_BEGIN_HOLLOW
                },
            );
            sink.AddLines(&p[1..]);
            sink.EndFigure(if closed {
                D2D1_FIGURE_END_CLOSED
            } else {
                D2D1_FIGURE_END_OPEN
            });
            sink.Close()?;
            Ok(g)
        }
    }
    pub fn path(&self, p: &[Point], col: Color, width: f32) {
        if p.len() < 2 {
            return;
        }
        if let Ok(g) = self.geometry(p, false) {
            unsafe { self.target.DrawGeometry(&g, self.brush(col), width, None) }
        }
    }
    pub fn polygon(&self, p: &[Point], c: Color) {
        if p.len() >= 3
            && let Ok(shape) = self.geometry(p, true)
        {
            unsafe { self.target.FillGeometry(&shape, self.brush(c), None) }
        }
    }
    pub fn wash(&self, r: Rect, radius: f32, from: Color, to: Color) {
        if let Ok(b) = self.gradient(
            pt(r.x, r.y),
            pt(r.x + r.w * 0.63, r.b()),
            rgba(from, 1.),
            rgba(to, 1.),
        ) {
            unsafe { self.target.FillRoundedRectangle(&r.rounded(radius), &b) }
        } else {
            self.fill(r, radius, to)
        }
    }
    fn gradient(
        &self,
        start: Point,
        end: Point,
        a: D2D1_COLOR_F,
        b: D2D1_COLOR_F,
    ) -> Result<ID2D1LinearGradientBrush> {
        unsafe {
            let stops = self.target.CreateGradientStopCollection(
                &[
                    D2D1_GRADIENT_STOP {
                        position: 0.,
                        color: a,
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.,
                        color: b,
                    },
                ],
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            self.target.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: start,
                    endPoint: end,
                },
                None,
                &stops,
            )
        }
    }
    pub fn fade(&self, r: Rect, a: Color, b: Color) {
        if let Ok(brush) = self.gradient(pt(r.x, r.y), pt(r.r(), r.y), rgba(a, 1.), rgba(b, 1.)) {
            unsafe { self.target.FillRectangle(&r.raw(), &brush) }
        }
    }
    pub fn graph(&self, points: &[Point], r: Rect, col: Color, width: f32) {
        if points.len() < 2 {
            if let Some(p) = points.first() {
                self.circle(p.x, p.y, width * 0.8, col);
            }
            return;
        }
        let mut area = points.to_vec();
        area.push(pt(points.last().unwrap().x, r.b()));
        area.push(pt(points[0].x, r.b()));
        if let Ok(g) = self.geometry(&area, true)
            && let Ok(b) = self.gradient(
                pt(r.x, r.y),
                pt(r.x, r.b()),
                rgba(col, if width > 2. { 0.47 } else { 0.27 }),
                rgba(col, 0.008),
            )
        {
            unsafe { self.target.FillGeometry(&g, &b, None) }
        }
        self.path(points, col, width);
    }
    pub fn trace(
        &mut self,
        segments: impl FnOnce() -> Vec<Vec<Point>>,
        area: Rect,
        color: Color,
        stroke: f32,
        layer: Option<&mut Option<PlotLayer>>,
    ) {
        let lines = std::cell::LazyCell::new(segments);
        let draw = |canvas: &Canvas<'_>, offset: Option<Point>| {
            for s in lines.iter() {
                if let Some(o) = offset {
                    let points = s
                        .iter()
                        .map(|p| pt(p.x - o.x, p.y - o.y))
                        .collect::<Vec<_>>();
                    canvas.graph(
                        &points,
                        rect(area.x - o.x, area.y - o.y, area.w, area.h),
                        color,
                        stroke,
                    );
                } else {
                    canvas.graph(s, area, color, stroke)
                }
            }
        };
        let Some(cache) = layer else {
            draw(self, None);
            return;
        };
        let (mut dpi, mut dy) = (0., 0.);
        unsafe { self.target.GetDpi(&mut dpi, &mut dy) }
        // Anchor the cached curve to the device grid to avoid filtering it a second
        // time when the plot origin falls between physical pixels.
        let px = 96. / dpi;
        let bounds = area.inset(-3.);
        let x = (bounds.x / px).floor() * px;
        let y = (bounds.y / px).floor() * px;
        let r = rect(
            x,
            y,
            ((bounds.r() - x) / px).ceil() * px,
            ((bounds.b() - y) / px).ceil() * px,
        );
        if cache
            .as_ref()
            .is_none_or(|p| p.rect != area || p.color != color || p.dpi != dpi)
        {
            let mut create = || -> Result<PlotLayer> {
                let size = D2D_SIZE_F {
                    width: r.w,
                    height: r.h,
                };
                // SAFETY: both targets share the same factory and UI thread.
                unsafe {
                    let surface = self.target.CreateCompatibleRenderTarget(
                        Some(&size),
                        None,
                        None,
                        D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE,
                    )?;
                    let base = surface.cast()?;
                    let g = Canvas::new(&base, self.store)?;
                    surface.BeginDraw();
                    surface.Clear(Some(&D2D1_COLOR_F::default()));
                    draw(&g, Some(pt(r.x, r.y)));
                    surface.EndDraw(None, None)?;
                    Ok(PlotLayer {
                        rect: area,
                        color,
                        dpi,
                        image: surface.GetBitmap()?,
                    })
                }
            };
            *cache = create().ok();
        }
        if let Some(p) = cache {
            unsafe {
                self.target.DrawBitmap(
                    &p.image,
                    Some(&r.raw()),
                    1.,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                )
            }
        } else {
            draw(self, None)
        }
    }
}
