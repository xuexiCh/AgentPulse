//! Best-effort local diagnostics. Never include a panic payload, user paths,
//! process data, search terms, clipboard content or command-line arguments.
use std::{fs, path::Path, time::SystemTime};

pub enum Reason<'a> {
    Windows(i32),
    Panic(Option<(&'a str, u32)>),
}

fn summary(reason: Reason<'_>, seconds: u64) -> String {
    let detail = match reason {
        Reason::Windows(code) => format!("windows HRESULT=0x{:08X}", code as u32),
        Reason::Panic(Some((file, line))) => {
            let leaf = file.rsplit(['/', '\\']).next().unwrap_or("");
            let name = if leaf.len() <= 64
                && leaf.ends_with(".rs")
                && leaf
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
            {
                leaf
            } else {
                "unknown"
            };
            format!("panic at {name}:{line}")
        }
        Reason::Panic(None) => "panic".to_owned(),
    };
    format!(
        "AgentPulse {}\nunix_time={seconds}\n{detail}\n",
        env!("CARGO_PKG_VERSION")
    )
}

fn save(dir: &Path, body: &str) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("failure-{}.tmp", std::process::id()));
    fs::write(&tmp, body)?;
    fs::rename(tmp, dir.join("last-failure.txt"))
}
pub fn record(reason: Reason<'_>) {
    if let Some(dir) = crate::theme::directory() {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let _ = save(&dir, &summary(reason, now));
    }
}
pub fn install() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        record(Reason::Panic(info.location().map(|l| (l.file(), l.line()))));
        previous(info)
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failure_summary_has_no_source_path_or_free_form_text() {
        let private = r"C:\Users\Example\PrivateProject\src\host.rs";
        let line = summary(Reason::Panic(Some((private, 90))), 20);
        assert_eq!(
            line,
            format!(
                "AgentPulse {}\nunix_time=20\npanic at host.rs:90\n",
                env!("CARGO_PKG_VERSION")
            )
        );
        assert!(!summary(Reason::Panic(Some(("/tmp/bad\nsecret", 42))), 1).contains("secret"));
    }
    #[test]
    fn newest_failure_replaces_prior_record() {
        let dir = Path::new("target").join(format!("failure-fixture-{}", std::process::id()));
        save(&dir, &summary(Reason::Panic(None), 1)).unwrap();
        save(&dir, &summary(Reason::Windows(0x80004005u32 as i32), 2)).unwrap();
        let data = fs::read_to_string(dir.join("last-failure.txt")).unwrap();
        assert!(data.ends_with("windows HRESULT=0x80004005\n"));
        assert!(!data.contains("panic"));
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    }
}
