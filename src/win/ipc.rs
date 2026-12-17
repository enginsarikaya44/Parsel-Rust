//! parsel-cli ile çalışan uygulama arasındaki adlandırılmış kanal (\\.\pipe\parsel-<kullanıcı>).

use serde_json::Value;
use std::sync::mpsc;
use std::time::Duration;

use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use super::wide;

pub const WM_APP_IPC: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 20;

pub fn pipe_name() -> String {
    let user = std::env::var("USERNAME").unwrap_or_else(|_| "user".into());
    let safe: String = user.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
    format!(r"\\.\pipe\parsel-{safe}")
}

/// Ana iş parçacığına iletilen istek; yanıt kanal üzerinden döner.
pub struct Request {
    pub payload: Value,
    pub reply: mpsc::Sender<Value>,
}

/// Sunucu iş parçacığını başlatır. İstekler `target` penceresine WM_APP_IPC ile gelir
/// (lParam = Box<Request> işaretçisi; alan taraf Box::from_raw ile geri almalı).
pub fn start_server(target: HWND) {
    let target = target.0 as isize;
    std::thread::spawn(move || {
        let name = wide(&pipe_name());
        loop {
            let pipe = unsafe {
                CreateNamedPipeW(
                    PCWSTR(name.as_ptr()),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    PIPE_UNLIMITED_INSTANCES,
                    65536,
                    65536,
                    0,
                    None,
                )
            };
            if pipe.is_invalid() {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
            unsafe {
                let connected = ConnectNamedPipe(pipe, None).is_ok() || GetLastError() == ERROR_PIPE_CONNECTED;
                if connected {
                    if let Some(line) = read_line(pipe) {
                        let payload: Value = serde_json::from_str(&line).unwrap_or(serde_json::json!({"cmd": "describe"}));
                        let (tx, rx) = mpsc::channel();
                        let req = Box::new(Request { payload, reply: tx });
                        let ptr = Box::into_raw(req);
                        if PostMessageW(Some(HWND(target as *mut _)), WM_APP_IPC, WPARAM(0), LPARAM(ptr as isize)).is_err() {
                            drop(Box::from_raw(ptr));
                        } else {
                            let resp = rx
                                .recv_timeout(Duration::from_secs(20))
                                .unwrap_or(serde_json::json!({"ok": false, "error": "zaman aşımı"}));
                            let mut out = serde_json::to_vec(&resp).unwrap_or_default();
                            out.push(b'\n');
                            let _ = WriteFile(pipe, Some(&out), None, None);
                            let _ = FlushFileBuffers(pipe);
                        }
                    }
                }
                let _ = DisconnectNamedPipe(pipe);
                let _ = CloseHandle(pipe);
            }
        }
    });
}

unsafe fn read_line(h: HANDLE) -> Option<String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let mut n = 0u32;
        if unsafe { ReadFile(h, Some(&mut chunk), Some(&mut n), None) }.is_err() || n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n as usize]);
        if buf.contains(&b'\n') {
            break;
        }
    }
    let s = String::from_utf8_lossy(&buf).to_string();
    let line = s.split('\n').next().unwrap_or("").trim().to_string();
    (!line.is_empty()).then_some(line)
}

/// Çalışan Parsel'e komut gönderir. Uygulama kapalıysa (ya da yanıt vermiyorsa) None.
pub fn send_to_running(payload: &Value, timeout_ms: u32) -> Option<Value> {
    let (tx, rx) = mpsc::channel();
    let p = payload.clone();
    std::thread::spawn(move || {
        let _ = tx.send(send_blocking(&p));
    });
    rx.recv_timeout(Duration::from_millis(timeout_ms as u64)).ok().flatten()
}

fn send_blocking(payload: &Value) -> Option<Value> {
    let name = wide(&pipe_name());
    unsafe {
        if !WaitNamedPipeW(PCWSTR(name.as_ptr()), 300).as_bool() {
            return None;
        }
        let h = CreateFileW(
            PCWSTR(name.as_ptr()),
            (GENERIC_READ | GENERIC_WRITE).0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
        .ok()?;
        let mut data = serde_json::to_vec(payload).ok()?;
        data.push(b'\n');
        let _ = WriteFile(h, Some(&data), None, None);
        let _ = FlushFileBuffers(h);
        let line = read_line(h);
        let _ = CloseHandle(h);
        Some(line.and_then(|l| serde_json::from_str(&l).ok()).unwrap_or(serde_json::json!({"ok": true})))
    }
}
