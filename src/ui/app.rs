//! Uygulama: bölme yöneticisi, ileti penceresi, tepsi simgesi, menüler, CLI sunucusu.

use std::collections::HashMap;

use serde_json::{json, Value};
use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_MENU};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::fence::{self, FenceWin, SIZE_ORDER};
use super::menu::Menu;
use super::overlay::{hinstance, register_class, Ghost, Guides, RenameTarget};
use super::settings::SettingsWin;
use super::theme;
use super::updater::{self, WM_APP_UPDATE};
use crate::config::{set_field, Config, Fence, Tab, FENCE_CHOICES};
use crate::core;
use crate::desktop;
use crate::i18n::{set_language, tr, trf};
use crate::win::dnd::{DropInfo, EFFECT_LINK, EFFECT_MOVE, EFFECT_NONE};
use crate::win::hooks::{self, WM_APP_DESKTOP_CHANGED, WM_APP_DESKTOP_DBL, WM_APP_FOREGROUND, WM_APP_PORTAL_CHANGED};
use crate::win::ipc::{self, Request, WM_APP_IPC};
use crate::win::icons::WM_APP_ICONS;
use crate::win::{icons, shell, WStr};

const WM_APP_DEFER: u32 = WM_APP + 1;
const WM_APP_TRAY: u32 = WM_APP + 2;
const T_SAVE: usize = 1;
const T_SYNC: usize = 2;
const T_CHECK: usize = 3;
const T_PORTAL: usize = 4;
const T_DISPLAY: usize = 5;
const T_UPDATE: usize = 6;
const NIN_SELECT: u32 = WM_USER;
const NIN_KEYSELECT: u32 = WM_USER + 1;
const NIN_BALLOONUSERCLICK: u32 = WM_USER + 5;

/// Bir klasör portalı sekmesinin çalışma durumu
pub struct Portal {
    pub root: String,
    pub cur: String,
    pub items: Vec<String>,
}

pub struct App {
    pub cfg: Config,
    pub msg: HWND,
    pub fences: Vec<Box<FenceWin>>,
    pub hidden_all: bool,
    pub on_top: bool,
    pushed: HashMap<String, Vec<(String, i32)>>,
    pub merge_target: Option<String>,
    pub guides: Guides,
    pub ghost: Ghost,
    pub settings: Option<Box<SettingsWin>>,
    deferred: Vec<Box<dyn FnOnce()>>,
    taskbar_created: u32,
    tray_added: bool,
    pub portals: HashMap<String, Portal>,
    watched: std::collections::HashSet<String>,
    pub layout_sig: String,
    pub update: updater::State,
}

static mut APP_PTR: *mut App = std::ptr::null_mut();

/// Tek iş parçacıklı UI: global uygulama durumu.
#[allow(static_mut_refs)]
pub fn app() -> &'static mut App {
    unsafe { &mut *APP_PTR }
}

/// İşlevi mevcut ileti işlendikten sonra çalıştırır (pencere ekleme/silme güvenliği için).
pub fn defer(f: Box<dyn FnOnce()>) {
    let a = app();
    a.deferred.push(f);
    unsafe {
        let _ = PostMessageW(Some(a.msg), WM_APP_DEFER, WPARAM(0), LPARAM(0));
    }
}

pub fn app_icon() -> HICON {
    unsafe {
        LoadIconW(Some(hinstance()), PCWSTR(1 as *const u16))
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))
            .unwrap_or_default()
    }
}

// ============================================================================ main
pub fn main() -> i32 {
    let args: Vec<String> = std::env::args().collect();
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    // güncellemeden sonra: eski kopyanın kapanmasını bekle
    if let Some(pid) = args.iter().find_map(|a| a.strip_prefix("--wait-pid=")).and_then(|p| p.parse::<u32>().ok()) {
        shell::wait_pid(pid, 15_000);
    }
    if args.iter().any(|a| a == "--restore-icons") {
        shell::set_desktop_icons_visible(true);
        if args.iter().any(|a| a == "--uninstall") {
            shell::set_start_with_windows(false);
        }
        return 0;
    }
    // çökme olursa: masaüstü simgelerini geri getir, günlüğe yaz
    std::panic::set_hook(Box::new(|info| {
        shell::set_desktop_icons_visible(true);
        let path = crate::config::app_dir().join("crash.log");
        let _ = std::fs::write(&path, format!("{} {info}\n", crate::util::now_iso()));
    }));
    // tek kopya: zaten çalışıyorsa ayarları aç
    if ipc::send_to_running(&json!({"cmd": "app.settings"}), 1500).is_some() {
        return 0;
    }
    unsafe {
        let _ = OleInitialize(None);
    }
    register_class("ParselMsg", Some(msg_proc), false, None);
    fence::register();
    super::settings::register();
    let cls = WStr::new("ParselMsg");
    let msg = unsafe {
        CreateWindowExW(WS_EX_TOOLWINDOW, cls.pcwstr(), windows::core::w!("Parsel"), WS_POPUP, 0, 0, 0, 0, None, None, Some(hinstance()), None)
            .unwrap_or_default()
    };
    let cfg = Config::load_default();
    let first = cfg.data.first_run || cfg.data.fences.is_empty();
    let app_box = Box::new(App {
        cfg,
        msg,
        fences: vec![],
        hidden_all: false,
        on_top: false,
        pushed: HashMap::new(),
        merge_target: None,
        guides: Guides::new(),
        ghost: Ghost::new(),
        settings: None,
        deferred: vec![],
        taskbar_created: unsafe { RegisterWindowMessageW(windows::core::w!("TaskbarCreated")) },
        tray_added: false,
        portals: HashMap::new(),
        watched: Default::default(),
        layout_sig: String::new(),
        update: updater::State::Idle,
    });
    unsafe {
        APP_PTR = Box::into_raw(app_box);
    }
    updater::cleanup_old();
    app().start(first);
    if args.iter().any(|a| a == "--updated") {
        app().notify(&trf("Parsel {} sürümüne güncellendi", &[&crate::config::VERSION]), &tr("Yenilikler için Ayarlar → Hakkında."));
    }
    if first || args.iter().any(|a| a == "--settings") {
        app().open_settings(Some("general"), None);
    }
    let mut m = MSG::default();
    unsafe {
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    app().shutdown();
    0
}

unsafe extern "system" fn msg_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if APP_PTR.is_null() {
            return DefWindowProcW(h, m, w, l);
        }
    }
    let a = app();
    match m {
        WM_APP_DEFER => {
            let jobs: Vec<Box<dyn FnOnce()>> = std::mem::take(&mut a.deferred);
            for j in jobs {
                j();
            }
            LRESULT(0)
        }
        WM_APP_DESKTOP_DBL => {
            let (x, y) = (w.0 as u32 as i32, l.0 as i32);
            if a.cfg.data.general.dblclick_hide && !shell::desktop_icon_at(x, y) {
                a.toggle_hidden();
            }
            LRESULT(0)
        }
        WM_APP_FOREGROUND => {
            a.on_foreground(HWND(w.0 as *mut _));
            LRESULT(0)
        }
        WM_APP_ICONS => {
            if icons::drain() {
                for fw in &a.fences {
                    fw.invalidate();
                }
                if let Some(s) = a.settings.as_ref() {
                    unsafe {
                        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(s.hwnd), None, false);
                    }
                }
            }
            LRESULT(0)
        }
        WM_APP_DESKTOP_CHANGED => {
            a.schedule_sync();
            LRESULT(0)
        }
        WM_APP_PORTAL_CHANGED => {
            unsafe {
                SetTimer(Some(h), T_PORTAL, 300, None);
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            unsafe {
                SetTimer(Some(h), T_DISPLAY, 1500, None);
            }
            LRESULT(0)
        }
        WM_APP_IPC => {
            let req = unsafe { Box::from_raw(l.0 as *mut Request) };
            let res = a.handle_command(&req.payload);
            let _ = req.reply.send(res);
            LRESULT(0)
        }
        WM_APP_UPDATE => {
            let m = unsafe { Box::from_raw(l.0 as *mut updater::Msg) };
            updater::on_message(*m);
            LRESULT(0)
        }
        WM_APP_TRAY => {
            let ev = (l.0 & 0xffff) as u32;
            if ev == NIN_BALLOONUSERCLICK {
                a.open_settings(Some("about"), None);
            } else if ev == WM_LBUTTONUP || ev == NIN_SELECT || ev == NIN_KEYSELECT {
                a.open_settings(None, None);
            } else if ev == WM_RBUTTONUP || ev == WM_CONTEXTMENU {
                let (x, y) = shell::cursor_pos();
                a.tray_menu(x, y);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            match w.0 {
                T_SAVE => {
                    unsafe {
                        let _ = KillTimer(Some(h), T_SAVE);
                    }
                    a.save_now();
                }
                T_SYNC => {
                    unsafe {
                        let _ = KillTimer(Some(h), T_SYNC);
                    }
                    a.sync();
                }
                T_CHECK => a.periodic_check(),
                T_UPDATE => {
                    // ilk denetim açılıştan 20 sn sonra, sonra günde bir
                    unsafe {
                        SetTimer(Some(h), T_UPDATE, 24 * 60 * 60 * 1000, None);
                    }
                    if a.cfg.data.general.auto_update {
                        updater::check(false);
                    }
                }
                T_PORTAL => {
                    unsafe {
                        let _ = KillTimer(Some(h), T_PORTAL);
                    }
                    a.reload_portals();
                }
                T_DISPLAY => {
                    unsafe {
                        let _ = KillTimer(Some(h), T_DISPLAY);
                    }
                    a.on_display_change();
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            if a.cfg.data.general.color_mode == "system" {
                a.apply_general();
            }
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        _ if m == a.taskbar_created && m != 0 => {
            a.tray_added = false;
            a.setup_tray();
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, m, w, l) },
    }
}

// ===================================================================== DnD routing
pub fn dnd_over(hwnd: HWND, info: &DropInfo, x: i32, y: i32, enter: bool) -> u32 {
    let a = app();
    let Some(fw) = a.win_by_hwnd(hwnd) else { return EFFECT_NONE };
    fw.dnd_over(x, y, enter);
    if info.paths.is_empty() {
        return EFFECT_NONE;
    }
    if fw.d().active_tab().is_portal() {
        return EFFECT_MOVE;
    }
    if info.internal { EFFECT_MOVE } else { EFFECT_LINK }
}

pub fn dnd_leave(hwnd: HWND) {
    if let Some(fw) = app().win_by_hwnd(hwnd) {
        fw.dnd_leave();
    }
}

pub fn dnd_drop(hwnd: HWND, info: &DropInfo, _x: i32, _y: i32) -> u32 {
    let a = app();
    let Some(fw) = a.win_by_hwnd(hwnd) else { return EFFECT_NONE };
    let idx = fw.take_drop_index();
    let fid = fw.id.clone();
    let paths = info.paths.clone();
    let tid = fw.d().active_tab().id.clone();
    if let Some((_, cur)) = a.portal_cur(&tid) {
        a.drop_into_portal(&paths, &cur);
        return EFFECT_MOVE;
    }
    if info.internal {
        a.move_items(&paths, &fid, idx);
        EFFECT_MOVE
    } else {
        a.add_external(&paths, &fid, idx);
        EFFECT_LINK
    }
}

// ============================================================================ App
impl App {
    fn start(&mut self, first: bool) {
        let t0 = std::time::Instant::now();
        let lap = |what: &str| crate::util::log(&format!("başlangıç: {what} ({} ms)", t0.elapsed().as_millis()));
        lap("başladı");
        icons::init(self.msg);
        set_language(&self.cfg.data.general.language);
        shell::set_menu_theme(theme::is_dark(&self.cfg.data.general));
        let present = shell::scan_desktop();
        lap(&format!("masaüstü tarandı, {} öğe", present.len()));
        if first {
            let mon = shell::primary_monitor();
            let w = mon.work;
            let scale = shell::dpi_at(w.left + 10, w.top + 10);
            core::first_run_setup(&mut self.cfg, &present, (w.left, w.top, w.right - w.left, w.bottom - w.top), scale);
        } else {
            core::sync(&mut self.cfg, &present);
        }
        // ekran düzeni: kapalıyken monitör değiştiyse kayıtlı yerleşimi uygula
        self.layout_sig = shell::monitor_signature();
        if self.cfg.data.general.auto_layout && !self.cfg.data.last_layout.is_empty() && self.cfg.data.last_layout != self.layout_sig {
            if !core::restore_layout(&mut self.cfg, &self.layout_sig) {
                core::clamp_to(&mut self.cfg, &shell::work_areas());
            }
            crate::util::log(&format!("ekran düzeni değişmiş: {}", core::describe_signature(&self.layout_sig)));
        }
        self.cfg.data.last_layout = self.layout_sig.clone();
        let _ = self.cfg.save();
        self.cfg.daily_backup();
        let ids: Vec<String> = self.cfg.data.fences.iter().map(|f| f.id.clone()).collect();
        for id in ids {
            self.create_window(&id);
        }
        lap(&format!("{} bölme oluşturuldu", self.fences.len()));
        hooks::watch_dirs(shell::desktop_dirs());
        self.apply_desktop_icons();
        shell::set_start_with_windows(self.cfg.data.general.start_with_windows);
        hooks::install(self.msg, self.cfg.data.general.dblclick_hide);
        ipc::start_server(self.msg);
        self.setup_tray();
        unsafe {
            SetTimer(Some(self.msg), T_CHECK, 4000, None);
        }
        unsafe {
            SetTimer(Some(self.msg), T_UPDATE, 20_000, None);
        }
        lap("hazır");
    }

    pub fn shutdown(&mut self) {
        self.save_now();
        hooks::uninstall();
        if self.cfg.data.general.hide_desktop_icons {
            shell::set_desktop_icons_visible(true);
        }
        self.remove_tray();
    }

    pub fn quit(&mut self) {
        unsafe { PostQuitMessage(0) };
    }

    fn periodic_check(&mut self) {
        hooks::set_mouse_hook(self.cfg.data.general.dblclick_hide);
        if self.cfg.data.general.hide_desktop_icons && !self.hidden_all && shell::desktop_icons_visible() {
            shell::set_desktop_icons_visible(false);
        }
    }

    pub fn apply_desktop_icons(&self) {
        shell::set_desktop_icons_visible(!self.cfg.data.general.hide_desktop_icons);
    }

    // ------------------------------------------------------------ windows
    fn create_window(&mut self, fid: &str) {
        if let Some(mut fw) = FenceWin::create(fid) {
            let stay = self.cfg.fence(fid).map(|f| f.stay_visible).unwrap_or(false);
            if !self.hidden_all || stay {
                fw.show();
            }
            self.fences.push(fw);
        }
    }

    pub fn win_by_hwnd(&mut self, h: HWND) -> Option<&mut FenceWin> {
        self.fences.iter_mut().find(|f| f.hwnd == h).map(|b| b.as_mut())
    }

    pub fn win(&mut self, fid: &str) -> Option<&mut FenceWin> {
        self.fences.iter_mut().find(|f| f.id == fid).map(|b| b.as_mut())
    }

    fn remove_window(&mut self, fid: &str) {
        if let Some(i) = self.fences.iter().position(|f| f.id == fid) {
            let mut fw = self.fences.remove(i);
            fw.destroy();
        }
    }

    /// Yapılandırma dışarıdan değişti: pencereleri eşitle.
    pub fn refresh_all(&mut self) {
        let ids: Vec<String> = self.cfg.data.fences.iter().map(|f| f.id.clone()).collect();
        let stale: Vec<String> = self.fences.iter().filter(|f| !ids.contains(&f.id)).map(|f| f.id.clone()).collect();
        for s in stale {
            self.remove_window(&s);
        }
        for id in ids {
            match self.win(&id) {
                Some(fw) => fw.restyle(),
                None => self.create_window(&id),
            }
        }
        self.settings_changed();
    }

    pub fn refresh_views(&mut self) {
        for fw in self.fences.iter_mut() {
            fw.refresh();
        }
        self.settings_changed();
    }

    pub fn apply_general(&mut self) {
        set_language(&self.cfg.data.general.language);
        shell::set_menu_theme(theme::is_dark(&self.cfg.data.general));
        fence::clear_fx_cache();
        for fw in self.fences.iter_mut() {
            fw.restyle();
        }
        self.apply_desktop_icons();
        shell::set_start_with_windows(self.cfg.data.general.start_with_windows);
        self.save();
    }

    pub fn settings_changed(&mut self) {
        if let Some(s) = self.settings.as_mut() {
            s.external_refresh();
        }
    }

    // ------------------------------------------------------------ save / sync
    pub fn save(&self) {
        hooks::set_mouse_hook(self.cfg.data.general.dblclick_hide);
        unsafe {
            SetTimer(Some(self.msg), T_SAVE, 500, None);
        }
    }

    pub fn save_now(&mut self) {
        if self.cfg.data.general.auto_layout && !self.layout_sig.is_empty() {
            let sig = self.layout_sig.clone();
            core::remember_layout(&mut self.cfg, &sig);
            self.cfg.data.last_layout = sig;
        }
        let _ = self.cfg.save();
    }

    // ------------------------------------------------------------ display layouts
    fn on_display_change(&mut self) {
        let sig = shell::monitor_signature();
        if sig == self.layout_sig {
            return;
        }
        crate::util::log(&format!("ekran düzeni değişti: {}", core::describe_signature(&sig)));
        if self.cfg.data.general.auto_layout {
            // eski düzenin son hali kayıtlı kalsın
            let old = self.layout_sig.clone();
            core::remember_layout(&mut self.cfg, &old);
            self.layout_sig = sig.clone();
            if !core::restore_layout(&mut self.cfg, &sig) {
                core::clamp_to(&mut self.cfg, &shell::work_areas());
            }
            for fw in self.fences.iter_mut() {
                fw.temp_open = false;
                fw.refresh();
            }
            self.save();
        } else {
            self.layout_sig = sig;
            if core::clamp_to(&mut self.cfg, &shell::work_areas()) {
                self.refresh_views();
                self.save();
            }
        }
        self.settings_changed();
    }

    // ------------------------------------------------------------ folder portals
    /// Sekmenin portal öğeleri (gerekirse ilk kez listeler).
    pub fn portal_items(&mut self, tid: &str, folder: &str, sort: Option<&str>) -> &Vec<String> {
        let need = match self.portals.get(tid) {
            Some(p) => p.root != folder,
            None => true,
        };
        if need {
            self.portals.insert(tid.to_string(), Portal { root: folder.to_string(), cur: folder.to_string(), items: core::portal_list(folder, sort) });
            self.watch(folder);
        }
        &self.portals.get(tid).unwrap().items
    }

    fn watch(&mut self, dir: &str) {
        if self.watched.insert(dir.to_lowercase()) {
            hooks::watch_dirs_msg(vec![dir.to_string()], WM_APP_PORTAL_CHANGED);
        }
    }

    pub fn reload_portals(&mut self) {
        let tabs: HashMap<String, Option<String>> = self
            .cfg
            .data
            .fences
            .iter()
            .flat_map(|f| f.tabs.iter().filter(|t| t.is_portal()).map(|t| (t.id.clone(), t.sort.clone())))
            .collect();
        self.portals.retain(|k, _| tabs.contains_key(k));
        for (tid, p) in self.portals.iter_mut() {
            if !std::path::Path::new(&p.cur).is_dir() {
                p.cur = p.root.clone();
            }
            p.items = core::portal_list(&p.cur, tabs.get(tid).and_then(|s| s.as_deref()));
        }
        for fw in self.fences.iter_mut() {
            fw.refresh();
        }
    }

    pub fn portal_enter(&mut self, fid: &str, dir: &str) {
        let Some(t) = self.cfg.fence(fid).map(|f| f.active_tab().clone()) else { return };
        if let Some(p) = self.portals.get_mut(&t.id) {
            p.cur = dir.to_string();
            p.items = core::portal_list(dir, t.sort.as_deref());
        }
        self.watch(dir);
        if let Some(w) = self.win(fid) {
            w.on_portal_navigated();
        }
    }

    pub fn portal_back(&mut self, fid: &str) {
        let Some(t) = self.cfg.fence(fid).map(|f| f.active_tab().clone()) else { return };
        let Some(p) = self.portals.get(&t.id) else { return };
        if p.cur == p.root {
            return;
        }
        let parent = std::path::Path::new(&p.cur).parent().map(|x| x.to_string_lossy().to_string()).unwrap_or(p.root.clone());
        let target = if parent.len() < p.root.len() { p.root.clone() } else { parent };
        self.portal_enter(fid, &target);
    }

    /// Portalın şu an gösterdiği klasör (sekme portal değilse None)
    pub fn portal_cur(&self, tid: &str) -> Option<(String, String)> {
        self.portals.get(tid).map(|p| (p.root.clone(), p.cur.clone()))
    }

    pub fn new_portal(&mut self, x: i32, y: i32) {
        let Some(folder) = shell::pick_folder(None, &tr("Portal olarak gösterilecek klasörü seçin")) else { return };
        let name = std::path::Path::new(&folder).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(folder.clone());
        let scale = shell::dpi_at(x, y);
        let id = self.cfg.new_fence(&name, x - (40.0 * scale) as i32, y - (16.0 * scale) as i32, (300.0 * scale) as i32, (260.0 * scale) as i32, false);
        self.cfg.fence_mut(&id).unwrap().tabs[0].folder = Some(folder);
        self.create_window(&id);
        self.save();
        self.settings_changed();
    }

    pub fn set_portal_folder(&mut self, tid: &str, folder: Option<String>) {
        if let Some(t) = self.cfg.tab_mut(tid) {
            if let Some(f) = &folder {
                t.name = std::path::Path::new(f).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(t.name.clone());
                t.catch_all = false;
                // içindeki masaüstü öğeleri Masaüstü bölmesine döner
                let items = std::mem::take(&mut t.items);
                if let Some(c) = self.cfg.catch_all_tab() {
                    self.cfg.tab_mut(&c).unwrap().items.extend(items);
                } else {
                    self.cfg.data.loose.extend(items);
                }
            }
        }
        if let Some(t) = self.cfg.tab_mut(tid) {
            t.folder = folder;
        }
        self.portals.remove(tid);
        if folder_is_none(&self.cfg, tid) {
            core::sync(&mut self.cfg, &shell::scan_desktop());
        }
        self.refresh_views();
        self.save();
    }

    /// Dosyaları bir portal klasörüne taşır/kopyalar
    fn drop_into_portal(&mut self, paths: &[String], dir: &str) {
        let paths: Vec<String> = paths.iter().filter(|p| std::path::Path::new(p).parent().map(|x| x.to_string_lossy() != dir).unwrap_or(true)).cloned().collect();
        if paths.is_empty() {
            return;
        }
        shell::move_or_copy_into(&paths, dir);
        self.reload_portals();
        self.schedule_sync();
    }

    pub fn schedule_sync(&self) {
        unsafe {
            SetTimer(Some(self.msg), T_SYNC, 450, None);
        }
    }

    pub fn sync(&mut self) {
        let present = shell::scan_desktop();
        if core::sync(&mut self.cfg, &present) {
            self.refresh_views();
            self.save();
        }
    }

    // ------------------------------------------------------------ hide / z-order
    pub fn toggle_hidden(&mut self) {
        self.hidden_all = !self.hidden_all;
        let hidden = self.hidden_all;
        for fw in self.fences.iter_mut() {
            if fw.d().stay_visible {
                continue;
            }
            fw.fade_to(!hidden);
        }
    }

    fn on_foreground(&mut self, hwnd: HWND) {
        let mut ours: Vec<HWND> = self.fences.iter().map(|f| f.hwnd).collect();
        if let Some(s) = &self.settings {
            ours.push(s.hwnd);
        }
        if ours.contains(&hwnd) {
            return;
        }
        let cls = shell::class_name(hwnd);
        if matches!(cls.as_str(), "WorkerW" | "Progman" | "SHELLDLL_DefView" | "SysListView32") {
            if shell::app_windows_visible(&ours) {
                return; // pencereler arasında masaüstüne tıklandı
            }
            self.on_top = true;
            for fw in &self.fences {
                if fw.visible() {
                    shell::bring_to_top(fw.hwnd);
                }
            }
        } else {
            self.on_top = false;
            for fw in &self.fences {
                if fw.visible() {
                    shell::send_to_bottom(fw.hwnd);
                }
            }
        }
    }

    // ------------------------------------------------------------ snapping
    pub fn snap_rect(&self, fid: &str, mut r: RECT, edges: &str) -> (RECT, Vec<(char, i32)>) {
        let g = &self.cfg.data.general;
        let alt = unsafe { GetKeyState(VK_MENU.0 as i32) } < 0;
        if !g.snap || alt {
            return (r, vec![]);
        }
        let mon = shell::monitor_at((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        let scale = self.fences.iter().find(|f| f.id == fid).map(|f| f.scale).unwrap_or(1.0);
        let sp = (g.spacing as f32 * scale) as i32;
        let t = (10.0 * scale) as i32;
        let a = mon.work;
        let others: Vec<RECT> = self.fences.iter().filter(|f| f.id != fid && f.visible()).map(|f| f.rect_px()).collect();
        let (x1, y1, x2, y2) = (r.left, r.top, r.right, r.bottom);
        let near_v: Vec<&RECT> = others.iter().filter(|o| o.top < y2 + 60 && o.bottom > y1 - 60).collect();
        let near_h: Vec<&RECT> = others.iter().filter(|o| o.left < x2 + 60 && o.right > x1 - 60).collect();
        let mut l: Vec<i32> = vec![a.left + sp];
        l.extend(near_v.iter().map(|o| o.right + sp));
        l.extend(others.iter().map(|o| o.left));
        let mut rr: Vec<i32> = vec![a.right - sp];
        rr.extend(near_v.iter().map(|o| o.left - sp));
        rr.extend(others.iter().map(|o| o.right));
        let cx = vec![(a.left + a.right) / 2];
        let mut tp: Vec<i32> = vec![a.top + sp];
        tp.extend(near_h.iter().map(|o| o.bottom + sp));
        tp.extend(others.iter().map(|o| o.top));
        let mut bt: Vec<i32> = vec![a.bottom - sp];
        bt.extend(near_h.iter().map(|o| o.top - sp));
        bt.extend(others.iter().map(|o| o.bottom));
        let cy = vec![(a.top + a.bottom) / 2];
        let best = |v: i32, ts: &[i32]| -> Option<(i32, i32)> {
            ts.iter().map(|&t2| (t2 - v, t2)).filter(|(d, _)| d.abs() <= t).min_by_key(|(d, _)| d.abs())
        };
        let mut guides = vec![];
        if edges == "move" {
            let opts: Vec<(i32, i32)> = [best(x1, &l), best(x2, &rr), best((x1 + x2) / 2, &cx)].into_iter().flatten().collect();
            if let Some(&(d, g2)) = opts.iter().min_by_key(|(d, _)| d.abs()) {
                r.left += d;
                r.right += d;
                guides.push(('v', g2));
            }
            let opts: Vec<(i32, i32)> = [best(y1, &tp), best(y2, &bt), best((y1 + y2) / 2, &cy)].into_iter().flatten().collect();
            if let Some(&(d, g2)) = opts.iter().min_by_key(|(d, _)| d.abs()) {
                r.top += d;
                r.bottom += d;
                guides.push(('h', g2));
            }
        } else {
            let all_x: Vec<i32> = l.iter().chain(rr.iter()).copied().collect();
            let all_y: Vec<i32> = tp.iter().chain(bt.iter()).copied().collect();
            if edges.contains('l') {
                if let Some((d, g2)) = best(x1, &all_x) {
                    r.left += d;
                    guides.push(('v', g2));
                }
            }
            if edges.contains('r') {
                if let Some((d, g2)) = best(x2, &all_x) {
                    r.right += d;
                    guides.push(('v', g2));
                }
            }
            if edges.contains('t') {
                if let Some((d, g2)) = best(y1, &all_y) {
                    r.top += d;
                    guides.push(('h', g2));
                }
            }
            if edges.contains('b') {
                if let Some((d, g2)) = best(y2, &all_y) {
                    r.bottom += d;
                    guides.push(('h', g2));
                }
            }
        }
        (r, guides)
    }

    pub fn show_guides(&self, guides: &[(char, i32)], r: &RECT) {
        if !self.cfg.data.general.guides || guides.is_empty() {
            self.guides.hide();
            return;
        }
        let mon = shell::monitor_at((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        self.guides.show(guides, mon.rect);
    }

    pub fn hide_guides(&self) {
        self.guides.hide();
    }

    // ------------------------------------------------------------ merge / tabs
    pub fn fence_title_at(&self, x: i32, y: i32, exclude: Option<&str>) -> Option<String> {
        self.fences
            .iter()
            .filter(|f| Some(f.id.as_str()) != exclude && f.visible())
            .find(|f| {
                let r = f.title_screen_rect();
                x >= r.left && x < r.right && y >= r.top && y < r.bottom
            })
            .map(|f| f.id.clone())
    }

    pub fn set_merge_target(&mut self, t: Option<String>) {
        if t == self.merge_target {
            return;
        }
        if let Some(old) = self.merge_target.take() {
            if let Some(fw) = self.win(&old) {
                fw.merge_hl = false;
                fw.invalidate();
            }
        }
        if let Some(new) = &t {
            if let Some(fw) = self.win(new) {
                fw.merge_hl = true;
                fw.invalidate();
            }
        }
        self.merge_target = t;
    }

    pub fn merge_fences(&mut self, src: &str, dst: &str) {
        let Some(si) = self.cfg.fence_idx(src) else { return };
        if self.cfg.fence(dst).is_none() || src == dst {
            return;
        }
        let f = self.cfg.data.fences.remove(si);
        let d = self.cfg.fence_mut(dst).unwrap();
        let n = d.tabs.len();
        d.tabs.extend(f.tabs);
        d.active = n;
        self.remove_window(src);
        if let Some(w) = self.win(dst) {
            w.refresh();
        }
        self.save();
        self.settings_changed();
    }

    pub fn move_tab(&mut self, src: &str, tid: &str, dst: &str) {
        let Some((fi, ti)) = self.cfg.find_tab(tid) else { return };
        if self.cfg.data.fences[fi].id != src || self.cfg.fence(dst).is_none() {
            return;
        }
        let t = self.cfg.data.fences[fi].tabs.remove(ti);
        let d = self.cfg.fence_mut(dst).unwrap();
        d.tabs.push(t);
        d.active = d.tabs.len() - 1;
        let empty = self.cfg.fence(src).map(|f| f.tabs.is_empty()).unwrap_or(false);
        if empty {
            if let Some(i) = self.cfg.fence_idx(src) {
                self.cfg.data.fences.remove(i);
            }
            self.remove_window(src);
        } else {
            let f = self.cfg.fence_mut(src).unwrap();
            f.active = f.active.min(f.tabs.len() - 1);
            if let Some(w) = self.win(src) {
                w.refresh();
            }
        }
        if let Some(w) = self.win(dst) {
            w.refresh();
        }
        self.save();
        self.settings_changed();
    }

    pub fn detach_tab(&mut self, src: &str, tid: &str, x: i32, y: i32) {
        let Some((fi, ti)) = self.cfg.find_tab(tid) else { return };
        let f = &mut self.cfg.data.fences[fi];
        if f.tabs.len() < 2 || f.id != src {
            return;
        }
        let t = f.tabs.remove(ti);
        f.active = f.active.min(f.tabs.len() - 1);
        let scale = shell::dpi_at(x, y);
        let nf = Fence {
            x: x - (60.0 * scale) as i32,
            y: y - (16.0 * scale) as i32,
            w: f.w,
            h: f.h,
            tabs: vec![t],
            icon_size: f.icon_size.clone(),
            tint: f.tint.clone(),
            opacity: f.opacity.clone(),
            spacing: f.spacing.clone(),
            ..Default::default()
        };
        let id = nf.id.clone();
        self.cfg.data.fences.push(nf);
        if let Some(w) = self.win(src) {
            w.refresh();
        }
        self.create_window(&id);
        self.save();
        self.settings_changed();
    }

    pub fn new_fence(&mut self, x: i32, y: i32) {
        let scale = shell::dpi_at(x, y);
        let id = self.cfg.new_fence(
            &tr("Yeni bölme"),
            x - (40.0 * scale) as i32,
            y - (16.0 * scale) as i32,
            (280.0 * scale) as i32,
            (210.0 * scale) as i32,
            false,
        );
        if self.cfg.catch_all_tab().is_none() {
            self.cfg.fence_mut(&id).unwrap().tabs[0].catch_all = true;
        }
        self.create_window(&id);
        self.save();
        self.settings_changed();
        defer(Box::new(move || {
            if let Some(w) = app().win(&id) {
                w.begin_rename_tab(0);
            }
        }));
    }

    pub fn delete_fence(&mut self, fid: &str) {
        let Some(f) = self.cfg.fence(fid) else { return };
        let msg = trf("“{}” bölmesi silinsin mi?\nİçindeki dosyalar silinmez, Masaüstü bölmesine taşınır.", &[&f.title()]);
        if !shell::confirm(&msg, &tr("Bölmeyi sil")) {
            return;
        }
        self.cfg.delete_fence(fid);
        self.remove_window(fid);
        self.refresh_views();
        self.save();
    }

    pub fn add_tab(&mut self, fid: &str) {
        let Some(f) = self.cfg.fence_mut(fid) else { return };
        f.tabs.push(Tab { name: tr("Yeni sekme"), ..Default::default() });
        f.active = f.tabs.len() - 1;
        let idx = f.active;
        if let Some(w) = self.win(fid) {
            w.refresh();
            w.begin_rename_tab(idx);
        }
        self.save();
        self.settings_changed();
    }

    pub fn close_tab(&mut self, fid: &str, tid: &str) {
        if self.cfg.fence(fid).map(|f| f.tabs.len() == 1).unwrap_or(true) {
            return self.delete_fence(fid);
        }
        self.cfg.delete_tab(tid);
        self.refresh_views();
        self.save();
    }

    pub fn rename_commit(&mut self, target: RenameTarget, text: String) {
        match target {
            RenameTarget::Tab(tid) => {
                if let Some(t) = self.cfg.tab_mut(&tid) {
                    t.name = text;
                }
                self.refresh_views();
                self.save();
            }
            RenameTarget::Item(path) => self.rename_item(&path, &text),
        }
    }

    pub fn set_catch_all(&mut self, tid: &str) {
        self.cfg.set_catch_all(tid);
        self.save();
        self.settings_changed();
    }

    pub fn dock(&mut self, fid: &str, on: bool) {
        let Some(r) = self.win(fid).map(|w| w.rect_px()) else { return };
        let mon = shell::monitor_at(r.left + 20, r.top + 20);
        let f = self.cfg.fence_mut(fid).unwrap();
        f.docked = on;
        if on {
            f.rolled = true;
            f.y = mon.rect.top;
        } else {
            f.y += 60;
        }
        if let Some(w) = self.win(fid) {
            w.temp_open = false;
            w.refresh();
        }
        self.save();
        self.settings_changed();
    }

    // ------------------------------------------------------------ push below
    pub fn push_below(&mut self, fid: &str, delta: i32) {
        if delta <= 0 {
            return;
        }
        let Some(w) = self.fences.iter().find(|f| f.id == fid) else { return };
        let r = w.rect_px();
        let top = r.top + w.rolled_h_px() - 2;
        let mut moved = vec![];
        for o in self.fences.iter() {
            if o.id == fid || !o.visible() {
                continue;
            }
            let or = o.rect_px();
            if or.top >= top && or.left < r.right && or.right > r.left {
                moved.push((o.id.clone(), or.top));
                unsafe {
                    let _ = SetWindowPos(o.hwnd, None, or.left, or.top + delta, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                }
            }
        }
        self.pushed.insert(fid.to_string(), moved);
    }

    pub fn restore_pushed(&mut self, fid: &str) {
        for (id, y) in self.pushed.remove(fid).unwrap_or_default() {
            if let Some(o) = self.fences.iter().find(|f| f.id == id) {
                let r = o.rect_px();
                unsafe {
                    let _ = SetWindowPos(o.hwnd, None, r.left, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                }
            }
        }
    }

    pub fn commit_pushed(&mut self, fid: &str) {
        for (id, _) in self.pushed.remove(fid).unwrap_or_default() {
            let y = self.fences.iter().find(|f| f.id == id).map(|o| o.rect_px().top);
            if let (Some(y), Some(f)) = (y, self.cfg.fence_mut(&id)) {
                f.y = y;
            }
        }
        self.save();
    }

    // ------------------------------------------------------------ items
    pub fn move_items(&mut self, paths: &[String], fid: &str, index: usize) {
        let Some(tid) = self.cfg.fence(fid).map(|f| f.active_tab().id.clone()) else { return };
        core::move_items(&mut self.cfg, paths, &tid, index);
        if let Some(w) = self.win(fid) {
            w.sel = paths.to_vec();
        }
        self.refresh_views();
        self.save();
    }

    pub fn add_external(&mut self, paths: &[String], fid: &str, index: usize) {
        let known: Vec<String> = self.cfg.assigned_items().into_iter().chain(self.cfg.data.loose.iter().cloned()).collect();
        let paths: Vec<String> = paths
            .iter()
            .filter(|p| std::path::Path::new(p).exists())
            .map(|p| known.iter().find(|k| k.to_lowercase() == p.to_lowercase()).cloned().unwrap_or_else(|| p.clone()))
            .collect();
        self.move_items(&paths, fid, index);
    }

    pub fn remove_from_fence(&mut self, paths: &[String]) {
        let catch = self.cfg.catch_all_tab();
        for p in paths {
            let cur = self.cfg.locate_item(p).map(|(fi, ti)| self.cfg.data.fences[fi].tabs[ti].id.clone());
            self.cfg.unassign(p);
            let on_desk = shell::in_desktop(p);
            match (&catch, on_desk) {
                (Some(c), true) if cur.as_ref() != Some(c) => self.cfg.tab_mut(c).unwrap().items.push(p.clone()),
                (_, true) => self.cfg.data.loose.push(p.clone()),
                _ => {}
            }
        }
        self.refresh_views();
        self.save();
    }

    pub fn open_items(&self, paths: &[String]) {
        for p in paths {
            shell::shell_execute(p, None);
        }
    }

    pub fn delete_items(&mut self, paths: &[String]) {
        let files: Vec<String> = paths.iter().filter(|p| !desktop::is_shell(p)).cloned().collect();
        if files.is_empty() {
            return;
        }
        let mut names: Vec<String> = files.iter().take(8).map(|p| desktop::display_name(p)).collect();
        if files.len() > 8 {
            names.push("…".into());
        }
        let msg = format!("{}\n\n{}", tr("Şunlar Geri Dönüşüm Kutusu'na taşınsın mı?"), names.join("\n"));
        if !shell::confirm(&msg, &tr("Sil")) {
            return;
        }
        shell::recycle(&files);
        for p in &files {
            if !std::path::Path::new(p).exists() {
                self.cfg.unassign(p);
            }
        }
        self.refresh_views();
        self.save();
    }

    fn rename_item(&mut self, path: &str, new_name: &str) {
        if desktop::is_shell(path) || new_name.chars().any(|c| "\\/:*?\"<>|".contains(c)) {
            return;
        }
        let p = std::path::Path::new(path);
        let ext = desktop::ext_of(path);
        let base = if desktop::HIDE_EXT.contains(&ext.as_str()) { format!("{new_name}{ext}") } else { new_name.to_string() };
        let new_path = p.with_file_name(base).to_string_lossy().to_string();
        if new_path == path {
            return;
        }
        if let Err(e) = std::fs::rename(path, &new_path) {
            shell::message_box(&e.to_string(), &tr("Yeniden adlandır"), MB_ICONWARNING);
            return;
        }
        for f in self.cfg.data.fences.iter_mut() {
            for t in f.tabs.iter_mut() {
                for it in t.items.iter_mut() {
                    if it == path {
                        *it = new_path.clone();
                    }
                }
            }
        }
        for it in self.cfg.data.loose.iter_mut() {
            if it == path {
                *it = new_path.clone();
            }
        }
        icons::invalidate(Some(path));
        self.reload_portals();
        self.refresh_views();
        self.save();
    }

    pub fn sort_tab(&mut self, fid: &str, how: &str) {
        if let Some(f) = self.cfg.fence_mut(fid) {
            let t = f.active_tab_mut();
            if t.is_portal() {
                t.sort = Some(how.to_string());
                self.save();
                self.reload_portals();
                return;
            }
            desktop::sort_items(&mut t.items, how);
        }
        if let Some(w) = self.win(fid) {
            w.refresh();
        }
        self.save();
    }

    pub fn set_fence_field(&mut self, fid: &str, key: &str, value: Value) {
        if let Some(f) = self.cfg.fence_mut(fid) {
            let _ = set_field(f, key, value, FENCE_CHOICES);
        }
        if let Some(w) = self.win(fid) {
            w.restyle();
        }
        self.save();
        self.settings_changed();
    }

    pub fn swap_displays(&mut self, i: usize, j: usize) {
        let mons = shell::monitors();
        if i == j || i >= mons.len() || j >= mons.len() {
            return;
        }
        let (a, b) = (mons[i].work, mons[j].work);
        let remap = |f: &mut Fence, s: RECT, d: RECT| {
            let rx = (f.x - s.left) as f32 / (s.right - s.left).max(1) as f32;
            let ry = (f.y - s.top) as f32 / (s.bottom - s.top).max(1) as f32;
            f.x = d.left + (rx * (d.right - d.left) as f32) as i32;
            f.y = d.top + (ry * (d.bottom - d.top) as f32) as i32;
        };
        let inside = |r: &RECT, x: i32, y: i32| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        for f in self.cfg.data.fences.iter_mut() {
            let (cx, cy) = (f.x + f.w / 2, f.y + 20);
            if inside(&a, cx, cy) {
                remap(f, a, b);
            } else if inside(&b, cx, cy) {
                remap(f, b, a);
            }
        }
        self.refresh_views();
        self.save();
    }

    // ------------------------------------------------------------ menus
    fn owner(&self, fid: &str) -> HWND {
        self.fences.iter().find(|f| f.id == fid).map(|f| f.hwnd).unwrap_or(self.msg)
    }

    fn icon_size_menu(&self, m: &mut Menu, fid: &str) {
        let f = self.cfg.fence(fid).unwrap();
        let cur = f.icon_size.clone().unwrap_or_else(|| self.cfg.data.general.icon_size.clone());
        let mut sm = m.sub(&tr("Simge boyutu"));
        for (k, label) in SIZE_ORDER.iter().zip(["Küçük simgeler", "Orta simgeler", "Büyük simgeler", "Çok büyük simgeler"]) {
            let (fid, k2) = (fid.to_string(), k.to_string());
            sm.check(&tr(label), *k == cur, move || app().set_fence_field(&fid, "icon_size", json!(k2)));
        }
        sm.sep();
        sm.disabled(&tr("Ctrl + fare tekerleği de çalışır"));
    }

    fn sort_menu(&self, m: &mut Menu, fid: &str) {
        let mut sm = m.sub(&tr("Sırala"));
        for (k, label) in [("name", "Ada göre"), ("type", "Türe göre"), ("date", "Değiştirilme tarihine göre"), ("size", "Boyuta göre")] {
            let fid = fid.to_string();
            sm.item(&tr(label), move || app().sort_tab(&fid, k));
        }
    }

    pub fn fence_menu(&mut self, fid: &str, tid: &str, x: i32, y: i32) {
        let Some(f) = self.cfg.fence(fid).cloned() else { return };
        let Some(tab) = f.tabs.iter().find(|t| t.id == tid).cloned() else { return };
        let ti = f.tabs.iter().position(|t| t.id == tid).unwrap_or(0);
        let mut m = Menu::new();
        let id = fid.to_string();
        {
            let id = id.clone();
            m.item(&tr("Yeniden adlandır…"), move || {
                if let Some(w) = app().win(&id) {
                    w.begin_rename_tab(ti);
                }
            });
        }
        {
            let id = id.clone();
            m.item(&tr("Yeni sekme"), move || app().add_tab(&id));
        }
        if f.tabs.len() > 1 {
            let (id1, t1) = (id.clone(), tid.to_string());
            m.item(&tr("Sekmeyi kapat"), move || app().close_tab(&id1, &t1));
            let (id2, t2) = (id.clone(), tid.to_string());
            m.item(&tr("Sekmeyi ayrı bölme yap"), move || {
                let r = app().win(&id2).map(|w| w.rect_px()).unwrap_or_default();
                app().detach_tab(&id2, &t2, r.right + 80, r.top + 30);
            });
        }
        m.sep();
        {
            let id = id.clone();
            m.item(&tr(if f.rolled { "Aç" } else { "Başlığa topla" }), move || {
                if let Some(w) = app().win(&id) {
                    w.toggle_roll();
                }
            });
        }
        self.icon_size_menu(&mut m, fid);
        self.sort_menu(&mut m, fid);
        {
            let mut tm = m.sub(&tr("Renk tonu"));
            for c in theme::TINTS {
                let id = id.clone();
                let col = c.map(|s| s.to_string());
                tm.swatch(&tr(theme::tint_name(*c)), c.map(crate::win::gfx::Color::hex), f.tint.as_deref() == *c, move || {
                    app().set_fence_field(&id, "tint", col.map(Value::from).unwrap_or(Value::Null))
                });
            }
        }
        for (label, key, val) in [
            ("Konumu ve boyutu kilitle", "lock", f.lock),
            ("Bölmeler gizlenince görünür kal", "stay_visible", f.stay_visible),
            ("Otomatik yükseklik", "auto_height", f.auto_height),
        ] {
            let id = id.clone();
            m.check(&tr(label), val, move || app().set_fence_field(&id, key, json!(!val)));
        }
        {
            let id = id.clone();
            let docked = f.docked;
            m.item(&tr(if docked { "Üstten ayır" } else { "Ekranın üstüne yasla" }), move || app().dock(&id, !docked));
        }
        if tab.is_portal() {
            let (t1, t2, t3) = (tid.to_string(), tid.to_string(), tid.to_string());
            let cur = self.portal_cur(tid).map(|c| c.1).or(tab.folder.clone()).unwrap_or_default();
            let mut pm = m.sub(&tr("Klasör portalı"));
            pm.item(&tr("Klasörü Gezgin'de aç"), move || shell::shell_execute(&cur, None));
            pm.item(&tr("Klasörü değiştir…"), move || {
                if let Some(f) = shell::pick_folder(None, &tr("Portal olarak gösterilecek klasörü seçin")) {
                    app().set_portal_folder(&t1, Some(f));
                }
            });
            pm.item(&tr("Yenile"), move || {
                let _ = &t3;
                app().reload_portals();
            });
            pm.item(&tr("Normal bölmeye dönüştür"), move || app().set_portal_folder(&t2, None));
        } else {
            let t = tid.to_string();
            m.check(&tr("Masaüstü bölmesi (sınıflanmayanlar buraya)"), tab.catch_all, move || app().set_catch_all(&t));
            let t2 = tid.to_string();
            m.item(&tr("Bu sekmeyi klasör portalı yap…"), move || {
                if let Some(f) = shell::pick_folder(None, &tr("Portal olarak gösterilecek klasörü seçin")) {
                    app().set_portal_folder(&t2, Some(f));
                }
            });
        }
        m.sep();
        m.item(&tr("Yeni bölme"), move || app().new_fence(x, y));
        m.item(&tr("Yeni klasör portalı…"), move || app().new_portal(x, y));
        {
            let id = id.clone();
            m.item(&tr("Bölmeyi sil…"), move || app().delete_fence(&id));
        }
        m.sep();
        {
            let id = id.clone();
            m.item(&tr("Bölme ayarları…"), move || app().open_settings(Some("fences"), Some(&id)));
        }
        m.item(&tr("Parsel ayarları…"), || app().open_settings(None, None));
        m.show(self.owner(fid), x, y);
    }

    pub fn item_menu(&mut self, fid: &str, paths: Vec<String>, x: i32, y: i32) {
        if paths.is_empty() {
            return;
        }
        let portal = self.cfg.fence(fid).map(|f| f.active_tab().is_portal()).unwrap_or(false);
        let mut m = Menu::new();
        let single = (paths.len() == 1).then(|| paths[0].clone());
        {
            let p = paths.clone();
            m.bold(&tr("Aç"), move || app().open_items(&p));
        }
        if let Some(s) = &single {
            if desktop::kind_of(s) == "program" {
                let s = s.clone();
                m.item(&tr("Yönetici olarak çalıştır"), move || shell::shell_execute(&s, Some("runas")));
            }
            let s2 = s.clone();
            m.item(&tr("Dosya konumunu aç"), move || shell::open_location(&s2));
        }
        m.sep();
        if let Some(s) = single.clone().filter(|s| !desktop::is_shell(s)) {
            let id = fid.to_string();
            m.item(&tr("Yeniden adlandır"), move || {
                if let Some(w) = app().win(&id) {
                    w.begin_rename_item(&s);
                }
            });
        }
        if !portal {
            let cur_tab = self.cfg.fence(fid).map(|f| f.active_tab().id.clone()).unwrap_or_default();
            let mut mv = m.sub(&tr("Şuraya taşı"));
            for (ffid, tid, label) in self.cfg.all_tabs() {
                if tid == cur_tab || !core::is_desktop_tab(&self.cfg, &tid) {
                    continue;
                }
                let p = paths.clone();
                mv.item(&label, move || {
                    core::move_items(&mut app().cfg, &p, &tid, usize::MAX);
                    let _ = &ffid;
                    app().refresh_views();
                    app().save();
                });
            }
            mv.sep();
            let p = paths.clone();
            mv.item(&tr("Yeni bölmeye…"), move || {
                let (cx, cy) = shell::cursor_pos();
                app().new_fence(cx, cy);
                if let Some(id) = app().cfg.data.fences.last().map(|f| f.id.clone()) {
                    app().move_items(&p, &id, 0);
                }
            });
        }
        if !portal {
            let p = paths.clone();
            m.item(&tr("Bölmeden çıkar"), move || app().remove_from_fence(&p));
        }
        if paths.iter().any(|p| !desktop::is_shell(p)) {
            let p = paths.clone();
            m.item(&tr("Sil"), move || app().delete_items(&p));
        }
        if let Some(s) = single {
            m.sep();
            m.item(&tr("Özellikler"), move || shell::show_properties(&s));
        }
        m.show(self.owner(fid), x, y);
    }

    pub fn area_menu(&mut self, fid: &str, x: i32, y: i32) {
        let mut m = Menu::new();
        m.item(&tr("Yeni bölme"), move || app().new_fence(x, y));
        m.item(&tr("Yeni klasör portalı…"), move || app().new_portal(x, y));
        {
            let id = fid.to_string();
            m.item(&tr("Yeni sekme"), move || app().add_tab(&id));
        }
        m.sep();
        self.sort_menu(&mut m, fid);
        self.icon_size_menu(&mut m, fid);
        m.sep();
        if let Some(d) = shell::desktop_dirs().first().cloned() {
            m.item(&tr("Masaüstü klasörünü aç"), move || shell::shell_execute(&d, None));
        }
        {
            let id = fid.to_string();
            m.item(&tr("Bölme ayarları…"), move || app().open_settings(Some("fences"), Some(&id)));
        }
        m.item(&tr("Parsel ayarları…"), || app().open_settings(None, None));
        m.show(self.owner(fid), x, y);
    }

    fn tray_menu(&mut self, x: i32, y: i32) {
        let mut m = Menu::new();
        m.bold(&tr("Ayarlar"), || app().open_settings(None, None));
        m.item(&tr("Yeni bölme"), || {
            let w = shell::primary_monitor().work;
            app().new_fence((w.left + w.right) / 2, (w.top + w.bottom) / 2);
        });
        m.item(&tr("Yeni klasör portalı…"), || {
            let w = shell::primary_monitor().work;
            app().new_portal((w.left + w.right) / 2, (w.top + w.bottom) / 2);
        });
        m.item(&tr(if self.hidden_all { "Bölmeleri göster" } else { "Bölmeleri gizle" }), || app().toggle_hidden());
        m.item(&tr("Masaüstünü yeniden tara"), || app().sync());
        if let updater::State::Available(r, _) = &self.update {
            m.bold(&trf("Parsel {} sürümüne güncelle", &[&r.version]), || updater::install());
        } else {
            m.item(&tr("Güncellemeleri denetle"), || {
                updater::check(true);
                app().open_settings(Some("about"), None);
            });
        }
        m.sep();
        m.item(&tr("Çıkış"), || app().quit());
        m.show(self.msg, x, y);
    }

    // ------------------------------------------------------------ tray
    fn tray_data(&self) -> NOTIFYICONDATAW {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.msg,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_APP_TRAY,
            hIcon: app_icon(),
            ..Default::default()
        };
        for (i, c) in "Parsel".encode_utf16().enumerate() {
            nid.szTip[i] = c;
        }
        nid
    }

    fn setup_tray(&mut self) {
        if self.tray_added {
            return;
        }
        let mut nid = self.tray_data();
        self.tray_added = unsafe { Shell_NotifyIconW(NIM_ADD, &nid).as_bool() };
        if self.tray_added {
            nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            unsafe {
                let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);
            }
        }
    }

    /// Tepsi simgesinden bildirim balonu
    pub fn notify(&mut self, title: &str, text: &str) {
        if !self.tray_added {
            return;
        }
        let mut nid = self.tray_data();
        nid.uFlags = NIF_INFO;
        nid.dwInfoFlags = NIIF_INFO;
        for (i, c) in title.encode_utf16().take(63).enumerate() {
            nid.szInfoTitle[i] = c;
        }
        for (i, c) in text.encode_utf16().take(255).enumerate() {
            nid.szInfo[i] = c;
        }
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    fn remove_tray(&mut self) {
        if self.tray_added {
            let nid = self.tray_data();
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            self.tray_added = false;
        }
    }

    // ------------------------------------------------------------ settings
    pub fn open_settings(&mut self, page: Option<&str>, fid: Option<&str>) {
        if self.settings.is_none() {
            self.settings = SettingsWin::create();
        }
        if let Some(s) = self.settings.as_mut() {
            s.open(page, fid);
        }
    }

    pub fn close_settings(&mut self) {
        if let Some(mut s) = self.settings.take() {
            s.destroy();
        }
    }

    // ------------------------------------------------------------ CLI
    pub fn handle_command(&mut self, payload: &Value) -> Value {
        match payload.get("cmd").and_then(|v| v.as_str()).unwrap_or("") {
            "app.settings" => {
                self.open_settings(None, None);
                return json!({"ok": true});
            }
            "app.toggle" => {
                self.toggle_hidden();
                return json!({"ok": true});
            }
            "app.update" => {
                updater::check(true);
                return json!({"ok": true, "result": "denetleniyor; sonuç Ayarlar → Hakkında'da görünür"});
            }
            "app.quit" => {
                defer(Box::new(|| app().quit()));
                return json!({"ok": true});
            }
            _ => {}
        }
        let present = shell::scan_desktop();
        let res = crate::commands::run(&mut self.cfg, payload, &present);
        if res["mutated"] == true {
            core::sync(&mut self.cfg, &present);
            self.refresh_all();
            self.apply_general();
            self.save_now();
        }
        res
    }
}

fn folder_is_none(cfg: &Config, tid: &str) -> bool {
    cfg.find_tab(tid).map(|(fi, ti)| cfg.data.fences[fi].tabs[ti].folder.is_none()).unwrap_or(true)
}
