//! Simge önbelleği. Simgeler arka plan iş parçacıklarında yüklenir (arayüz asla beklemez);
//! hazır olunca hedef pencereye WM_APP_ICONS gönderilir.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{mpsc, Mutex, OnceLock};

use windows::core::Interface;
use windows::Win32::Foundation::{HWND, LPARAM, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use super::shell::shell_item;
use crate::desktop;

pub const WM_APP_ICONS: u32 = WM_APP + 30;

/// Önceden çarpılmış BGRA piksel verisi
pub struct Icon {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
    pub stamp: u64,
}

struct Raw {
    w: u32,
    h: u32,
    data: Vec<u8>,
}

type Key = (String, u32);

static TARGET: AtomicIsize = AtomicIsize::new(0);
static QUEUE: OnceLock<Mutex<mpsc::Sender<Key>>> = OnceLock::new();
static DONE: Mutex<Vec<(Key, Option<Raw>)>> = Mutex::new(Vec::new());

thread_local! {
    static CACHE: RefCell<HashMap<Key, Option<Rc<Icon>>>> = RefCell::new(HashMap::new());
    static PENDING: RefCell<HashSet<Key>> = RefCell::new(HashSet::new());
    static STAMP: std::cell::Cell<u64> = const { std::cell::Cell::new(1) };
}

fn next_stamp() -> u64 {
    STAMP.with(|s| {
        let v = s.get();
        s.set(v + 1);
        v
    })
}

/// İki yükleyici iş parçacığı başlatır. `notify`: hazır simgeler için bildirim penceresi.
pub fn init(notify: HWND) {
    TARGET.store(notify.0 as isize, Ordering::Relaxed);
    let (tx, rx) = mpsc::channel::<Key>();
    let _ = QUEUE.set(Mutex::new(tx));
    let rx = std::sync::Arc::new(Mutex::new(rx));
    for _ in 0..2 {
        let rx = rx.clone();
        std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            loop {
                let key = match rx.lock().unwrap().recv() {
                    Ok(k) => k,
                    Err(_) => return,
                };
                let t = std::time::Instant::now();
                let raw = load(&key.0, key.1);
                let ms = t.elapsed().as_millis();
                if ms > 400 {
                    crate::util::log(&format!("yavaş simge ({ms} ms): {}", key.0));
                }
                DONE.lock().unwrap().push((key, raw));
                let h = HWND(TARGET.load(Ordering::Relaxed) as *mut _);
                unsafe {
                    let _ = PostMessageW(Some(h), WM_APP_ICONS, WPARAM(0), LPARAM(0));
                }
            }
        });
    }
}

/// Yüklenen simgeleri önbelleğe alır. Yeni simge geldiyse true.
pub fn drain() -> bool {
    let done: Vec<(Key, Option<Raw>)> = std::mem::take(&mut *DONE.lock().unwrap());
    if done.is_empty() {
        return false;
    }
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        for (k, raw) in done {
            PENDING.with(|p| p.borrow_mut().remove(&k));
            let icon = raw.map(|r| Rc::new(Icon { w: r.w, h: r.h, data: r.data, stamp: next_stamp() }));
            c.insert(k, icon);
        }
    });
    true
}

pub fn invalidate(path: Option<&str>) {
    CACHE.with(|c| match path {
        Some(p) => c.borrow_mut().retain(|k, _| k.0 != p),
        None => c.borrow_mut().clear(),
    });
}

/// Önbellekte varsa simgeyi döndürür; yoksa yüklemeyi sıraya koyar ve None döner.
pub fn get(path: &str, px: u32) -> Option<Rc<Icon>> {
    let key = (path.to_string(), px);
    if let Some(v) = CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return v; // None = yüklenemedi, tekrar deneme
    }
    let queued = PENDING.with(|p| !p.borrow_mut().insert(key.clone()));
    if !queued {
        if let Some(q) = QUEUE.get() {
            let _ = q.lock().unwrap().send(key);
        }
    }
    None
}

/// Bulutta duran (indirilmemiş) dosya mı? Bunlarda küçük resim istemek indirmeyi tetikler.
fn cloud_only(path: &str) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if let Ok(m) = std::fs::symlink_metadata(path) {
            // OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS
            return m.file_attributes() & (0x1000 | 0x40000 | 0x400000) != 0;
        }
    }
    let _ = path;
    false
}

fn load(path: &str, px: u32) -> Option<Raw> {
    // 1) kabuk görüntü fabrikası (küçük resimler ve çoğu simge)
    // 2) olmazsa Explorer'ın sistem simge listesi: "Bu bilgisayar", kullanıcı klasörü gibi
    //    sanal öğelerde fabrika bazı sistemlerde hata ya da boş görüntü döndürür.
    //    3) son çare: kayıt defterindeki DefaultIcon (CLSID'li sistem öğeleri)
    let raw = match load_factory(path, px) {
        Ok(r) => r,
        Err(e1) => match unsafe { load_sysicon(path, px) } {
            Ok(r) => r,
            Err(e2) => match unsafe { load_default_icon(path, px) } {
                Ok(r) => r,
                Err(e3) => {
                    crate::util::log(&format!("simge alınamadı: {path} (fabrika: {e1}; sistem listesi: {e2}; DefaultIcon: {e3})"));
                    return None;
                }
            },
        },
    };
    Some(fit(raw, px))
}

fn load_factory(path: &str, px: u32) -> Result<Raw, String> {
    unsafe {
        let item = shell_item(path).ok_or("öğe yok")?;
        let factory: IShellItemImageFactory = item.cast().map_err(|e| e.to_string())?;
        let size = SIZE { cx: px as i32, cy: px as i32 };
        let want_thumb = desktop::kind_of(path) == "image" && !cloud_only(path);
        // E_PENDING: kabuk simgeyi bu iş parçacığının ileti kuyruğu üzerinden hazırlıyor;
        // iletileri işleyip tekrar sor (en çok ~3 sn).
        let get = |flags: SIIGBF| {
            let mut tries = 0;
            loop {
                match factory.GetImage(size, flags) {
                    Err(e) if e.code() == windows::core::HRESULT(0x8000000A_u32 as i32) && tries < 30 => {
                        tries += 1;
                        pump_messages(100);
                    }
                    r => return r,
                }
            }
        };
        let res = if want_thumb {
            get(SIIGBF_BIGGERSIZEOK | SIIGBF_THUMBNAILONLY).or_else(|_| get(SIIGBF_BIGGERSIZEOK | SIIGBF_ICONONLY))
        } else {
            get(SIIGBF_BIGGERSIZEOK | SIIGBF_ICONONLY).or_else(|_| get(SIIGBF_ICONONLY))
        };
        let hbm = res.map_err(|e| format!("GetImage: {e}"))?;
        let r = hbitmap_pixels(hbm);
        let _ = DeleteObject(hbm.into());
        let mut raw = r.ok_or("bit eşlem okunamadı")?;
        if raw.data.iter().all(|b| *b == 0) {
            return Err("boş görüntü".into());
        }
        if raw.data.chunks_exact(4).all(|p| p[3] == 0) {
            for p in raw.data.chunks_exact_mut(4) {
                p[3] = 255;
            }
        }
        premultiply_if_straight(&mut raw.data);
        Ok(raw)
    }
}

/// `ms` boyunca bu iş parçacığının iletilerini işler (STA'da kabuk geri çağrıları için).
fn pump_messages(ms: u64) {
    use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE};
    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    while std::time::Instant::now() < end {
        unsafe {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// shell:::{CLSID} öğeleri için HKCR\CLSID\{..}\DefaultIcon ("dosya,indis") simgesi.
unsafe fn load_default_icon(path: &str, px: u32) -> Result<Raw, String> {
    use windows::Win32::System::Registry::HKEY_CLASSES_ROOT;
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};
    let guid = path.strip_prefix("shell:::").filter(|g| g.starts_with('{')).ok_or("CLSID değil")?;
    let spec = super::shell::reg_string(HKEY_CLASSES_ROOT, &format!(r"CLSID\{guid}\DefaultIcon"), None).ok_or("kayıt yok")?;
    let (file, idx) = match spec.rsplit_once(',') {
        Some((f, i)) => (f.trim().trim_matches('"').to_string(), i.trim().parse::<i32>().unwrap_or(0)),
        None => (spec.trim().trim_matches('"').to_string(), 0),
    };
    let size = px.clamp(16, 256);
    let w = super::wide(&file);
    let mut large = HICON::default();
    unsafe {
        SHDefExtractIconW(windows::core::PCWSTR(w.as_ptr()), idx, 0, Some(&mut large), None, size & 0xffff).ok().map_err(|e| format!("{file},{idx}: {e}"))?;
        if large.is_invalid() {
            return Err(format!("{file},{idx}: boş"));
        }
        let r = hicon_pixels(large, size, size);
        let _ = DestroyIcon(large);
        r.ok_or_else(|| "çizilemedi".to_string())
    }
}

/// Sistem simge listesinden (SHGetFileInfo + SHGetImageList) simge alır.
unsafe fn load_sysicon(path: &str, px: u32) -> Result<Raw, String> {
    use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
    use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;
    unsafe {
        let item = shell_item(path).ok_or("öğe yok")?;
        let pidl = SHGetIDListFromObject(&item).map_err(|e| format!("pidl: {e}"))?;
        let mut sfi = SHFILEINFOW::default();
        let ok = SHGetFileInfoW(
            windows::core::PCWSTR(pidl as *const u16),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut sfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_PIDL | SHGFI_SYSICONINDEX,
        );
        CoTaskMemFree(Some(pidl as *const c_void));
        if ok == 0 {
            return Err("SHGetFileInfo başarısız".into());
        }
        // 48 px'e kadar "çok büyük" (48), üstünde "dev" (256) liste
        let kind = if px > 48 { SHIL_JUMBO } else { SHIL_EXTRALARGE };
        let il: IImageList = SHGetImageList(kind as i32).map_err(|e| format!("liste: {e}"))?;
        let hicon = il.GetIcon(sfi.iIcon, ILD_TRANSPARENT.0).map_err(|e| format!("GetIcon({}): {e}", sfi.iIcon))?;
        let (mut cx, mut cy) = (0i32, 0i32);
        let _ = il.GetIconSize(&mut cx, &mut cy);
        let r = hicon_pixels(hicon, cx.max(16) as u32, cy.max(16) as u32);
        let _ = DestroyIcon(hicon);
        let mut raw = r.ok_or("boş simge")?;
        trim_transparent(&mut raw);
        Ok(raw)
    }
}

/// HICON'u önceden çarpılmış BGRA'ya çevirir: siyah ve beyaz zemine ayrı ayrı çizip
/// farktan alfayı çıkarır. Eski (maskeli) ve yeni (32 bit) simgelerin hepsinde doğru çalışır.
unsafe fn hicon_pixels(hicon: windows::Win32::UI::WindowsAndMessaging::HICON, w: u32, h: u32) -> Option<Raw> {
    use windows::Win32::UI::WindowsAndMessaging::{DrawIconEx, DI_NORMAL};
    unsafe {
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        ReleaseDC(None, screen);
        let mut bits: *mut c_void = std::ptr::null_mut();
        let Ok(dib) = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        let old = SelectObject(dc, dib.into());
        let n = (w * h * 4) as usize;
        let px = std::slice::from_raw_parts_mut(bits as *mut u8, n);
        let mut grab = |fill: u8| -> Vec<u8> {
            px.fill(fill);
            for p in px.chunks_exact_mut(4) {
                p[3] = 255;
            }
            let _ = DrawIconEx(dc, 0, 0, hicon, w as i32, h as i32, 0, None, DI_NORMAL);
            let _ = GdiFlush();
            px.to_vec()
        };
        let black = grab(0);
        let white = grab(255);
        SelectObject(dc, old);
        let _ = DeleteObject(dib.into());
        let _ = DeleteDC(dc);
        let mut data = vec![0u8; n];
        let mut any = false;
        for i in (0..n).step_by(4) {
            // beyaz - siyah = 255 * (1 - a)
            let d = (0..3).map(|c| white[i + c] as i32 - black[i + c] as i32).sum::<i32>() / 3;
            let a = (255 - d).clamp(0, 255) as u8;
            data[i] = black[i].min(a);
            data[i + 1] = black[i + 1].min(a);
            data[i + 2] = black[i + 2].min(a);
            data[i + 3] = a;
            any |= a > 0;
        }
        any.then_some(Raw { w, h, data })
    }
}

/// Dev listedeki küçük simgeler 256 px tuvalin sol üstünde durur: saydam kenarları kırp.
fn trim_transparent(raw: &mut Raw) {
    let (w, h) = (raw.w as usize, raw.h as usize);
    let (mut x1, mut y1, mut x2, mut y2) = (w, h, 0usize, 0usize);
    for y in 0..h {
        for x in 0..w {
            if raw.data[(y * w + x) * 4 + 3] > 0 {
                x1 = x1.min(x);
                y1 = y1.min(y);
                x2 = x2.max(x + 1);
                y2 = y2.max(y + 1);
            }
        }
    }
    if x2 <= x1 || y2 <= y1 {
        return;
    }
    // yalnızca simge tuvali belirgin biçimde boşsa kırp (normal simgelerin kendi boşluğunu koru)
    let (cw, ch) = (x2 - x1, y2 - y1);
    if cw.max(ch) * 2 > w.max(h) {
        return;
    }
    let side = cw.max(ch);
    let mut out = vec![0u8; side * side * 4];
    let (ox, oy) = ((side - cw) / 2, (side - ch) / 2);
    for y in 0..ch {
        let src = ((y1 + y) * w + x1) * 4;
        let dst = ((oy + y) * side + ox) * 4;
        out[dst..dst + cw * 4].copy_from_slice(&raw.data[src..src + cw * 4]);
    }
    raw.w = side as u32;
    raw.h = side as u32;
    raw.data = out;
}

/// Kabuk simgeleri çoğunlukla düz (çarpılmamış) alfa ile gelir; Direct2D ise önceden
/// çarpılmış alfa bekler. Düz alfayı çarpılmış gibi çizmek yarı saydam kenarlarda ve
/// gölgelerde açık renkli saçaklar oluşturur. Herhangi bir renk kanalı alfadan büyükse
/// veri kesinlikle düz alfadır: çarp. Değilse zaten çarpılmıştır, dokunma.
pub fn premultiply_if_straight(data: &mut [u8]) {
    let straight = data.chunks_exact(4).any(|p| p[3] < 255 && (p[0] > p[3] || p[1] > p[3] || p[2] > p[3]));
    if !straight {
        return;
    }
    for p in data.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a == 255 {
            continue;
        }
        for c in &mut p[..3] {
            *c = ((*c as u32 * a + 127) / 255) as u8;
        }
    }
}

/// Görüntüyü en-boy oranını koruyarak `px` kutusuna sığdırır. Küçültme alan ortalamasıyla
/// yapılır (her hedef piksel, kapladığı tüm kaynak piksellerin ağırlıklı ortalaması);
/// böylece 256 px'lik simge 48 px'e inerken tırtık ve pürüz oluşmaz.
fn fit(raw: Raw, px: u32) -> Raw {
    let px = px.max(1);
    if raw.w <= px && raw.h <= px {
        return raw;
    }
    let k = (px as f32 / raw.w as f32).min(px as f32 / raw.h as f32);
    let dw = ((raw.w as f32 * k).round() as u32).clamp(1, px);
    let dh = ((raw.h as f32 * k).round() as u32).clamp(1, px);
    Raw { w: dw, h: dh, data: resize_area(&raw.data, raw.w, raw.h, dw, dh) }
}

/// Ayrılabilir alan-ortalama küçültme (önceden çarpılmış BGRA için doğrudur).
fn resize_area(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    // bir eksende her hedef örnek için (kaynak indis, ağırlık) listesi
    fn weights(sn: u32, dn: u32) -> Vec<Vec<(usize, f32)>> {
        let scale = sn as f32 / dn as f32;
        (0..dn)
            .map(|d| {
                let (a, b) = (d as f32 * scale, (d + 1) as f32 * scale);
                let mut v = vec![];
                let mut i = a.floor() as u32;
                while (i as f32) < b && i < sn {
                    let w = (b.min(i as f32 + 1.0) - a.max(i as f32)).max(0.0);
                    if w > 0.0 {
                        v.push((i as usize, w / scale));
                    }
                    i += 1;
                }
                v
            })
            .collect()
    }
    let (sw, sh, dw, dh) = (sw as usize, sh as usize, dw as usize, dh as usize);
    let wx = weights(sw as u32, dw as u32);
    let wy = weights(sh as u32, dh as u32);
    // yatay geçiş: sh x dw
    let mut tmp = vec![0f32; sh * dw * 4];
    for y in 0..sh {
        let row = &src[y * sw * 4..(y + 1) * sw * 4];
        for (x, ws) in wx.iter().enumerate() {
            let o = (y * dw + x) * 4;
            for &(i, w) in ws {
                for c in 0..4 {
                    tmp[o + c] += row[i * 4 + c] as f32 * w;
                }
            }
        }
    }
    // dikey geçiş: dh x dw
    let mut out = vec![0u8; dh * dw * 4];
    for (y, ws) in wy.iter().enumerate() {
        for x in 0..dw {
            let mut acc = [0f32; 4];
            for &(j, w) in ws {
                let o = (j * dw + x) * 4;
                for c in 0..4 {
                    acc[c] += tmp[o + c] * w;
                }
            }
            let o = (y * dw + x) * 4;
            for c in 0..4 {
                out[o + c] = acc[c].round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn premultiply_and_fit() {
        // düz alfa: beyaz, %50 saydam -> 128'e çarpılmalı
        let mut d = vec![255, 255, 255, 128, 0, 0, 0, 255];
        premultiply_if_straight(&mut d);
        assert_eq!(&d[..4], &[128, 128, 128, 128]);
        // zaten çarpılmış veri değişmemeli
        let mut d2 = vec![100, 50, 20, 128];
        premultiply_if_straight(&mut d2);
        assert_eq!(d2, vec![100, 50, 20, 128]);
        // 4x4 dama -> 2x2: her piksel ortalama (gri) olmalı
        let mut src = vec![];
        for y in 0..4 {
            for x in 0..4 {
                let v = if (x + y) % 2 == 0 { 255 } else { 0 };
                src.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let r = fit(Raw { w: 4, h: 4, data: src }, 2);
        assert_eq!((r.w, r.h), (2, 2));
        assert!(r.data.chunks_exact(4).all(|p| (p[0] as i32 - 128).abs() <= 1 && p[3] == 255));
        // en-boy oranı korunur
        let r = fit(Raw { w: 200, h: 100, data: vec![255; 200 * 100 * 4] }, 50);
        assert_eq!((r.w, r.h), (50, 25));
    }
}

unsafe fn hbitmap_pixels(hbm: HBITMAP) -> Option<Raw> {
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(hbm.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut BITMAP as *mut c_void)) == 0 {
            return None;
        }
        let (w, h) = (bm.bmWidth.max(1) as u32, bm.bmHeight.unsigned_abs().max(1));
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let mut data = vec![0u8; (w * h * 4) as usize];
        let dc = GetDC(None);
        let n = GetDIBits(dc, hbm, 0, h, Some(data.as_mut_ptr() as *mut c_void), &mut bi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        if n == 0 {
            return None;
        }
        Some(Raw { w, h, data })
    }
}

/// Ton ve bukalemun efekti uygulanmış kopya.
pub fn with_effects(icon: &Icon, tint: Option<(u8, u8, u8)>, strength: f32, chameleon: bool) -> Icon {
    let mut data = icon.data.clone();
    for p in data.chunks_exact_mut(4) {
        let a = p[3] as f32;
        let (mut b, mut g, mut r) = (p[0] as f32, p[1] as f32, p[2] as f32);
        if chameleon {
            let gray = 0.3 * r + 0.59 * g + 0.11 * b;
            r = r * 0.45 + gray * 0.55;
            g = g * 0.45 + gray * 0.55;
            b = b * 0.45 + gray * 0.55;
        }
        if let Some((tr, tg, tb)) = tint {
            let k = strength;
            r = r * (1.0 - k) + tr as f32 * (a / 255.0) * k;
            g = g * (1.0 - k) + tg as f32 * (a / 255.0) * k;
            b = b * (1.0 - k) + tb as f32 * (a / 255.0) * k;
        }
        let m = if chameleon { 0.72 } else { 1.0 };
        p[0] = (b * m).min(255.0) as u8;
        p[1] = (g * m).min(255.0) as u8;
        p[2] = (r * m).min(255.0) as u8;
        p[3] = (a * m) as u8;
    }
    Icon { w: icon.w, h: icon.h, data, stamp: next_stamp() }
}
