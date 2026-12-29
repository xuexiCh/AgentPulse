//! Data shared by sampling, history and rendering. No Win32 or drawing types.
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Ord, PartialOrd)]
pub struct Key {
    pub pid: u32,
    /// Windows process creation time, in 100 ns units. PID alone is reusable.
    pub born: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Ord, PartialOrd)]
#[repr(u8)]
pub enum Agent {
    Codex,
    Claude,
    Cursor,
    OpenCode,
}
pub const AGENTS: [Agent; 4] = [Agent::Codex, Agent::Claude, Agent::Cursor, Agent::OpenCode];
impl Agent {
    pub fn name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude Code",
            Self::Cursor => "Cursor",
            Self::OpenCode => "OpenCode",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Root,
    Child,
    Detached,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    pub key: Key,
    pub parent: Option<Key>,
    pub agent: Agent,
    pub name: String,
    pub project: Option<String>,
    pub mcp: bool,
    pub root: bool,
}

#[derive(Clone, Debug)]
pub struct Reading {
    pub meta: Arc<Meta>,
    /// CPU in hundredths of one percent of total machine capacity.
    pub cpu: Option<u16>,
    /// Resident private memory in KiB; unavailable values are never zero-filled.
    pub private_kib: Option<u32>,
    pub link: Link,
    pub since_lost: Option<u64>,
}
impl Reading {
    pub fn suspect(&self, tick: u64) -> bool {
        self.since_lost
            .is_some_and(|t| tick.saturating_sub(t) >= 10_000)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Usage {
    pub count: u32,
    pub cpu: u32,
    pub mem: u64,
    pub cpu_count: u32,
    pub mem_count: u32,
}
impl Usage {
    pub fn plus(&mut self, other: Self) {
        self.count += other.count;
        self.cpu += other.cpu;
        self.mem += other.mem;
        self.cpu_count += other.cpu_count;
        self.mem_count += other.mem_count;
    }
    pub fn of(r: &Reading) -> Self {
        Self {
            count: 1,
            cpu: r.cpu.unwrap_or(0) as u32,
            mem: r.private_kib.unwrap_or(0) as u64,
            cpu_count: r.cpu.is_some() as u32,
            mem_count: r.private_kib.is_some() as u32,
        }
    }
    pub fn cpu_text(self) -> String {
        if self.cpu_count == 0 {
            return "—".to_owned();
        }
        format!(
            "{}{:.1}%",
            if self.cpu_count < self.count {
                "≥"
            } else {
                ""
            },
            self.cpu as f64 / 100.
        )
    }
    pub fn mem_text(self) -> String {
        if self.mem_count == 0 {
            return "—".to_owned();
        }
        let mark = if self.mem_count < self.count {
            "≥"
        } else {
            ""
        };
        if self.mem >= 256 * 1024 {
            format!("{}{:.2} GiB", mark, self.mem as f64 / 1048576.)
        } else {
            format!("{}{:.1} MiB", mark, self.mem as f64 / 1024.)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Selection {
    Group(Agent),
    Pid(Key),
}

#[derive(Debug)]
pub struct Frame {
    /// Monotonic milliseconds since the sampler started.
    pub tick: u64,
    /// Local seconds since midnight, for display only.
    pub clock: u32,
    pub groups: [Usage; 4],
    pub total: Usage,
    pub rows: Vec<Reading>,
    pub mcp_count: usize,
    pub alerts: usize,
    pub incomplete: u32,
    pub command_labels: bool,
    pub error: bool,
}

impl Frame {
    pub fn new(tick: u64, clock: u32, mut rows: Vec<Reading>) -> Self {
        rows.sort_unstable_by_key(|r| r.meta.key);
        let mut f = Self {
            tick,
            clock,
            rows,
            groups: [Usage::default(); 4],
            total: Usage::default(),
            mcp_count: 0,
            alerts: 0,
            incomplete: 0,
            command_labels: true,
            error: false,
        };
        for row in &f.rows {
            let usage = Usage::of(row);
            f.groups[row.meta.agent as usize].plus(usage);
            f.total.plus(usage);
            f.mcp_count += usize::from(row.meta.mcp);
            f.alerts += usize::from(row.suspect(tick));
        }
        f
    }
    pub fn find(&self, key: Key) -> Option<&Reading> {
        self.rows
            .binary_search_by_key(&key, |r| r.meta.key)
            .ok()
            .map(|i| &self.rows[i])
    }
    pub fn usage(&self, sel: Selection) -> Option<Usage> {
        match sel {
            Selection::Group(a) => Some(self.groups[a as usize]).filter(|u| u.count > 0),
            Selection::Pid(k) => self.find(k).map(Usage::of),
        }
    }
    pub fn agents(&self) -> usize {
        self.groups.iter().filter(|u| u.count > 0).count()
    }
}

pub fn clock_string(sec: u32, full: bool) -> String {
    if full {
        format!(
            "{:02}:{:02}:{:02}",
            sec / 3600 % 24,
            sec / 60 % 60,
            sec % 60
        )
    } else {
        format!("{:02}:{:02}", sec / 3600 % 24, sec / 60 % 60)
    }
}
