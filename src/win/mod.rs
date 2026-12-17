//! Windows katmanı (Win32 + Direct2D).

pub mod dnd;
pub mod gfx;
pub mod hooks;
pub mod http;
pub mod icons;
pub mod ipc;
pub mod shell;

use windows::core::PCWSTR;

/// UTF-16, sonu sıfırlı.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Geçici PCWSTR: dönen Vec yaşadığı sürece geçerli.
pub struct WStr(pub Vec<u16>);

impl WStr {
    pub fn new(s: &str) -> WStr {
        WStr(wide(s))
    }
    pub fn pcwstr(&self) -> PCWSTR {
        PCWSTR(self.0.as_ptr())
    }
}

pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub unsafe fn from_pwstr(p: windows::core::PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    unsafe {
        while *p.0.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p.0, n))
    }
}

/// lParam'dan işaretli x/y
pub fn lparam_xy(l: windows::Win32::Foundation::LPARAM) -> (i32, i32) {
    let v = l.0 as u32;
    ((v & 0xffff) as i16 as i32, ((v >> 16) & 0xffff) as i16 as i32)
}
