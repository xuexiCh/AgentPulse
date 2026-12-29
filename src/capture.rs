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

/// Check the actual Direct2D pixels after consecutive incremental paints.
/// Read the retained target before forcing a fresh redraw on the same bitmap.
#[test]
fn incremental_matches_full_redraw() -> windows::core::Result<()> {
    use crate::view::{Action, Page, Pop, Sort};
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED)? }
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    let _apartment = Apartment;
    let mut renderer = Renderer::new()?;
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };
    for (width, height, scale) in [(1360u32, 838u32, 1f32), (1060, 656, 1.25)] {
        let (w, h) = (
            (width as f32 * scale) as u32,
            (height as f32 * scale) as u32,
        );
        let size = (width as f32, height as f32);
        let mut view = View::new(
            Preferences {
                chinese: true,
                ..Default::default()
            },
            load_themes(false),
            true,
        );
        let mut retained = scene::TraceCache::default();
        let mut actual = vec![0u8; (w * h * 4) as usize];
        let mut expected = actual.clone();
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
        // SAFETY: WIC owns a w*h bitmap. CopyPixels receives an exact BGRA buffer.
        unsafe {
            let bitmap =
                factory.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
            let target = renderer
                .factory
                .CreateWicBitmapRenderTarget(&bitmap, &props)?;
            for (index, action) in [
                Action::Pin,
                Action::Pin,
                Action::Pin,
                Action::Popup(Pop::Theme),
                Action::Theme(2),
                Action::Pin,
                Action::Language,
                Action::Pin,
                Action::Live,
                Action::Sort(Sort::Memory),
                Action::CollapseNav,
                Action::Page(Page::Mcp),
                Action::Pin,
                Action::Pin,
                Action::Popup(Pop::Settings),
                Action::ClosePopup,
                Action::Search,
                Action::Clear,
            ]
            .into_iter()
            .enumerate()
            {
                view.apply(action, (index % 5) as f32 * 0.19, 5);
                let hover = if matches!(action, Action::Pin) {
                    Some(Action::Pin)
                } else {
                    None
                };
                let mut paint = |cache: &mut scene::TraceCache,
                                 pixels: &mut [u8]|
                 -> windows::core::Result<scene::Hits> {
                    let mut g = Canvas::new(&target, &mut renderer)?;
                    target.BeginDraw();
                    let hits = scene::draw(&mut g, &mut view, size, hover, cache);
                    target.EndDraw(None, None)?;
                    bitmap.CopyPixels(std::ptr::null(), w * 4, pixels)?;
                    Ok(hits)
                };
                let incremental = paint(&mut retained, &mut actual)?;
                let full = paint(&mut scene::TraceCache::default(), &mut expected)?;
                if let Some(p) = actual.iter().zip(&expected).position(|(a, b)| a != b) {
                    panic!(
                        "scale={scale}, step={index} {action:?}: first changed pixel at {},{}",
                        (p / 4) % w as usize,
                        (p / 4) / w as usize
                    )
                }
                for button in [
                    Action::Live,
                    Action::Close,
                    Action::Pin,
                    Action::Page(Page::Diagnostics),
                ] {
                    assert_eq!(incremental.center(button), full.center(button));
                }
            }
        }
    }
    Ok(())
}
