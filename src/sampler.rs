//! One background owner of all OS queries. No process mutation or elevation.
#[cfg(test)]
mod bench;
mod discovery;
use crate::{
    detect::{self, Label, Process, Tracker},
    model::{Frame, Key},
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    mem::size_of,
    time::Instant,
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_NO_MORE_FILES, FILETIME, HANDLE, HLOCAL, LocalFree},
        System::{
            Com::*,
            Diagnostics::ToolHelp::*,
            ProcessStatus::*,
            Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE},
            SystemInformation::GetLocalTime,
            Threading::*,
            Variant::*,
            Wmi::*,
        },
        UI::Shell::CommandLineToArgvW,
    },
    core::{BSTR, PCWSTR, w},
};

struct Owned(HANDLE);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
fn ft(x: FILETIME) -> u64 {
    (x.dwHighDateTime as u64) << 32 | x.dwLowDateTime as u64
}
pub(crate) fn times(h: HANDLE) -> Option<(u64, u64)> {
    let (mut b, mut e, mut k, mut u) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: All four out-parameters point to live, independent FILETIMEs.
    unsafe { GetProcessTimes(h, &mut b, &mut e, &mut k, &mut u).ok()? }
    Some((ft(b), ft(k).saturating_add(ft(u))))
}

// PROCESS_MEMORY_COUNTERS_EX2 appends these two fields to the ABI of EX.
// Older Windows builds may only populate EX. Never substitute shared working
// set or private commit for a missing private working set.
#[derive(Default)]
#[repr(C)]
struct Counters {
    ex: PROCESS_MEMORY_COUNTERS_EX,
    private_ws: usize,
    shared_commit: u64,
}
pub fn memory(h: HANDLE) -> (Option<u32>, u64) {
    let len = size_of::<Counters>() as u32;
    let mut data = Counters {
        private_ws: usize::MAX,
        ..Default::default()
    };
    data.ex.cb = len;
    // SAFETY: repr(C) preserves the counters prefix and total buffer size.
    if unsafe { GetProcessMemoryInfo(h, (&mut data as *mut Counters).cast(), len) }.is_err() {
        return (None, 0);
    }
    let ws = (data.private_ws != usize::MAX)
        .then_some((data.private_ws / 1024).min(u32::MAX as usize) as u32);
    (ws, data.ex.PrivateUsage as u64 / 1024)
}
pub fn clock() -> u32 {
    let now = unsafe { GetLocalTime() };
    now.wHour as u32 * 3600 + now.wMinute as u32 * 60 + now.wSecond as u32
}
#[derive(Debug)]
struct Basic {
    pid: u32,
    parent: u32,
    exe: String,
}
fn list() -> windows::core::Result<Vec<Basic>> {
    // SAFETY: Toolhelp operates on the local process table. The snapshot
    // handle lives through the entire walk. No target process is suspended.
    unsafe {
        let h = Owned(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?);
        let mut e = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        Process32FirstW(h.0, &mut e)?;
        let mut items = Vec::with_capacity(384);
        loop {
            let n = e
                .szExeFile
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(e.szExeFile.len());
            items.push(Basic {
                pid: e.th32ProcessID,
                parent: e.th32ParentProcessID,
                exe: String::from_utf16_lossy(&e.szExeFile[..n]),
            });
            if let Err(err) = Process32NextW(h.0, &mut e) {
                if err.code() != ERROR_NO_MORE_FILES.to_hresult() {
                    return Err(err);
                }
                break;
            }
        }
        Ok(items)
    }
}

/// A BSTR provided by WMI is examined only long enough to get labels. Neither
/// the query nor the app writes the command line to disk or includes it in logs.
fn inspect(exe: &str, cmd: &BSTR) -> Label {
    if cmd.is_empty() {
        return detect::classify(exe, &[]);
    }
    let mut count = 0;
    // SAFETY: BSTR is NUL terminated. Only read the reported argv entries;
    // CommandLineToArgvW allocates one block released with LocalFree.
    unsafe {
        let args = CommandLineToArgvW(PCWSTR(cmd.as_wide().as_ptr()), &mut count);
        if args.is_null() {
            return detect::classify(exe, &[]);
        }
        let pieces: Vec<String> = (0..count.clamp(0, 21) as usize)
            .map(|i| (*args.add(i)).to_string().unwrap_or_default())
            .collect();
        let _ = LocalFree(HLOCAL(args.cast()));
        detect::classify(exe, &pieces)
    }
}

struct Property(VARIANT);
impl Drop for Property {
    fn drop(&mut self) {
        unsafe {
            let _ = VariantClear(&mut self.0);
        }
    }
}
fn property(object: &IWbemClassObject, key: PCWSTR) -> windows::core::Result<Property> {
    let mut prop = Property(VARIANT::default());
    unsafe { object.Get(key, 0, &mut prop.0, None, None)? };
    Ok(prop)
}

struct LocalWmi(IWbemServices);
impl LocalWmi {
    fn connect() -> windows::core::Result<Self> {
        // SAFETY: Called exclusively on the COM-initialized sampling thread,
        // with the current user's credentials and the local CIMV2 namespace.
        unsafe {
            let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
            let empty = BSTR::new();
            let svc = locator.ConnectServer(
                &BSTR::from(r"ROOT\CIMV2"),
                &empty,
                &empty,
                &empty,
                WBEM_FLAG_CONNECT_USE_MAX_WAIT.0,
                &empty,
                None,
            )?;
            CoSetProxyBlanket(
                &svc,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                PCWSTR::null(),
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )?;
            Ok(Self(svc))
        }
    }
    fn fetch(
        &self,
        new: &[(Key, String)],
        out: &mut HashMap<Key, Label>,
    ) -> windows::core::Result<()> {
        if new.is_empty() {
            return Ok(());
        }
        let clause = new
            .iter()
            .map(|x| format!("ProcessId={}", x.0.pid))
            .collect::<Vec<_>>()
            .join(" OR ");
        let query = format!("SELECT ProcessId, CommandLine FROM Win32_Process WHERE {clause}");
        // SAFETY: WMI proxies stay on the owning thread. Validate the VARIANT
        // type before accessing its union, and keep Property alive while borrowing.
        unsafe {
            let en = self.0.ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(query.as_str()),
                WBEM_FLAG_RETURN_IMMEDIATELY | WBEM_FLAG_FORWARD_ONLY,
                None,
            )?;
            // A cold WMI provider can take more than 150 ms to return its
            // first row. Bound the whole batch instead of timing each PID.
            let started = Instant::now();
            for _ in 0..new.len() {
                let mut objects = [None];
                let mut count = 0;
                let remaining = 700i32.saturating_sub(started.elapsed().as_millis() as i32);
                if remaining <= 0 {
                    break;
                }
                en.Next(remaining, &mut objects, &mut count).ok()?;
                let Some(o) = objects[0].take() else { break };
                let pid = VariantToUInt32(&property(&o, w!("ProcessId"))?.0)?;
                let Some((key, exe)) = new.iter().find(|x| x.0.pid == pid) else {
                    continue;
                };
                let cmd = property(&o, w!("CommandLine"))?;
                if cmd.0.Anonymous.Anonymous.vt == VT_BSTR {
                    // A PID can be recycled between Toolhelp and the WMI call.
                    let Ok(h) =
                        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).map(Owned)
                    else {
                        continue;
                    };
                    if times(h.0).is_some_and(|t| t.0 == key.born) {
                        out.insert(
                            *key,
                            inspect(exe, &cmd.0.Anonymous.Anonymous.Anonymous.bstrVal),
                        );
                    }
                }
            }
        }
        Ok(())
    }
}
#[derive(Default)]
struct Retry {
    misses: u8,
    next: u64,
}
impl Retry {
    fn miss(&mut self, tick: u64) {
        self.misses = self.misses.saturating_add(1);
        self.next = tick
            + match self.misses {
                1 => 1000,
                2 => 5000,
                3 => 30000,
                _ => 120000,
            };
    }
}
pub struct Sampler {
    directory: discovery::Directory,
    tracker: Tracker,
    logical: u32,
    labels: HashMap<Key, Label>,
    wmi: Option<LocalWmi>,
    com: bool,
    unavailable: HashMap<Key, Retry>,
    connect_after: u64,
    start: Instant,
}
impl Drop for Sampler {
    fn drop(&mut self) {
        self.wmi.take();
        if self.com {
            unsafe { CoUninitialize() }
        }
    }
}
impl Sampler {
    pub fn new() -> Self {
        let logical = unsafe { GetActiveProcessorCount(0xffff) }.max(1);
        Self {
            directory: discovery::Directory::new(),
            tracker: Tracker::default(),
            logical,
            labels: HashMap::new(),
            wmi: None,
            com: false,
            unavailable: HashMap::new(),
            connect_after: 0,
            start: Instant::now(),
        }
    }
    pub fn sample(&mut self, labels: bool) -> Frame {
        let tick = self.start.elapsed().as_millis() as u64;
        let wall = clock();
        let Ok(basics) = self.directory.list() else {
            let mut f = Frame::new(tick, wall, vec![]);
            f.error = true;
            return f;
        };
        let mut kids: HashMap<u32, Vec<usize>> = HashMap::new();
        let mut queue = VecDeque::new();
        let prior: HashSet<_> = self.tracker.ids().collect();
        let mut seen = HashSet::with_capacity(basics.len());
        for (i, b) in basics.iter().enumerate() {
            seen.insert(b.pid);
            kids.entry(b.parent).or_default().push(i);
            if prior.contains(&b.pid) || detect::root(&b.exe).is_some() {
                queue.push_back(i)
            }
        }
        let mut visited = HashSet::with_capacity(prior.len());
        let mut current = HashSet::with_capacity(prior.len());
        let mut rows = Vec::with_capacity(prior.len());
        let mut new = Vec::new();
        let mut denied = 0;
        while let Some(i) = queue.pop_front() {
            let b = &basics[i];
            if b.pid == std::process::id() || b.pid == 0 || !visited.insert(b.pid) {
                continue;
            }
            if let Some(related) = kids.get(&b.pid) {
                queue.extend(related)
            }
            // Only query candidate agent processes, with limited read access.
            let Ok(h) =
                unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, b.pid) }.map(Owned)
            else {
                denied += 1;
                continue;
            };
            let Some((born, cpu)) = times(h.0) else {
                denied += 1;
                continue;
            };
            let key = Key { pid: b.pid, born };
            current.insert(key);
            let cached = self.labels.get(&key).filter(|_| labels);
            let label = cached
                .cloned()
                .unwrap_or_else(|| detect::classify(&b.exe, &[]));
            if labels
                && cached.is_none()
                && new.len() < 24
                && (label.agent.is_some() || detect::interpreter(&b.exe))
                && self
                    .unavailable
                    .get(&key)
                    .is_none_or(|retry| tick >= retry.next)
            {
                new.push((key, b.exe.clone()))
            }
            rows.push(Process {
                key,
                parent: b.parent,
                exe: b.exe.clone(),
                counter: Some(cpu),
                private_kib: memory(h.0).0,
                label,
            });
        }
        self.labels.retain(|k, _| labels && current.contains(k));
        self.unavailable
            .retain(|k, _| labels && current.contains(k));
        if !new.is_empty() && self.wmi.is_none() && tick >= self.connect_after {
            if !self.com {
                self.com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
            }
            if self.com {
                self.wmi = LocalWmi::connect().ok()
            }
            self.connect_after = tick + 30_000;
        }
        if !new.is_empty()
            && let Some(wmi) = &self.wmi
        {
            if wmi.fetch(&new, &mut self.labels).is_err() {
                self.wmi = None;
                self.connect_after = tick + 5000;
            }
            for p in &mut rows {
                if let Some(label) = self.labels.get(&p.key) {
                    p.label = label.clone()
                }
            }
            for (k, _) in &new {
                if self.labels.contains_key(k) {
                    self.unavailable.remove(k);
                } else {
                    self.unavailable.entry(*k).or_default().miss(tick);
                }
            }
        }
        let mut f = self.tracker.assemble(tick, wall, rows, self.logical, &seen);
        f.incomplete = denied;
        f.command_labels =
            labels && self.unavailable.is_empty() && (new.is_empty() || self.wmi.is_some());
        f
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn label_fixture() {
        if std::env::var_os("AGENTPULSE_LABEL_FIXTURE").is_some() {
            std::thread::sleep(std::time::Duration::from_secs(3));
        }
    }
    /// Queries one short-lived child of this test process. The server string is
    /// a harmless test-filter argument. No Node or MCP installation is needed.
    #[test]
    #[ignore = "requires local Windows WMI service"]
    fn real_wmi_label_and_pid_reuse_guard() {
        use std::{
            os::windows::process::CommandExt,
            process::{Command, Stdio},
        };
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).unwrap() }
        let wmi = LocalWmi::connect().unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["@playwright/mcp", "sampler::tests::label_fixture"])
            .env("AGENTPULSE_LABEL_FIXTURE", "1")
            .creation_flags(CREATE_NO_WINDOW.0)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        let h =
            Owned(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.unwrap());
        let key = Key {
            pid,
            born: times(h.0).unwrap().0,
        };
        let mut labels = HashMap::new();
        wmi.fetch(&[(key, "node.exe".into())], &mut labels).unwrap();
        assert_eq!(labels.get(&key).and_then(|l| l.mcp), Some("Playwright MCP"));
        let reused = Key {
            pid,
            born: key.born + 1,
        };
        wmi.fetch(&[(reused, "node.exe".into())], &mut labels)
            .unwrap();
        assert!(!labels.contains_key(&reused));
        drop(wmi);
        unsafe { CoUninitialize() }
        assert!(child.wait().unwrap().success());
    }
    #[test]
    fn delayed_provider_is_retried_with_backoff() {
        let mut r = Retry::default();
        for delay in [1000, 5000, 30000, 120000, 120000] {
            let tick = r.next;
            r.miss(tick);
            assert_eq!(r.next, tick + delay);
        }
    }
    #[test]
    fn windows_argument_decoding_keeps_only_safe_labels() {
        let label = inspect(
            "codex.exe",
            &BSTR::from(r#"codex -C "D:\workspace\demo project" --token value"#),
        );
        assert_eq!(label.project.as_deref(), Some("demo project"));
        assert_eq!(
            inspect(
                "node.exe",
                &BSTR::from(r#"node "C:\Program Files\npm\npx-cli.js" -y @playwright/mcp"#)
            )
            .mcp,
            Some("Playwright MCP")
        );
        assert_eq!(
            inspect(
                "node.exe",
                &BSTR::from(r#"node app.js --prompt "playwright mcp server""#)
            )
            .mcp,
            None
        );
    }
}
