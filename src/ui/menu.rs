//! Yerel açılır menüler (koyu tema destekli) ve renk örneği simgeleri.

use std::cell::RefCell;
use std::rc::Rc;

use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::win::gfx::Color;
use crate::win::wide;

type Action = Box<dyn FnOnce()>;

pub struct Menu {
    h: HMENU,
    actions: Rc<RefCell<Vec<Option<Action>>>>,
    bitmaps: Rc<RefCell<Vec<HBITMAP>>>,
}

impl Menu {
    pub fn new() -> Menu {
        Menu {
            h: unsafe { CreatePopupMenu().unwrap_or_default() },
            actions: Rc::new(RefCell::new(vec![])),
            bitmaps: Rc::new(RefCell::new(vec![])),
        }
    }

    fn add(&mut self, text: &str, flags: MENU_ITEM_FLAGS, f: Option<Action>) -> u32 {
        let id = {
            let mut a = self.actions.borrow_mut();
            a.push(f);
            a.len() as u32
        };
        let w = wide(text);
        unsafe {
            let _ = AppendMenuW(self.h, flags, id as usize, PCWSTR(w.as_ptr()));
        }
        id
    }

    pub fn item(&mut self, text: &str, f: impl FnOnce() + 'static) -> &mut Self {
        self.add(text, MF_STRING, Some(Box::new(f)));
        self
    }

    pub fn bold(&mut self, text: &str, f: impl FnOnce() + 'static) -> &mut Self {
        let id = self.add(text, MF_STRING, Some(Box::new(f)));
        unsafe {
            let _ = SetMenuDefaultItem(self.h, id, 0);
        }
        self
    }

    pub fn check(&mut self, text: &str, checked: bool, f: impl FnOnce() + 'static) -> &mut Self {
        self.add(text, if checked { MF_STRING | MF_CHECKED } else { MF_STRING }, Some(Box::new(f)));
        self
    }

    pub fn disabled(&mut self, text: &str) -> &mut Self {
        self.add(text, MF_STRING | MF_GRAYED, None);
        self
    }

    /// Renk örneği simgeli öğe
    pub fn swatch(&mut self, text: &str, color: Option<Color>, checked: bool, f: impl FnOnce() + 'static) -> &mut Self {
        let id = self.add(text, if checked { MF_STRING | MF_CHECKED } else { MF_STRING }, Some(Box::new(f)));
        if let Some(bmp) = swatch_bitmap(color) {
            self.bitmaps.borrow_mut().push(bmp);
            let mii = MENUITEMINFOW {
                cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_BITMAP,
                hbmpItem: bmp,
                ..Default::default()
            };
            unsafe {
                let _ = SetMenuItemInfoW(self.h, id, false, &mii);
            }
        }
        self
    }

    pub fn sep(&mut self) -> &mut Self {
        unsafe {
            let _ = AppendMenuW(self.h, MF_SEPARATOR, 0, PCWSTR::null());
        }
        self
    }

    pub fn sub(&mut self, text: &str) -> Menu {
        let sub = Menu { h: unsafe { CreatePopupMenu().unwrap_or_default() }, actions: self.actions.clone(), bitmaps: self.bitmaps.clone() };
        let w = wide(text);
        unsafe {
            let _ = AppendMenuW(self.h, MF_POPUP | MF_STRING, sub.h.0 as usize, PCWSTR(w.as_ptr()));
        }
        sub
    }

    /// Menüyü gösterir; seçilen eylem mevcut ileti işlendikten sonra çalışır.
    pub fn show(self, owner: HWND, x: i32, y: i32) {
        unsafe {
            let _ = SetForegroundWindow(owner);
            let cmd = TrackPopupMenu(self.h, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, x, y, None, owner, None);
            let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(self.h);
            for b in self.bitmaps.borrow().iter() {
                let _ = DeleteObject((*b).into());
            }
            let id = cmd.0 as usize;
            if id > 0 {
                if let Some(f) = self.actions.borrow_mut().get_mut(id - 1).and_then(|a| a.take()) {
                    super::app::defer(f);
                }
            }
        }
    }
}

impl Default for Menu {
    fn default() -> Self {
        Menu::new()
    }
}

/// 16x16 yuvarlak renk örneği (None = üstü çizili boş daire)
pub fn swatch_bitmap(color: Option<Color>) -> Option<HBITMAP> {
    let s = 16i32;
    unsafe {
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: s,
                biHeight: -s,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(None, &bi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let px = std::slice::from_raw_parts_mut(bits as *mut u8, (s * s * 4) as usize);
        for y in 0..s {
            for x in 0..s {
                let dx = x as f32 + 0.5 - 8.0;
                let dy = y as f32 + 0.5 - 8.0;
                let d = (dx * dx + dy * dy).sqrt();
                let i = ((y * s + x) * 4) as usize;
                let (a, c) = match color {
                    Some(col) => ((6.5 - d).clamp(0.0, 1.0), col.rgb8()),
                    None => {
                        let ring = (1.0 - (d - 6.0).abs()).clamp(0.0, 1.0);
                        let slash = if (dx + dy).abs() < 0.9 && d < 6.0 { 1.0 } else { 0.0 };
                        (ring.max(slash), (150, 150, 150))
                    }
                };
                px[i] = (c.2 as f32 * a) as u8;
                px[i + 1] = (c.1 as f32 * a) as u8;
                px[i + 2] = (c.0 as f32 * a) as u8;
                px[i + 3] = (a * 255.0) as u8;
            }
        }
        Some(bmp)
    }
}
