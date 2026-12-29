#[cfg(windows)]
fn main() {
    use std::{env, fs, path::PathBuf};
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("pulse.ico"), icon()).unwrap();
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=app.manifest");
    embed_resource::compile("app.rc", embed_resource::NONE)
        .manifest_required()
        .unwrap();
}
#[cfg(not(windows))]
fn main() {}

// Rasterize our native pulse mark at the sizes used by the taskbar, shell and
// notification area. Each DIB in the ICO has its own alpha channel and mask.
#[cfg(windows)]
fn icon() -> Vec<u8> {
    let sizes = [16u32, 20, 24, 32, 40, 48, 64, 128, 256];
    let mut ico = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut data = Vec::new();
    let curve = [
        (3.8f32, 17.2f32),
        (7., 17.2),
        (11.5, 7.),
        (18.5, 25.),
        (23.5, 13.3),
        (28.2, 13.3),
    ];
    for size in sizes {
        let stride = size.div_ceil(32) * 4;
        let bytes = 40 + size * size * 4 + stride * size;
        ico.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend(bytes.to_le_bytes());
        ico.extend((6 + 16 * sizes.len() as u32 + data.len() as u32).to_le_bytes());
        for v in [
            40,
            size,
            2 * size,
            32 << 16 | 1,
            0,
            size * size * 4,
            0,
            0,
            0,
            0,
        ] {
            data.extend(v.to_le_bytes())
        }
        for y in (0..size).rev() {
            for x in 0..size {
                let mut a = 0;
                let mut green = 0;
                for j in 0..4 {
                    for i in 0..4 {
                        let px = (x as f32 + (i as f32 + 0.5) / 4.) * 32. / size as f32;
                        let py = (y as f32 + (j as f32 + 0.5) / 4.) * 32. / size as f32;
                        let dx = ((px - 16.).abs() - 8.).max(0.);
                        let dy = ((py - 16.).abs() - 8.).max(0.);
                        if dx * dx + dy * dy > 60. {
                            continue;
                        }
                        a += 1;
                        if curve.windows(2).any(|p| {
                            let (x, y) = p[0];
                            let (vx, vy) = (p[1].0 - x, p[1].1 - y);
                            let t = (((px - x) * vx + (py - y) * vy) / (vx * vx + vy * vy))
                                .clamp(0., 1.);
                            (px - x - vx * t).powi(2) + (py - y - vy * t).powi(2) < 3.4
                        }) {
                            green += 1
                        }
                    }
                }
                let mix = |c: i32, d: i32| (c + (d - c) * green / a.max(1)) as u8;
                data.extend([
                    mix(16, 104),
                    mix(17, 250),
                    mix(15, 206),
                    (255 * a / 16) as u8,
                ]);
            }
        }
        data.resize(data.len() + (stride * size) as usize, 0);
    }
    ico.extend(data);
    ico
}
