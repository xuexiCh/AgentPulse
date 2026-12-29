//! Lazy HWND drawing resources. Hiding the window releases all drawing caches.
//! The timeline survives minimizing, resizing, DPI changes and device loss.
use crate::{
    draw::{Canvas, Point, Renderer, pt},
    scene::{self, Hits, TraceCache},
    view::{Action, View},
};
use windows::{
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::Direct2D::{Common::D2D_SIZE_U, ID2D1HwndRenderTarget},
        UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::GetClientRect},
    },
    core::{ComInterface, Result},
};

pub struct Surface {
    target: Option<ID2D1HwndRenderTarget>,
    renderer: Option<Renderer>,
    size: (u32, u32),
    pub scale: f32,
    pub hits: Hits,
    pub hover: Option<Action>,
    trace: TraceCache,
    pub software: bool,
}
fn scale_for(width: f32, height: f32, dpi: f32) -> f32 {
    let base = (dpi / 96.).max(1.);
    let fit = (height / 900.).min(width / 1490.);
    fit.clamp(0.84 * base, 1.25 * base)
        .min(width / 1050.)
        .min(height / 650.)
}
impl Surface {
    pub fn new(software: bool) -> Self {
        Self {
            target: None,
            renderer: None,
            size: (0, 0),
            scale: 1.,
            hits: Hits::default(),
            hover: None,
            trace: TraceCache::default(),
            software,
        }
    }
    pub fn point(&self, x: i32, y: i32) -> Point {
        pt(x as f32 / self.scale, y as f32 / self.scale)
    }
    pub fn release(&mut self) {
        *self = Self::new(self.software)
    }
    pub fn paint(&mut self, hwnd: HWND, v: &mut View) -> Result<()> {
        let mut r = RECT::default();
        unsafe { GetClientRect(hwnd, &mut r)? }
        if r.right <= 0 || r.bottom <= 0 {
            return Ok(());
        }
        let (w, h) = (r.right as u32, r.bottom as u32);
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        let scale = scale_for(w as f32, h as f32, dpi as f32);
        // Resize discards the retained buffer, even at an unchanged DIP size.
        if self.size != (w, h) || self.scale != scale {
            self.trace = TraceCache::default();
        }
        self.scale = scale;
        let logical_dpi = self.scale * 96.;
        if self.renderer.is_none() {
            self.renderer = Some(Renderer::new()?)
        }
        let renderer = self.renderer.as_mut().unwrap();
        let target = if let Some(target) = &self.target {
            if self.size != (w, h) {
                unsafe {
                    target.Resize(&D2D_SIZE_U {
                        width: w,
                        height: h,
                    })?;
                }
            }
            target
        } else {
            self.target
                .insert(renderer.target(hwnd, w, h, logical_dpi, self.software)?)
        };
        self.size = (w, h);
        // SAFETY: the target and brushes are confined to the UI thread. Exactly
        // one EndDraw follows every BeginDraw, including after device changes.
        unsafe {
            target.SetDpi(logical_dpi, logical_dpi);
            let base = target.cast()?;
            let mut g = Canvas::new(&base, renderer)?;
            target.BeginDraw();
            let dimensions = (w as f32 / self.scale, h as f32 / self.scale);
            self.hits = scene::draw(&mut g, v, dimensions, self.hover, &mut self.trace);
            target.EndDraw(None, None)
        }
    }
    pub fn present(&mut self, hwnd: HWND, v: &mut View) -> Result<()> {
        if self.paint(hwnd, v).is_ok() {
            return Ok(());
        }
        // Try fresh resources, then WARP/CPU software mode when necessary.
        self.release();
        if !self.software && self.paint(hwnd, v).is_ok() {
            return Ok(());
        }
        self.release();
        self.software = true;
        self.paint(hwnd, v)
    }
}
#[test]
fn layout_bounds() {
    for (w, h, dpi) in [
        (850., 540., 96.),
        (1366., 720., 96.),
        (1920., 1080., 144.),
        (2880., 1800., 192.),
    ] {
        let scale = scale_for(w, h, dpi);
        assert!(w / scale >= 1049. && h / scale >= 649.);
    }
}
