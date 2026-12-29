//! Optional, developer-only native screenshots. Never initializes the system sampler.
use crate::{draw::*, scene, theme::*, view::View};
use std::{
    fs::{self, File},
    path::Path,
};
use windows::Win32::{
    Graphics::{
        Direct2D::Common::*, Direct2D::*, Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM, Imaging::*,
    },
    System::Com::*,
};

pub fn render() -> Result<(), Box<dyn std::error::Error>> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED)? }
    let r = capture();
    unsafe { CoUninitialize() };
    r
}
fn capture() -> Result<(), Box<dyn std::error::Error>> {
    let dir = Path::new("target/screens");
    fs::create_dir_all(dir)?;
    let mut renderer = Renderer::new()?;
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };
    for (lang, theme, width, height, scale) in [
        (true, "lime", 1584, 990, 1.5f32),
        (false, "lime", 1584, 990, 1.5),
        (true, "day", 1366, 822, 1.),
        (false, "ocean", 1366, 822, 1.),
        (false, "lime", 1060, 656, 1.),
        (true, "lime", 1360, 838, 1.),
        (false, "lime", 1360, 838, 1.),
    ] {
        let w = (width as f32 * scale) as u32;
        let h = (height as f32 * scale) as u32;
        let pref = Preferences {
            chinese: lang,
            theme: theme.into(),
            ..Default::default()
        };
        let mut v = View::new(pref, load_themes(false), true);
        let mut cache = scene::TraceCache::default();
        let mut data = vec![0u8; (w * h * 4) as usize];
        // SAFETY: The WIC bitmap and target exist for the duration of the draw.
        unsafe {
            let bitmap =
                factory.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: scale * 96.,
                dpiY: scale * 96.,
                ..Default::default()
            };
            let target = renderer
                .factory
                .CreateWicBitmapRenderTarget(&bitmap, &props)?;
            target.BeginDraw();
            let mut g = Canvas::new(&target, &mut renderer)?;
            scene::draw(
                &mut g,
                &mut v,
                (width as f32, height as f32),
                None,
                &mut cache,
            );
            target.EndDraw(None, None)?;
            bitmap.CopyPixels(std::ptr::null(), w * 4, &mut data)?;
        }
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for p in data.as_chunks::<4>().0 {
            rgb.extend([p[2], p[1], p[0]])
        }
        let file = dir.join(format!(
            "{}-{theme}-{width}.png",
            if lang { "zh" } else { "en" }
        ));
        let mut encoder = png::Encoder::new(File::create(file)?, w, h);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&rgb)?;
        writer.finish()?;
    }
    Ok(())
}
