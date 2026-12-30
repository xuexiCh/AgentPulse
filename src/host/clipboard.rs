//! Plain text only, synchronously and exclusively on explicit copy/paste.
use windows::Win32::{
    Foundation::*,
    System::{DataExchange::*, Memory::*, Ole::CF_UNICODETEXT},
};

struct Clipboard;
impl Clipboard {
    fn open(hwnd: HWND) -> Option<Self> {
        // SAFETY: the live top-level window is owned by this UI thread.
        unsafe { OpenClipboard(hwnd).ok()? }
        Some(Self)
    }
}
impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}
struct Block(HGLOBAL);
impl Drop for Block {
    fn drop(&mut self) {
        // Only an allocation not transferred to Windows is freed here.
        unsafe {
            let _ = GlobalFree(self.0);
        }
    }
}
fn first_line(units: &[u16]) -> String {
    let end = units
        .iter()
        .position(|&x| matches!(x, 0 | 10 | 13))
        .unwrap_or(units.len());
    char::decode_utf16(units[..end].iter().copied())
        .filter_map(Result::ok)
        .filter(|c| !c.is_control())
        .take(80)
        .collect()
}
pub(super) fn read(hwnd: HWND) -> Option<String> {
    let _clipboard = Clipboard::open(hwnd)?;
    // SAFETY: Windows owns the handle. Bound the read to its actual allocation
    // and at most 80 surrogate pairs. Copy before unlocking and closing.
    unsafe {
        let data = GetClipboardData(CF_UNICODETEXT.0.into()).ok()?;
        let h = HGLOBAL(data.0 as *mut _);
        let len = (GlobalSize(h) / 2).min(160);
        if len == 0 {
            return None;
        }
        let ptr = GlobalLock(h).cast::<u16>();
        if ptr.is_null() {
            return None;
        }
        let s = first_line(std::slice::from_raw_parts(ptr, len));
        let _ = GlobalUnlock(h);
        Some(s)
    }
}
pub(super) fn write(hwnd: HWND, text: &str) -> Option<()> {
    if text.is_empty() {
        return None;
    }
    let chars: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // SAFETY: memory is movable and unlocked before ownership is offered to
    // Windows. Allocate and fill before touching the existing clipboard.
    unsafe {
        let owned = Block(GlobalAlloc(GMEM_MOVEABLE, chars.len() * 2).ok()?);
        let p = GlobalLock(owned.0).cast::<u16>();
        if p.is_null() {
            return None;
        }
        std::ptr::copy_nonoverlapping(chars.as_ptr(), p, chars.len());
        let _ = GlobalUnlock(owned.0);
        let _clipboard = Clipboard::open(hwnd)?;
        EmptyClipboard().ok()?;
        SetClipboardData(CF_UNICODETEXT.0.into(), HANDLE(owned.0.0 as isize)).ok()?;
        std::mem::forget(owned);
        Some(())
    }
}
#[test]
fn pasted_text_is_bounded_and_single_line() {
    let read = |s: &str| first_line(&s.encode_utf16().collect::<Vec<_>>());
    assert_eq!(read("18420\r\nanother process"), "18420");
    assert_eq!(read("项目😀\0ignored"), "项目😀");
    assert_eq!(read(&"😀".repeat(88)).chars().count(), 80);
    assert_eq!(first_line(&[0xd83d]), "");
}
