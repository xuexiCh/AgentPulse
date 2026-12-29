use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Color(pub u32);
impl TryFrom<String> for Color {
    type Error = &'static str;
    fn try_from(v: String) -> Result<Self, Self::Error> {
        if v.len() != 7
            || !v.starts_with('#')
            || !v.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
        {
            return Err("expected #RRGGBB");
        }
        u32::from_str_radix(&v[1..], 16)
            .map(Color)
            .map_err(|_| "invalid color")
    }
}
impl Color {
    pub fn rgb(self) -> [f32; 3] {
        [16, 8, 0].map(|n| ((self.0 >> n) & 255) as f32 / 255.)
    }
    pub fn mix(self, other: Self, t: f32) -> Self {
        let (a, b) = (self.rgb(), other.rgb());
        let mut c = 0;
        for i in 0..3 {
            c = c << 8 | ((a[i] * (1. - t) + b[i] * t) * 255.).round() as u32
        }
        Self(c)
    }
    fn luminance(self) -> f32 {
        let [r, g, b] = self.rgb().map(|c| {
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        });
        r * 0.2126 + g * 0.7152 + b * 0.0722
    }
    pub fn contrast(self, b: Self) -> f32 {
        let (x, y) = (self.luminance(), b.luminance());
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    version: u8,
    pub id: String,
    pub zh: String,
    pub en: String,
    pub light: bool,
    pub bg: Color,
    pub sidebar: Color,
    pub surface: Color,
    pub raised: Color,
    pub text: Color,
    pub muted: Color,
    pub dim: Color,
    pub line: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub warning: Color,
    pub success: Color,
    pub palette: [Color; 4],
}
impl Theme {
    pub fn name(&self, zh: bool) -> &str {
        if zh { &self.zh } else { &self.en }
    }
    pub fn selected(&self, base: Color) -> Color {
        base.mix(self.accent, if self.light { 0.065 } else { 0.115 })
    }
    pub fn parse(input: &str) -> Option<Self> {
        let t: Self = serde_json::from_str(input.trim_start_matches('\u{feff}')).ok()?;
        if t.version != 1
            || t.id.is_empty()
            || t.id.len() > 36
            || !t
                .id
                .bytes()
                .all(|x| x.is_ascii_alphanumeric() || x == b'-' || x == b'_')
            || [&t.zh, &t.en].iter().any(|s| {
                s.trim().is_empty() || s.chars().count() > 24 || s.chars().any(|c| c.is_control())
            })
        {
            return None;
        }
        if t.on_accent.contrast(t.accent) < 4.5
            || t.accent.contrast(t.selected(t.sidebar)) < 4.5
            || [t.text, t.muted, t.dim, t.accent]
                .iter()
                .chain(t.palette.iter())
                .any(|x| x.contrast(t.surface) < 4.5)
            || t.text.contrast(t.bg) < 4.5
            || t.text.contrast(t.raised) < 4.5
            || t.muted.contrast(t.sidebar) < 4.5
        {
            return None;
        }
        Some(t)
    }
}

pub fn directory() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    base.is_absolute().then(|| base.join("AgentPulse"))
}
fn read_small(file: &Path) -> Option<String> {
    let mut buf = String::new();
    fs::File::open(file)
        .ok()?
        .take(16385)
        .read_to_string(&mut buf)
        .ok()?;
    (buf.len() <= 16384).then_some(buf)
}
pub fn load_themes(custom: bool) -> Vec<Theme> {
    themes_from(if custom { directory() } else { None })
}
fn themes_from(root: Option<PathBuf>) -> Vec<Theme> {
    let mut themes = vec![];
    for json in [
        include_str!("../themes/lime.json"),
        include_str!("../themes/ocean.json"),
        include_str!("../themes/day.json"),
    ] {
        themes.push(Theme::parse(json).expect("built-in theme"));
    }
    if let Some(root) = root
        && let Ok(entries) = root.join("themes").read_dir()
    {
        let mut files = entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|s| s == "json"))
            .take(64)
            .collect::<Vec<_>>();
        files.sort();
        for f in files {
            if let Some(t) = read_small(&f).and_then(|x| Theme::parse(&x))
                && !themes.iter().any(|v| v.id == t.id)
            {
                themes.push(t)
            }
            if themes.len() == 8 {
                break;
            }
        }
    }
    themes
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub theme: String,
    pub chinese: bool,
    pub labels: bool,
    pub minimize_to_tray: bool,
    pub compact: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        #[cfg(windows)]
        let chinese =
            unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() } & 0x03ff == 4;
        #[cfg(not(windows))]
        let chinese = false;
        Self {
            theme: "lime".into(),
            chinese,
            labels: true,
            minimize_to_tray: true,
            compact: false,
        }
    }
}
impl Preferences {
    pub fn load() -> Self {
        directory()
            .and_then(|p| read_small(&p.join("settings.json")))
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) -> std::io::Result<()> {
        let dir = directory().ok_or(std::io::ErrorKind::NotFound)?;
        fs::create_dir_all(&dir)?;
        let tmp = dir.join(format!("settings.{}.tmp", std::process::id()));
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(tmp, dir.join("settings.json"))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn builtin_palette_contrast() {
        let t = load_themes(false);
        assert_eq!(t.len(), 3);
        assert!(t[2].light);
        assert_eq!(t[0].accent, Color(0xcefa68));
        assert_eq!(t[1].name(false), "Deep Ocean")
    }
    #[test]
    fn user_palette_is_isolated_and_bounded() {
        let dir = PathBuf::from("target").join(format!("theme-fixture-{}", std::process::id()));
        let folder = dir.join("themes");
        fs::create_dir_all(&folder).unwrap();
        let sample = include_str!("../themes/lime.json");
        fs::write(folder.join("00.json"), sample).unwrap();
        fs::write(
            folder.join("01.json"),
            sample.replace("lime", "big") + " ".repeat(17000).as_str(),
        )
        .unwrap();
        fs::write(folder.join("02.json"), "invalid").unwrap();
        for i in 3..11 {
            fs::write(
                folder.join(format!("{i:02}.json")),
                sample.replace("lime", &format!("skin{i}")),
            )
            .unwrap();
        }
        let list = themes_from(Some(dir));
        assert_eq!(list.len(), 8);
        assert_eq!(list[3].id, "skin3");
        assert_eq!(list[7].id, "skin7");
        assert_eq!(load_themes(false).len(), 3);
    }
    #[test]
    fn unsupported_input_falls_back() {
        let example = include_str!("../themes/lime.json");
        for invalid in [
            example.replace("#CEFA68", "#090B0B"),
            example.replace("lime", "../lime"),
            example.replace("\"version\": 1", "\"version\": 2"),
            example.replace("#131516", "broken"),
        ] {
            assert!(Theme::parse(&invalid).is_none())
        }
        assert!(serde_json::from_str::<Preferences>("{}").unwrap().labels);
    }
}
