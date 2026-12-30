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
    use crate::{
        model::{Agent, Frame},
        view::{Action, Pop},
    };
    for (lang, theme, width, height, scale, example) in [
        (true, "lime", 1584, 990, 1.5f32, ""),
        (false, "lime", 1584, 990, 1.5, ""),
        (true, "day", 1366, 822, 1., ""),
        (false, "ocean", 1366, 822, 1., ""),
        (false, "lime", 1060, 656, 1., ""),
        (true, "lime", 1360, 838, 1., ""),
        (false, "lime", 1360, 838, 1., ""),
        (true, "lime", 1360, 838, 1., "-chart"),
        (true, "lime", 1360, 838, 1., "-memory"),
        (true, "lime", 1360, 838, 1., "-themes"),
        (true, "day", 1360, 838, 1., "-settings"),
        (true, "lime", 1360, 838, 1., "-empty"),
        (false, "lime", 1050, 650, 1., "-expanded"),
        (true, "ocean", 1360, 838, 1., "-group"),
        (true, "lime", 1060, 656, 1., "-long"),
        (true, "lime", 1360, 838, 1., "-search"),
        (true, "lime", 1360, 838, 1., "-peak"),
        (true, "lime", 1360, 838, 1., "-zoom"),
        (true, "lime", 1360, 838, 1., "-preview"),
        (false, "day", 1050, 650, 1., "-help"),
    ] {
        let w = (width as f32 * scale) as u32;
        let h = (height as f32 * scale) as u32;
        let pref = Preferences {
            chinese: lang,
            theme: theme.into(),
            ..Default::default()
        };
        let mut v = View::new(pref, load_themes(false), example != "-empty");
        let mut hover = None;
        v.hint_ready = true;
        match example {
            "-search" => {
                v.start_search(false);
                v.replace_search("MCP");
                v.move_row(1);
            }
            "-peak" => {
                v.apply(Action::Live, 0., 0);
                v.apply(Action::TotalPeak, 0., 0);
            }
            "-zoom" => {
                v.zoom_at(1, 0.7);
                v.peek = Some(0.48);
                hover = Some(Action::Pin);
            }
            "-preview" => {
                v.pop = Some(Pop::Theme);
                hover = Some(Action::Theme(1));
            }
            "-help" => v.pop = Some(Pop::Help),
            "-chart" => {
                v.peek = Some(0.37);
                hover = Some(Action::Pin)
            }
            "-memory" => hover = Some(Action::Inspect(Agent::Claude)),
            "-themes" => v.pop = Some(Pop::Theme),
            "-settings" => v.pop = Some(Pop::Settings),
            "-empty" => {
                v.push(Frame::new(1000, 51000, vec![]));
            }
            "-expanded" => v.compact_nav = Some(false),
            "-long" => {
                use crate::{demo::Demo, model::Selection};
                v.apply(Action::Live, 0., 0);
                let mut f = Demo::new().frame(v.history.latest_tick() + 1000);
                let row = f
                    .rows
                    .iter_mut()
                    .find(|r| r.meta.key == Demo::play())
                    .unwrap();
                std::sync::Arc::make_mut(&mut row.meta).name =
                    "Playwright MCP · chromium-browser-automation-worker".into();
                v.push(f);
                hover = Some(Action::Select(Selection::Pid(Demo::play())));
            }
            "-group" => {
                v.apply(Action::Inspect(Agent::Claude), 0., 0);
            }
            _ => {}
        }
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
                hover,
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
            "{}-{theme}-{width}{example}.png",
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
    use crate::{
        model::Agent,
        view::{Action, Page, Pop, Sort},
    };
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
    for (width, height, scale) in [(1360u32, 838u32, 1f32), (1060, 656, 1.25), (1366, 822, 1.5)] {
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
                Action::CollapseNav(true),
                Action::CollapseNav(true),
                Action::Tray,
                Action::Tray,
                Action::Inspect(Agent::Claude),
                Action::Back,
                Action::TotalPeak,
                Action::Step(-1),
                Action::Step(1),
                Action::Back,
                Action::CollapseNav(false),
                Action::Page(Page::Mcp),
                Action::Pin,
                Action::Pin,
                Action::Popup(Pop::Settings),
                Action::Compact,
                Action::ClosePopup,
                Action::Popup(Pop::ConfirmLabels),
                Action::ClosePopup,
                Action::Search,
                Action::Clear,
            ]
            .into_iter()
            .enumerate()
            {
                view.apply(action, (index % 5) as f32 * 0.19, 5);
                view.hint_ready = true;
                let hover = match action {
                    Action::Pin => {
                        view.peek = Some(0.27 + index as f32 * 0.015);
                        Some(Action::Pin)
                    }
                    Action::Inspect(_) => Some(action),
                    Action::Search => {
                        for c in "长项目名😀test".repeat(10).chars() {
                            view.input(c);
                        }
                        Some(action)
                    }
                    Action::Popup(Pop::Theme) => Some(Action::Theme(2)),
                    Action::Popup(Pop::Settings) => Some(Action::MinTray),
                    Action::CollapseNav(true) => Some(Action::Page(Page::Mcp)),
                    Action::Tray => Some(action),
                    _ => None,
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
                    let differences = actual
                        .iter()
                        .zip(&expected)
                        .enumerate()
                        .filter(|(_, (a, b))| a != b)
                        .map(|(k, (a, b))| {
                            ((k / 4) % w as usize, (k / 4) / w as usize, a.abs_diff(*b))
                        })
                        .collect::<Vec<_>>();
                    eprintln!(
                        "{} different channels, largest delta {:?}, sample {:?}",
                        differences.len(),
                        differences.iter().max_by_key(|d| d.2),
                        &differences[..differences.len().min(6)]
                    );
                    panic!(
                        "scale={scale}, step={index} {action:?}: first changed pixel at {},{}",
                        (p / 4) % w as usize,
                        (p / 4) / w as usize
                    )
                }
                if action == Action::Popup(Pop::Theme) {
                    let item = incremental.center(Action::Theme(2)).unwrap();
                    assert_eq!(incremental.at(item), Some(Action::Theme(2)));
                    assert_eq!(incremental.at(pt(0., 0.)), Some(Action::ClosePopup));
                }
                for button in [
                    Action::Inspect(Agent::Codex),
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
