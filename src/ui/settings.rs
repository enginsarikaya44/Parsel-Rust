//! Ayarlar penceresi: Windows 11 Fluent görünümü, Direct2D ile çizilir.
//! Sayfalar: Genel, Bölmeler, Sıralama kuralları, Düzen ve yedekler, Hakkında.

use serde_json::{json, Value};
use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::app::{app, defer};
use super::menu::Menu;
use super::overlay::{hinstance, register_class, ui_font};
use super::theme;
use crate::config::{set_field, Rule, GENERAL_CHOICES, VERSION};
use crate::core;
use crate::desktop;
use crate::i18n::{tr, trf};
use crate::win::gfx::{Canvas, Color, Font, HAlign, Rect, VAlign};
use crate::win::{from_wide, icons, lparam_xy, shell, wide, WStr};

const NAV_W: f32 = 250.0;
const PAGES: [&str; 5] = ["general", "fences", "rules", "layout", "about"];

fn glyph(key: &str) -> &'static str {
    match key {
        "general" => "\u{E713}",
        "fences" => "\u{E8A9}",
        "rules" => "\u{E8CB}",
        "layout" => "\u{E7F4}",
        "about" => "\u{E946}",
        "brush" => "\u{E771}",
        "contrast" => "\u{E793}",
        "align" => "\u{E8E4}",
        "tabs" => "\u{E737}",
        "image" => "\u{E8B9}",
        "tint" => "\u{E790}",
        "chameleon" => "\u{E706}",
        "language" => "\u{E774}",
        "power" => "\u{E7E8}",
        "hide" | "eye" | "blur" => "\u{E7B3}",
        "click" => "\u{E8B0}",
        "down" => "\u{E74B}",
        "title" => "\u{E8D2}",
        "switch" => "\u{E8AB}",
        "snap" => "\u{E8A0}",
        "spacing" => "\u{E8A9}",
        "lock" => "\u{E72E}",
        "up" => "\u{E74A}",
        "name" => "\u{E8AC}",
        "height" => "\u{E7C4}",
        "camera" => "\u{E722}",
        "monitor" => "\u{E7F4}",
        "export" => "\u{E8B5}",
        "file" => "\u{E8A5}",
        "help" => "\u{E897}",
        "cli" => "\u{E756}",
        "fix" => "\u{E90F}",
        "sync" => "\u{E895}",
        "link" => "\u{E71B}",
        _ => "",
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Act {
    Nav(usize),
    General(&'static str),
    Theme(&'static str),
    Fence(&'static str),
    PickFence,
    NewFence,
    NewTab,
    DeleteFence,
    Dock,
    RuleEnabled(usize),
    RuleField(usize),
    RuleKind(usize),
    RuleTarget(usize),
    RuleMove(usize, i32),
    RuleDel(usize),
    AddRule,
    ApplyRules,
    SnapSave,
    SnapRestore(usize),
    SnapDel(usize),
    SwapA,
    SwapB,
    Swap,
    Export,
    Import,
    OpenConfigDir,
    RestoreBackup(String),
    OpenManual,
    CopyCli,
    ShowIcons,
    Rescan,
    PortalPick,
    PortalClear,
    NewPortal,
    UpdateCheck,
    UpdateInstall,
    UpdateNotes,
}

#[derive(Clone)]
#[allow(dead_code)]
enum Ctrl {
    None,
    Toggle(bool, Act),
    Combo(Vec<(Value, String)>, usize, Act, f32),
    Swatches(Vec<Option<&'static str>>, Option<String>, Act),
    Button(String, bool, Act),
    Buttons(Vec<(String, bool, Act)>),
    Edit(EditKey, String, f32),
}

#[derive(Clone, Debug, PartialEq)]
enum EditKey {
    FenceName,
    RuleValue(usize),
    SnapName,
    UpdateRepo,
}

#[derive(Clone)]
enum Row {
    H1(String),
    H2(String),
    Desc(String),
    Card { icon: &'static str, title: String, desc: Option<String>, ctrl: Ctrl, enabled: bool },
    Themes,
    Rule(usize),
    Buttons(Vec<(String, bool, Act)>),
    Logo,
    Space(f32),
}

/// Yerleşmiş tıklanabilir alan (içerik koordinatı)
#[derive(Clone)]
struct Hit {
    rect: Rect,
    act: Act,
    kind: HitKind,
}

#[derive(Clone)]
enum HitKind {
    Click,
    Combo(Vec<(Value, String)>, usize),
    Swatch(Option<&'static str>),
}

pub struct SettingsWin {
    pub hwnd: HWND,
    canvas: Option<Canvas>,
    scale: f32,
    page: usize,
    fence_id: Option<String>,
    scroll: f32,
    content_h: f32,
    rows: Vec<Row>,
    placed: Vec<(Rect, Row)>,
    hits: Vec<Hit>,
    hover: Option<usize>,
    edits: Vec<(EditKey, HWND, Rect)>,
    edit_font: HFONT,
    edit_brush: HBRUSH,
    busy: bool,
    snap_name: String,
    swap: (usize, usize),
    tracking: bool,
}

pub fn register() {
    register_class("ParselSettings", Some(settings_proc), false, None);
}

unsafe extern "system" fn settings_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let a = app();
    if let Some(s) = a.settings.as_mut() {
        if s.hwnd == h {
            let s: *mut SettingsWin = s.as_mut();
            if let Some(r) = unsafe { (*s).handle(m, w, l) } {
                return r;
            }
        }
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

struct Pal {
    bg: Color,
    card: Color,
    card_b: Color,
    text: Color,
    sub: Color,
    ctrl: Color,
    ctrl_b: Color,
    ctrl_h: Color,
    sel: Color,
    accent: Color,
    on_accent: Color,
}

fn pal() -> Pal {
    if theme::is_dark(&app().cfg.data.general) {
        Pal {
            bg: Color::rgb(0x20, 0x20, 0x20),
            card: Color::rgb(0x2b, 0x2b, 0x2b),
            card_b: Color::rgb(0x1d, 0x1d, 0x1d),
            text: Color::rgb(255, 255, 255),
            sub: Color::rgb(0x9a, 0x9a, 0x9a),
            ctrl: Color::rgb(0x2d, 0x2d, 0x2d),
            ctrl_b: Color::rgb(0x3a, 0x3a, 0x3a),
            ctrl_h: Color::rgb(0x35, 0x35, 0x35),
            sel: Color::rgb(0x2d, 0x2d, 0x2d),
            accent: theme::ACCENT,
            on_accent: Color::rgb(0, 0, 0),
        }
    } else {
        Pal {
            bg: Color::rgb(0xf3, 0xf3, 0xf3),
            card: Color::rgb(0xfb, 0xfb, 0xfb),
            card_b: Color::rgb(0xe5, 0xe5, 0xe5),
            text: Color::rgb(0x1b, 0x1b, 0x1b),
            sub: Color::rgb(0x6b, 0x6b, 0x6b),
            ctrl: Color::rgb(255, 255, 255),
            ctrl_b: Color::rgb(0xd6, 0xd6, 0xd6),
            ctrl_h: Color::rgb(0xf5, 0xf5, 0xf5),
            sel: Color::rgb(0xea, 0xea, 0xea),
            accent: theme::ACCENT_LIGHT,
            on_accent: Color::rgb(255, 255, 255),
        }
    }
}

fn opts(v: &[(&str, &str)]) -> Vec<(Value, String)> {
    v.iter().map(|(k, l)| (json!(k), tr(l))).collect()
}

fn size_opts() -> Vec<(Value, String)> {
    opts(&[("small", "Küçük simgeler"), ("medium", "Orta simgeler"), ("large", "Büyük simgeler"), ("xlarge", "Çok büyük simgeler")])
}

fn idx_of(options: &[(Value, String)], v: &Value) -> usize {
    options.iter().position(|(k, _)| k == v).unwrap_or(0)
}

impl SettingsWin {
    pub fn create() -> Option<Box<SettingsWin>> {
        let cls = WStr::new("ParselSettings");
        let title = WStr::new(&tr("Parsel Ayarları"));
        let (cx, cy) = shell::cursor_pos();
        let scale = shell::dpi_at(cx, cy);
        let (w, h) = ((1000.0 * scale) as i32, (720.0 * scale) as i32);
        let mon = shell::monitor_at(cx, cy).work;
        let x = mon.left + ((mon.right - mon.left) - w) / 2;
        let y = mon.top + ((mon.bottom - mon.top) - h) / 2;
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                cls.pcwstr(),
                title.pcwstr(),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                x,
                y,
                w,
                h,
                None,
                None,
                Some(hinstance()),
                None,
            )
            .ok()?
        };
        let scale = unsafe { GetDpiForWindow(hwnd) } as f32 / 96.0;
        let mut s = Box::new(SettingsWin {
            hwnd,
            canvas: None,
            scale: if scale > 0.0 { scale } else { 1.0 },
            page: 0,
            fence_id: None,
            scroll: 0.0,
            content_h: 0.0,
            rows: vec![],
            placed: vec![],
            hits: vec![],
            hover: None,
            edits: vec![],
            edit_font: ui_font(-(14.0 * scale.max(1.0)) as i32, false),
            edit_brush: HBRUSH::default(),
            busy: false,
            snap_name: String::new(),
            swap: (0, 1),
            tracking: false,
        });
        shell::set_dark_titlebar(hwnd, theme::is_dark(&app().cfg.data.general));
        s.rebuild();
        Some(s)
    }

    pub fn open(&mut self, page: Option<&str>, fid: Option<&str>) {
        if let Some(f) = fid {
            self.fence_id = Some(f.to_string());
        }
        if let Some(p) = page.and_then(|p| PAGES.iter().position(|x| *x == p)) {
            self.page = p;
            self.scroll = 0.0;
        }
        self.rebuild();
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    pub fn destroy(&mut self) {
        self.clear_edits();
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            let _ = DeleteObject(self.edit_font.into());
            if !self.edit_brush.is_invalid() {
                let _ = DeleteObject(self.edit_brush.into());
            }
        }
    }

    pub fn external_refresh(&mut self) {
        if self.busy || !unsafe { IsWindowVisible(self.hwnd).as_bool() } {
            return;
        }
        self.rebuild();
    }

    fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn size_dip(&self) -> (f32, f32) {
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut r);
        }
        ((r.right - r.left) as f32 / self.scale, (r.bottom - r.top) as f32 / self.scale)
    }

    // ================================================================ pages
    fn rebuild(&mut self) {
        let rows = match PAGES[self.page] {
            "general" => self.page_general(),
            "fences" => self.page_fences(),
            "rules" => self.page_rules(),
            "layout" => self.page_layout(),
            _ => self.page_about(),
        };
        self.rows = rows;
        self.layout();
        self.sync_edits();
        self.invalidate();
    }

    fn g_toggle(key: &'static str) -> Ctrl {
        let v = serde_json::to_value(&app().cfg.data.general).unwrap();
        Ctrl::Toggle(v[key].as_bool().unwrap_or(false), Act::General(key))
    }

    fn g_combo(key: &'static str, options: Vec<(Value, String)>) -> Ctrl {
        let v = serde_json::to_value(&app().cfg.data.general).unwrap();
        let i = idx_of(&options, &v[key]);
        Ctrl::Combo(options, i, Act::General(key), 200.0)
    }

    fn card(icon: &'static str, title: &str, desc: Option<&str>, ctrl: Ctrl) -> Row {
        Row::Card { icon, title: tr(title), desc: desc.map(tr), ctrl, enabled: true }
    }

    fn page_general(&self) -> Vec<Row> {
        let g = &app().cfg.data.general;
        let mut r = vec![Row::H1(tr("Genel")), Row::H2(tr("Görünüm")), Row::Themes];
        r.push(Self::card("contrast", "Renk modu", None, Self::g_combo("color_mode", opts(&[("system", "Windows modunu kullan"), ("dark", "Koyu"), ("light", "Açık renk")]))));
        r.push(Self::card("blur", "Arka plan bulanıklığı", Some("Bölmelerin arkasını buzlu cam gibi bulanıklaştırır. Kapatmak performansı artırır."), Self::g_toggle("blur")));
        r.push(Self::card("align", "Başlık hizalama", None, Self::g_combo("title_align", opts(&[("left", "Sol"), ("center", "Orta"), ("right", "Sağ")]))));
        r.push(Self::card("tabs", "Sekme çubuğu konumu", Some("Sekmeler başlık çubuğu boyunca dizilir ya da solda bir sütunda durur"), Self::g_combo("tabbar", opts(&[("top", "Üst"), ("left", "Sol")]))));
        r.push(Self::card("image", "Varsayılan simge boyutu", Some("Yeni bölmeler için. Her bölme için Bölmeler sayfasından ya da sağ tık menüsünden değiştirin"), Self::g_combo("icon_size", size_opts())));
        r.push(Self::card("tint", "Simge tonu", None, Ctrl::Swatches(theme::ICON_TINTS.to_vec(), g.icon_tint.clone(), Act::General("icon_tint"))));
        r.push(Row::Card {
            icon: "",
            title: tr("Simge tonu gücü"),
            desc: None,
            ctrl: Self::g_combo("tint_strength", opts(&[("light", "Hafif"), ("medium", "Orta"), ("strong", "Güçlü")])),
            enabled: g.icon_tint.is_some(),
        });
        r.push(Self::card("chameleon", "Simgeleri arka planla kaynaştır (Bukalemun)", Some("Daha sakin bir masaüstü için simge doygunluğunu ve opaklığını azaltır"), Self::g_toggle("chameleon")));
        r.push(Self::card("language", "Görüntüleme dili", Some("Değişiklik hemen uygulanır. Dosya adlarınız ve özel adlarınız değişmez"),
            Ctrl::Combo(vec![(json!("system"), tr("Sistem ayarını kullan")), (json!("tr"), "Türkçe".into()), (json!("en"), "English".into())],
                ["system", "tr", "en"].iter().position(|x| *x == g.language).unwrap_or(0), Act::General("language"), 200.0)));
        r.push(Row::H2(tr("Masaüstü ve başlangıç")));
        r.push(Self::card("power", "Windows ile başlat", None, Self::g_toggle("start_with_windows")));
        r.push(Self::card("hide", "Windows masaüstü simgelerini gizle", Some("Masaüstü öğeleri yalnızca bölmelerde görünür; atanmamış öğeler ve Geri Dönüşüm Kutusu gibi sistem simgeleri Masaüstü bölmesine gider"), Self::g_toggle("hide_desktop_icons")));
        r.push(Self::card("click", "Gizlemek veya göstermek için masaüstüne çift tıkla", Some("Masaüstünün boş bir yerine çift tıklayınca tüm bölmeler kaybolur; tekrar çift tıklayınca geri gelir"), Self::g_toggle("dblclick_hide")));
        r.push(Row::H2(tr("Davranış")));
        r.push(Self::card("click", "Toplanmış bölmeleri açmak için tıklama gerekir", Some("Üzerine gelince açılmayı kapatır; başlığı sürüklemek bölmeyi yine taşır"), Self::g_toggle("require_click")));
        r.push(Self::card("down", "Biri açılınca alttaki bölmeleri aşağı it", Some("Bölme tekrar toplanınca geri kayarlar"), Self::g_toggle("push_below")));
        r.push(Self::card("title", "Başlık çubuğunu yalnızca üzerine gelince göster", Some("Gezinmediğiniz sürece yalnızca simgeler görünür; her bölme kendi ayarında bunu değiştirebilir"), Self::g_toggle("title_on_hover")));
        r.push(Self::card("switch", "Üzerine gelince sekme değiştir", Some("İşaretçiyi bir sekmede biraz bekletince tıklamadan geçer"), Self::g_toggle("hover_tabs")));
        r.push(Self::card("eye", "Kaydırma çubuklarını otomatik gizle", Some("Yalnızca işaretçi bölmenin üzerindeyken gösterilir"), Self::g_toggle("autohide_scrollbars")));
        r.push(Row::H2(tr("Yaslama ve hizalama")));
        r.push(Self::card("snap", "Taşırken bölmeleri yasla", Some("Sürüklerken diğer bölmelere, ekran kenarlarına ve ekranın orta çizgilerine yaslanır; serbest taşımak için Alt tuşunu basılı tutun"), Self::g_toggle("snap")));
        r.push(Self::card("", "Hizalama kılavuzlarını göster", None, Self::g_toggle("guides")));
        let sp: Vec<(Value, String)> = [0, 4, 8, 12, 16, 24].iter().map(|v| (json!(v), format!("{v} px"))).collect();
        r.push(Self::card("spacing", "Bölmeler arası boşluk", Some("Taşırken veya boyutlandırırken bölmeler arasında ve ekran kenarlarında bırakılan boşluk"), Self::g_combo("spacing", sp)));
        r.push(Row::Space(30.0));
        r
    }

    fn page_fences(&mut self) -> Vec<Row> {
        let cfg = &app().cfg;
        let mut r = vec![Row::H1(tr("Bölmeler"))];
        if cfg.data.fences.is_empty() {
            r.push(Row::Desc(tr("Henüz bölme yok.")));
            r.push(Row::Buttons(vec![(tr("Yeni bölme"), true, Act::NewFence)]));
            return r;
        }
        if !self.fence_id.as_ref().map(|f| cfg.fence(f).is_some()).unwrap_or(false) {
            self.fence_id = Some(cfg.data.fences[0].id.clone());
        }
        let f = cfg.fence(self.fence_id.as_ref().unwrap()).unwrap();
        let list: Vec<(Value, String)> = cfg
            .data
            .fences
            .iter()
            .map(|x| (json!(x.id), x.title() + if x.tabs.iter().any(|t| t.catch_all) { "  ⌂" } else { "" }))
            .collect();
        let cur = idx_of(&list, &json!(f.id));
        r.push(Row::Card { icon: "fences", title: trf("Bölmeler: {}", &[&cfg.data.fences.len()]), desc: None, ctrl: Ctrl::Combo(list, cur, Act::PickFence, 300.0), enabled: true });
        let fv = serde_json::to_value(f).unwrap();
        let fcombo = |key: &'static str, o: Vec<(Value, String)>| {
            let i = idx_of(&o, &fv[key]);
            Ctrl::Combo(o, i, Act::Fence(key), 200.0)
        };
        let ftoggle = |key: &'static str| Ctrl::Toggle(fv[key].as_bool().unwrap_or(false), Act::Fence(key));
        r.push(Self::card("name", "Bölme adı", if f.tabs.len() > 1 { Some("Etkin sekmenin adı") } else { None }, Ctrl::Edit(EditKey::FenceName, f.active_tab().name.clone(), 240.0)));
        let tab = f.active_tab();
        match &tab.folder {
            Some(folder) => r.push(Row::Card {
                icon: "file",
                title: tr("Klasör portalı"),
                desc: Some(folder.clone()),
                ctrl: Ctrl::Buttons(vec![(tr("Klasörü değiştir…"), false, Act::PortalPick), (tr("Normal bölmeye dönüştür"), false, Act::PortalClear)]),
                enabled: true,
            }),
            None => r.push(Self::card("file", "Klasör portalı", Some("Bu sekmede masaüstü yerine bir klasörün içeriğini canlı gösterin; alt klasörlere çift tıklayarak girilir"),
                Ctrl::Button(tr("Klasör seç…"), false, Act::PortalPick))),
        }
        r.push(Row::H2(tr("Görünüm")));
        r.push(Self::card("contrast", "Opaklık", Some("Varsayılan: masaüstü içinden görünür. Daha opak: düz bir arka plan ekler. Tamamen saydam: cam yalnızca üzerine gelince görünür"),
            fcombo("opacity", opts(&[("default", "Varsayılan"), ("solid", "Daha opak"), ("transparent", "Tamamen saydam")]))));
        r.push(Self::card("tint", "Renk tonu", Some("Camı ve sekme göstergelerini renklendirir"), Ctrl::Swatches(theme::TINTS.to_vec(), f.tint.clone(), Act::Fence("tint"))));
        r.push(Self::card("title", "Başlık rengi", Some("Tonla eşleştirmek için önce bir ton seçin"),
            fcombo("title_color", opts(&[("theme", "Temaya uy"), ("tint", "Tona uy"), ("white", "Beyaz"), ("black", "Siyah")]))));
        r.push(Self::card("title", "Başlık yazı boyutu", Some("Bölme başlığı ve sekme adlarının boyutu"),
            fcombo("title_size", opts(&[("small", "Küçük"), ("standard", "Standart"), ("large", "Büyük")]))));
        r.push(Self::card("eye", "Başlık çubuğunu göster", Some("Üzerine gelince: başlık çubuğu işaretçi bölmenin üzerine gelene kadar gizli kalır"),
            fcombo("show_title", opts(&[("general", "Genel ayarı kullan"), ("always", "Her zaman"), ("hover", "Üzerine gelince")]))));
        r.push(Row::H2(tr("Düzen")));
        let mut so = vec![(Value::Null, tr("Genel ayarı kullan"))];
        so.extend(size_opts());
        r.push(Self::card("image", "Simge boyutu", Some("Bölme içinde Ctrl + fare tekerleğini de kullanabilirsiniz"), fcombo("icon_size", so)));
        r.push(Self::card("spacing", "Simge aralığı", None, fcombo("spacing", opts(&[("compact", "Sıkışık"), ("standard", "Standart"), ("spacious", "Geniş")]))));
        r.push(Self::card("height", "Otomatik yükseklik", Some("İçerik satırları değiştikçe yükseklik yumuşakça ayarlanır"), ftoggle("auto_height")));
        r.push(Row::H2(tr("Davranış")));
        r.push(Self::card("lock", "Konumu ve boyutu kilitle", Some("Bölme taşınamaz veya boyutlandırılamaz; yine de tıklayabilir, sağ tıklayabilir ve başlığa çift tıklayabilirsiniz"), ftoggle("lock")));
        r.push(Self::card("eye", "Bölmeler gizlenince görünür kal", Some("Masaüstüne çift tıklayıp bölmeleri gizlediğinizde bu bölme kalır"), ftoggle("stay_visible")));
        r.push(Self::card("up", "Ekranın üstüne yasla", Some("Üstte toplanır; üzerine gelince çekmece gibi açılır"),
            Ctrl::Button(tr(if f.docked { "Ayır" } else { "Yasla" }), false, Act::Dock)));
        r.push(Row::Space(8.0));
        r.push(Row::Buttons(vec![(tr("Yeni bölme"), false, Act::NewFence), (tr("Yeni klasör portalı…"), false, Act::NewPortal), (tr("Yeni sekme"), false, Act::NewTab), (tr("Bölmeyi sil…"), false, Act::DeleteFence)]));
        r.push(Row::Space(30.0));
        r
    }

    fn page_rules(&self) -> Vec<Row> {
        let mut r = vec![
            Row::H1(tr("Sıralama kuralları")),
            Row::Desc(tr("Masaüstüne yeni bir öğe geldiğinde kurallar yukarıdan aşağı denenir; ilk eşleşen kural öğeyi hedef bölmeye koyar. Hiçbiri eşleşmezse öğe Masaüstü bölmesine gider.")),
            Row::Space(6.0),
        ];
        for i in 0..app().cfg.data.rules.len() {
            r.push(Row::Rule(i));
        }
        if app().cfg.data.rules.is_empty() {
            r.push(Row::Desc(tr("Henüz kural yok.")));
        }
        r.push(Row::Space(8.0));
        r.push(Row::Buttons(vec![(tr("Kural ekle"), false, Act::AddRule), (tr("Kuralları şimdi uygula"), true, Act::ApplyRules)]));
        r.push(Row::Desc(tr("İpucu: “Şimdi uygula” masaüstündeki her şeyi kurallara göre yeniden dağıtır; elle taşıdığınız öğeler de yer değiştirebilir. Öncesinde otomatik anlık görüntü alınır.")));
        r
    }

    fn page_layout(&self) -> Vec<Row> {
        let cfg = &app().cfg;
        let mut r = vec![Row::H1(tr("Düzen ve yedekler")), Row::H2(tr("Anlık görüntüler"))];
        r.push(Self::card("camera", "Geçerli düzeni kaydet", Some("Her bölmenin konumunu, boyutunu ve içeriğini kaydeder; istediğiniz zaman geri yükleyin"),
            Ctrl::Edit(EditKey::SnapName, self.snap_name.clone(), 200.0)));
        r.push(Row::Buttons(vec![(tr("Anlık görüntü kaydet"), true, Act::SnapSave)]));
        if cfg.data.snapshots.is_empty() {
            r.push(Self::card("", "Henüz anlık görüntü yok", None, Ctrl::None));
        }
        for (i, s) in cfg.data.snapshots.iter().enumerate().take(12) {
            r.push(Row::Card {
                icon: "",
                title: s.name.clone(),
                desc: Some(format!("{} · {}", s.date.replace('T', " "), trf("{} bölme", &[&s.fences.len()]))),
                ctrl: Ctrl::Buttons(vec![(tr("Geri yükle"), false, Act::SnapRestore(i)), ("✕".into(), false, Act::SnapDel(i))]),
                enabled: true,
            });
        }
        r.push(Row::H2(tr("Birden çok ekran")));
        let sig = app().layout_sig.clone();
        r.push(Row::Card {
            icon: "monitor",
            title: tr("Ekran düzenine göre otomatik yerleşim"),
            desc: Some(trf("Monitör takılıp çıkarılınca her düzenin yerleşimi geri gelir. Geçerli: {} ekran · kayıtlı düzen: {}",
                &[&crate::core::describe_signature(&sig), &cfg.data.layouts.len()])),
            ctrl: Self::g_toggle("auto_layout"),
            enabled: true,
        });
        let mons = shell::monitors();
        let mo: Vec<(Value, String)> = mons
            .iter()
            .enumerate()
            .map(|(i, m)| (json!(i), format!("{} {} ({}×{})", tr("Ekran"), i + 1, m.rect.right - m.rect.left, m.rect.bottom - m.rect.top)))
            .collect();
        let (a, b) = (self.swap.0.min(mo.len().saturating_sub(1)), self.swap.1.min(mo.len().saturating_sub(1)));
        r.push(Row::Card { icon: "monitor", title: tr("Bölmeleri iki ekran arasında değiştir"), desc: Some(tr("Seçili ekranlar arasındaki tüm bölmelerin yerini değiştirir")), ctrl: Ctrl::Combo(mo.clone(), a, Act::SwapA, 170.0), enabled: true });
        r.push(Row::Card { icon: "", title: String::new(), desc: None, ctrl: Ctrl::Combo(mo, b, Act::SwapB, 170.0), enabled: true });
        r.push(Row::Buttons(vec![(tr("Değiştir"), false, Act::Swap)]));
        r.push(Row::H2(tr("Yedekler")));
        r.push(Self::card("export", "Yapılandırmayı dışa veya içe aktar", Some("Kurulumunuzu başka bir bilgisayara taşımak için JSON dosyası. İçe aktarmadan önce otomatik anlık görüntü alınır"),
            Ctrl::Buttons(vec![(tr("Dışa aktar…"), false, Act::Export), (tr("İçe aktar…"), false, Act::Import)])));
        r.push(Row::Card { icon: "file", title: tr("Yapılandırma dosyası"), desc: Some(cfg.path.to_string_lossy().to_string()), ctrl: Ctrl::Button(tr("Yapılandırma klasörünü aç"), false, Act::OpenConfigDir), enabled: true });
        for n in cfg.list_backups().into_iter().take(7) {
            let date = n.trim_start_matches("config-").trim_end_matches(".json").to_string();
            r.push(Row::Card { icon: "", title: date, desc: Some(tr("Otomatik günlük yedek")), ctrl: Ctrl::Button(tr("Geri yükle"), false, Act::RestoreBackup(n)), enabled: true });
        }
        r.push(Row::Space(30.0));
        r
    }

    fn page_about(&self) -> Vec<Row> {
        let (nf, ni) = app().cfg.counts();
        vec![
            Row::H1(tr("Hakkında")),
            Row::Logo,
            Row::Desc(format!("{} · {}", trf("Bellek: {} MB", &[&format!("{:.1}", shell::memory_mb())]), trf("Bölmeler: {} · Öğeler: {}", &[&nf, &ni]))),
            Row::Space(10.0),
            Self::card("help", "Kılavuz", Some("Her özellik, kısa açıklamalarıyla"), Ctrl::Button(tr("Aç"), false, Act::OpenManual)),
            Self::card("cli", "Ya da yapay zekânıza sorun", Some("parsel-cli yerleşiktir; Claude Code, Codex ve Cursor gibi ajanlar düzeninizi okuyup değiştirebilir. Ajana önce bu komutu çalıştırmasını söyleyin."),
                Ctrl::Button("parsel-cli describe  ⧉".into(), false, Act::CopyCli)),
            Row::H2(tr("Güncellemeler")),
            {
                let st = &app().update;
                let ctrl = match st {
                    super::updater::State::Available(..) => Ctrl::Buttons(vec![
                        (tr("Sürüm notları"), false, Act::UpdateNotes),
                        (tr("Güncelle ve yeniden başlat"), true, Act::UpdateInstall),
                    ]),
                    super::updater::State::Downloading(..) | super::updater::State::Installing | super::updater::State::Checking => Ctrl::None,
                    _ => Ctrl::Button(tr("Şimdi denetle"), false, Act::UpdateCheck),
                };
                Row::Card {
                    icon: "sync",
                    title: trf("Sürüm {}", &[&VERSION]),
                    desc: Some(super::updater::status_text(st)),
                    ctrl,
                    enabled: true,
                }
            },
            Self::card("sync", "Güncellemeleri otomatik denetle", Some("Açılışta ve günde bir kez denetlenir; yeni sürüm olunca bildirim gelir, siz onaylamadan kurulmaz"), Self::g_toggle("auto_update")),
            Self::card("link", "Güncelleme kaynağı", Some("GitHub deposu (sahip/ad). Sürümler deponun Releases sayfasından alınır"),
                Ctrl::Edit(EditKey::UpdateRepo, app().cfg.data.general.update_repo.clone(), 220.0)),
            Row::H2(tr("Sorun giderme")),
            Self::card("fix", "Windows masaüstü simgeleri", Some("Simgeler gizli kaldıysa ve görünmüyorsa, Windows'un kendi simgelerini geri getirin"), Ctrl::Button(tr("Windows masaüstü simgelerini göster"), false, Act::ShowIcons)),
            Self::card("fix", "Masaüstünü yeniden tara", Some("Bölmeleri masaüstündeki dosyalarla hemen eşitler"), Ctrl::Button(tr("Tara"), false, Act::Rescan)),
        ]
    }

    // ================================================================ layout
    fn ctrl_width(&mut self, c: &Ctrl) -> f32 {
        let f = Font::ui(14.0);
        let cv = self.canvas.as_mut();
        let tw = |cv: Option<&mut Canvas>, s: &str| cv.map(|c| c.text_width(s, f)).unwrap_or(s.chars().count() as f32 * 7.5);
        match c {
            Ctrl::None => 0.0,
            Ctrl::Toggle(..) => 92.0,
            Ctrl::Combo(_, _, _, w) => *w,
            Ctrl::Swatches(v, ..) => v.len() as f32 * 29.0 + 4.0,
            Ctrl::Button(t, ..) => tw(cv, t) + 32.0,
            Ctrl::Buttons(v) => {
                let mut cv = cv;
                v.iter().map(|(t, ..)| tw(cv.as_deref_mut(), t) + 32.0 + 8.0).sum()
            }
            Ctrl::Edit(_, _, w) => *w,
        }
    }

    fn layout(&mut self) {
        self.ensure_canvas();
        let (w, _) = self.size_dip();
        let x0 = NAV_W + 36.0;
        let cw = (w - x0 - 36.0).max(300.0);
        let mut y = 26.0;
        let mut placed = vec![];
        let mut hits = vec![];
        let rows = self.rows.clone();
        let rule_count = app().cfg.data.rules.len();
        for row in rows {
            let (h, gap) = match &row {
                Row::H1(_) => (48.0, 6.0),
                Row::H2(_) => (34.0, 2.0),
                Row::Desc(t) => {
                    let lines = (t.chars().count() as f32 * 7.0 / cw).ceil().max(1.0);
                    (lines * 19.0 + 6.0, 4.0)
                }
                Row::Card { desc, .. } => (if desc.is_some() { 66.0 } else { 56.0 }, 4.0),
                Row::Themes => (210.0, 4.0),
                Row::Rule(_) => (52.0, 4.0),
                Row::Buttons(_) => (40.0, 4.0),
                Row::Logo => (80.0, 4.0),
                Row::Space(s) => (*s, 0.0),
            };
            let r = Rect::new(x0, y, cw, h);
            match &row {
                Row::Card { ctrl, enabled, .. } => {
                    if *enabled {
                        let cw2 = self.ctrl_width(ctrl);
                        let cr = Rect::new(r.right() - 16.0 - cw2, r.cy() - 16.0, cw2, 32.0);
                        self.ctrl_hits(ctrl, cr, &mut hits);
                    }
                }
                Row::Themes => {
                    for (i, k) in ["fluent", "glass"].iter().enumerate() {
                        hits.push(Hit { rect: Rect::new(r.x + 16.0 + i as f32 * 262.0, r.y + 40.0, 250.0, 158.0), act: Act::Theme(k), kind: HitKind::Click });
                    }
                }
                Row::Rule(i) => {
                    if *i < rule_count {
                        self.rule_hits(*i, r, &mut hits);
                    }
                }
                Row::Buttons(v) => {
                    let mut bx = r.x;
                    for (t, _, a) in v {
                        let bw = self.ctrl_width(&Ctrl::Button(t.clone(), false, Act::Rescan));
                        hits.push(Hit { rect: Rect::new(bx, r.y + 4.0, bw, 32.0), act: a.clone(), kind: HitKind::Click });
                        bx += bw + 8.0;
                    }
                }
                _ => {}
            }
            placed.push((r, row));
            y += h + gap;
        }
        self.content_h = y + 20.0;
        self.placed = placed;
        self.hits = hits;
        let (_, hh) = self.size_dip();
        self.scroll = self.scroll.clamp(0.0, (self.content_h - hh).max(0.0));
    }

    fn ctrl_hits(&mut self, c: &Ctrl, cr: Rect, hits: &mut Vec<Hit>) {
        match c {
            Ctrl::Toggle(_, a) => hits.push(Hit { rect: cr, act: a.clone(), kind: HitKind::Click }),
            Ctrl::Combo(o, i, a, _) => hits.push(Hit { rect: cr, act: a.clone(), kind: HitKind::Combo(o.clone(), *i) }),
            Ctrl::Swatches(v, _, a) => {
                for (k, col) in v.iter().enumerate() {
                    hits.push(Hit { rect: Rect::new(cr.x + k as f32 * 29.0 + 2.0, cr.y + 2.0, 28.0, 28.0), act: a.clone(), kind: HitKind::Swatch(*col) });
                }
            }
            Ctrl::Button(_, _, a) => hits.push(Hit { rect: cr, act: a.clone(), kind: HitKind::Click }),
            Ctrl::Buttons(v) => {
                let mut bx = cr.x;
                for (t, _, a) in v {
                    let bw = self.ctrl_width(&Ctrl::Button(t.clone(), false, Act::Rescan));
                    hits.push(Hit { rect: Rect::new(bx, cr.y, bw, 32.0), act: a.clone(), kind: HitKind::Click });
                    bx += bw + 8.0;
                }
            }
            _ => {}
        }
    }

    fn rule_parts(r: Rect) -> [Rect; 7] {
        // toggle, alan, değer, hedef, yukarı, aşağı, sil
        let y = r.cy() - 16.0;
        let right = r.right() - 12.0;
        let del = Rect::new(right - 30.0, y, 30.0, 32.0);
        let dn = Rect::new(del.x - 34.0, y, 30.0, 32.0);
        let up = Rect::new(dn.x - 34.0, y, 30.0, 32.0);
        let target = Rect::new(up.x - 8.0 - 190.0, y, 190.0, 32.0);
        let toggle = Rect::new(r.x + 12.0, y, 44.0, 32.0);
        let field = Rect::new(toggle.right() + 8.0, y, 120.0, 32.0);
        let value = Rect::new(field.right() + 8.0, y, (target.x - 26.0 - field.right() - 8.0).max(80.0), 32.0);
        [toggle, field, value, target, up, dn, del]
    }

    fn rule_hits(&self, i: usize, r: Rect, hits: &mut Vec<Hit>) {
        let rule = &app().cfg.data.rules[i];
        let p = Self::rule_parts(r);
        hits.push(Hit { rect: p[0], act: Act::RuleEnabled(i), kind: HitKind::Click });
        let fo = opts(&[("kind", "Tür"), ("ext", "Uzantı"), ("name", "Ad içerir")]);
        let fi = idx_of(&fo, &json!(rule.field));
        hits.push(Hit { rect: p[1], act: Act::RuleField(i), kind: HitKind::Combo(fo, fi) });
        if rule.field == "kind" {
            let ko: Vec<(Value, String)> = desktop::kind_names().into_iter().map(|(k, l)| (json!(k), l)).collect();
            let ki = idx_of(&ko, &json!(rule.value));
            hits.push(Hit { rect: p[2], act: Act::RuleKind(i), kind: HitKind::Combo(ko, ki) });
        }
        let mut to = vec![(Value::Null, tr("— hedef seçin —"))];
        to.extend(app().cfg.all_tabs().into_iter().map(|(_, t, l)| (json!(t), l)));
        let ti = idx_of(&to, &json!(rule.target));
        hits.push(Hit { rect: p[3], act: Act::RuleTarget(i), kind: HitKind::Combo(to, ti) });
        hits.push(Hit { rect: p[4], act: Act::RuleMove(i, -1), kind: HitKind::Click });
        hits.push(Hit { rect: p[5], act: Act::RuleMove(i, 1), kind: HitKind::Click });
        hits.push(Hit { rect: p[6], act: Act::RuleDel(i), kind: HitKind::Click });
    }

    // ================================================================ edits
    fn clear_edits(&mut self) {
        for (_, h, _) in self.edits.drain(..) {
            unsafe {
                let _ = DestroyWindow(h);
            }
        }
    }

    fn sync_edits(&mut self) {
        let mut want: Vec<(EditKey, String, Rect)> = vec![];
        for (r, row) in &self.placed {
            match row {
                Row::Card { ctrl: Ctrl::Edit(k, text, w), .. } => {
                    want.push((k.clone(), text.clone(), Rect::new(r.right() - 16.0 - w, r.cy() - 15.0, *w, 30.0)));
                }
                Row::Rule(i) => {
                    if let Some(rule) = app().cfg.data.rules.get(*i) {
                        if rule.field != "kind" {
                            let p = Self::rule_parts(*r);
                            want.push((EditKey::RuleValue(*i), rule.value.clone(), p[2].inset(0.0, 1.0)));
                        }
                    }
                }
                _ => {}
            }
        }
        let same = want.len() == self.edits.len() && want.iter().zip(self.edits.iter()).all(|(a, b)| a.0 == b.0);
        if !same {
            self.clear_edits();
            for (k, text, r) in &want {
                let t = WStr::new(text);
                let h = unsafe {
                    CreateWindowExW(
                        WS_EX_CLIENTEDGE,
                        windows::core::w!("EDIT"),
                        t.pcwstr(),
                        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                        0,
                        0,
                        10,
                        10,
                        Some(self.hwnd),
                        None,
                        Some(hinstance()),
                        None,
                    )
                    .unwrap_or_default()
                };
                unsafe {
                    SendMessageW(h, WM_SETFONT, Some(WPARAM(self.edit_font.0 as usize)), Some(LPARAM(1)));
                    if let EditKey::SnapName = k {
                        let ph = wide(&tr("Anlık görüntü adı (isteğe bağlı)"));
                        SendMessageW(h, 0x1501, Some(WPARAM(1)), Some(LPARAM(ph.as_ptr() as isize))); // EM_SETCUEBANNER
                    }
                }
                self.edits.push((k.clone(), h, *r));
            }
        } else {
            for (i, (_, _, r)) in want.iter().enumerate() {
                self.edits[i].2 = *r;
            }
        }
        self.position_edits();
    }

    fn position_edits(&self) {
        let s = self.scale;
        for (_, h, r) in &self.edits {
            unsafe {
                let _ = MoveWindow(*h, (r.x * s) as i32, ((r.y - self.scroll) * s) as i32, (r.w * s) as i32, (r.h * s) as i32, true);
            }
        }
    }

    fn edit_changed(&mut self, h: HWND) {
        let Some((k, ..)) = self.edits.iter().find(|e| e.1 == h).cloned() else { return };
        let len = unsafe { GetWindowTextLengthW(h) };
        let mut buf = vec![0u16; len as usize + 1];
        unsafe {
            GetWindowTextW(h, &mut buf);
        }
        let text = from_wide(&buf);
        match k {
            EditKey::SnapName => self.snap_name = text,
            EditKey::UpdateRepo => {
                app().cfg.data.general.update_repo = text.trim().to_string();
                app().save();
            }
            EditKey::RuleValue(i) => {
                if let Some(r) = app().cfg.data.rules.get_mut(i) {
                    r.value = text;
                    app().save();
                }
            }
            EditKey::FenceName => {
                let t = text.trim().to_string();
                if t.is_empty() {
                    return;
                }
                if let Some(fid) = self.fence_id.clone() {
                    if let Some(f) = app().cfg.fence_mut(&fid) {
                        f.active_tab_mut().name = t;
                    }
                    if let Some(w) = app().win(&fid) {
                        w.refresh();
                    }
                    app().save();
                }
            }
        }
    }

    // ================================================================ actions
    fn apply(&mut self, act: Act, v: Value) {
        self.busy = true;
        let a = app();
        let mut rebuild_settings = false;
        match act {
            Act::Nav(i) => {
                self.page = i;
                self.scroll = 0.0;
            }
            Act::General(key) => {
                let v = if v.is_null() && key != "icon_tint" {
                    // aç/kapa
                    let cur = serde_json::to_value(&a.cfg.data.general).unwrap();
                    json!(!cur[key].as_bool().unwrap_or(false))
                } else {
                    v
                };
                let _ = set_field(&mut a.cfg.data.general, key, v, GENERAL_CHOICES);
                a.apply_general();
                if key == "language" {
                    rebuild_settings = true;
                }
                if key == "color_mode" {
                    shell::set_dark_titlebar(self.hwnd, theme::is_dark(&a.cfg.data.general));
                }
            }
            Act::Theme(k) => {
                a.cfg.data.general.theme = k.to_string();
                a.apply_general();
            }
            Act::Fence(key) => {
                if let Some(fid) = self.fence_id.clone() {
                    let v = if v.is_null() && key != "tint" && key != "icon_size" {
                        let cur = serde_json::to_value(a.cfg.fence(&fid).unwrap()).unwrap();
                        json!(!cur[key].as_bool().unwrap_or(false))
                    } else {
                        v
                    };
                    a.set_fence_field(&fid, key, v);
                }
            }
            Act::PickFence => self.fence_id = v.as_str().map(|s| s.to_string()),
            Act::NewFence => {
                let w = shell::primary_monitor().work;
                a.new_fence((w.left + w.right) / 2, (w.top + w.bottom) / 2);
                self.fence_id = a.cfg.data.fences.last().map(|f| f.id.clone());
            }
            Act::NewTab => {
                if let Some(fid) = self.fence_id.clone() {
                    a.add_tab(&fid);
                }
            }
            Act::DeleteFence => {
                if let Some(fid) = self.fence_id.clone() {
                    a.delete_fence(&fid);
                }
            }
            Act::Dock => {
                if let Some(fid) = self.fence_id.clone() {
                    let docked = a.cfg.fence(&fid).map(|f| f.docked).unwrap_or(false);
                    a.dock(&fid, !docked);
                }
            }
            Act::RuleEnabled(i) => {
                if let Some(r) = a.cfg.data.rules.get_mut(i) {
                    r.enabled = !r.enabled;
                }
                a.save();
            }
            Act::RuleField(i) => {
                if let Some(r) = a.cfg.data.rules.get_mut(i) {
                    r.field = v.as_str().unwrap_or("kind").to_string();
                    r.value = if r.field == "kind" { "file".into() } else { String::new() };
                }
                a.save();
            }
            Act::RuleKind(i) => {
                if let Some(r) = a.cfg.data.rules.get_mut(i) {
                    r.value = v.as_str().unwrap_or("file").to_string();
                }
                a.save();
            }
            Act::RuleTarget(i) => {
                if let Some(r) = a.cfg.data.rules.get_mut(i) {
                    r.target = v.as_str().map(|s| s.to_string());
                }
                a.save();
            }
            Act::RuleMove(i, d) => {
                let j = i as i32 + d;
                if j >= 0 && (j as usize) < a.cfg.data.rules.len() {
                    a.cfg.data.rules.swap(i, j as usize);
                    a.save();
                }
            }
            Act::RuleDel(i) => {
                if i < a.cfg.data.rules.len() {
                    a.cfg.data.rules.remove(i);
                    a.save();
                }
            }
            Act::AddRule => {
                a.cfg.data.rules.push(Rule { field: "ext".into(), ..Default::default() });
                a.save();
            }
            Act::ApplyRules => {
                a.cfg.snapshot_save(&tr("kurallar uygulanmadan önce"));
                let moved = core::apply_rules_all(&mut a.cfg, &shell::scan_desktop());
                a.refresh_views();
                a.save();
                shell::message_box(&trf("{} öğe taşındı.", &[&moved]), &tr("Sıralama kuralları"), MB_ICONINFORMATION);
            }
            Act::SnapSave => {
                let n = std::mem::take(&mut self.snap_name);
                a.cfg.snapshot_save(&n);
                a.save();
            }
            Act::SnapRestore(i) => {
                a.cfg.snapshot_restore(i);
                core::sync(&mut a.cfg, &shell::scan_desktop());
                a.refresh_all();
                a.save();
            }
            Act::SnapDel(i) => {
                if i < a.cfg.data.snapshots.len() {
                    a.cfg.data.snapshots.remove(i);
                    a.save();
                }
            }
            Act::SwapA => self.swap.0 = v.as_u64().unwrap_or(0) as usize,
            Act::SwapB => self.swap.1 = v.as_u64().unwrap_or(1) as usize,
            Act::Swap => a.swap_displays(self.swap.0, self.swap.1),
            Act::Export => {
                if let Some(p) = shell::file_dialog(true, "parsel-config.json") {
                    if let Err(e) = a.cfg.export(std::path::Path::new(&p)) {
                        shell::message_box(&e, &tr("Dışa aktar"), MB_ICONWARNING);
                    }
                }
            }
            Act::Import => {
                if let Some(p) = shell::file_dialog(false, "") {
                    match a.cfg.import(std::path::Path::new(&p)) {
                        Ok(()) => {
                            core::sync(&mut a.cfg, &shell::scan_desktop());
                            a.refresh_all();
                            a.apply_general();
                            a.save();
                        }
                        Err(e) => {
                            shell::message_box(&e, &tr("İçe aktar"), MB_ICONWARNING);
                        }
                    }
                }
            }
            Act::OpenConfigDir => {
                if let Some(d) = a.cfg.path.parent() {
                    shell::shell_execute(&d.to_string_lossy(), None);
                }
            }
            Act::RestoreBackup(n) => {
                if a.cfg.restore_backup(&n).is_ok() {
                    core::sync(&mut a.cfg, &shell::scan_desktop());
                    a.refresh_all();
                    a.apply_general();
                    a.save();
                }
            }
            Act::OpenManual => {
                let path = crate::config::app_dir().join("manual.html");
                let _ = std::fs::write(&path, include_str!("../../resources/manual.html"));
                shell::shell_execute(&path.to_string_lossy(), None);
            }
            Act::CopyCli => copy_text("parsel-cli describe"),
            Act::ShowIcons => {
                a.cfg.data.general.hide_desktop_icons = false;
                a.apply_general();
            }
            Act::Rescan => a.sync(),
            Act::PortalPick => {
                if let Some(fid) = self.fence_id.clone() {
                    let tid = a.cfg.fence(&fid).map(|f| f.active_tab().id.clone());
                    if let (Some(tid), Some(folder)) = (tid, shell::pick_folder(Some(self.hwnd), &tr("Portal olarak gösterilecek klasörü seçin"))) {
                        a.set_portal_folder(&tid, Some(folder));
                    }
                }
            }
            Act::PortalClear => {
                if let Some(fid) = self.fence_id.clone() {
                    if let Some(tid) = a.cfg.fence(&fid).map(|f| f.active_tab().id.clone()) {
                        a.set_portal_folder(&tid, None);
                    }
                }
            }
            Act::UpdateCheck => super::updater::check(true),
            Act::UpdateInstall => super::updater::install(),
            Act::UpdateNotes => {
                if let super::updater::State::Available(r, _) = &a.update {
                    if !r.page.is_empty() {
                        shell::shell_execute(&r.page, None);
                    }
                }
            }
            Act::NewPortal => {
                let w = shell::primary_monitor().work;
                a.new_portal((w.left + w.right) / 2, (w.top + w.bottom) / 2);
                self.fence_id = a.cfg.data.fences.last().map(|f| f.id.clone());
            }
        }
        self.busy = false;
        if rebuild_settings {
            unsafe {
                let t = wide(&tr("Parsel Ayarları"));
                let _ = SetWindowTextW(self.hwnd, PCWSTR(t.as_ptr()));
            }
        }
        self.rebuild();
    }

    fn click(&mut self, x: f32, y: f32) {
        // gezinme
        if x < NAV_W {
            for i in 0..PAGES.len() {
                if Rect::new(10.0, 70.0 + i as f32 * 40.0, NAV_W - 20.0, 36.0).contains(x, y) {
                    self.apply(Act::Nav(i), Value::Null);
                    return;
                }
            }
            return;
        }
        let cy = y + self.scroll;
        let Some(hit) = self.hits.iter().find(|h| h.rect.contains(x, cy)).cloned() else { return };
        match hit.kind {
            HitKind::Click => self.apply(hit.act, Value::Null),
            HitKind::Swatch(c) => self.apply(hit.act, c.map(Value::from).unwrap_or(Value::Null)),
            HitKind::Combo(options, cur) => {
                let mut m = Menu::new();
                for (i, (val, label)) in options.into_iter().enumerate() {
                    let act = hit.act.clone();
                    m.check(&label, i == cur, move || {
                        if let Some(s) = app().settings.as_mut() {
                            s.apply(act, val);
                        }
                    });
                }
                let s = self.scale;
                let mut pt = POINT { x: (hit.rect.x * s) as i32, y: ((hit.rect.bottom() - self.scroll) * s) as i32 };
                unsafe {
                    let _ = ClientToScreen(self.hwnd, &mut pt);
                }
                m.show(self.hwnd, pt.x, pt.y);
            }
        }
    }

    // ================================================================ paint
    fn ensure_canvas(&mut self) {
        if self.canvas.is_none() {
            let mut r = RECT::default();
            unsafe {
                let _ = GetClientRect(self.hwnd, &mut r);
            }
            self.canvas = Canvas::new(self.hwnd, (r.right - r.left) as u32, (r.bottom - r.top) as u32, self.scale, false).ok();
        }
    }

    fn paint(&mut self) {
        self.ensure_canvas();
        let p = pal();
        let (w, h) = self.size_dip();
        let page = self.page;
        let scroll = self.scroll;
        let hover = self.hover;
        let placed = self.placed.clone();
        let hits = self.hits.clone();
        let g = app().cfg.data.general.clone();
        let (nf, ni) = app().cfg.counts();
        let logo = std::env::current_exe().ok().and_then(|e| icons::get(&e.to_string_lossy(), (32.0 * self.scale) as u32));
        let big_logo = std::env::current_exe().ok().and_then(|e| icons::get(&e.to_string_lossy(), (64.0 * self.scale) as u32));
        let Some(c) = self.canvas.as_mut() else { return };
        c.begin();
        c.clear(p.bg);
        // ---- gezinme
        if let Some(l) = &logo {
            c.draw_icon(l, Rect::new(18.0, 20.0, 26.0, 26.0), 1.0);
        }
        c.text("Parsel", Rect::new(52.0, 18.0, 180.0, 30.0), Font::bold(15.0), p.text, HAlign::Left, VAlign::Center, 1);
        let labels = ["Genel", "Bölmeler", "Sıralama kuralları", "Düzen ve yedekler", "Hakkında"];
        for (i, key) in PAGES.iter().enumerate() {
            let r = Rect::new(10.0, 70.0 + i as f32 * 40.0, NAV_W - 20.0, 36.0);
            if i == page || hover == Some(10_000 + i) {
                c.fill_rrect(r, 5.0, p.sel);
            }
            if i == page {
                c.fill_rrect(Rect::new(r.x, r.cy() - 8.0, 3.0, 16.0), 1.5, p.accent);
            }
            c.text(glyph(key), Rect::new(r.x + 12.0, r.y, 24.0, r.h), Font::icons(15.0), p.text, HAlign::Left, VAlign::Center, 1);
            c.text(&tr(labels[i]), Rect::new(r.x + 44.0, r.y, r.w - 50.0, r.h), Font::ui(14.0), p.text, HAlign::Left, VAlign::Center, 1);
        }
        c.text(&trf("Bölmeler: {} · Öğeler: {}", &[&nf, &ni]), Rect::new(20.0, h - 36.0, NAV_W - 30.0, 24.0), Font::ui(12.0), p.sub, HAlign::Left, VAlign::Center, 1);
        // ---- içerik
        let area = Rect::new(NAV_W, 0.0, w - NAV_W, h);
        c.push_clip(area);
        for (r0, row) in &placed {
            let r = r0.translate(0.0, -scroll);
            if r.bottom() < 0.0 || r.y > h {
                continue;
            }
            match row {
                Row::H1(t) => c.text(t, r, Font::bold(28.0), p.text, HAlign::Left, VAlign::Center, 1),
                Row::H2(t) => c.text(t, Rect::new(r.x, r.y + 10.0, r.w, 22.0), Font::bold(14.0), p.text, HAlign::Left, VAlign::Top, 1),
                Row::Desc(t) => c.text(t, r, Font::ui(13.0), p.sub, HAlign::Left, VAlign::Top, 0),
                Row::Space(_) => {}
                Row::Logo => {
                    if let Some(l) = &big_logo {
                        c.draw_icon(l, Rect::new(r.x, r.y + 8.0, 60.0, 60.0), 1.0);
                    }
                    c.text("Parsel", Rect::new(r.x + 76.0, r.y + 10.0, 200.0, 32.0), Font::bold(22.0), p.text, HAlign::Left, VAlign::Center, 1);
                    c.text(&format!("v{VERSION} · Rust"), Rect::new(r.x + 160.0, r.y + 14.0, 200.0, 28.0), Font::ui(12.0), p.sub, HAlign::Left, VAlign::Center, 1);
                    c.text(&tr("Windows 11 için masaüstü düzenleyici"), Rect::new(r.x + 76.0, r.y + 44.0, 400.0, 22.0), Font::ui(13.0), p.sub, HAlign::Left, VAlign::Center, 1);
                }
                Row::Card { icon, title, desc, ctrl, enabled } => {
                    c.fill_rrect(r, 6.0, p.card);
                    c.stroke_rrect(r.inset(0.5, 0.5), 6.0, p.card_b, 1.0);
                    c.text(glyph(icon), Rect::new(r.x + 16.0, r.y, 24.0, r.h), Font::icons(16.0), p.text, HAlign::Left, VAlign::Center, 1);
                    let tx = r.x + 56.0;
                    let ctrl_w = match ctrl {
                        Ctrl::None => 0.0,
                        Ctrl::Combo(_, _, _, cw) | Ctrl::Edit(_, _, cw) => *cw,
                        Ctrl::Toggle(..) => 92.0,
                        Ctrl::Swatches(v, ..) => v.len() as f32 * 29.0,
                        _ => 260.0,
                    };
                    let tw = r.w - 56.0 - ctrl_w - 40.0;
                    let tcol = if *enabled { p.text } else { p.sub };
                    match desc {
                        Some(d) => {
                            c.text(title, Rect::new(tx, r.y + 12.0, tw, 20.0), Font::ui(14.0), tcol, HAlign::Left, VAlign::Top, 1);
                            c.text(d, Rect::new(tx, r.y + 33.0, tw, 30.0), Font::ui(12.0), p.sub, HAlign::Left, VAlign::Top, 2);
                        }
                        None => c.text(title, Rect::new(tx, r.y, tw, r.h), Font::ui(14.0), tcol, HAlign::Left, VAlign::Center, 1),
                    }
                    let _ = enabled;
                }
                Row::Themes => {
                    c.fill_rrect(r, 6.0, p.card);
                    c.stroke_rrect(r.inset(0.5, 0.5), 6.0, p.card_b, 1.0);
                    c.text(glyph("brush"), Rect::new(r.x + 16.0, r.y + 8.0, 24.0, 24.0), Font::icons(16.0), p.text, HAlign::Left, VAlign::Center, 1);
                    c.text(&tr("Tema stili"), Rect::new(r.x + 56.0, r.y + 8.0, 300.0, 24.0), Font::ui(14.0), p.text, HAlign::Left, VAlign::Center, 1);
                    for (i, (k, label)) in [("fluent", format!("Fluent · {}", tr("Klasik"))), ("glass", tr("Sıvı Cam"))].iter().enumerate() {
                        let cr = Rect::new(r.x + 16.0 + i as f32 * 262.0, r.y + 40.0, 250.0, 158.0);
                        let checked = g.theme == *k;
                        c.fill_rrect(cr, 7.0, p.ctrl);
                        c.stroke_rrect(cr.inset(0.5, 0.5), 7.0, if checked { p.accent } else { p.ctrl_b }, if checked { 2.0 } else { 1.0 });
                        let pv = Rect::new(cr.x + 8.0, cr.y + 8.0, cr.w - 16.0, 112.0);
                        c.fill_rrect_dgradient(pv, 5.0, &[(0.0, Color::hex("#2c3e78")), (0.6, Color::hex("#6a4c93")), (1.0, Color::hex("#d9807a"))]);
                        let mini = Rect::new(pv.x + 30.0, pv.y + 22.0, pv.w - 60.0, 70.0);
                        if *k == "glass" {
                            c.fill_rrect(mini, 12.0, Color::rgba(255, 255, 255, 40));
                            c.stroke_rrect(mini, 12.0, Color::rgba(255, 255, 255, 200), 1.6);
                        } else {
                            c.fill_rrect(mini, 6.0, Color::rgba(24, 24, 30, 200));
                            c.stroke_rrect(mini, 6.0, Color::rgba(255, 255, 255, 50), 1.0);
                        }
                        c.text("Workspace", Rect::new(mini.x + 12.0, mini.y + 6.0, 120.0, 20.0), Font::bold(11.0), Color::rgb(255, 255, 255), HAlign::Left, VAlign::Center, 1);
                        for (j, col) in ["#d9b65d", "#6aa0d8", "#6fbf8a"].iter().enumerate() {
                            c.fill_rrect(Rect::new(mini.x + 12.0 + j as f32 * 28.0, mini.y + 34.0, 22.0, 22.0), 4.0, Color::hex(col));
                        }
                        c.stroke_ellipse(cr.x + 20.0, cr.y + 139.0, 7.0, if checked { p.accent } else { p.sub }, 1.5);
                        if checked {
                            c.fill_ellipse(cr.x + 20.0, cr.y + 139.0, 4.0, p.accent);
                        }
                        c.text(label, Rect::new(cr.x + 34.0, cr.y + 128.0, 200.0, 22.0), Font::ui(13.0), p.text, HAlign::Left, VAlign::Center, 1);
                    }
                }
                Row::Rule(i) => {
                    c.fill_rrect(r, 6.0, p.card);
                    c.stroke_rrect(r.inset(0.5, 0.5), 6.0, p.card_b, 1.0);
                    let parts = SettingsWin::rule_parts(r);
                    c.text("→", Rect::new(parts[2].right() + 4.0, r.y, 20.0, r.h), Font::ui(14.0), p.sub, HAlign::Center, VAlign::Center, 1);
                    let _ = i;
                }
                Row::Buttons(_) => {}
            }
        }
        // ---- denetimler
        for (hi, hit) in hits.iter().enumerate() {
            let r = hit.rect.translate(0.0, -scroll);
            if r.bottom() < 0.0 || r.y > h {
                continue;
            }
            let hov = hover == Some(hi);
            draw_hit(c, &p, hit, r, hov, &g, &placed);
        }
        c.pop_clip();
        // kaydırma çubuğu
        if self.content_h > h {
            let track = h - 8.0;
            let bar = (track * h / self.content_h).max(30.0);
            let y = 4.0 + (track - bar) * scroll / (self.content_h - h);
            c.fill_rrect(Rect::new(w - 8.0, y, 4.0, bar), 2.0, p.ctrl_b);
        }
        if !c.end() {
            self.canvas = None;
        }
    }

    // ================================================================ messages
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
                self.layout();
                self.sync_edits();
                self.invalidate();
                Some(LRESULT(0))
            }
            WM_GETMINMAXINFO => {
                let mmi = unsafe { &mut *(l.0 as *mut MINMAXINFO) };
                mmi.ptMinTrackSize = POINT { x: (760.0 * self.scale) as i32, y: (520.0 * self.scale) as i32 };
                Some(LRESULT(0))
            }
            WM_DPICHANGED => {
                self.scale = ((w.0 & 0xffff) as f32 / 96.0).max(1.0);
                if let Some(c) = self.canvas.as_mut() {
                    c.set_scale(self.scale);
                }
                let r = unsafe { &*(l.0 as *const RECT) };
                unsafe {
                    let _ = DeleteObject(self.edit_font.into());
                    self.edit_font = ui_font(-(14.0 * self.scale) as i32, false);
                    for (_, h, _) in &self.edits {
                        SendMessageW(*h, WM_SETFONT, Some(WPARAM(self.edit_font.0 as usize)), Some(LPARAM(1)));
                    }
                    let _ = SetWindowPos(self.hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                Some(LRESULT(0))
            }
            WM_MOUSEWHEEL => {
                let delta = ((w.0 >> 16) & 0xffff) as i16 as f32;
                let (_, h) = self.size_dip();
                self.scroll = (self.scroll - delta / 120.0 * 60.0).clamp(0.0, (self.content_h - h).max(0.0));
                self.position_edits();
                self.invalidate();
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE => {
                let (x, y) = lparam_xy(l);
                let (x, y) = (x as f32 / self.scale, y as f32 / self.scale);
                if !self.tracking {
                    self.tracking = true;
                    let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
                    unsafe {
                        let _ = TrackMouseEvent(&mut tme);
                    }
                }
                let hov = if x < NAV_W {
                    (0..PAGES.len()).find(|i| Rect::new(10.0, 70.0 + *i as f32 * 40.0, NAV_W - 20.0, 36.0).contains(x, y)).map(|i| 10_000 + i)
                } else {
                    self.hits.iter().position(|h| h.rect.contains(x, y + self.scroll))
                };
                if hov != self.hover {
                    self.hover = hov;
                    unsafe {
                        let cur = LoadCursorW(None, if hov.is_some() { IDC_HAND } else { IDC_ARROW }).unwrap_or_default();
                        SetCursor(Some(cur));
                    }
                    self.invalidate();
                }
                Some(LRESULT(0))
            }
            0x02A3 => {
                // WM_MOUSELEAVE
                self.tracking = false;
                self.hover = None;
                self.invalidate();
                Some(LRESULT(0))
            }
            WM_SETCURSOR => {
                if (l.0 & 0xffff) as u32 == HTCLIENT && self.hover.is_some() {
                    unsafe {
                        SetCursor(Some(LoadCursorW(None, IDC_HAND).unwrap_or_default()));
                    }
                    return Some(LRESULT(1));
                }
                None
            }
            WM_LBUTTONDOWN => {
                unsafe {
                    let _ = SetFocus(Some(self.hwnd));
                }
                let (x, y) = lparam_xy(l);
                let (x, y) = (x as f32 / self.scale, y as f32 / self.scale);
                self.click(x, y);
                Some(LRESULT(0))
            }
            WM_COMMAND => {
                let code = ((w.0 >> 16) & 0xffff) as u32;
                if code == EN_CHANGE {
                    self.edit_changed(HWND(l.0 as *mut _));
                }
                Some(LRESULT(0))
            }
            WM_CTLCOLOREDIT => {
                let p = pal();
                let dc = HDC(w.0 as *mut _);
                let (r, g, b) = p.ctrl.rgb8();
                let (tr_, tg, tb) = p.text.rgb8();
                unsafe {
                    SetTextColor(dc, COLORREF(tr_ as u32 | (tg as u32) << 8 | (tb as u32) << 16));
                    SetBkColor(dc, COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16));
                    if !self.edit_brush.is_invalid() {
                        let _ = DeleteObject(self.edit_brush.into());
                    }
                    self.edit_brush = CreateSolidBrush(COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16));
                }
                Some(LRESULT(self.edit_brush.0 as isize))
            }
            WM_CLOSE => {
                defer(Box::new(|| app().close_settings()));
                Some(LRESULT(0))
            }
            _ => None,
        }
    }
}

fn copy_text(s: &str) {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    unsafe {
        if OpenClipboard(None).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        let w = wide(s);
        if let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2) {
            let p = GlobalLock(h) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                let _ = GlobalUnlock(h);
                let _ = SetClipboardData(13, Some(HANDLE(h.0))); // CF_UNICODETEXT
            }
        }
        let _ = CloseClipboard();
    }
}

fn draw_hit(c: &mut Canvas, p: &Pal, hit: &Hit, r: Rect, hov: bool, g: &crate::config::General, _placed: &[(Rect, Row)]) {
    let rules = &app().cfg.data.rules;
    match (&hit.kind, &hit.act) {
        (HitKind::Click, Act::Theme(_)) => {}
        (HitKind::Click, Act::RuleEnabled(i)) => {
            let on = rules.get(*i).map(|r| r.enabled).unwrap_or(false);
            draw_switch(c, p, Rect::new(r.x, r.y + 6.0, 40.0, 20.0), on);
        }
        (HitKind::Click, Act::General(_)) | (HitKind::Click, Act::Fence(_)) => {
            // toggle: durum, ilgili satırdaki Ctrl::Toggle değerinden
            let on = toggle_state(&hit.act, g);
            let label = tr(if on { "Açık" } else { "Kapalı" });
            c.text(&label, Rect::new(r.x, r.y, 40.0, r.h), Font::ui(14.0), p.text, HAlign::Right, VAlign::Center, 1);
            draw_switch(c, p, Rect::new(r.x + 50.0, r.y + 6.0, 40.0, 20.0), on);
        }
        (HitKind::Click, act) => {
            let label = match act {
                Act::RuleMove(_, d) => if *d < 0 { "↑".to_string() } else { "↓".to_string() },
                Act::RuleDel(_) => "✕".to_string(),
                _ => button_label(act),
            };
            let accent = matches!(act, Act::ApplyRules | Act::SnapSave | Act::UpdateInstall);
            c.fill_rrect(r, 5.0, if accent { p.accent } else if hov { p.ctrl_h } else { p.ctrl });
            if !accent {
                c.stroke_rrect(r.inset(0.5, 0.5), 5.0, p.ctrl_b, 1.0);
            }
            c.text(&label, r, Font::ui(14.0), if accent { p.on_accent } else { p.text }, HAlign::Center, VAlign::Center, 1);
        }
        (HitKind::Combo(options, cur), _) => {
            c.fill_rrect(r, 5.0, if hov { p.ctrl_h } else { p.ctrl });
            c.stroke_rrect(r.inset(0.5, 0.5), 5.0, p.ctrl_b, 1.0);
            let label = options.get(*cur).map(|o| o.1.clone()).unwrap_or_default();
            let text = c.elide(&label, Font::ui(14.0), r.w - 40.0);
            c.text(&text, Rect::new(r.x + 12.0, r.y, r.w - 36.0, r.h), Font::ui(14.0), p.text, HAlign::Left, VAlign::Center, 1);
            c.chevron(r.right() - 16.0, r.cy(), false, p.sub);
        }
        (HitKind::Swatch(col), act) => {
            let cur = match act {
                Act::General(_) => g.icon_tint.clone(),
                Act::Fence(_) => app().settings.as_ref().and_then(|s| s.fence_id.clone()).and_then(|f| app().cfg.fence(&f).and_then(|x| x.tint.clone())),
                _ => None,
            };
            let (cx, cy) = (r.cx(), r.cy());
            if cur.as_deref() == *col {
                c.stroke_ellipse(cx, cy, 13.0, p.text, 2.0);
            }
            match col {
                Some(hex) => c.fill_ellipse(cx, cy, 10.0, Color::hex(hex)),
                None => {
                    c.stroke_ellipse(cx, cy, 10.0, p.sub, 1.2);
                    c.line(cx - 6.0, cy + 6.0, cx + 6.0, cy - 6.0, p.sub, 1.2);
                }
            }
        }
    }
}

fn toggle_state(act: &Act, g: &crate::config::General) -> bool {
    match act {
        Act::General(k) => serde_json::to_value(g).unwrap()[*k].as_bool().unwrap_or(false),
        Act::Fence(k) => app()
            .settings
            .as_ref()
            .and_then(|s| s.fence_id.clone())
            .and_then(|f| app().cfg.fence(&f).map(|x| serde_json::to_value(x).unwrap()[*k].as_bool().unwrap_or(false)))
            .unwrap_or(false),
        _ => false,
    }
}

fn draw_switch(c: &mut Canvas, p: &Pal, r: Rect, on: bool) {
    if on {
        c.fill_rrect(r, 10.0, p.accent);
        c.fill_ellipse(r.right() - 10.0, r.cy(), 6.0, p.on_accent);
    } else {
        c.stroke_rrect(r.inset(0.5, 0.5), 10.0, p.sub, 1.0);
        c.fill_ellipse(r.x + 10.0, r.cy(), 5.0, p.sub);
    }
}

fn button_label(act: &Act) -> String {
    let s = match act {
        Act::NewFence => "Yeni bölme",
        Act::NewTab => "Yeni sekme",
        Act::DeleteFence => "Bölmeyi sil…",
        Act::Dock => {
            let docked = app().settings.as_ref().and_then(|s| s.fence_id.clone()).and_then(|f| app().cfg.fence(&f).map(|x| x.docked)).unwrap_or(false);
            if docked { "Ayır" } else { "Yasla" }
        }
        Act::AddRule => "Kural ekle",
        Act::ApplyRules => "Kuralları şimdi uygula",
        Act::SnapSave => "Anlık görüntü kaydet",
        Act::SnapRestore(_) => "Geri yükle",
        Act::SnapDel(_) => return "✕".into(),
        Act::Swap => "Değiştir",
        Act::Export => "Dışa aktar…",
        Act::Import => "İçe aktar…",
        Act::OpenConfigDir => "Yapılandırma klasörünü aç",
        Act::RestoreBackup(_) => "Geri yükle",
        Act::OpenManual => "Aç",
        Act::CopyCli => return "parsel-cli describe  ⧉".into(),
        Act::ShowIcons => "Windows masaüstü simgelerini göster",
        Act::Rescan => "Tara",
        Act::PortalPick => {
            let portal = app().settings.as_ref().and_then(|s| s.fence_id.clone()).and_then(|f| app().cfg.fence(&f).map(|x| x.active_tab().is_portal())).unwrap_or(false);
            if portal { "Klasörü değiştir…" } else { "Klasör seç…" }
        }
        Act::PortalClear => "Normal bölmeye dönüştür",
        Act::NewPortal => "Yeni klasör portalı…",
        Act::UpdateCheck => "Şimdi denetle",
        Act::UpdateInstall => "Güncelle ve yeniden başlat",
        Act::UpdateNotes => "Sürüm notları",
        _ => "",
    };
    tr(s)
}
