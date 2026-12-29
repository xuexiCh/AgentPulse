//! Prefer the compact process snapshot available on recent Windows 11. The
//! documented Tool Help iterator remains the fallback on other builds and on
//! any unexpected result. No extra handles to monitored processes are required.
use super::Basic;
use std::{ffi::c_void, mem::size_of};
use windows::{
    Win32::{
        Foundation::{NTSTATUS, STATUS_BUFFER_TOO_SMALL, STATUS_INFO_LENGTH_MISMATCH},
        System::LibraryLoader::{GetModuleHandleW, GetProcAddress},
    },
    core::{s, w},
};

// SystemBasicProcessInformation is newer than the pinned windows-rs metadata.
// https://learn.microsoft.com/windows/win32/api/winternl/nf-winternl-ntquerysysteminformation
const BASIC_PROCESS_INFORMATION: u32 = 252;
const LIMIT: usize = 16 * 1024 * 1024;
type Query = unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> NTSTATUS;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ImageName {
    length: u16,
    capacity: u16,
    address: usize,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Entry {
    next: u32,
    pid: usize,
    parent: usize,
    sequence: u64,
    image: ImageName,
}

pub(super) struct Directory {
    query: Option<Query>,
    buffer: Vec<u64>,
}
impl Directory {
    pub fn new() -> Self {
        // SAFETY: resolve the documented routine from the already loaded OS
        // module. It has process lifetime. Use Tool Help if unavailable.
        let query = unsafe {
            GetModuleHandleW(w!("ntdll.dll"))
                .ok()
                .and_then(|module| GetProcAddress(module, s!("NtQuerySystemInformation")))
                .map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, Query>(f))
        };
        Self {
            query,
            buffer: Vec::new(),
        }
    }
    pub fn list(&mut self) -> windows::core::Result<Vec<Basic>> {
        if self.query.is_some() {
            if let Some(rows) = self.compact() {
                return Ok(rows);
            }
            // Do not pay for two enumerations on every tick on old systems.
            self.query = None;
            self.buffer = Vec::new();
        }
        super::list()
    }
    fn compact(&mut self) -> Option<Vec<Basic>> {
        let query = self.query?;
        if self.buffer.is_empty() {
            self.buffer.resize(16 * 1024, 0);
        }
        for _ in 0..4 {
            let size = std::mem::size_of_val(self.buffer.as_slice());
            let mut used = 0;
            // SAFETY: the initialized buffer is 8-byte aligned, the byte count
            // is bounded by LIMIT, and the call writes no more than size.
            let status = unsafe {
                query(
                    BASIC_PROCESS_INFORMATION,
                    self.buffer.as_mut_ptr().cast(),
                    size as u32,
                    &mut used,
                )
            };
            let used = used as usize;
            if matches!(
                status,
                STATUS_INFO_LENGTH_MISMATCH | STATUS_BUFFER_TOO_SMALL
            ) {
                let need = used.max(size * 2);
                if need > LIMIT {
                    return None;
                }
                self.buffer.resize(need.div_ceil(8), 0);
                continue;
            }
            if status.0 != 0 || used > size {
                return None;
            }
            return parse(&self.buffer, used);
        }
        None
    }
}

fn parse(buffer: &[u64], used: usize) -> Option<Vec<Basic>> {
    if used > std::mem::size_of_val(buffer) || used > LIMIT {
        return None;
    }
    let start = buffer.as_ptr().cast::<u8>();
    let mut at = 0usize;
    let mut entries = Vec::with_capacity(512);
    loop {
        let end = at.checked_add(size_of::<Entry>())?;
        if end > used {
            return None;
        }
        // SAFETY: checked range inside the allocation, all Entry fields are
        // integers and accept any bit pattern. Never dereference a returned
        // string pointer directly, rebase it into our checked allocation.
        let row = unsafe { start.add(at).cast::<Entry>().read_unaligned() };
        let next = if row.next == 0 {
            used
        } else {
            at.checked_add(row.next as usize)?
        };
        if next < end || next > used {
            return None;
        }
        let n = row.image.length as usize;
        let exe = if n == 0 {
            String::new()
        } else {
            let pos = row.image.address.checked_sub(start as usize)?;
            if row.image.length > row.image.capacity
                || !n.is_multiple_of(2)
                || !pos.is_multiple_of(2)
                || pos < end
                || pos.checked_add(n)? > next
            {
                return None;
            }
            // SAFETY: both the offset and length are even, within this record.
            let words = unsafe { std::slice::from_raw_parts(start.add(pos).cast::<u16>(), n / 2) };
            String::from_utf16_lossy(words)
        };
        entries.push(Basic {
            pid: row.pid.try_into().ok()?,
            parent: row.parent.try_into().ok()?,
            exe,
        });
        if row.next == 0 {
            break;
        }
        at = next;
    }
    // Reject a layout mismatch rather than silently showing an empty view.
    entries
        .iter()
        .any(|row| row.pid == std::process::id() && !row.exe.is_empty())
        .then_some(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_untrusted_offsets() {
        let mut buf = vec![0u64; 10];
        let size = std::mem::size_of_val(buf.as_slice());
        let row = Entry {
            pid: std::process::id() as usize,
            image: ImageName {
                length: 2,
                capacity: 2,
                address: buf.as_ptr() as usize + size_of::<Entry>(),
            },
            ..Default::default()
        };
        let put = |buf: &mut [u64], row| unsafe { buf.as_mut_ptr().cast::<Entry>().write(row) };
        put(&mut buf, row);
        assert_eq!(parse(&buf, size).unwrap().len(), 1);
        assert!(parse(&buf, size_of::<Entry>() - 1).is_none());
        for invalid in [
            Entry { next: 1, ..row },
            Entry { next: 5000, ..row },
            Entry {
                image: ImageName {
                    address: usize::MAX - 1,
                    ..row.image
                },
                ..row
            },
            Entry {
                image: ImageName {
                    length: 1,
                    ..row.image
                },
                ..row
            },
        ] {
            put(&mut buf, invalid);
            assert!(parse(&buf, size).is_none())
        }
    }
    #[test]
    fn unsupported_os_uses_toolhelp() {
        let mut directory = Directory {
            query: None,
            buffer: Vec::new(),
        };
        let own = std::process::id();
        assert!(
            directory
                .list()
                .unwrap()
                .iter()
                .any(|p| p.pid == own && !p.exe.is_empty())
        );
    }
    #[test]
    fn snapshot_identifies_this_process() {
        let mut d = Directory::new();
        let own = std::process::id();
        let mine = |rows: Vec<Basic>| {
            rows.into_iter()
                .find(|p| p.pid == own)
                .map(|p| (p.parent, p.exe))
        };
        assert_eq!(mine(d.list().unwrap()), mine(super::super::list().unwrap()));
        println!("compact snapshot in use: {}", d.query.is_some());
    }
}
