//! Bölme (fence) penceresi: cam panel, başlık/sekmeler, simge ızgarası, seçim, kaydırma, toplama animasyonu.

use std::time::Instant;

use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{InvalidateRect, ValidateRect};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::System::SystemServices::MK_CONTROL;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::app::{app, defer};
use super::overlay::{begin_rename, register_class, hinstance, RenameTarget};
use super::theme::{self, Palette};
use crate::config::{icon_px, Fence};
use crate::core::{cell_size, MARGIN};
use crate::desktop;
use crate::i18n::tr;
use crate::win::gfx::{Canvas, Color, Font, HAlign, Rect, VAlign};
use crate::win::{dnd, icons, lparam_xy, shell, WStr};

const M: f32 = MARGIN;
const PAD: f32 = 6.0;
const RADIUS: f32 = 9.0;
const SIDE_ROW: f32 = 30.0;

const T_ANIM: usize = 1;
const T_OPEN: usize = 2;
const T_CLOSE: usize = 3;
const T_HOVERTAB: usize = 4;
const T_FADE: usize = 5;

pub const SIZE_ORDER: [&str; 4] = ["small", "medium", "large", "xlarge"];

#[derive(Clone, Copy, Debug)]
enum Press {
    Item { idx: usize, x: f32, y: f32, ctrl: bool },
    Tab { idx: usize, x: f32, y: f32, dragging: bool, side: bool },
    Chevron,
    Back,
    Band { x: f32, y: f32 },
}

struct Anim {
    from: f32,
    to: f32,
    start: Instant,
    ms: f32,
}

pub struct FenceWin {
    pub id: String,
    pub hwnd: HWND,
    canvas: Option<Canvas>,
    pub scale: f32,
    pub hovered: bool,
    pub temp_open: bool,
    pub merge_hl: bool,
    pub sel: Vec<String>,
    hover_item: Option<usize>,
    hover_tab: Option<usize>,
    scroll: f32,
    press: Option<Press>,
    band: Option<Rect>,
    pub drop_index: Option<usize>,
    anim: Option<Anim>,
    fade: Option<Anim>,
    pub opacity: f32,
    blur_state: i32,
    sizemove_start: Option<RECT>,
    tracking: bool,
    pub dragging_items: bool,
    /// Ekranda gösterilen öğeler (portal içeriği ve arama süzgeci uygulanmış)
    shown: Vec<String>,
    /// süzgeç uygulanmış listenin kaynağı ve sorgusu (gereksiz yeniden süzmeyi önler)
    shown_src: Vec<String>,
    shown_q: String,
    filter: String,
    searching: bool,
}

pub fn register() {
    register_class("ParselFence", Some(fence_proc), true, None);
}

unsafe extern "system" fn fence_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if let Some(fw) = app().win_by_hwnd(h) {
        let fw: *mut FenceWin = fw;
        if let Some(r) = unsafe { (*fw).handle(m, w, l) } {
            return r;
        }
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

impl FenceWin {
    pub fn create(fid: &str) -> Option<Box<FenceWin>> {
        let f = app().cfg.fence(fid)?.clone();
        let cls = WStr::new("ParselFence");
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                cls.pcwstr(),
                PCWSTR::null(),
                WS_POPUP | WS_CLIPCHILDREN,
                f.x,
                f.y,
                f.w.max(120),
                f.h.max(40),
                None,
                None,
                Some(hinstance()),
                None,
            )
            .ok()?
        };
        let scale = unsafe { GetDpiForWindow(hwnd) } as f32 / 96.0;
        let mut fw = Box::new(FenceWin {
            id: fid.to_string(),
            hwnd,
            canvas: None,
            scale: if scale > 0.0 { scale } else { 1.0 },
            hovered: false,
            temp_open: false,
            merge_hl: false,
            sel: vec![],
            hover_item: None,
            hover_tab: None,
            scroll: 0.0,
            press: None,
            band: None,
            drop_index: None,
            anim: None,
            fade: None,
            opacity: 1.0,
            blur_state: -1,
            sizemove_start: None,
            tracking: false,
            dragging_items: false,
            shown: vec![],
            shown_src: vec![],
            shown_q: String::new(),
            filter: String::new(),
            searching: false,
        });
        shell::extend_frame(hwnd);
        shell::set_round_corners(hwnd, true);
        dnd::DropTarget::register(hwnd);
        let h = fw.target_h_px();
        unsafe {
            let _ = SetWindowPos(hwnd, None, f.x, f.y, f.w.max(120), h, SWP_NOACTIVATE | SWP_NOZORDER);
        }
        fw.ensure_canvas();
        Some(fw)
    }

    pub fn show(&mut self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
        if !app().on_top {
            shell::send_to_bottom(self.hwnd);
        }
        self.blur_state = -1;
        self.apply_blur();
        self.invalidate();
    }

    pub fn destroy(&mut self) {
        unsafe {
            let _ = windows::Win32::System::Ole::RevokeDragDrop(self.hwnd);
            let _ = DestroyWindow(self.hwnd);
        }
    }

    pub fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd).as_bool() }
    }

    /// Bölmenin yapılandırması. Silinmişse (pencere kapanırken gelen iletiler) zararsız bir varsayılan döner.
    pub fn d(&self) -> &'static Fence {
        match app().cfg.fence(&self.id) {
            Some(f) => f,
            None => fallback(),
        }
    }

    pub fn d_mut(&self) -> &'static mut Fence {
        match app().cfg.fence_mut(&self.id) {
            Some(f) => f,
            None => Box::leak(Box::new(fallback().clone())),
        }
    }

    fn pal(&self) -> Palette {
        theme::fence_palette(&app().cfg.data.general, self.d(), self.hovered)
    }

    pub fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    pub fn rect_px(&self) -> RECT {
        let mut r = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut r);
        }
        r
    }

    fn size_dip(&self) -> (f32, f32) {
        let r = self.rect_px();
        ((r.right - r.left) as f32 / self.scale, (r.bottom - r.top) as f32 / self.scale)
    }

    fn ensure_canvas(&mut self) {
        if self.canvas.is_none() {
            let r = self.rect_px();
            self.canvas =
                Canvas::new(self.hwnd, (r.right - r.left) as u32, (r.bottom - r.top) as u32, self.scale, true).ok();
        }
    }

    // ============================================================ geometry
    pub fn title_pt(&self) -> f32 {
        theme::title_size(&self.d().title_size)
    }

    pub fn th(&self) -> f32 {
        self.title_pt() * 1.35 + 18.0
    }

    pub fn is_open(&self) -> bool {
        !self.d().rolled || self.temp_open
    }

    pub fn rolled_h_px(&self) -> i32 {
        ((self.th() + 2.0 * M) * self.scale).round() as i32
    }

    pub fn icon_px(&self) -> f32 {
        icon_px(self.d().icon_size.as_deref().unwrap_or(&app().cfg.data.general.icon_size))
    }

    fn side_visible(&self) -> bool {
        app().cfg.data.general.tabbar == "left" && self.d().tabs.len() > 1
    }

    fn side_w(&self) -> f32 {
        (self.d().w as f32 / self.scale * 0.34).clamp(70.0, 120.0)
    }

    fn title_rect(&self) -> Rect {
        let (w, _) = self.size_dip();
        Rect::new(M, M, w - 2.0 * M, self.th())
    }

    fn body_rect(&self) -> Rect {
        let (w, h) = self.size_dip();
        Rect::new(M, M + self.th(), w - 2.0 * M, (h - 2.0 * M - self.th()).max(0.0))
    }

    fn items_rect(&self) -> Rect {
        let mut b = self.body_rect();
        if self.side_visible() {
            let sw = self.side_w();
            b.x += sw;
            b.w -= sw;
        }
        b
    }

    fn side_rect(&self) -> Rect {
        let b = self.body_rect();
        Rect::new(b.x, b.y, self.side_w(), b.h)
    }

    fn grid(&self, width: f32) -> (usize, f32, f32) {
        let (cw, ch) = cell_size(&app().cfg, self.d());
        let cols = (((width - 2.0 * PAD) / cw).floor() as usize).max(1);
        let cwe = (width - 2.0 * PAD) / cols as f32;
        (cols, cwe, ch)
    }

    fn items(&self) -> &Vec<String> {
        &self.shown
    }

    /// Gösterilecek öğeleri yeniden hesaplar: portal klasörü ya da sekme öğeleri, sonra arama süzgeci.
    /// Kaynak ve süzgeç değişmediyse hiçbir şey ayırmaz; çizim başına liste kopyalanmaz.
    fn recompute(&mut self) {
        let t = self.d().active_tab();
        let base: &Vec<String> = match &t.folder {
            Some(f) => app().portal_items(&t.id, f, t.sort.as_deref()),
            None => &t.items,
        };
        let q = self.filter.to_lowercase();
        if q.is_empty() {
            if self.shown != *base {
                self.shown = base.clone();
            }
            self.shown_src.clear();
            self.shown_q.clear();
            return;
        }
        if self.shown_q == q && self.shown_src == *base {
            return;
        }
        self.shown = base.iter().filter(|p| desktop::display_name(p).to_lowercase().contains(&q)).cloned().collect();
        self.shown_src = base.clone();
        self.shown_q = q;
    }

    /// Portalda alt klasördeysek (kök, geçerli)
    fn portal_sub(&self) -> Option<(String, String)> {
        let t = self.d().active_tab();
        t.folder.as_ref()?;
        app().portal_cur(&t.id).filter(|(root, cur)| root != cur)
    }

    fn back_rect(&self) -> Rect {
        let tr = self.title_rect();
        Rect::new(tr.x + 2.0, tr.y, 26.0, tr.h)
    }

    fn search_rect(&self) -> Rect {
        let tr = self.title_rect();
        let chev = self.chevron_rect();
        Rect::new(tr.x + 4.0, tr.y + 5.0, (chev.x - 38.0 - tr.x).max(60.0), tr.h - 10.0)
    }

    pub fn end_search(&mut self) {
        if self.searching || !self.filter.is_empty() {
            self.searching = false;
            self.filter.clear();
            self.recompute();
            self.invalidate();
        }
    }

    pub fn on_portal_navigated(&mut self) {
        self.filter.clear();
        self.searching = false;
        self.sel.clear();
        self.scroll = 0.0;
        self.refresh();
    }

    fn title_label(&self) -> String {
        let t = self.d().active_tab();
        match self.portal_sub() {
            Some((root, cur)) => {
                let rel = cur.get(root.len()..).unwrap_or("").trim_start_matches(['\\', '/']).replace(['\\', '/'], " › ");
                format!("{} › {}", t.name, rel)
            }
            None => t.name.clone(),
        }
    }

    fn cell_rect(&self, i: usize) -> Rect {
        let a = self.items_rect();
        let (cols, cwe, ch) = self.grid(a.w);
        Rect::new(a.x + PAD + (i % cols) as f32 * cwe, a.y + PAD + (i / cols) as f32 * ch - self.scroll, cwe, ch)
    }

    fn content_h(&self, width: f32) -> f32 {
        let (cols, _, ch) = self.grid(width);
        let rows = self.items().len().div_ceil(cols).max(1);
        2.0 * PAD + rows as f32 * ch
    }

    fn max_scroll(&self) -> f32 {
        let a = self.items_rect();
        (self.content_h(a.w) - a.h).max(0.0)
    }

    pub fn expanded_h_px(&self) -> i32 {
        let d = self.d();
        if d.auto_height {
            let mut w = d.w as f32 / self.scale - 2.0 * M;
            if self.side_visible() {
                w -= self.side_w();
            }
            let h = self.th() + 2.0 * M + self.content_h(w) + 2.0;
            let r = self.rect_px();
            let mon = shell::monitor_at(r.left + 10, r.top + 10);
            let max = (mon.work.bottom - mon.work.top) as f32 * 0.85;
            return ((h * self.scale).min(max) as i32).max(self.rolled_h_px() + 60);
        }
        d.h
    }

    pub fn target_h_px(&self) -> i32 {
        if self.is_open() { self.expanded_h_px() } else { self.rolled_h_px() }
    }

    /// Başlık içi sekme dikdörtgenleri (DIP, pencere koordinatı)
    fn tab_rects(&mut self) -> Vec<Rect> {
        let tr = self.title_rect();
        let d = self.d();
        let g = &app().cfg.data.general;
        let font = Font::bold(self.title_pt());
        let back = if self.portal_sub().is_some() { 26.0 } else { 0.0 };
        let label = self.title_label();
        let Some(c) = self.canvas.as_mut() else { return vec![] };
        if d.tabs.len() > 1 && g.tabbar == "top" {
            let avail = tr.w - 64.0 - 8.0 - back;
            let mut widths: Vec<f32> = d.tabs.iter().map(|t| c.text_width(&t.name, font) + 22.0).collect();
            let total: f32 = widths.iter().sum();
            if total > avail {
                let k = avail / total.max(1.0);
                widths = widths.iter().map(|w| (w * k).max(36.0)).collect();
            }
            let mut x = tr.x + 6.0 + back;
            return widths
                .iter()
                .map(|w| {
                    let r = Rect::new(x, tr.y, *w, tr.h);
                    x += w;
                    r
                })
                .collect();
        }
        let w = (c.text_width(&label, font) + 22.0).min(tr.w - 66.0 - back);
        let x = match g.title_align.as_str() {
            "center" => tr.x + (tr.w - w) / 2.0,
            "right" => tr.right() - 62.0 - w,
            _ => tr.x + 4.0 + back,
        };
        vec![Rect::new(x.max(tr.x + 4.0 + back), tr.y, w, tr.h)]
    }

    fn chevron_rect(&self) -> Rect {
        let tr = self.title_rect();
        Rect::new(tr.right() - 28.0, tr.y, 26.0, tr.h)
    }

    fn title_alpha(&self) -> f32 {
        let d = self.d();
        let mut mode = d.show_title.as_str();
        if mode == "general" {
            mode = if app().cfg.data.general.title_on_hover { "hover" } else { "always" };
        }
        if mode == "hover" && !self.hovered && self.is_open() { 0.0 } else { 1.0 }
    }

    fn item_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.items_rect().contains(x, y) {
            return None;
        }
        (0..self.items().len()).find(|&i| self.cell_rect(i).inset(3.0, 2.0).contains(x, y))
    }

    fn insert_index(&self, x: f32, y: f32) -> usize {
        let a = self.items_rect();
        let (cols, cwe, ch) = self.grid(a.w);
        let row = ((y - a.y - PAD + self.scroll) / ch).floor().max(0.0) as usize;
        let col = (((x - a.x - PAD) / cwe).round().max(0.0) as usize).min(cols);
        (row * cols + col).min(self.items().len())
    }

    fn side_tab_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.side_visible() {
            return None;
        }
        let s = self.side_rect();
        if !s.contains(x, y) {
            return None;
        }
        let i = ((y - s.y - 4.0) / SIDE_ROW).floor();
        (i >= 0.0 && (i as usize) < self.d().tabs.len()).then_some(i as usize)
    }

    /// Ekran pikselinden pencere DIP koordinatına
    fn to_dip(&self, sx: i32, sy: i32) -> (f32, f32) {
        let r = self.rect_px();
        ((sx - r.left) as f32 / self.scale, (sy - r.top) as f32 / self.scale)
    }

    /// Başlık çubuğu ekran dikdörtgeni (birleştirme hedefi için)
    pub fn title_screen_rect(&self) -> RECT {
        let r = self.rect_px();
        let s = self.scale;
        let t = self.title_rect();
        RECT {
            left: r.left + (t.x * s) as i32 - 4,
            top: r.top + (t.y * s) as i32 - 4,
            right: r.left + (t.right() * s) as i32 + 4,
            bottom: r.top + (t.bottom() * s) as i32 + 4,
        }
    }

    // ============================================================ state
    pub fn apply_blur(&mut self) {
        let g = &app().cfg.data.general;
        let d = self.d();
        let state = if !g.blur || (d.opacity == "transparent" && !self.hovered) || self.fade.is_some() || self.opacity < 1.0 {
            0
        } else if g.theme == "glass" {
            3
        } else {
            4
        };
        if state != self.blur_state {
            self.blur_state = state;
            let dark = theme::is_dark(g);
            shell::set_blur(self.hwnd, state, if dark { 0x0110_1018 } else { 0x01F4_F4F8 });
        }
    }

    pub fn restyle(&mut self) {
        self.blur_state = -1;
        self.apply_blur();
        if let Some(c) = self.canvas.as_mut() {
            c.clear_bitmaps();
        }
        self.refresh();
    }

    /// Veri değişti: boyut/konum/görünüm yenile
    pub fn refresh(&mut self) {
        let d = self.d();
        self.recompute();
        let tab_items = self.items().clone();
        self.sel.retain(|p| tab_items.contains(p));
        self.scroll = self.scroll.min(self.max_scroll());
        if self.sizemove_start.is_none() {
            let r = self.rect_px();
            let th = self.target_h_px();
            if r.left != d.x || r.top != d.y || r.right - r.left != d.w {
                unsafe {
                    let _ = SetWindowPos(self.hwnd, None, d.x, d.y, d.w, r.bottom - r.top, SWP_NOACTIVATE | SWP_NOZORDER);
                }
            }
            let cur = self.rect_px();
            if (cur.bottom - cur.top - th).abs() > 1 && self.anim.as_ref().map(|a| a.to as i32 != th).unwrap_or(true) {
                self.animate_height(th);
            }
        }
        self.invalidate();
    }

    pub fn animate_height(&mut self, h: i32) {
        let r = self.rect_px();
        self.anim = Some(Anim { from: (r.bottom - r.top) as f32, to: h as f32, start: Instant::now(), ms: 170.0 });
        unsafe {
            SetTimer(Some(self.hwnd), T_ANIM, 15, None);
        }
    }

    fn tick_anim(&mut self) {
        let Some(a) = &self.anim else {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), T_ANIM);
            }
            return;
        };
        let t = (a.start.elapsed().as_secs_f32() * 1000.0 / a.ms).min(1.0);
        let e = 1.0 - (1.0 - t).powi(3);
        let h = (a.from + (a.to - a.from) * e).round() as i32;
        let done = t >= 1.0;
        let r = self.rect_px();
        unsafe {
            let _ = SetWindowPos(self.hwnd, None, 0, 0, r.right - r.left, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        if done {
            self.anim = None;
            unsafe {
                let _ = KillTimer(Some(self.hwnd), T_ANIM);
            }
        }
    }

    pub fn fade_to(&mut self, show: bool) {
        if show {
            self.opacity = 0.0;
            self.show();
        }
        self.apply_blur_off();
        self.fade = Some(Anim { from: self.opacity, to: if show { 1.0 } else { 0.0 }, start: Instant::now(), ms: 160.0 });
        unsafe {
            SetTimer(Some(self.hwnd), T_FADE, 15, None);
        }
    }

    fn apply_blur_off(&mut self) {
        self.blur_state = 0;
        shell::set_blur(self.hwnd, 0, 0);
    }

    fn tick_fade(&mut self) {
        let Some(a) = &self.fade else { return };
        let t = (a.start.elapsed().as_secs_f32() * 1000.0 / a.ms).min(1.0);
        self.opacity = a.from + (a.to - a.from) * t;
        let done = t >= 1.0;
        let to = a.to;
        if done {
            self.fade = None;
            unsafe {
                let _ = KillTimer(Some(self.hwnd), T_FADE);
            }
            if to <= 0.0 {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
                self.opacity = 1.0;
            } else {
                self.opacity = 1.0;
                self.blur_state = -1;
                self.apply_blur();
            }
        }
        self.invalidate();
    }

    pub fn toggle_roll(&mut self) {
        let d = self.d_mut();
        if d.rolled {
            d.rolled = false;
            let was_temp = self.temp_open;
            self.temp_open = false;
            if was_temp {
                app().commit_pushed(&self.id);
            } else {
                let h = self.expanded_h_px();
                self.animate_height(h);
            }
        } else {
            d.rolled = true;
            self.temp_open = false;
            let h = self.rolled_h_px();
            self.animate_height(h);
            app().restore_pushed(&self.id);
        }
        self.invalidate();
        app().save();
    }

    pub fn set_temp_open(&mut self, on: bool) {
        if !self.d().rolled || on == self.temp_open {
            return;
        }
        self.temp_open = on;
        if on {
            let target = self.expanded_h_px();
            let r = self.rect_px();
            if app().cfg.data.general.push_below {
                app().push_below(&self.id, target - (r.bottom - r.top));
            }
            self.animate_height(target);
        } else {
            let h = self.rolled_h_px();
            self.animate_height(h);
            app().restore_pushed(&self.id);
        }
        self.invalidate();
    }

    fn maybe_close(&mut self) {
        let (cx, cy) = shell::cursor_pos();
        let r = self.rect_px();
        let inside = cx >= r.left && cx < r.right && cy >= r.top && cy < r.bottom;
        if inside || self.dragging_items || self.sizemove_start.is_some() || super::overlay::renaming() {
            unsafe {
                SetTimer(Some(self.hwnd), T_CLOSE, 380, None);
            }
            return;
        }
        unsafe {
            let _ = KillTimer(Some(self.hwnd), T_CLOSE);
        }
        self.set_temp_open(false);
    }

    pub fn set_active(&mut self, i: usize) {
        let d = self.d_mut();
        if i < d.tabs.len() && i != d.active {
            d.active = i;
            self.filter.clear();
            self.searching = false;
            self.sel.clear();
            self.hover_item = None;
            self.scroll = 0.0;
            self.refresh();
            app().save();
        }
    }

    pub fn step_icon_size(&mut self, step: i32) {
        let d = self.d_mut();
        let cur = d.icon_size.clone().unwrap_or_else(|| app().cfg.data.general.icon_size.clone());
        let i = SIZE_ORDER.iter().position(|s| *s == cur).unwrap_or(1) as i32;
        let n = (i + step).clamp(0, SIZE_ORDER.len() as i32 - 1) as usize;
        if SIZE_ORDER[n] != cur {
            d.icon_size = Some(SIZE_ORDER[n].to_string());
            self.refresh();
            app().save();
            app().settings_changed();
        }
    }

    fn set_hovered(&mut self, on: bool) {
        if self.hovered == on {
            return;
        }
        self.hovered = on;
        self.apply_blur();
        self.invalidate();
    }

    pub fn begin_rename_tab(&mut self, tab_idx: usize) {
        let rects = self.tab_rects();
        let d = self.d();
        let Some(tab) = d.tabs.get(tab_idx) else { return };
        let r = if rects.len() > 1 { rects[tab_idx] } else { rects.first().copied().unwrap_or(self.title_rect()) };
        let wr = self.rect_px();
        let s = self.scale;
        begin_rename(
            self.hwnd,
            RenameTarget::Tab(tab.id.clone()),
            &tab.name,
            wr.left + (r.x * s) as i32,
            wr.top + ((r.y + 4.0) * s) as i32,
            ((r.w.max(140.0)) * s) as i32,
            ((r.h - 8.0) * s) as i32,
            s,
        );
    }

    pub fn begin_rename_item(&mut self, path: &str) {
        if desktop::is_shell(path) {
            return;
        }
        let Some(i) = self.items().iter().position(|p| p == path) else { return };
        let r = self.cell_rect(i);
        let wr = self.rect_px();
        let s = self.scale;
        let y = r.y + 7.0 + self.icon_px() + 2.0;
        begin_rename(
            self.hwnd,
            RenameTarget::Item(path.to_string()),
            &desktop::display_name(path),
            wr.left + ((r.x - 10.0) * s) as i32,
            wr.top + (y * s) as i32,
            ((r.w + 20.0) * s) as i32,
            (26.0 * s) as i32,
            s,
        );
    }

    // ============================================================ paint
    fn paint(&mut self) {
        self.ensure_canvas();
        self.recompute();
        let label = self.title_label();
        let sub = self.portal_sub().is_some();
        let back_r = self.back_rect();
        let search_r = self.search_rect();
        let searching = self.searching;
        let filter = self.filter.clone();
        let tab_rects = self.tab_rects();
        let pal = self.pal();
        let g = &app().cfg.data.general;
        let d = self.d();
        let (w, h) = self.size_dip();
        let open = self.is_open();
        let title_a = self.title_alpha();
        let th = self.th();
        let tpt = self.title_pt();
        let items_r = self.items_rect();
        let side_r = self.side_rect();
        let side = self.side_visible();
        let icon_px = self.icon_px();
        let chev = self.chevron_rect();
        let cells: Vec<Rect> = {
            // ızgarayı bir kez hesapla (öğe başına değil)
            let a = self.items_rect();
            let (cols, cwe, ch) = self.grid(a.w);
            (0..self.shown.len())
                .map(|i| Rect::new(a.x + PAD + (i % cols) as f32 * cwe, a.y + PAD + (i / cols) as f32 * ch - self.scroll, cwe, ch))
                .collect()
        };
        let max_scroll = self.max_scroll();
        let content_h = self.content_h(items_r.w);
        let opacity = self.opacity;
        let shown = std::mem::take(&mut self.shown);
        // çok seçimde her öğe için listede arama yapma
        let selset: std::collections::HashSet<&str> = self.sel.iter().map(|s| s.as_str()).collect();
        let Some(c) = self.canvas.as_mut() else {
            self.shown = shown;
            return;
        };
        c.begin();
        c.clear(Color::rgba(0, 0, 0, 0));
        let layered = c.push_opacity(opacity);
        let full = Rect::new(0.5, 0.5, w - 1.0, h - 1.0);
        c.fill_rrect(full, RADIUS, pal.bg);
        if pal.glass && pal.bg.a > 0.0 {
            c.fill_rrect_vgradient(
                full,
                RADIUS,
                &[(0.0, Color::rgba(255, 255, 255, if pal.dark { 46 } else { 90 })), (0.35, Color::rgba(255, 255, 255, 8)), (1.0, Color::rgba(255, 255, 255, 0))],
            );
        }
        if self.merge_hl {
            c.stroke_rrect(full.inset(0.5, 0.5), RADIUS, pal.indicator, 2.0);
        } else {
            c.stroke_rrect(full, RADIUS, pal.border, 1.0);
        }
        // ---- başlık
        let multi = tab_rects.len() > 1;
        let tfont = Font::bold(tpt);
        if title_a > 0.0 && searching {
            // arama kutusu başlığın yerini alır
            c.fill_rrect(search_r, 6.0, pal.hover);
            c.text("\u{E721}", Rect::new(search_r.x + 8.0, search_r.y, 18.0, search_r.h), Font::icons(11.0), pal.title, HAlign::Left, VAlign::Center, 1);
            let tx = Rect::new(search_r.x + 28.0, search_r.y, search_r.w - 34.0, search_r.h);
            if filter.is_empty() {
                let mut ph = pal.title;
                ph.a = 0.5;
                c.text(&tr("Bu bölmede ara…"), tx, Font::ui(tpt - 0.5), ph, HAlign::Left, VAlign::Center, 1);
            } else {
                let shown_text = format!("{filter}▏");
                c.text(&shown_text, tx, Font::ui(tpt - 0.5), pal.title, HAlign::Left, VAlign::Center, 1);
            }
        }
        if title_a > 0.0 && sub && !searching {
            let mut bc = pal.title;
            bc.a = 0.85;
            let (cx, cy) = (back_r.cx(), back_r.cy());
            c.line(cx + 2.0, cy - 5.0, cx - 3.0, cy, bc, 1.6);
            c.line(cx - 3.0, cy, cx + 2.0, cy + 5.0, bc, 1.6);
        }
        if title_a > 0.0 && !searching {
            for (i, r) in tab_rects.iter().enumerate() {
                let t = if multi { &d.tabs[i] } else { d.active_tab() };
                let active = !multi || i == d.active;
                let mut col = pal.title;
                if multi && !active {
                    col.a = 0.6;
                }
                if multi && Some(i) == self.hover_tab && !active {
                    c.fill_rrect(Rect::new(r.x + 2.0, r.y + 5.0, r.w - 4.0, r.h - 10.0), 5.0, pal.hover);
                }
                let tr = Rect::new(r.x + 10.0, r.y, r.w - 16.0, r.h);
                let name = if multi { t.name.clone() } else { label.clone() };
                let text = c.elide(&name, tfont, tr.w);
                if pal.dark {
                    c.text(&text, tr.translate(0.0, 1.0), tfont, Color::rgba(0, 0, 0, 110), HAlign::Left, VAlign::Center, 1);
                }
                c.text(&text, tr, tfont, col, HAlign::Left, VAlign::Center, 1);
                if multi && active {
                    let tw = c.text_width(&text, tfont).min(22.0);
                    c.fill_rrect(Rect::new(tr.x, r.bottom() - 5.0, tw, 3.0), 1.5, pal.indicator);
                }
            }
        }
        if title_a > 0.0 {
            let mut dim = pal.title;
            dim.a = 0.55;
            let cnt = Rect::new(chev.x - 32.0, chev.y, 30.0, chev.h);
            c.text(&shown.len().to_string(), cnt, Font::ui((tpt - 1.5).max(10.0)), dim, HAlign::Right, VAlign::Center, 1);
            c.chevron(chev.cx(), chev.cy(), open && !d.rolled, dim);
        }
        if open && h > (th + 2.0 * M) + 4.0 && title_a > 0.0 {
            let mut sc = pal.border;
            sc.a = sc.a.min(34.0 / 255.0);
            c.line(M + 6.0, M + th - 0.5, w - M - 6.0, M + th - 0.5, sc, 1.0);
        }
        // ---- yan sekmeler
        if side && open {
            let sfont = Font::bold(tpt);
            for (i, t) in d.tabs.iter().enumerate() {
                let r = Rect::new(side_r.x + 2.0, side_r.y + 4.0 + i as f32 * SIDE_ROW, side_r.w - 6.0, SIDE_ROW - 2.0);
                let active = i == d.active;
                if active || Some(i) == self.hover_tab {
                    c.fill_rrect(r, 5.0, pal.hover);
                }
                if active {
                    c.fill_rrect(Rect::new(r.x + 1.0, r.cy() - 7.0, 3.0, 14.0), 1.5, pal.indicator);
                }
                let mut col = pal.title;
                if !active {
                    col.a = 0.65;
                }
                let tr = Rect::new(r.x + 10.0, r.y, r.w - 14.0, r.h);
                let text = c.elide(&t.name, sfont, tr.w);
                c.text(&text, tr, sfont, col, HAlign::Left, VAlign::Center, 1);
            }
        }
        // ---- öğeler
        if open && items_r.h > 6.0 {
            c.push_clip(items_r);
            let ifont = Font::ui(12.0);
            let lh = c.line_height(ifont);
            let tint = g.icon_tint.as_deref().map(|t| Color::hex(t).rgb8());
            let strength = match g.tint_strength.as_str() {
                "light" => 0.22,
                "strong" => 0.65,
                _ => 0.42,
            };
            let real_px = (icon_px * self.scale).round() as u32;
            for (i, path) in shown.iter().enumerate() {
                let r = cells[i];
                if r.bottom() < items_r.y || r.y > items_r.bottom() {
                    continue;
                }
                let selected = selset.contains(path.as_str());
                let hov = Some(i) == self.hover_item;
                if selected || hov {
                    c.fill_rrect(r.inset(3.0, 2.0), 6.0, if selected { pal.selected } else { pal.hover });
                }
                let ir = Rect::new(r.cx() - icon_px / 2.0, r.y + 7.0, icon_px, icon_px);
                let icon = icons::get(path, real_px);
                if icon.is_none() {
                    // yükleniyor: yer tutucu
                    c.fill_rrect(ir.inset(icon_px * 0.12, icon_px * 0.12), icon_px * 0.18, pal.hover);
                }
                if let Some(icon) = icon {
                    if tint.is_some() || g.chameleon {
                        let key = format!("fx|{path}|{tint:?}|{strength}|{}", g.chameleon);
                        let fx = fx_cache(&key, || icons::with_effects(&icon, tint, strength, g.chameleon));
                        c.draw_icon(&fx, ir, 1.0);
                    } else {
                        c.draw_icon(&icon, ir, 1.0);
                    }
                }
                let lines = if selected || hov { 3 } else { 2 };
                let tr = Rect::new(r.x + 4.0, ir.bottom() + 4.0, r.w - 8.0, lh * lines as f32 + 1.0);
                let name = desktop::display_name(path);
                if pal.dark {
                    c.text(&name, tr.translate(0.0, 1.0), ifont, pal.shadow, HAlign::Center, VAlign::Top, lines);
                }
                c.text(&name, tr, ifont, pal.text, HAlign::Center, VAlign::Top, lines);
            }
            if let Some(di) = self.drop_index {
                let n = cells.len();
                let (x, r) = if n == 0 {
                    let (cw, ch) = cell_size(&app().cfg, d);
                    (items_r.x + PAD, Rect::new(items_r.x + PAD, items_r.y + PAD, cw, ch))
                } else if di < n {
                    (cells[di].x, cells[di])
                } else {
                    (cells[n - 1].right(), cells[n - 1])
                };
                c.fill_rrect(Rect::new(x - 1.5, r.y + 6.0, 3.0, r.h - 14.0), 1.5, pal.indicator);
            }
            if let Some(b) = self.band {
                c.fill_rect(b, pal.indicator.alpha(0.18));
                c.stroke_rrect(b, 0.0, pal.indicator.alpha(0.65), 1.0);
            }
            if shown.is_empty() && self.drop_index.is_none() {
                let mut col = pal.text;
                col.a = 0.45;
                let hint = if !filter.is_empty() {
                    tr("Eşleşme yok")
                } else if d.active_tab().is_portal() {
                    tr("Bu klasör boş")
                } else {
                    tr("Dosyaları buraya sürükleyin")
                };
                c.text(&hint, items_r.inset(8.0, 8.0), Font::ui(12.0), col, HAlign::Center, VAlign::Center, 0);
            }
            c.pop_clip();
            // kaydırma çubuğu
            if max_scroll > 0.0 && (!g.autohide_scrollbars || self.hovered) {
                let track = items_r.h - 4.0;
                let bar_h = (track * items_r.h / content_h).max(24.0);
                let y = items_r.y + 2.0 + (track - bar_h) * (self.scroll / max_scroll);
                let col = if pal.dark { Color::rgba(255, 255, 255, 70) } else { Color::rgba(0, 0, 0, 60) };
                c.fill_rrect(Rect::new(items_r.right() - 5.0, y, 3.0, bar_h), 1.5, col);
            }
        }
        if layered {
            c.pop_layer();
        }
        let ok = c.end();
        drop(selset);
        if !ok {
            self.canvas = None;
        }
        self.shown = shown;
    }

    // ============================================================ input
    fn handle(&mut self, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match m {
            WM_PAINT => {
                self.paint();
                unsafe {
                    let _ = ValidateRect(Some(self.hwnd), None);
                }
                Some(LRESULT(0))
            }
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_SIZE => {
                let (cw, ch) = ((l.0 & 0xffff) as u32, ((l.0 >> 16) & 0xffff) as u32);
                if let Some(c) = self.canvas.as_mut() {
                    c.resize(cw, ch);
                }
                self.invalidate();
                Some(LRESULT(0))
            }
            WM_DPICHANGED => {
                self.scale = ((w.0 & 0xffff) as f32 / 96.0).max(1.0);
                if let Some(c) = self.canvas.as_mut() {
                    c.set_scale(self.scale);
                }
                let r = unsafe { &*(l.0 as *const RECT) };
                unsafe {
                    let _ = SetWindowPos(self.hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                Some(LRESULT(0))
            }
            WM_NCHITTEST => Some(LRESULT(self.hit_test(l) as isize)),
            WM_NCLBUTTONDBLCLK => {
                if w.0 as u32 == HTCAPTION {
                    let a = self.d().active;
                    self.begin_rename_tab(a);
                    return Some(LRESULT(0));
                }
                None
            }
            WM_NCRBUTTONUP | WM_NCRBUTTONDOWN => {
                if m == WM_NCRBUTTONUP {
                    let (x, y) = lparam_xy(l);
                    let tid = self.d().active_tab().id.clone();
                    app().fence_menu(&self.id, &tid, x, y);
                }
                Some(LRESULT(0))
            }
            WM_CONTEXTMENU => Some(LRESULT(0)),
            WM_ENTERSIZEMOVE => {
                self.sizemove_start = Some(self.rect_px());
                Some(LRESULT(0))
            }
            WM_MOVING => {
                let r = unsafe { &mut *(l.0 as *mut RECT) };
                if self.d().docked {
                    let s = self.sizemove_start.unwrap_or(*r);
                    let h = r.bottom - r.top;
                    r.top = s.top;
                    r.bottom = s.top + h;
                }
                let (nr, guides) = app().snap_rect(&self.id, *r, "move");
                *r = nr;
                app().show_guides(&guides, r);
                let (cx, cy) = shell::cursor_pos();
                let t = app().fence_title_at(cx, cy, Some(&self.id));
                app().set_merge_target(if self.d().docked { None } else { t });
                Some(LRESULT(1))
            }
            WM_SIZING => {
                let r = unsafe { &mut *(l.0 as *mut RECT) };
                let edges = match w.0 as u32 {
                    WMSZ_LEFT => "l",
                    WMSZ_RIGHT => "r",
                    WMSZ_TOP => "t",
                    WMSZ_BOTTOM => "b",
                    WMSZ_TOPLEFT => "tl",
                    WMSZ_TOPRIGHT => "tr",
                    WMSZ_BOTTOMLEFT => "bl",
                    _ => "br",
                };
                let min_w = (140.0 * self.scale) as i32;
                let min_h = self.rolled_h_px() + (50.0 * self.scale) as i32;
                if r.right - r.left < min_w {
                    if edges.contains('l') { r.left = r.right - min_w } else { r.right = r.left + min_w }
                }
                if r.bottom - r.top < min_h && self.is_open() {
                    if edges.contains('t') { r.top = r.bottom - min_h } else { r.bottom = r.top + min_h }
                }
                let (nr, guides) = app().snap_rect(&self.id, *r, edges);
                *r = nr;
                app().show_guides(&guides, r);
                Some(LRESULT(1))
            }
            WM_EXITSIZEMOVE => {
                let start = self.sizemove_start.take();
                app().hide_guides();
                let r = self.rect_px();
                let moved = start.map(|s| s != r).unwrap_or(false);
                let (cx, cy) = shell::cursor_pos();
                let target = app().fence_title_at(cx, cy, Some(&self.id));
                app().set_merge_target(None);
                if !app().on_top {
                    shell::send_to_bottom(self.hwnd);
                }
                if moved {
                    if let (Some(t), false) = (target, self.d().docked) {
                        let src = self.id.clone();
                        defer(Box::new(move || app().merge_fences(&src, &t)));
                        return Some(LRESULT(0));
                    }
                    let d = self.d_mut();
                    d.x = r.left;
                    d.y = r.top;
                    d.w = r.right - r.left;
                    if self.is_open() && !d.auto_height && start.map(|s| s.bottom - s.top != r.bottom - r.top).unwrap_or(false) {
                        d.h = r.bottom - r.top;
                    }
                    app().save();
                    self.invalidate();
                } else if self.d().rolled && app().cfg.data.general.require_click {
                    let on = !self.temp_open;
                    self.set_temp_open(on);
                }
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE => {
                let (x, y) = lparam_xy(l);
                self.on_mouse_move(x as f32 / self.scale, y as f32 / self.scale);
                Some(LRESULT(0))
            }
            0x02A3 => {
                // WM_MOUSELEAVE
                self.tracking = false;
                let (cx, cy) = shell::cursor_pos();
                let r = self.rect_px();
                if cx >= r.left && cx < r.right && cy >= r.top && cy < r.bottom {
                    return Some(LRESULT(0)); // başlık (HTCAPTION) alanına geçiş
                }
                self.set_hovered(false);
                self.hover_item = None;
                self.hover_tab = None;
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), T_OPEN);
                    let _ = KillTimer(Some(self.hwnd), T_HOVERTAB);
                }
                if self.temp_open {
                    unsafe {
                        SetTimer(Some(self.hwnd), T_CLOSE, 380, None);
                    }
                }
                self.invalidate();
                Some(LRESULT(0))
            }
            WM_NCMOUSEMOVE => {
                self.track_enter();
                Some(LRESULT(0))
            }
            WM_NCMOUSELEAVE => {
                self.tracking = false;
                let (cx, cy) = shell::cursor_pos();
                let r = self.rect_px();
                if !(cx >= r.left && cx < r.right && cy >= r.top && cy < r.bottom) {
                    self.set_hovered(false);
                    if self.temp_open {
                        unsafe {
                            SetTimer(Some(self.hwnd), T_CLOSE, 380, None);
                        }
                    }
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                let (x, y) = lparam_xy(l);
                let ctrl = (w.0 as u32 & MK_CONTROL.0) != 0;
                self.on_lbutton_down(x as f32 / self.scale, y as f32 / self.scale, ctrl);
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                let (x, y) = lparam_xy(l);
                self.on_lbutton_up(x as f32 / self.scale, y as f32 / self.scale);
                Some(LRESULT(0))
            }
            WM_LBUTTONDBLCLK => {
                let (x, y) = lparam_xy(l);
                let (x, y) = (x as f32 / self.scale, y as f32 / self.scale);
                if let Some(i) = self.item_at(x, y) {
                    let p = self.items()[i].clone();
                    if self.d().active_tab().is_portal() && std::path::Path::new(&p).is_dir() {
                        let id = self.id.clone();
                        defer(Box::new(move || app().portal_enter(&id, &p)));
                    } else {
                        app().open_items(&[p]);
                    }
                } else if let Some(i) = self.side_tab_at(x, y) {
                    self.begin_rename_tab(i);
                } else if self.title_rect().contains(x, y) && !self.chevron_rect().contains(x, y) {
                    let rects = self.tab_rects();
                    let i = rects.iter().position(|r| r.contains(x, y)).filter(|_| rects.len() > 1).unwrap_or(self.d().active);
                    self.begin_rename_tab(i);
                }
                Some(LRESULT(0))
            }
            WM_RBUTTONUP => {
                let (x, y) = lparam_xy(l);
                let (x, y) = (x as f32 / self.scale, y as f32 / self.scale);
                let mut pt = POINT { x: lparam_xy(l).0, y: lparam_xy(l).1 };
                unsafe {
                    let _ = windows::Win32::Graphics::Gdi::ClientToScreen(self.hwnd, &mut pt);
                }
                if let Some(i) = self.item_at(x, y) {
                    let p = self.items()[i].clone();
                    if !self.sel.contains(&p) {
                        self.sel = vec![p];
                    }
                    self.invalidate();
                    let paths = self.selected_paths();
                    app().item_menu(&self.id, paths, pt.x, pt.y);
                } else if let Some(i) = self.side_tab_at(x, y) {
                    let tid = self.d().tabs[i].id.clone();
                    app().fence_menu(&self.id, &tid, pt.x, pt.y);
                } else if self.title_rect().contains(x, y) {
                    let rects = self.tab_rects();
                    let i = rects.iter().position(|r| r.contains(x, y)).filter(|_| rects.len() > 1).unwrap_or(self.d().active);
                    let tid = self.d().tabs[i].id.clone();
                    app().fence_menu(&self.id, &tid, pt.x, pt.y);
                } else if self.items_rect().contains(x, y) {
                    self.sel.clear();
                    self.invalidate();
                    app().area_menu(&self.id, pt.x, pt.y);
                } else {
                    let tid = self.d().active_tab().id.clone();
                    app().fence_menu(&self.id, &tid, pt.x, pt.y);
                }
                Some(LRESULT(0))
            }
            WM_MOUSEWHEEL => {
                let delta = ((w.0 >> 16) & 0xffff) as i16 as f32;
                let keys = (w.0 & 0xffff) as u32;
                let (sx, sy) = lparam_xy(l);
                let (x, y) = self.to_dip(sx, sy);
                if keys & MK_CONTROL.0 != 0 {
                    self.step_icon_size(if delta > 0.0 { 1 } else { -1 });
                } else if self.title_rect().contains(x, y) && self.d().tabs.len() > 1 {
                    let n = self.d().tabs.len();
                    let a = self.d().active;
                    self.set_active(if delta > 0.0 { (a + n - 1) % n } else { (a + 1) % n });
                } else {
                    self.scroll = (self.scroll - delta / 120.0 * 60.0).clamp(0.0, self.max_scroll());
                    self.invalidate();
                }
                Some(LRESULT(0))
            }
            WM_KEYDOWN => {
                self.on_key(w.0 as u16);
                Some(LRESULT(0))
            }
            WM_TIMER => {
                match w.0 {
                    T_ANIM => self.tick_anim(),
                    T_FADE => self.tick_fade(),
                    T_OPEN => {
                        unsafe {
                            let _ = KillTimer(Some(self.hwnd), T_OPEN);
                        }
                        if self.hovered {
                            self.set_temp_open(true);
                        }
                    }
                    T_CLOSE => self.maybe_close(),
                    T_HOVERTAB => {
                        unsafe {
                            let _ = KillTimer(Some(self.hwnd), T_HOVERTAB);
                        }
                        if let Some(i) = self.hover_tab {
                            self.set_active(i);
                        }
                    }
                    _ => {}
                }
                Some(LRESULT(0))
            }
            WM_CHAR => {
                self.on_char(w.0 as u32);
                Some(LRESULT(0))
            }
            WM_ACTIVATE => {
                if (w.0 & 0xffff) as u32 == WA_INACTIVE {
                    self.end_search();
                }
                if (w.0 & 0xffff) as u32 == WA_INACTIVE && !app().on_top {
                    let h = self.hwnd;
                    defer(Box::new(move || shell::send_to_bottom(h)));
                }
                None
            }
            _ => None,
        }
    }

    fn hit_test(&mut self, l: LPARAM) -> u32 {
        let (sx, sy) = lparam_xy(l);
        let (x, y) = self.to_dip(sx, sy);
        let (w, h) = self.size_dip();
        let d = self.d();
        if !d.lock {
            let e = 6.0;
            let open = self.is_open();
            let top = open && !d.docked && y < e;
            let bottom = open && y > h - e;
            let left = x < e;
            let right = x > w - e;
            match (top, bottom, left, right) {
                (true, _, true, _) => return HTTOPLEFT,
                (true, _, _, true) => return HTTOPRIGHT,
                (_, true, true, _) => return HTBOTTOMLEFT,
                (_, true, _, true) => return HTBOTTOMRIGHT,
                (true, ..) => return HTTOP,
                (_, true, ..) => return HTBOTTOM,
                (_, _, true, _) => return HTLEFT,
                (_, _, _, true) => return HTRIGHT,
                _ => {}
            }
        }
        if self.title_rect().contains(x, y) && !d.lock {
            if self.chevron_rect().contains(x, y) || self.searching {
                return HTCLIENT;
            }
            if self.portal_sub().is_some() && self.back_rect().contains(x, y) {
                return HTCLIENT;
            }
            let rects = self.tab_rects();
            if rects.len() > 1 && rects.iter().any(|r| r.contains(x, y)) {
                return HTCLIENT;
            }
            return HTCAPTION;
        }
        HTCLIENT
    }

    fn track_enter(&mut self) {
        if !self.tracking {
            self.tracking = true;
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
            }
            let mut tme2 = TRACKMOUSEEVENT { dwFlags: TME_LEAVE | TME_NONCLIENT, ..tme };
            unsafe {
                let _ = TrackMouseEvent(&mut tme2);
            }
        }
        if !self.hovered {
            self.set_hovered(true);
            unsafe {
                let _ = KillTimer(Some(self.hwnd), T_CLOSE);
            }
            if self.d().rolled && !self.temp_open && !app().cfg.data.general.require_click {
                unsafe {
                    SetTimer(Some(self.hwnd), T_OPEN, 140, None);
                }
            }
        }
    }

    fn on_mouse_move(&mut self, x: f32, y: f32) {
        self.track_enter();
        if let Some(p) = self.press {
            match p {
                Press::Item { x: px, y: py, .. } => {
                    if (x - px).abs() + (y - py).abs() >= 5.0 {
                        self.press = None;
                        unsafe {
                            let _ = ReleaseCapture();
                        }
                        let paths = self.selected_paths();
                        if !paths.is_empty() {
                            self.dragging_items = true;
                            let h = self.hwnd;
                            dnd::start_drag(h, &paths);
                            self.dragging_items = false;
                            app().schedule_sync();
                        }
                    }
                    return;
                }
                Press::Tab { idx, x: px, y: py, dragging, side } => {
                    if !dragging && (x - px).abs() + (y - py).abs() < 5.0 {
                        return;
                    }
                    let outside = if side {
                        !self.side_rect().inset(-10.0, -10.0).contains(x, y)
                    } else {
                        let t = self.title_rect();
                        y < t.y - 10.0 || y > t.bottom() + 10.0 || x < t.x - 10.0 || x > t.right() + 10.0
                    };
                    let (sx, sy) = shell::cursor_pos();
                    if dragging {
                        app().ghost.move_to(sx, sy);
                        let t = app().fence_title_at(sx, sy, None);
                        app().set_merge_target(t.filter(|t| *t != self.id));
                    } else if outside {
                        self.press = Some(Press::Tab { idx, x: px, y: py, dragging: true, side });
                        let name = self.d().tabs[idx].name.clone();
                        app().ghost.show(&name, sx, sy);
                    } else {
                        // başlık içinde sürükleme -> yeniden sırala
                        let j = if side {
                            self.side_tab_at(x, y)
                        } else {
                            let rects = self.tab_rects();
                            rects.iter().position(|r| r.contains(x, y))
                        };
                        if let Some(j) = j {
                            if j != idx {
                                let d = self.d_mut();
                                let t = d.tabs.remove(idx);
                                d.tabs.insert(j, t);
                                d.active = j;
                                self.press = Some(Press::Tab { idx: j, x: px, y: py, dragging: false, side });
                                self.invalidate();
                                app().save();
                            }
                        }
                    }
                    return;
                }
                Press::Band { x: bx, y: by } => {
                    let r = Rect::new(bx.min(x), by.min(y), (x - bx).abs(), (y - by).abs());
                    self.band = Some(r);
                    let sel: Vec<String> = (0..self.shown.len())
                        .filter(|i| self.cell_rect(*i).inset(6.0, 4.0).intersects(&r))
                        .map(|i| self.shown[i].clone())
                        .collect();
                    if sel != self.sel {
                        self.sel = sel;
                    } else {
                        return; // seçim değişmedi: yeniden çizme
                    }
                    self.invalidate();
                    return;
                }
                Press::Chevron | Press::Back => return,
            }
        }
        let hi = self.item_at(x, y);
        let ht = if self.title_rect().contains(x, y) {
            let rects = self.tab_rects();
            if rects.len() > 1 { rects.iter().position(|r| r.contains(x, y)) } else { None }
        } else {
            self.side_tab_at(x, y)
        };
        if hi != self.hover_item || ht != self.hover_tab {
            if ht != self.hover_tab {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), T_HOVERTAB);
                }
                if let Some(t) = ht {
                    if t != self.d().active && app().cfg.data.general.hover_tabs {
                        unsafe {
                            SetTimer(Some(self.hwnd), T_HOVERTAB, 450, None);
                        }
                    }
                }
            }
            self.hover_item = hi;
            self.hover_tab = ht;
            self.invalidate();
        }
    }

    fn on_lbutton_down(&mut self, x: f32, y: f32, ctrl: bool) {
        unsafe {
            let _ = SetCapture(self.hwnd);
        }
        if self.chevron_rect().contains(x, y) && self.title_rect().contains(x, y) {
            self.press = Some(Press::Chevron);
            return;
        }
        if self.portal_sub().is_some() && !self.searching && self.back_rect().contains(x, y) {
            self.press = Some(Press::Back);
            return;
        }
        if self.title_rect().contains(x, y) {
            let rects = self.tab_rects();
            if let Some(i) = rects.iter().position(|r| r.contains(x, y)).filter(|_| rects.len() > 1) {
                self.press = Some(Press::Tab { idx: i, x, y, dragging: false, side: false });
            }
            return;
        }
        if let Some(i) = self.side_tab_at(x, y) {
            self.press = Some(Press::Tab { idx: i, x, y, dragging: false, side: true });
            return;
        }
        if let Some(i) = self.item_at(x, y) {
            let p = self.items()[i].clone();
            if ctrl {
                if let Some(k) = self.sel.iter().position(|s| *s == p) {
                    self.sel.remove(k);
                } else {
                    self.sel.push(p);
                }
            } else if !self.sel.contains(&p) {
                self.sel = vec![p];
            }
            self.press = Some(Press::Item { idx: i, x, y, ctrl });
        } else if self.items_rect().contains(x, y) {
            if !ctrl {
                self.sel.clear();
            }
            self.press = Some(Press::Band { x, y });
        }
        self.invalidate();
    }

    fn on_lbutton_up(&mut self, x: f32, y: f32) {
        unsafe {
            let _ = ReleaseCapture();
        }
        let p = self.press.take();
        match p {
            Some(Press::Back) => {
                if self.back_rect().contains(x, y) {
                    let id = self.id.clone();
                    defer(Box::new(move || app().portal_back(&id)));
                }
            }
            Some(Press::Chevron) => {
                if self.chevron_rect().contains(x, y) {
                    self.toggle_roll();
                }
            }
            Some(Press::Tab { idx, dragging, .. }) => {
                if dragging {
                    app().ghost.hide();
                    let (sx, sy) = shell::cursor_pos();
                    let target = app().fence_title_at(sx, sy, None);
                    app().set_merge_target(None);
                    let tid = self.d().tabs[idx].id.clone();
                    let src = self.id.clone();
                    match target {
                        Some(t) if t == src => {}
                        Some(t) => defer(Box::new(move || app().move_tab(&src, &tid, &t))),
                        None => defer(Box::new(move || app().detach_tab(&src, &tid, sx, sy))),
                    }
                } else {
                    self.set_active(idx);
                }
            }
            Some(Press::Item { idx, ctrl, .. }) => {
                if !ctrl && idx < self.items().len() {
                    self.sel = vec![self.items()[idx].clone()];
                }
            }
            Some(Press::Band { .. }) => {
                self.band = None;
            }
            None => {}
        }
        self.invalidate();
    }

    fn selected_paths(&self) -> Vec<String> {
        self.items().iter().filter(|p| self.sel.contains(p)).cloned().collect()
    }

    fn on_key(&mut self, vk: u16) {
        let paths = self.selected_paths();
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
        if vk == VK_DELETE.0 && !paths.is_empty() {
            defer(Box::new(move || app().delete_items(&paths)));
        } else if vk == VK_F2.0 && paths.len() == 1 {
            self.begin_rename_item(&paths[0]);
        } else if vk == VK_RETURN.0 && !paths.is_empty() {
            app().open_items(&paths);
        } else if vk == VK_RETURN.0 && self.searching && !self.shown.is_empty() {
            let first = self.shown[0].clone();
            app().open_items(&[first]);
        } else if vk == b'F' as u16 && ctrl {
            self.searching = true;
            self.invalidate();
        } else if vk == b'A' as u16 && ctrl {
            self.sel = self.items().clone();
            self.invalidate();
        } else if vk == VK_ESCAPE.0 {
            if self.searching {
                self.end_search();
            } else {
                self.sel.clear();
                self.invalidate();
            }
        }
    }

    /// Yazılan karakter: bölme içinde arama. Geri tuşu portalda üst klasöre çıkar.
    fn on_char(&mut self, ch: u32) {
        if ch == 8 {
            if !self.filter.is_empty() {
                self.filter.pop();
                self.after_filter();
            } else if !self.searching && self.portal_sub().is_some() {
                let id = self.id.clone();
                defer(Box::new(move || app().portal_back(&id)));
            }
            return;
        }
        if ch < 32 || ch == 127 {
            return;
        }
        if let Some(c) = char::from_u32(ch) {
            self.searching = true;
            self.filter.push(c);
            self.after_filter();
        }
    }

    fn after_filter(&mut self) {
        self.scroll = 0.0;
        self.sel.clear();
        self.hover_item = None;
        self.recompute();
        if let Some(first) = self.shown.first().cloned() {
            if !self.filter.is_empty() {
                self.sel = vec![first];
            }
        }
        self.invalidate();
    }

    // ============================================================ drag&drop target
    pub fn dnd_over(&mut self, sx: i32, sy: i32, enter: bool) -> u32 {
        if enter && self.d().rolled && !self.temp_open {
            self.set_temp_open(true);
        }
        let (x, y) = self.to_dip(sx, sy);
        let idx = if self.items_rect().contains(x, y) && self.filter.is_empty() {
            Some(self.insert_index(x, y))
        } else {
            Some(self.items().len())
        };
        if idx != self.drop_index {
            self.drop_index = idx;
            self.invalidate();
        }
        self.track_enter();
        0
    }

    pub fn dnd_leave(&mut self) {
        self.drop_index = None;
        self.invalidate();
        if self.temp_open {
            unsafe {
                SetTimer(Some(self.hwnd), T_CLOSE, 380, None);
            }
        }
    }

    pub fn take_drop_index(&mut self) -> usize {
        let i = self.drop_index.take().unwrap_or(self.items().len());
        self.invalidate();
        i
    }
}

fn fallback() -> &'static Fence {
    static F: std::sync::OnceLock<Fence> = std::sync::OnceLock::new();
    F.get_or_init(|| {
        let mut f = Fence::default();
        f.normalize();
        f
    })
}

thread_local! {
    static FX: std::cell::RefCell<std::collections::HashMap<String, std::rc::Rc<icons::Icon>>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

fn fx_cache(key: &str, make: impl FnOnce() -> icons::Icon) -> std::rc::Rc<icons::Icon> {
    FX.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 800 {
            c.clear();
        }
        c.entry(key.to_string()).or_insert_with(|| std::rc::Rc::new(make())).clone()
    })
}

pub fn clear_fx_cache() {
    FX.with(|c| c.borrow_mut().clear());
}
