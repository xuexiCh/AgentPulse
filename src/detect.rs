//! Read-only ownership inference. A command line is classified transiently.
//! Neither raw arguments nor environment variables go into a sample.
use crate::model::*;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Label {
    pub agent: Option<Agent>,
    pub mcp: Option<&'static str>,
    pub project: Option<String>,
    pub launcher: bool,
}

pub fn root(exe: &str) -> Option<Agent> {
    let exe = exe.to_ascii_lowercase();
    match exe.strip_suffix(".exe").unwrap_or(&exe) {
        "codex"
        | "codex-x86_64-pc-windows-msvc"
        | "codex-aarch64-pc-windows-msvc"
        | "codex-app-server" => Some(Agent::Codex),
        "claude" | "claude-code" => Some(Agent::Claude),
        "cursor" | "cursor-agent" => Some(Agent::Cursor),
        "opencode" | "opencode-desktop" | "opencode-cli" => Some(Agent::OpenCode),
        _ => None,
    }
}
pub fn interpreter(exe: &str) -> bool {
    matches!(
        exe.to_ascii_lowercase().as_str(),
        "node.exe"
            | "bun.exe"
            | "python.exe"
            | "pythonw.exe"
            | "python3.exe"
            | "deno.exe"
            | "uv.exe"
            | "uvx.exe"
            | "npx.exe"
            | "docker.exe"
    )
}
fn mcp_label(s: &str) -> Option<&'static str> {
    let s = s.trim_end_matches(".exe");
    if s.contains("playwright") && s.contains("mcp") {
        return Some("Playwright MCP");
    }
    if s.contains("context7") && s.contains("mcp") {
        return Some("Context7 MCP");
    }
    if s.contains("chrome-devtools-mcp") {
        return Some("DevTools MCP");
    }
    if s.contains("server-filesystem") && s.contains("modelcontextprotocol") {
        return Some("Filesystem MCP");
    }
    if s.contains("github-mcp-server") {
        return Some("GitHub MCP");
    }
    if s.contains("modelcontextprotocol/server-")
        || s.contains("mcp-server")
        || s.contains("server-mcp")
        || s.starts_with("mcp-")
        || s.ends_with("-mcp")
        || s.contains("@mcp/")
        || s.contains("-mcp/")
    {
        return Some("MCP");
    }
    None
}
fn project_leaf(s: &str) -> Option<String> {
    let name = s.trim_end_matches(['\\', '/']).rsplit(['/', '\\']).next()?;
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.len() > 96
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || " -_.".contains(c))
    {
        return None;
    }
    Some(name.into())
}
/// Inspect only the launcher and package positions. Words in a prompt are not
/// evidence of an agent. Arguments have already been split by Windows.
pub fn classify(exe: &str, args: &[String]) -> Label {
    let mut l = Label {
        agent: root(exe),
        ..Default::default()
    };
    let lower = exe.to_ascii_lowercase();
    if l.agent.is_none() {
        l.mcp = mcp_label(&lower)
    }
    if interpreter(exe) {
        let mut wrapper = matches!(lower.as_str(), "npx.exe" | "uv.exe" | "uvx.exe");
        for s in args.iter().skip(1).take(12) {
            if matches!(s.as_str(), "-e" | "-c" | "--eval" | "--print" | "-p") {
                break;
            }
            if s.starts_with('-') {
                continue;
            }
            let path = s.replace('\\', "/").to_ascii_lowercase();
            if path.ends_with("npx-cli.js")
                || path.ends_with("npm-cli.js")
                || matches!(path.as_str(), "run" | "exec" | "x" | "runx")
            {
                wrapper = true;
                continue;
            }
            l.agent = if path.contains("@openai/codex/") || path == "@openai/codex" {
                Some(Agent::Codex)
            } else if path.contains("@anthropic-ai/claude-code/")
                || path == "@anthropic-ai/claude-code"
            {
                Some(Agent::Claude)
            } else if path.contains("opencode-ai/") || path == "opencode-ai" {
                Some(Agent::OpenCode)
            } else {
                None
            };
            if l.agent.is_none() {
                l.mcp = mcp_label(&path)
            }
            l.launcher = wrapper;
            if !wrapper || l.agent.is_some() || l.mcp.is_some() || !path.starts_with("npm:") {
                break;
            }
        }
    }
    if l.agent.is_some() {
        for pair in args.windows(2).skip(1).take(20) {
            if matches!(pair[0].as_str(), "--" | "-p" | "--prompt" | "--print") {
                break;
            }
            if matches!(pair[0].as_str(), "--cd" | "--cwd" | "-C" | "--workspace") {
                l.project = project_leaf(&pair[1]);
                break;
            }
        }
    }
    l
}

#[derive(Clone, Debug)]
pub struct Process {
    pub key: Key,
    pub parent: u32,
    pub exe: String,
    pub label: Label,
    pub counter: Option<u64>,
    pub private_kib: Option<u32>,
}
struct Prior {
    meta: Arc<Meta>,
    counter: Option<u64>,
    since_lost: Option<u64>,
}
#[derive(Default)]
pub struct Tracker {
    previous: HashMap<Key, Prior>,
    last_tick: Option<u64>,
}

pub fn percent(previous: u64, current: u64, elapsed_ms: u64, logical: u32) -> Option<u16> {
    if elapsed_ms == 0 || logical == 0 {
        return None;
    }
    let delta = current.checked_sub(previous)?;
    // 100 ns units / elapsed milliseconds already yields hundredths of 1%.
    Some(
        (delta as f64 / elapsed_ms as f64 / logical as f64)
            .round()
            .clamp(0., 10000.) as u16,
    )
}
impl Tracker {
    pub fn ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.previous.keys().map(|k| k.pid)
    }
    pub fn assemble(
        &mut self,
        tick: u64,
        clock: u32,
        processes: Vec<Process>,
        logical: u32,
        seen: &HashSet<u32>,
    ) -> Frame {
        let elapsed = self.last_tick.map(|t| tick.saturating_sub(t)).unwrap_or(0);
        self.last_tick = Some(tick);
        let lookup: HashMap<_, _> = processes.iter().map(|p| (p.key.pid, p)).collect();
        // npx and its actual server often name the same package, with cmd.exe
        // in between. Keep every process and its usage, but only label the
        // server when the launcher is unambiguously duplicated in its ancestry.
        let mut wrappers = HashSet::new();
        for proc in processes.iter().filter(|p| p.label.mcp.is_some()) {
            let mut child = proc;
            for _ in 0..8 {
                let Some(parent) = lookup.get(&child.parent) else {
                    break;
                };
                if parent.key.born > child.key.born
                    || parent.key == child.key
                    || parent.label.agent.is_some()
                {
                    break;
                }
                if parent.label.launcher && parent.label.mcp == proc.label.mcp {
                    wrappers.insert(parent.key);
                }
                child = parent;
            }
        }
        // This vector lives in the one-hour ring. Avoid rounding e.g. a
        // 70-process frame up to 128 elements on every sample.
        let mut rows = Vec::with_capacity(processes.len());
        let mut next = HashMap::with_capacity(processes.len());
        for p in &processes {
            let old = self.previous.get(&p.key);
            let parent = lookup
                .get(&p.parent)
                .map(|a| a.key)
                .filter(|k| *k != p.key && k.born <= p.key.born);
            let mut current = p;
            let mut owner = None;
            let mut project = None;
            let mut is_root = false;
            let mut detached = false;
            let mut associated_ancestor = None;
            // The birth-time test prevents connecting a reused PID to an older child.
            // Bound the walk even in case of a corrupt or cyclic snapshot.
            for depth in 0..64 {
                if let Some(a) = current.label.agent {
                    if owner.is_some_and(|o| o != a) {
                        break;
                    }
                    if depth == 0 {
                        is_root = true
                    }
                    owner = Some(a);
                    project = project.or_else(|| current.label.project.clone());
                }
                let Some(parent) = lookup.get(&current.parent) else {
                    break;
                };
                if parent.key.born > current.key.born || parent.key == current.key {
                    break;
                }
                if associated_ancestor.is_none() {
                    associated_ancestor = self.previous.get(&parent.key);
                }
                current = parent;
            }
            // Retain only a previously observed association, not a guessed one.
            if owner.is_none()
                && let Some(prior) = old
            {
                owner = Some(prior.meta.agent);
                project = prior.meta.project.clone();
                let vanished = !seen.contains(&p.parent)
                    || lookup
                        .get(&p.parent)
                        .is_some_and(|pr| pr.key.born > p.key.born);
                detached = vanished && (prior.meta.parent.is_some() || prior.since_lost.is_some());
            }
            if owner.is_none()
                && let Some(prior) = associated_ancestor
            {
                owner = Some(prior.meta.agent);
                project = prior.meta.project.clone();
            }
            let Some(agent) = owner else { continue };
            let mcp = p.label.mcp.filter(|_| !wrappers.contains(&p.key));
            let meta = Meta {
                key: p.key,
                parent,
                agent,
                project,
                name: mcp.map_or_else(|| p.exe.clone(), str::to_string),
                mcp: mcp.is_some(),
                root: is_root,
            };
            let meta = old
                .filter(|e| *e.meta == meta)
                .map(|t| t.meta.clone())
                .unwrap_or_else(|| Arc::new(meta));
            let cpu = old.and_then(|o| percent(o.counter?, p.counter?, elapsed, logical));
            let lost = detached.then(|| old.and_then(|e| e.since_lost).unwrap_or(tick));
            let link = if detached {
                Link::Detached
            } else if is_root {
                Link::Root
            } else {
                Link::Child
            };
            next.insert(
                p.key,
                Prior {
                    meta: meta.clone(),
                    counter: p.counter,
                    since_lost: lost,
                },
            );
            rows.push(Reading {
                meta,
                cpu,
                private_kib: p.private_kib,
                link,
                since_lost: lost,
            });
        }
        self.previous = next;
        Frame::new(tick, clock, rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn proc(pid: u32, born: u64, parent: u32, exe: &str) -> Process {
        Process {
            key: Key { pid, born },
            parent,
            exe: exe.into(),
            label: classify(exe, &[]),
            counter: Some(20),
            private_kib: Some(10),
        }
    }
    #[test]
    fn launcher_is_only_counted_until_the_server_starts() {
        let root = proc(1, 1, 0, "Codex.exe");
        let mut npx = proc(2, 2, 1, "node.exe");
        npx.label = classify(
            "node.exe",
            &[
                "node".into(),
                "npx-cli.js".into(),
                "-y".into(),
                "@playwright/mcp".into(),
            ],
        );
        let bridge = proc(3, 3, 2, "cmd.exe");
        let mut server = proc(4, 4, 3, "node.exe");
        server.label = classify(
            "node.exe",
            &["node".into(), "lib/@playwright/mcp/cli.js".into()],
        );
        let mut t = Tracker::default();
        let f = t.assemble(0, 0, vec![root.clone(), npx.clone()], 4, &HashSet::new());
        assert_eq!(f.mcp_count, 1);
        let f = t.assemble(1000, 1, vec![root, npx, bridge, server], 4, &HashSet::new());
        assert_eq!(f.total.count, 4);
        assert_eq!(f.mcp_count, 1);
        assert!(!f.rows[1].meta.mcp);
        assert!(f.rows[3].meta.mcp);
    }
    #[test]
    fn child_of_previously_observed_detached_process_inherits_owner() {
        let mut t = Tracker::default();
        let a = proc(11, 1, 0, "opencode.exe");
        let b = proc(12, 2, 11, "node.exe");
        t.assemble(0, 0, vec![a, b.clone()], 2, &HashSet::from([11, 12]));
        let f = t.assemble(
            2000,
            2,
            vec![b, proc(13, 3, 12, "worker.exe")],
            2,
            &HashSet::from([12, 13]),
        );
        assert_eq!(f.total.count, 2);
        assert_eq!(f.rows[1].meta.agent, Agent::OpenCode);
        assert_eq!(f.rows[1].link, Link::Child);
    }
    #[test]
    fn normalization_and_reset() {
        assert_eq!(percent(0, 10_000_000, 1000, 20), Some(500));
        assert_eq!(percent(5, 0, 1000, 4), None);
        assert_eq!(percent(5, 10, 0, 4), None);
    }
    #[test]
    fn exact_names_and_no_prompt_matching() {
        assert_eq!(root("CODEX.EXE"), Some(Agent::Codex));
        assert_eq!(root("my-claude-helper.exe"), None);
        let a = classify(
            "node.exe",
            &[
                "node".into(),
                "app.js".into(),
                "@openai/codex/bin/codex.js".into(),
            ],
        );
        assert_eq!(a.agent, None);
        assert_eq!(
            classify(
                "node.exe",
                &[
                    "node".into(),
                    "lib/npx-cli.js".into(),
                    "-y".into(),
                    "@playwright/mcp@latest".into()
                ]
            )
            .mcp,
            Some("Playwright MCP")
        );
        let a = classify(
            "codex.exe",
            &[
                "codex".into(),
                "-C".into(),
                r"D:\team\app".into(),
                "--token".into(),
                "private".into(),
            ],
        );
        assert_eq!(a.project.as_deref(), Some("app"));
        assert!(!format!("{a:?}").contains("private"))
    }
    #[test]
    fn reuse_does_not_inherit_and_exit_has_grace() {
        let mut t = Tracker::default();
        let a = proc(22, 1, 0, "Codex.exe");
        let c = proc(33, 2, 22, "node.exe");
        let f = t.assemble(0, 0, vec![a, c.clone()], 4, &HashSet::from([22, 33]));
        assert_eq!(f.total.count, 2);
        assert_eq!(f.total.cpu_count, 0);
        let other = proc(22, 3, 0, "Cursor.exe");
        let f = t.assemble(
            2000,
            2,
            vec![other.clone(), c.clone()],
            4,
            &HashSet::from([22, 33]),
        );
        assert_eq!(f.rows[1].meta.agent, Agent::Codex);
        assert_eq!(f.alerts, 0);
        let f = t.assemble(13000, 13, vec![other, c], 4, &HashSet::from([22, 33]));
        assert_eq!(f.alerts, 1);
        let fresh = proc(33, 4, 22, "node.exe");
        assert_eq!(
            t.assemble(14000, 14, vec![fresh], 4, &HashSet::new())
                .total
                .count,
            0
        )
    }
    #[test]
    fn nested_ownership_does_not_double_count() {
        let f = Tracker::default().assemble(
            0,
            0,
            vec![
                proc(1, 1, 0, "Cursor.exe"),
                proc(2, 2, 1, "codex.exe"),
                proc(3, 3, 2, "node.exe"),
            ],
            4,
            &HashSet::new(),
        );
        assert_eq!(f.groups[0].count, 2);
        assert_eq!(f.groups[2].count, 1);
        assert_eq!(f.total.mem, 30)
    }
}
