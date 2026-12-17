//! Masaüstüne çift tıklama (WH_MOUSE_LL), ön plan penceresi değişimi (WinEvent) ve masaüstü klasör izleyicisi.

use std::cell::Cell;
use std::sync::atomic::{AtomicIsize, Ordering};

use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{WaitForMultipleObjects, INFINITE};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::shell;

pub const WM_APP_DESKTOP_DBL: u32 = WM_APP + 10;
pub const WM_APP_FOREGROUND: u32 = WM_APP + 11;
pub const WM_APP_DESKTOP_CHANGED: u32 = WM_APP + 12;
pub const WM_APP_PORTAL_CHANGED: u32 = WM_APP + 13;

static TARGET: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static LAST: Cell<(i32, i32, u32)> = const { Cell::new((0, 0, 0)) };
    static MOUSE_HOOK: Cell<isize> = const { Cell::new(0) };
    static FG_HOOK: Cell<isize> = const { Cell::new(0) };
}

fn post(msg: u32, w: usize, l: isize) {
    let h = HWND(TARGET.load(Ordering::Relaxed) as *mut _);
    if !h.is_invalid() {
        unsafe {
            let _ = PostMessageW(Some(h), msg, WPARAM(w), LPARAM(l));
        }
    }
}

unsafe extern "system" fn mouse_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == 0 && w.0 as u32 == WM_LBUTTONDOWN {
        let ms = unsafe { &*(l.0 as *const MSLLHOOKSTRUCT) };
        let (x, y, t) = (ms.pt.x, ms.pt.y, ms.time);
        let (lx, ly, lt) = LAST.with(|c| c.get());
        let dt = t.wrapping_sub(lt);
        let dbl = unsafe { GetDoubleClickTime() };
        if lt != 0 && dt <= dbl && (x - lx).abs() <= 4 && (y - ly).abs() <= 4 && shell::is_desktop_point(x, y) {
            LAST.with(|c| c.set((0, 0, 0)));
            post(WM_APP_DESKTOP_DBL, x as u32 as usize, y as isize);
        } else {
            LAST.with(|c| c.set((x, y, t)));
        }
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}

unsafe extern "system" fn win_event(_h: HWINEVENTHOOK, _ev: u32, hwnd: HWND, _o: i32, _c: i32, _t: u32, _ms: u32) {
    post(WM_APP_FOREGROUND, hwnd.0 as usize, 0);
}

/// Kanca iş parçacığına: wParam=1 fare kancasını kur, 0 kaldır.
const WM_HOOK_MOUSE: u32 = WM_APP + 1;
static MOUSE_WANTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

unsafe fn set_mouse_hook_here(on: bool) {
    let cur = MOUSE_HOOK.with(|c| c.get());
    if on && cur == 0 {
        let hmod = unsafe { GetModuleHandleW(None) }.ok().map(|m| HINSTANCE(m.0));
        if let Ok(h) = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hmod, 0) } {
            MOUSE_HOOK.with(|c| c.set(h.0 as isize));
        }
    } else if !on && cur != 0 {
        unsafe {
            let _ = UnhookWindowsHookEx(HHOOK(cur as *mut _));
        }
        MOUSE_HOOK.with(|c| c.set(0));
        LAST.with(|c| c.set((0, 0, 0)));
    }
}

/// Düşük düzey fare kancası yalnızca "çift tıklayınca gizle" açıkken kurulur.
/// Kapalıyken sistemdeki her fare hareketi Parsel'e uğramaz.
pub fn set_mouse_hook(on: bool) {
    if MOUSE_WANTED.swap(on, Ordering::Relaxed) == on {
        return;
    }
    let tid = HOOK_THREAD.load(Ordering::Relaxed);
    if tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(tid, WM_HOOK_MOUSE, WPARAM(on as usize), LPARAM(0));
        }
    }
}

static HOOK_THREAD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Kancaları kendi ileti döngüsü olan ayrı bir iş parçacığında kurar.
/// Böylece arayüz meşgulken bile sistemin faresi asla beklemez.
pub fn install(target: HWND, mouse: bool) {
    TARGET.store(target.0 as isize, Ordering::Relaxed);
    MOUSE_WANTED.store(mouse, Ordering::Relaxed);
    std::thread::spawn(|| unsafe {
        HOOK_THREAD.store(windows::Win32::System::Threading::GetCurrentThreadId(), Ordering::Relaxed);
        set_mouse_hook_here(MOUSE_WANTED.load(Ordering::Relaxed));
        let h = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT);
        FG_HOOK.with(|c| c.set(h.0 as isize));
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if m.hwnd.is_invalid() && m.message == WM_HOOK_MOUSE {
                set_mouse_hook_here(m.wParam.0 != 0);
                continue;
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        let mh = MOUSE_HOOK.with(|c| c.replace(0));
        if mh != 0 {
            let _ = UnhookWindowsHookEx(HHOOK(mh as *mut _));
        }
        let fh = FG_HOOK.with(|c| c.replace(0));
        if fh != 0 {
            let _ = UnhookWinEvent(HWINEVENTHOOK(fh as *mut _));
        }
    });
}

pub fn uninstall() {
    let tid = HOOK_THREAD.swap(0, Ordering::Relaxed);
    if tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

/// Masaüstü klasörlerini izleyen iş parçacığı; değişiklikte WM_APP_DESKTOP_CHANGED gönderir.
pub fn watch_dirs(dirs: Vec<String>) {
    watch_dirs_msg(dirs, WM_APP_DESKTOP_CHANGED);
}

/// Klasörleri izler; değişiklikte `msg` gönderir.
pub fn watch_dirs_msg(dirs: Vec<String>, msg: u32) {
    std::thread::spawn(move || unsafe {
        let mut handles = vec![];
        for d in &dirs {
            let w = super::wide(d);
            let h = FindFirstChangeNotificationW(
                windows::core::PCWSTR(w.as_ptr()),
                false,
                FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_ATTRIBUTES,
            );
            if let Ok(h) = h {
                if !h.is_invalid() {
                    handles.push(h);
                }
            }
        }
        if handles.is_empty() {
            return;
        }
        loop {
            let r = WaitForMultipleObjects(&handles, false, INFINITE);
            let i = r.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
            if i >= handles.len() {
                std::thread::sleep(std::time::Duration::from_secs(2));
                continue;
            }
            post(msg, 0, 0);
            if FindNextChangeNotification(handles[i]).is_err() {
                return;
            }
        }
    });
}
