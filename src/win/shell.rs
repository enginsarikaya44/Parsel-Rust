//! Kabuk yardımcıları: masaüstü klasörleri, sistem simgeleri, masaüstü simgelerini gizleme,
//! dosya işlemleri, başlangıç kaydı, DWM efektleri, ekranlar.

use std::ffi::c_void;
use windows::core::{BOOL, PCSTR, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::Debug::WriteProcessMemory;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Memory::*;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::{from_pwstr, wide, WStr};
use crate::desktop;

// ================================================================== folders
pub fn desktop_dirs() -> Vec<String> {
    let mut out = vec![];
    for id in [&FOLDERID_Desktop, &FOLDERID_PublicDesktop] {
        unsafe {
            if let Ok(p) = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None) {
                let s = from_pwstr(p);
                CoTaskMemFree(Some(p.0 as *const c_void));
                if !s.is_empty() && std::path::Path::new(&s).is_dir() {
                    out.push(s);
                }
            }
        }
    }
    if out.is_empty() {
        if let Ok(h) = std::env::var("USERPROFILE") {
            out.push(format!("{h}\\Desktop"));
        }
    }
    out
}

fn reg_dword(root: HKEY, sub: &str, name: &str) -> Option<u32> {
    let mut v: u32 = 0;
    let mut sz = 4u32;
    let (s, n) = (WStr::new(sub), WStr::new(name));
    let r = unsafe {
        RegGetValueW(root, s.pcwstr(), n.pcwstr(), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut c_void), Some(&mut sz))
    };
    (r == ERROR_SUCCESS).then_some(v)
}

/// Kayıt defterinden metin değeri (REG_SZ / REG_EXPAND_SZ, ortam değişkenleri açılmış).
pub fn reg_string(root: HKEY, sub: &str, name: Option<&str>) -> Option<String> {
    let s = WStr::new(sub);
    let n = name.map(WStr::new);
    let np = n.as_ref().map(|n| n.pcwstr()).unwrap_or(PCWSTR::null());
    let mut sz = 0u32;
    unsafe {
        if RegGetValueW(root, s.pcwstr(), np, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ, None, None, Some(&mut sz)) != ERROR_SUCCESS {
            return None;
        }
        let mut buf = vec![0u16; (sz as usize / 2) + 2];
        sz = (buf.len() * 2) as u32;
        if RegGetValueW(root, s.pcwstr(), np, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ, None, Some(buf.as_mut_ptr() as *mut c_void), Some(&mut sz)) != ERROR_SUCCESS {
            return None;
        }
        Some(expand_env(&super::from_wide(&buf)))
    }
}

/// "%SystemRoot%\x" gibi ortam değişkenlerini açar.
pub fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find('%') {
            Some(j) => {
                let name = &after[..j];
                match std::env::var(name) {
                    Ok(v) if !name.is_empty() => out.push_str(&v),
                    _ => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[j + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// "Masaüstü simgesi ayarları"nda açık olan sistem simgeleri.
pub fn enabled_system_items() -> Vec<String> {
    let key = r"Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel";
    desktop::SYSTEM_ITEMS
        .iter()
        .filter(|(guid, default_on, _)| match reg_dword(HKEY_CURRENT_USER, key, guid) {
            Some(v) => v == 0,
            None => *default_on,
        })
        .map(|(g, ..)| format!("shell:::{g}"))
        .collect()
}

pub fn shell_item(path: &str) -> Option<IShellItem> {
    let parse = path.strip_prefix("shell:").unwrap_or(path);
    let w = WStr::new(parse);
    unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(w.pcwstr(), None).ok() }
}

pub fn shell_display_name(path: &str) -> Option<String> {
    let item = shell_item(path)?;
    unsafe {
        let p = item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?;
        let s = from_pwstr(p);
        CoTaskMemFree(Some(p.0 as *const c_void));
        Some(s)
    }
}

/// Masaüstünü tarar, sistem simgelerinin adlarını önbelleğe yazar.
pub fn scan_desktop() -> Vec<String> {
    let system = enabled_system_items();
    for s in &system {
        if let Some(n) = shell_display_name(s) {
            desktop::set_shell_name(s, &n);
        }
    }
    desktop::scan_dirs(&desktop_dirs(), &system)
}

pub fn in_desktop(path: &str) -> bool {
    if desktop::is_shell(path) {
        return true;
    }
    let parent = std::path::Path::new(path).parent().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default();
    desktop_dirs().iter().any(|d| d.to_lowercase() == parent)
}

// ============================================================ desktop window
pub fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn find_defview() -> Option<HWND> {
    unsafe {
        if let Ok(pm) = FindWindowW(windows::core::w!("Progman"), PCWSTR::null()) {
            if let Ok(dv) = FindWindowExW(Some(pm), None, windows::core::w!("SHELLDLL_DefView"), PCWSTR::null()) {
                return Some(dv);
            }
        }
        let mut found = HWND::default();
        unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
            unsafe {
                if let Ok(dv) = FindWindowExW(Some(h), None, windows::core::w!("SHELLDLL_DefView"), PCWSTR::null()) {
                    *(l.0 as *mut HWND) = dv;
                    return false.into();
                }
            }
            true.into()
        }
        let _ = EnumWindows(Some(cb), LPARAM(&mut found as *mut HWND as isize));
        (!found.is_invalid()).then_some(found)
    }
}

fn desktop_listview() -> Option<(HWND, HWND)> {
    let dv = find_defview()?;
    let lv = unsafe { FindWindowExW(Some(dv), None, windows::core::w!("SysListView32"), PCWSTR::null()).ok()? };
    Some((dv, lv))
}

pub fn desktop_icons_visible() -> bool {
    desktop_listview().map(|(_, lv)| unsafe { IsWindowVisible(lv).as_bool() }).unwrap_or(true)
}

pub fn set_desktop_icons_visible(visible: bool) {
    if let Some((dv, lv)) = desktop_listview() {
        unsafe {
            if IsWindowVisible(lv).as_bool() != visible {
                // Gezgin meşgulse bekleme: en çok 1 sn
                let _ = SendMessageTimeoutW(dv, WM_COMMAND, WPARAM(0x7402), LPARAM(0), SMTO_ABORTIFHUNG | SMTO_NORMAL, 1000, None);
            }
        }
    }
}

pub fn is_desktop_point(x: i32, y: i32) -> bool {
    unsafe {
        let h = WindowFromPoint(POINT { x, y });
        if h.is_invalid() {
            return false;
        }
        let c = class_name(h);
        if matches!(c.as_str(), "WorkerW" | "Progman" | "SHELLDLL_DefView") {
            return true;
        }
        if c == "SysListView32" {
            if let Ok(p) = GetParent(h) {
                return class_name(p) == "SHELLDLL_DefView";
            }
        }
        false
    }
}

/// Noktada görünür bir masaüstü simgesi var mı? (explorer belleğinde LVM_HITTEST)
pub fn desktop_icon_at(x: i32, y: i32) -> bool {
    let Some((_, lv)) = desktop_listview() else { return false };
    unsafe {
        if !IsWindowVisible(lv).as_bool() {
            return false;
        }
        let mut pt = POINT { x, y };
        let _ = ScreenToClient(lv, &mut pt);
        let mut pid = 0u32;
        GetWindowThreadProcessId(lv, Some(&mut pid));
        let Ok(hp) = OpenProcess(PROCESS_VM_OPERATION | PROCESS_VM_READ | PROCESS_VM_WRITE | PROCESS_QUERY_INFORMATION, false, pid) else {
            return false;
        };
        let mem = VirtualAllocEx(hp, None, 64, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        let mut hit = false;
        if !mem.is_null() {
            let data: [i32; 6] = [pt.x, pt.y, 0, -1, 0, 0];
            let _ = WriteProcessMemory(hp, mem, data.as_ptr() as *const c_void, 24, None);
            let mut res: usize = usize::MAX;
            let ok = SendMessageTimeoutW(lv, 0x1012, WPARAM(0), LPARAM(mem as isize), SMTO_ABORTIFHUNG | SMTO_NORMAL, 300, Some(&mut res));
            hit = ok.0 != 0 && (res as isize) >= 0;
            let _ = VirtualFreeEx(hp, mem, 0, MEM_RELEASE);
        }
        let _ = CloseHandle(hp);
        hit
    }
}

/// Ekranda simge durumuna küçültülmemiş normal bir uygulama penceresi var mı?
pub fn app_windows_visible(exclude: &[HWND]) -> bool {
    struct Ctx<'a> {
        exclude: &'a [HWND],
        found: bool,
    }
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        unsafe {
            let ctx = &mut *(l.0 as *mut Ctx);
            if ctx.exclude.contains(&h) || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
                return true.into();
            }
            if GetWindowTextLengthW(h) == 0 {
                return true.into();
            }
            if GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
                return true.into();
            }
            let c = class_name(h);
            if matches!(c.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow") {
                return true.into();
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut c_void, 4);
            if cloaked != 0 {
                return true.into();
            }
            ctx.found = true;
            false.into()
        }
    }
    let mut ctx = Ctx { exclude, found: false };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    ctx.found
}

// ================================================================ z-order
pub fn send_to_bottom(hwnd: HWND) {
    unsafe {
        let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

pub fn bring_to_top(hwnd: HWND) {
    unsafe {
        let _ = SetWindowPos(hwnd, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

// ================================================================ file ops
pub fn shell_execute(path: &str, verb: Option<&str>) {
    let p = WStr::new(path);
    let v = verb.map(WStr::new);
    unsafe {
        ShellExecuteW(None, v.as_ref().map(|v| v.pcwstr()).unwrap_or(PCWSTR::null()), p.pcwstr(), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

/// Programı bağımsız değişkenlerle başlatır.
pub fn launch(path: &str, args: &str) -> Result<(), String> {
    let (p, a) = (WStr::new(path), WStr::new(args));
    let r = unsafe { ShellExecuteW(None, windows::core::w!("open"), p.pcwstr(), a.pcwstr(), PCWSTR::null(), SW_SHOWNORMAL) };
    if r.0 as isize > 32 { Ok(()) } else { Err(format!("{path} başlatılamadı")) }
}

/// Verilen süreç kapanana kadar bekler (en çok `ms`).
pub fn wait_pid(pid: u32, ms: u32) {
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let _ = WaitForSingleObject(h, ms);
            let _ = CloseHandle(h);
        }
    }
}

pub fn show_properties(path: &str) {
    let p = WStr::new(path);
    unsafe {
        let _ = SHObjectProperties(None, SHOP_FILEPATH, p.pcwstr(), PCWSTR::null());
    }
}

pub fn open_location(path: &str) {
    if desktop::is_shell(path) {
        return shell_execute(path, None);
    }
    let p = WStr::new(path);
    unsafe {
        let pidl = ILCreateFromPathW(p.pcwstr());
        if !pidl.is_null() {
            let _ = SHOpenFolderAndSelectItems(pidl, None, 0);
            ILFree(Some(pidl as *const ITEMIDLIST));
        }
    }
}

pub fn recycle(paths: &[String]) -> bool {
    if paths.is_empty() {
        return false;
    }
    let mut from: Vec<u16> = vec![];
    for p in paths {
        from.extend(p.encode_utf16());
        from.push(0);
    }
    from.push(0);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: FOF_ALLOWUNDO.0 as u16,
        ..Default::default()
    };
    unsafe { SHFileOperationW(&mut op) == 0 && !op.fAnyOperationsAborted.as_bool() }
}

// ================================================================ startup
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub fn set_start_with_windows(on: bool) {
    let key = WStr::new(RUN_KEY);
    let name = WStr::new("Parsel");
    unsafe {
        if on {
            let exe = std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
            let val = wide(&format!("\"{exe}\""));
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, key.pcwstr(), name.pcwstr(), REG_SZ.0, Some(val.as_ptr() as *const c_void), (val.len() * 2) as u32);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, key.pcwstr(), name.pcwstr());
        }
    }
}

pub fn system_dark() -> bool {
    reg_dword(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme")
        .map(|v| v == 0)
        .unwrap_or(true)
}

pub fn memory_mb() -> f64 {
    unsafe {
        let mut pmc = PROCESS_MEMORY_COUNTERS { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb).is_ok() {
            return pmc.WorkingSetSize as f64 / 1048576.0;
        }
    }
    0.0
}

// ================================================================== DWM
#[repr(C)]
struct AccentPolicy {
    state: i32,
    flags: i32,
    color: u32,
    anim: i32,
}
#[repr(C)]
struct WinCompAttrData {
    attr: i32,
    data: *mut c_void,
    size: usize,
}
type SetWcaFn = unsafe extern "system" fn(HWND, *mut WinCompAttrData) -> BOOL;

fn user32_proc(name: &[u8]) -> Option<unsafe extern "system" fn() -> isize> {
    unsafe {
        let h = GetModuleHandleW(windows::core::w!("user32.dll")).ok()?;
        GetProcAddress(h, PCSTR(name.as_ptr()))
    }
}

/// mode: 0 kapalı, 3 bulanıklık, 4 akrilik. argb: renk.
pub fn set_blur(hwnd: HWND, mode: i32, argb: u32) {
    let Some(f) = user32_proc(b"SetWindowCompositionAttribute\0") else { return };
    let f: SetWcaFn = unsafe { std::mem::transmute(f) };
    let (a, r, g, b) = (argb >> 24, (argb >> 16) & 255, (argb >> 8) & 255, argb & 255);
    let mut accent = AccentPolicy { state: mode, flags: if mode == 4 { 2 } else { 0 }, color: (a << 24) | (b << 16) | (g << 8) | r, anim: 0 };
    let mut data = WinCompAttrData { attr: 19, data: &mut accent as *mut _ as *mut c_void, size: std::mem::size_of::<AccentPolicy>() };
    unsafe {
        let _ = f(hwnd, &mut data);
    }
}

pub fn extend_frame(hwnd: HWND) {
    let m = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
    unsafe {
        let _ = DwmExtendFrameIntoClientArea(hwnd, &m);
    }
}

pub fn set_round_corners(hwnd: HWND, round: bool) {
    let pref = if round { DWMWCP_ROUND } else { DWMWCP_DONOTROUND };
    let none_color: u32 = 0xFFFFFFFE; // DWMWA_COLOR_NONE: Windows'un ince kenarını kaldır
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &pref as *const _ as *const c_void, 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &none_color as *const u32 as *const c_void, 4);
    }
}

pub fn set_dark_titlebar(hwnd: HWND, dark: bool) {
    let v: BOOL = dark.into();
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &v as *const BOOL as *const c_void, 4);
    }
}

/// Bağlam menülerini koyu/açık temaya ayarlar (uxtheme sıra numarası 135 / 136).
pub fn set_menu_theme(dark: bool) {
    unsafe {
        let Ok(h) = LoadLibraryW(windows::core::w!("uxtheme.dll")) else { return };
        if let Some(f) = GetProcAddress(h, PCSTR(135 as *const u8)) {
            let f: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            f(if dark { 2 } else { 3 });
        }
        if let Some(f) = GetProcAddress(h, PCSTR(136 as *const u8)) {
            let f: unsafe extern "system" fn() = std::mem::transmute(f);
            f();
        }
    }
}

// ================================================================ monitors
#[derive(Clone, Copy, Debug)]
pub struct Monitor {
    pub rect: RECT,
    pub work: RECT,
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn cb(h: HMONITOR, _dc: HDC, _r: *mut RECT, l: LPARAM) -> BOOL {
        unsafe {
            let v = &mut *(l.0 as *mut Vec<Monitor>);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(h, &mut mi).as_bool() {
                v.push(Monitor { rect: mi.rcMonitor, work: mi.rcWork });
            }
        }
        true.into()
    }
    let mut v: Vec<Monitor> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

pub fn monitor_at(x: i32, y: i32) -> Monitor {
    unsafe {
        let h = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(h, &mut mi);
        Monitor { rect: mi.rcMonitor, work: mi.rcWork }
    }
}

pub fn primary_monitor() -> Monitor {
    monitor_at(0, 0)
}

pub fn dpi_at(x: i32, y: i32) -> f32 {
    unsafe {
        let h = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = windows::Win32::UI::HiDpi::GetDpiForMonitor(h, windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        dx as f32 / 96.0
    }
}

pub fn cursor_pos() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

pub fn message_box(text: &str, title: &str, flags: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let (t, c) = (WStr::new(text), WStr::new(title));
    unsafe { MessageBoxW(None, t.pcwstr(), c.pcwstr(), flags | MB_SETFOREGROUND) }
}

pub fn confirm(text: &str, title: &str) -> bool {
    message_box(text, title, MB_YESNO | MB_ICONQUESTION) == IDYES
}

/// Dosya kaydet/aç iletişim kutusu (JSON)
pub fn file_dialog(save: bool, default_name: &str) -> Option<String> {
    use windows::Win32::UI::Controls::Dialogs::*;
    let mut buf = [0u16; 1024];
    for (i, c) in default_name.encode_utf16().enumerate().take(1000) {
        buf[i] = c;
    }
    let filter: Vec<u16> = "JSON (*.json)\0*.json\0\0".encode_utf16().collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrDefExt: windows::core::w!("json"),
        Flags: if save { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST },
        ..Default::default()
    };
    let ok = unsafe { if save { GetSaveFileNameW(&mut ofn).as_bool() } else { GetOpenFileNameW(&mut ofn).as_bool() } };
    ok.then(|| super::from_wide(&buf))
}

// ================================================================ folders & file ops
/// Klasör seçme iletişim kutusu
pub fn pick_folder(owner: Option<HWND>, title: &str) -> Option<String> {
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dlg.GetOptions().unwrap_or_default();
        let _ = dlg.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST);
        let t = WStr::new(title);
        let _ = dlg.SetTitle(t.pcwstr());
        dlg.Show(owner).ok()?;
        let item = dlg.GetResult().ok()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = from_pwstr(p);
        CoTaskMemFree(Some(p.0 as *const c_void));
        (!s.is_empty()).then_some(s)
    }
}

/// Dosyaları bir klasöre taşır (aynı sürücü) ya da kopyalar (farklı sürücü). Gezgin gibi geri alınabilir.
pub fn move_or_copy_into(paths: &[String], dest: &str) -> bool {
    let files: Vec<&String> = paths.iter().filter(|p| !desktop::is_shell(p)).collect();
    if files.is_empty() {
        return false;
    }
    let drive = |p: &str| p.chars().take(2).collect::<String>().to_lowercase();
    let same = files.iter().all(|p| drive(p) == drive(dest));
    let mut from: Vec<u16> = vec![];
    for p in &files {
        from.extend(p.encode_utf16());
        from.push(0);
    }
    from.push(0);
    let mut to: Vec<u16> = dest.encode_utf16().collect();
    to.push(0);
    to.push(0);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: if same { FO_MOVE } else { FO_COPY },
        pFrom: PCWSTR(from.as_ptr()),
        pTo: PCWSTR(to.as_ptr()),
        fFlags: FOF_ALLOWUNDO.0 as u16,
        ..Default::default()
    };
    unsafe { SHFileOperationW(&mut op) == 0 && !op.fAnyOperationsAborted.as_bool() }
}

pub fn monitor_signature() -> String {
    let rects: Vec<(i32, i32, i32, i32)> =
        monitors().iter().map(|m| (m.rect.left, m.rect.top, m.rect.right - m.rect.left, m.rect.bottom - m.rect.top)).collect();
    crate::core::layout_signature(&rects)
}

pub fn work_areas() -> Vec<(i32, i32, i32, i32)> {
    let prim = primary_monitor().work;
    let mut v: Vec<(i32, i32, i32, i32)> = vec![(prim.left, prim.top, prim.right, prim.bottom)];
    for m in monitors() {
        let w = (m.work.left, m.work.top, m.work.right, m.work.bottom);
        if !v.contains(&w) {
            v.push(w);
        }
    }
    v
}
