//! OLE sürükle-bırak: Gezgin'den dosya kabul etme (IDropTarget) ve öğeleri dışarı sürükleme (SHDoDragDrop).

use std::cell::RefCell;

use windows::core::{Ref, Result, GUID};
use windows_core::implement;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;

use super::{shell, wide};

thread_local! {
    /// Kendi sürüklediğimiz öğeler (iç sürükleme)
    static INTERNAL: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
    static HELPER: RefCell<Option<IDropTargetHelper>> = const { RefCell::new(None) };
}

#[derive(Clone, Debug, Default)]
pub struct DropInfo {
    pub paths: Vec<String>,
    pub internal: bool,
}

fn helper() -> Option<IDropTargetHelper> {
    HELPER.with(|h| {
        if h.borrow().is_none() {
            let v: Option<IDropTargetHelper> = unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok() };
            *h.borrow_mut() = v;
        }
        h.borrow().clone()
    })
}

unsafe fn files_from(data: &IDataObject) -> Vec<String> {
    let fmt = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    let mut out = vec![];
    unsafe {
        if let Ok(mut med) = data.GetData(&fmt) {
            let hdrop = HDROP(med.u.hGlobal.0);
            let n = DragQueryFileW(hdrop, u32::MAX, None);
            for i in 0..n {
                let len = DragQueryFileW(hdrop, i, None) as usize;
                let mut buf = vec![0u16; len + 1];
                DragQueryFileW(hdrop, i, Some(&mut buf));
                out.push(super::from_wide(&buf));
            }
            ReleaseStgMedium(&mut med);
        }
    }
    out
}

#[implement(IDropTarget)]
pub struct DropTarget {
    hwnd: isize,
    info: std::sync::Mutex<DropInfo>,
}

impl DropTarget {
    pub fn register(hwnd: HWND) {
        let t: IDropTarget = DropTarget { hwnd: hwnd.0 as isize, info: std::sync::Mutex::new(DropInfo::default()) }.into();
        unsafe {
            let _ = RegisterDragDrop(hwnd, &t);
        }
    }
}

impl DropTarget {
    fn hwnd(&self) -> HWND {
        HWND(self.hwnd as *mut _)
    }
}

fn effect_of(e: u32) -> DROPEFFECT {
    DROPEFFECT(e)
}

impl IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let internal = INTERNAL.with(|i| i.borrow().clone());
        let info = match internal {
            Some(p) => DropInfo { paths: p, internal: true },
            None => DropInfo { paths: data.as_ref().map(|d| unsafe { files_from(d) }).unwrap_or_default(), internal: false },
        };
        let e = crate::ui::app::dnd_over(self.hwnd(), &info, pt.x, pt.y, true);
        *self.info.lock().unwrap() = info;
        unsafe {
            *effect = effect_of(e);
            if let (Some(h), Some(d)) = (helper(), data.as_ref()) {
                let p = POINT { x: pt.x, y: pt.y };
                let _ = h.DragEnter(self.hwnd(), d, &p, *effect);
            }
        }
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let info = self.info.lock().unwrap().clone();
        let e = crate::ui::app::dnd_over(self.hwnd(), &info, pt.x, pt.y, false);
        unsafe {
            *effect = effect_of(e);
            if let Some(h) = helper() {
                let p = POINT { x: pt.x, y: pt.y };
                let _ = h.DragOver(&p, *effect);
            }
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        crate::ui::app::dnd_leave(self.hwnd());
        if let Some(h) = helper() {
            unsafe {
                let _ = h.DragLeave();
            }
        }
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, _keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let info = self.info.lock().unwrap().clone();
        let e = crate::ui::app::dnd_drop(self.hwnd(), &info, pt.x, pt.y);
        unsafe {
            *effect = effect_of(e);
            if let (Some(h), Some(d)) = (helper(), data.as_ref()) {
                let p = POINT { x: pt.x, y: pt.y };
                let _ = h.Drop(d, &p, *effect);
            }
        }
        Ok(())
    }
}

/// Öğeleri Gezgin'e / masaüstüne / başka bölmeye sürükler (sürükleme görüntüsüyle birlikte).
pub fn start_drag(hwnd: HWND, paths: &[String]) -> u32 {
    unsafe {
        let mut pidls: Vec<*const ITEMIDLIST> = vec![];
        for p in paths {
            let parse = p.strip_prefix("shell:").unwrap_or(p);
            let w = wide(parse);
            let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            if SHParseDisplayName(windows::core::PCWSTR(w.as_ptr()), None, &mut pidl, 0, None).is_ok() && !pidl.is_null() {
                pidls.push(pidl);
            }
        }
        if pidls.is_empty() {
            return 0;
        }
        let mut result = 0;
        if let Ok(arr) = SHCreateShellItemArrayFromIDLists(&pidls) {
            let data: Result<IDataObject> = arr.BindToHandler(None, &BHID_DataObject as *const GUID);
            if let Ok(data) = data {
                INTERNAL.with(|i| *i.borrow_mut() = Some(paths.to_vec()));
                let r = SHDoDragDrop(Some(hwnd), &data, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK);
                INTERNAL.with(|i| *i.borrow_mut() = None);
                result = r.map(|e| e.0).unwrap_or(0);
            }
        }
        for p in pidls {
            CoTaskMemFree(Some(p as *const std::ffi::c_void));
        }
        let _ = shell::in_desktop;
        result
    }
}

pub const EFFECT_NONE: u32 = 0;
pub const EFFECT_COPY: u32 = 1;
pub const EFFECT_MOVE: u32 = 2;
pub const EFFECT_LINK: u32 = 4;
