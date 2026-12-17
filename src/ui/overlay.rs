//! Yardımcı pencereler: hizalama kılavuzları, sekme hayaleti, yerinde yeniden adlandırma kutusu.

use std::cell::RefCell;

use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::win::{from_wide, wide, WStr};

pub fn hinstance() -> HINSTANCE {
    unsafe { GetModuleHandleW(None).map(|m| HINSTANCE(m.0)).unwrap_or_default() }
}

pub fn register_class(name: &str, proc_: WNDPROC, dblclks: bool, bg: Option<HBRUSH>) {
    let w = WStr::new(name);
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: if dblclks { CS_DBLCLKS } else { WNDCLASS_STYLES(0) },
        lpfnWndProc: proc_,
        hInstance: hinstance(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        hbrBackground: bg.unwrap_or_default(),
        lpszClassName: w.pcwstr(),
        hIcon: super::app::app_icon(),
        ..Default::default()
    };
    unsafe {
        RegisterClassExW(&wc);
    }
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}

// ================================================================ guides
pub struct Guides {
    v: HWND,
    h: HWND,
}

unsafe extern "system" fn guide_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_PAINT {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            let br = CreateSolidBrush(rgb(0x4C, 0xC2, 0xFF));
            let mut rc = RECT::default();
            let _ = GetClientRect(h, &mut rc);
            FillRect(dc, &rc, br);
            let _ = DeleteObject(br.into());
            let _ = EndPaint(h, &ps);
            return LRESULT(0);
        }
        DefWindowProcW(h, m, w, l)
    }
}

fn overlay_window(class: &str, alpha: u8) -> HWND {
    let c = WStr::new(class);
    unsafe {
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            c.pcwstr(),
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(hinstance()),
            None,
        )
        .unwrap_or_default();
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), alpha, LWA_ALPHA);
        h
    }
}

impl Guides {
    pub fn new() -> Guides {
        register_class("ParselGuide", Some(guide_proc), false, None);
        Guides { v: overlay_window("ParselGuide", 210), h: overlay_window("ParselGuide", 210) }
    }

    /// lines: ('v', x) / ('h', y), rect: ekran sınırları
    pub fn show(&self, lines: &[(char, i32)], screen: RECT) {
        let mut vs = false;
        let mut hs = false;
        for &(k, v) in lines {
            unsafe {
                if k == 'v' && !vs {
                    vs = true;
                    let _ = SetWindowPos(self.v, Some(HWND_TOPMOST), v, screen.top, 1, screen.bottom - screen.top, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                } else if k == 'h' && !hs {
                    hs = true;
                    let _ = SetWindowPos(self.h, Some(HWND_TOPMOST), screen.left, v, screen.right - screen.left, 1, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                }
            }
        }
        unsafe {
            if !vs {
                let _ = ShowWindow(self.v, SW_HIDE);
            }
            if !hs {
                let _ = ShowWindow(self.h, SW_HIDE);
            }
        }
    }

    pub fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.v, SW_HIDE);
            let _ = ShowWindow(self.h, SW_HIDE);
        }
    }
}

// ================================================================ ghost
thread_local! {
    static GHOST_TEXT: RefCell<String> = const { RefCell::new(String::new()) };
}

unsafe extern "system" fn ghost_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_PAINT {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(h, &mut rc);
            let bg = CreateSolidBrush(rgb(36, 36, 44));
            FillRect(dc, &rc, bg);
            let _ = DeleteObject(bg.into());
            let border = CreateSolidBrush(rgb(0x4C, 0xC2, 0xFF));
            let _ = FrameRect(dc, &rc, border);
            let _ = DeleteObject(border.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, rgb(255, 255, 255));
            let font = ui_font(-15, true);
            let old = SelectObject(dc, font.into());
            let mut text = GHOST_TEXT.with(|t| wide(&t.borrow()));
            text.pop();
            let mut tr = RECT { left: 12, top: 6, right: rc.right - 8, bottom: 30 };
            DrawTextW(dc, &mut text, &mut tr, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
            SelectObject(dc, old);
            let _ = DeleteObject(font.into());
            let tile = CreateSolidBrush(rgb(80, 80, 92));
            for i in 0..3 {
                let r = RECT { left: 12 + i * 22, top: 36, right: 28 + i * 22, bottom: 52 };
                FillRect(dc, &r, tile);
            }
            let _ = DeleteObject(tile.into());
            let _ = EndPaint(h, &ps);
            return LRESULT(0);
        }
        DefWindowProcW(h, m, w, l)
    }
}

pub fn ui_font(height: i32, bold: bool) -> HFONT {
    let face = wide("Segoe UI");
    let mut lf = LOGFONTW { lfHeight: height, lfWeight: if bold { 600 } else { 400 }, lfQuality: CLEARTYPE_QUALITY, ..Default::default() };
    for (i, c) in face.iter().enumerate().take(31) {
        lf.lfFaceName[i] = *c;
    }
    unsafe { CreateFontIndirectW(&lf) }
}

pub struct Ghost {
    hwnd: HWND,
}

impl Ghost {
    pub fn new() -> Ghost {
        register_class("ParselGhost", Some(ghost_proc), false, None);
        Ghost { hwnd: overlay_window("ParselGhost", 225) }
    }

    pub fn show(&self, text: &str, x: i32, y: i32) {
        GHOST_TEXT.with(|t| *t.borrow_mut() = text.to_string());
        let w = (text.chars().count() as i32 * 8 + 48).clamp(120, 280);
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x + 12, y + 8, w, 62, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            let _ = InvalidateRect(Some(self.hwnd), None, true);
        }
    }

    pub fn move_to(&self, x: i32, y: i32) {
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x + 12, y + 8, 0, 0, SWP_NOACTIVATE | SWP_NOSIZE);
        }
    }

    pub fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}

// ================================================================ rename box
#[derive(Clone, Debug)]
pub enum RenameTarget {
    Item(String),
    Tab(String),
}

pub struct RenameBox {
    pub popup: HWND,
    pub edit: HWND,
    pub target: RenameTarget,
    font: HFONT,
    done: bool,
}

thread_local! {
    static RENAME: RefCell<Option<RenameBox>> = const { RefCell::new(None) };
    static EDIT_BRUSH: RefCell<Option<HBRUSH>> = const { RefCell::new(None) };
}

unsafe extern "system" fn rename_popup_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_CTLCOLOREDIT {
            let dc = HDC(w.0 as *mut _);
            SetTextColor(dc, rgb(255, 255, 255));
            SetBkColor(dc, rgb(43, 43, 43));
            let br = EDIT_BRUSH.with(|b| *b.borrow_mut().get_or_insert_with(|| CreateSolidBrush(rgb(43, 43, 43))));
            return LRESULT(br.0 as isize);
        }
        if m == WM_ACTIVATE && (w.0 & 0xffff) as u32 == WA_INACTIVE {
            finish_rename(true);
        }
        DefWindowProcW(h, m, w, l)
    }
}

unsafe extern "system" fn edit_subclass(h: HWND, m: u32, w: WPARAM, l: LPARAM, _id: usize, _data: usize) -> LRESULT {
    unsafe {
        if m == WM_KEYDOWN && w.0 as u16 == VK_RETURN.0 {
            finish_rename(true);
            return LRESULT(0);
        }
        if m == WM_KEYDOWN && w.0 as u16 == VK_ESCAPE.0 {
            finish_rename(false);
            return LRESULT(0);
        }
        if m == WM_CHAR && (w.0 == 13 || w.0 == 27) {
            return LRESULT(0);
        }
        if m == WM_KILLFOCUS {
            finish_rename(true);
        }
        DefSubclassProc(h, m, w, l)
    }
}

pub fn begin_rename(owner: HWND, target: RenameTarget, text: &str, x: i32, y: i32, w: i32, h: i32, scale: f32) {
    finish_rename(true);
    register_class("ParselRename", Some(rename_popup_proc), false, None);
    let c = WStr::new("ParselRename");
    let t = WStr::new(text);
    unsafe {
        let Ok(popup) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            c.pcwstr(),
            PCWSTR::null(),
            WS_POPUP | WS_BORDER,
            x,
            y,
            w,
            h,
            Some(owner),
            None,
            Some(hinstance()),
            None,
        ) else {
            return;
        };
        let Ok(edit) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            windows::core::w!("EDIT"),
            t.pcwstr(),
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE((ES_AUTOHSCROLL | ES_CENTER) as u32),
            2,
            2,
            w - 6,
            h - 6,
            Some(popup),
            None,
            Some(hinstance()),
            None,
        ) else {
            let _ = DestroyWindow(popup);
            return;
        };
        let font = ui_font(-(13.0 * scale) as i32, false);
        SendMessageW(edit, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        let _ = SetWindowSubclass(edit, Some(edit_subclass), 1, 0);
        RENAME.with(|r| *r.borrow_mut() = Some(RenameBox { popup, edit, target, font, done: false }));
        let _ = ShowWindow(popup, SW_SHOW);
        let _ = SetForegroundWindow(popup);
        let _ = SetFocus(Some(edit));
        SendMessageW(edit, 0x00B1, Some(WPARAM(0)), Some(LPARAM(-1))); // EM_SETSEL: hepsini seç
    }
}

pub fn finish_rename(commit: bool) {
    let rb = RENAME.with(|r| {
        let mut b = r.borrow_mut();
        match b.as_mut() {
            Some(x) if !x.done => {
                x.done = true;
                b.take()
            }
            _ => None,
        }
    });
    let Some(rb) = rb else { return };
    unsafe {
        let len = GetWindowTextLengthW(rb.edit);
        let mut buf = vec![0u16; len as usize + 1];
        GetWindowTextW(rb.edit, &mut buf);
        let text = from_wide(&buf).trim().to_string();
        let _ = DestroyWindow(rb.popup);
        let _ = DeleteObject(rb.font.into());
        if commit && !text.is_empty() {
            let target = rb.target.clone();
            super::app::defer(Box::new(move || super::app::app().rename_commit(target, text)));
        }
    }
}

pub fn renaming() -> bool {
    RENAME.with(|r| r.borrow().is_some())
}
