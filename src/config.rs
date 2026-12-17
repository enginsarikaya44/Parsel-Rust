//! Yapılandırma: bölmeler, sekmeler, kurallar, anlık görüntüler ve yedekler.
//! %APPDATA%\Parsel\config.json — Python sürümüyle aynı biçim.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

use crate::util;

pub const APP_NAME: &str = "Parsel";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const ICON_SIZES: [(&str, f32); 4] = [("small", 32.0), ("medium", 48.0), ("large", 64.0), ("xlarge", 96.0)];

pub fn icon_px(key: &str) -> f32 {
    ICON_SIZES.iter().find(|(k, _)| *k == key).map(|(_, v)| *v).unwrap_or(48.0)
}

pub fn spacing_factor(key: &str) -> f32 {
    match key {
        "compact" => 0.86,
        "spacious" => 1.2,
        _ => 1.0,
    }
}

pub fn new_id() -> String {
    format!("{:08x}", util::rand_u32())
}

// ------------------------------------------------------------------ general
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct General {
    pub theme: String,
    pub color_mode: String,
    pub title_align: String,
    pub tabbar: String,
    pub icon_size: String,
    pub icon_tint: Option<String>,
    pub tint_strength: String,
    pub chameleon: bool,
    pub blur: bool,
    pub language: String,
    pub start_with_windows: bool,
    pub hide_desktop_icons: bool,
    pub dblclick_hide: bool,
    pub require_click: bool,
    pub push_below: bool,
    pub title_on_hover: bool,
    pub hover_tabs: bool,
    pub autohide_scrollbars: bool,
    pub snap: bool,
    pub guides: bool,
    pub spacing: i32,
    pub auto_layout: bool,
    pub auto_update: bool,
    /// GitHub deposu "sahip/ad": güncellemeler buradaki Releases'tan alınır
    pub update_repo: String,
}

impl Default for General {
    fn default() -> Self {
        General {
            theme: "fluent".into(),
            color_mode: "system".into(),
            title_align: "left".into(),
            tabbar: "top".into(),
            icon_size: "medium".into(),
            icon_tint: None,
            tint_strength: "medium".into(),
            chameleon: false,
            blur: true,
            language: "system".into(),
            start_with_windows: true,
            hide_desktop_icons: true,
            dblclick_hide: true,
            require_click: false,
            push_below: true,
            title_on_hover: false,
            hover_tabs: false,
            autohide_scrollbars: false,
            snap: true,
            guides: true,
            spacing: 8,
            auto_layout: true,
            auto_update: true,
            update_repo: String::new(),
        }
    }
}

pub const GENERAL_CHOICES: &[(&str, &[&str])] = &[
    ("theme", &["fluent", "glass"]),
    ("color_mode", &["system", "dark", "light"]),
    ("title_align", &["left", "center", "right"]),
    ("tabbar", &["top", "left"]),
    ("icon_size", &["small", "medium", "large", "xlarge"]),
    ("tint_strength", &["light", "medium", "strong"]),
    ("language", &["system", "tr", "en"]),
];

pub const FENCE_CHOICES: &[(&str, &[&str])] = &[
    ("opacity", &["default", "solid", "transparent"]),
    ("title_color", &["theme", "tint", "white", "black"]),
    ("title_size", &["small", "standard", "large"]),
    ("show_title", &["general", "always", "hover"]),
    ("icon_size", &["null", "small", "medium", "large", "xlarge"]),
    ("spacing", &["compact", "standard", "spacious"]),
];

// ------------------------------------------------------------------ fences
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Tab {
    pub id: String,
    pub name: String,
    pub items: Vec<String>,
    pub catch_all: bool,
    /// Klasör portalı: masaüstü yerine bu klasörün içeriği canlı gösterilir
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Portal sıralaması: name | type | date | size
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<String>,
}

impl Default for Tab {
    fn default() -> Self {
        Tab { id: new_id(), name: "Bölme".into(), items: vec![], catch_all: false, folder: None, sort: None }
    }
}

impl Tab {
    pub fn is_portal(&self) -> bool {
        self.folder.is_some()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Fence {
    pub id: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub rolled: bool,
    pub active: usize,
    pub lock: bool,
    pub stay_visible: bool,
    pub opacity: String,
    pub tint: Option<String>,
    pub title_color: String,
    pub title_size: String,
    pub show_title: String,
    pub icon_size: Option<String>,
    pub spacing: String,
    pub auto_height: bool,
    pub docked: bool,
    pub tabs: Vec<Tab>,
}

impl Default for Fence {
    fn default() -> Self {
        Fence {
            id: new_id(),
            x: 40,
            y: 40,
            w: 270,
            h: 220,
            rolled: false,
            active: 0,
            lock: false,
            stay_visible: false,
            opacity: "default".into(),
            tint: None,
            title_color: "theme".into(),
            title_size: "standard".into(),
            show_title: "general".into(),
            icon_size: None,
            spacing: "standard".into(),
            auto_height: false,
            docked: false,
            tabs: vec![],
        }
    }
}

impl Fence {
    pub fn normalize(&mut self) {
        if self.id.is_empty() {
            self.id = new_id();
        }
        if self.tabs.is_empty() {
            self.tabs.push(Tab::default());
        }
        for t in &mut self.tabs {
            if t.id.is_empty() {
                t.id = new_id();
            }
        }
        if self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        }
    }
    pub fn active_tab(&self) -> &Tab {
        &self.tabs[self.active.min(self.tabs.len() - 1)]
    }
    pub fn active_tab_mut(&mut self) -> &mut Tab {
        let i = self.active.min(self.tabs.len() - 1);
        &mut self.tabs[i]
    }
    pub fn title(&self) -> String {
        self.tabs.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(" · ")
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Rule {
    pub id: String,
    pub enabled: bool,
    pub field: String,
    pub value: String,
    pub target: Option<String>,
}

impl Default for Rule {
    fn default() -> Self {
        Rule { id: new_id(), enabled: true, field: "kind".into(), value: String::new(), target: None }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Snapshot {
    pub name: String,
    pub date: String,
    pub fences: Vec<Fence>,
    pub loose: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Data {
    pub version: u32,
    pub general: General,
    pub fences: Vec<Fence>,
    pub rules: Vec<Rule>,
    pub loose: Vec<String>,
    pub snapshots: Vec<Snapshot>,
    pub first_run: bool,
    /// Ekran düzeni imzası -> o düzendeki bölme yerleşimleri
    pub layouts: std::collections::BTreeMap<String, Vec<Geom>>,
    /// Son kullanılan ekran düzeni imzası
    pub last_layout: String,
}

/// Bir bölmenin bir ekran düzenindeki yeri
#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct Geom {
    pub id: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub rolled: bool,
    pub docked: bool,
}

impl Default for Data {
    fn default() -> Self {
        Data {
            version: 1,
            general: General::default(),
            fences: vec![],
            rules: vec![],
            loose: vec![],
            snapshots: vec![],
            first_run: true,
            layouts: Default::default(),
            last_layout: String::new(),
        }
    }
}

impl Data {
    pub fn normalize(&mut self) {
        for f in &mut self.fences {
            f.normalize();
        }
        for r in &mut self.rules {
            if r.id.is_empty() {
                r.id = new_id();
            }
        }
    }
}

// ------------------------------------------------------------------ config
pub struct Config {
    pub path: PathBuf,
    pub data: Data,
}

pub fn app_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"));
    let d = base.join(APP_NAME);
    let _ = fs::create_dir_all(&d);
    d
}

impl Config {
    pub fn load_default() -> Config {
        Config::load(app_dir().join("config.json"))
    }

    pub fn load(path: PathBuf) -> Config {
        let mut data = Data::default();
        match fs::read_to_string(&path) {
            Ok(s) => match serde_json::from_str::<Data>(&s) {
                Ok(d) => data = d,
                Err(_) => {
                    let _ = fs::copy(&path, path.with_extension("json.broken"));
                }
            },
            Err(_) => {}
        }
        data.normalize();
        Config { path, data }
    }

    pub fn reload(&mut self) {
        *self = Config::load(self.path.clone());
    }

    pub fn save(&self) -> std::io::Result<()> {
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(&self.data).unwrap_or_default())?;
        fs::rename(&tmp, &self.path)
    }

    // -------------------------------------------------------- lookups
    pub fn fence_idx(&self, fid: &str) -> Option<usize> {
        self.data.fences.iter().position(|f| f.id == fid)
    }

    pub fn fence(&self, fid: &str) -> Option<&Fence> {
        self.data.fences.iter().find(|f| f.id == fid)
    }

    pub fn fence_mut(&mut self, fid: &str) -> Option<&mut Fence> {
        self.data.fences.iter_mut().find(|f| f.id == fid)
    }

    /// (bölme indeksi, sekme indeksi)
    pub fn find_tab(&self, tid: &str) -> Option<(usize, usize)> {
        for (fi, f) in self.data.fences.iter().enumerate() {
            for (ti, t) in f.tabs.iter().enumerate() {
                if t.id == tid {
                    return Some((fi, ti));
                }
            }
        }
        None
    }

    pub fn tab_mut(&mut self, tid: &str) -> Option<&mut Tab> {
        let (fi, ti) = self.find_tab(tid)?;
        Some(&mut self.data.fences[fi].tabs[ti])
    }

    pub fn catch_all_tab(&self) -> Option<String> {
        for f in &self.data.fences {
            for t in &f.tabs {
                if t.catch_all && !t.is_portal() {
                    return Some(t.id.clone());
                }
            }
        }
        None
    }

    pub fn locate_item(&self, path: &str) -> Option<(usize, usize)> {
        for (fi, f) in self.data.fences.iter().enumerate() {
            for (ti, t) in f.tabs.iter().enumerate() {
                if t.items.iter().any(|p| p == path) {
                    return Some((fi, ti));
                }
            }
        }
        None
    }

    pub fn assigned_items(&self) -> Vec<String> {
        self.data.fences.iter().flat_map(|f| f.tabs.iter().flat_map(|t| t.items.iter().cloned())).collect()
    }

    pub fn unassign(&mut self, path: &str) {
        for f in &mut self.data.fences {
            for t in &mut f.tabs {
                t.items.retain(|p| p != path);
            }
        }
        self.data.loose.retain(|p| p != path);
    }

    pub fn all_tabs(&self) -> Vec<(String, String, String)> {
        // (bölme id, sekme id, etiket)
        let mut out = vec![];
        for f in &self.data.fences {
            for t in &f.tabs {
                let label =
                    if f.tabs.len() == 1 { t.name.clone() } else { format!("{} › {}", f.tabs[0].name, t.name) };
                out.push((f.id.clone(), t.id.clone(), label));
            }
        }
        out
    }

    pub fn new_fence(&mut self, name: &str, x: i32, y: i32, w: i32, h: i32, catch_all: bool) -> String {
        let mut f = Fence { x, y, w, h, ..Default::default() };
        f.tabs.push(Tab { name: name.to_string(), catch_all, ..Default::default() });
        let id = f.id.clone();
        self.data.fences.push(f);
        id
    }

    pub fn counts(&self) -> (usize, usize) {
        let n: usize = self.data.fences.iter().map(|f| f.tabs.iter().map(|t| t.items.len()).sum::<usize>()).sum();
        (self.data.fences.len(), n)
    }

    // -------------------------------------------------------- tabs / fences
    pub fn delete_tab(&mut self, tid: &str) {
        let Some((fi, ti)) = self.find_tab(tid) else { return };
        let t = self.data.fences[fi].tabs.remove(ti);
        if self.data.fences[fi].tabs.is_empty() {
            self.data.fences.remove(fi);
            if t.catch_all {
                if let Some(f) = self.data.fences.first_mut() {
                    f.tabs[0].catch_all = true;
                }
            }
        } else {
            let f = &mut self.data.fences[fi];
            if f.active >= f.tabs.len() {
                f.active = f.tabs.len() - 1;
            }
            if t.catch_all {
                f.tabs[0].catch_all = true;
            }
        }
        self.data.rules.retain(|r| r.target.as_deref() != Some(tid));
        self.return_items(t.items);
    }

    pub fn delete_fence(&mut self, fid: &str) {
        let Some(fi) = self.fence_idx(fid) else { return };
        let f = self.data.fences.remove(fi);
        let had_catch = f.tabs.iter().any(|t| t.catch_all);
        let ids: Vec<&String> = f.tabs.iter().map(|t| &t.id).collect();
        self.data.rules.retain(|r| r.target.as_ref().map(|t| !ids.contains(&t)).unwrap_or(true));
        if had_catch {
            if let Some(f0) = self.data.fences.first_mut() {
                f0.tabs[0].catch_all = true;
            }
        }
        let items: Vec<String> = f.tabs.into_iter().flat_map(|t| t.items).collect();
        self.return_items(items);
    }

    fn return_items(&mut self, items: Vec<String>) {
        if let Some(cid) = self.catch_all_tab() {
            let t = self.tab_mut(&cid).unwrap();
            for i in items {
                if !t.items.contains(&i) {
                    t.items.push(i);
                }
            }
        } else {
            self.data.loose.extend(items);
        }
    }

    pub fn set_catch_all(&mut self, tid: &str) {
        if self.find_tab(tid).map(|(fi, ti)| self.data.fences[fi].tabs[ti].is_portal()).unwrap_or(true) {
            return;
        }
        for f in &mut self.data.fences {
            for t in &mut f.tabs {
                t.catch_all = t.id == tid;
            }
        }
    }

    // -------------------------------------------------------- backups
    pub fn backup_dir(&self) -> PathBuf {
        let d = self.path.parent().unwrap_or(Path::new(".")).join("backups");
        let _ = fs::create_dir_all(&d);
        d
    }

    pub fn list_backups(&self) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(self.backup_dir())
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .filter(|n| n.starts_with("config-") && n.ends_with(".json"))
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v.reverse();
        v
    }

    pub fn daily_backup(&self) {
        if !self.path.exists() {
            return;
        }
        let dst = self.backup_dir().join(format!("config-{}.json", util::today()));
        if !dst.exists() {
            let _ = fs::copy(&self.path, &dst);
        }
        for old in self.list_backups().into_iter().skip(10) {
            let _ = fs::remove_file(self.backup_dir().join(old));
        }
    }

    fn replace_data(&mut self, mut d: Data) {
        let snaps = std::mem::take(&mut self.data.snapshots);
        let extra = std::mem::take(&mut d.snapshots);
        d.snapshots = snaps;
        for s in extra {
            if !d.snapshots.iter().any(|x| x.date == s.date && x.name == s.name) {
                d.snapshots.push(s);
            }
        }
        d.normalize();
        self.data = d;
    }

    pub fn restore_backup(&mut self, name: &str) -> Result<(), String> {
        let s = fs::read_to_string(self.backup_dir().join(name)).map_err(|e| e.to_string())?;
        let d: Data = serde_json::from_str(&s).map_err(|e| e.to_string())?;
        self.snapshot_save(&format!("auto: {}", util::now_string()));
        self.replace_data(d);
        Ok(())
    }

    pub fn export(&self, path: &Path) -> Result<(), String> {
        fs::write(path, serde_json::to_string_pretty(&self.data).unwrap_or_default()).map_err(|e| e.to_string())
    }

    pub fn import(&mut self, path: &Path) -> Result<(), String> {
        let s = fs::read_to_string(path).map_err(|e| e.to_string())?;
        let v: Value = serde_json::from_str(&s).map_err(|e| e.to_string())?;
        if v.get("fences").is_none() {
            return Err("Geçersiz Parsel yapılandırması".into());
        }
        let d: Data = serde_json::from_value(v).map_err(|e| e.to_string())?;
        self.snapshot_save(&format!("içe aktarma öncesi {}", util::now_string()));
        self.replace_data(d);
        Ok(())
    }

    // -------------------------------------------------------- snapshots
    pub fn snapshot_save(&mut self, name: &str) -> String {
        let name = if name.trim().is_empty() { util::now_string() } else { name.trim().to_string() };
        let snap = Snapshot {
            name: name.clone(),
            date: util::now_iso(),
            fences: self.data.fences.clone(),
            loose: self.data.loose.clone(),
        };
        self.data.snapshots.insert(0, snap);
        self.data.snapshots.truncate(30);
        name
    }

    pub fn snapshot_restore(&mut self, index: usize) -> bool {
        let Some(s) = self.data.snapshots.get(index).cloned() else { return false };
        self.data.fences = s.fences;
        self.data.loose = s.loose;
        self.data.normalize();
        true
    }
}

// ------------------------------------------------------------------ generic key access
/// Bir yapının alanını JSON üzerinden okur/yazar (CLI ve ayarlar için).
pub fn set_field<T: Serialize + for<'de> Deserialize<'de>>(
    obj: &mut T,
    key: &str,
    value: Value,
    choices: &[(&str, &[&str])],
) -> Result<(), String> {
    let mut v = serde_json::to_value(&*obj).map_err(|e| e.to_string())?;
    let map = v.as_object_mut().ok_or("nesne değil")?;
    let Some(old) = map.get(key) else { return Err(format!("bilinmeyen ayar: {key}")) };
    if let Some((_, ch)) = choices.iter().find(|(k, _)| *k == key) {
        let s = match &value {
            Value::Null => "null".to_string(),
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        if !ch.contains(&s.as_str()) {
            return Err(format!("{key} için geçerli değerler: {}", ch.join(", ")));
        }
    }
    let value = coerce(old, value);
    map.insert(key.to_string(), value);
    *obj = serde_json::from_value(v).map_err(|e| format!("{key}: {e}"))?;
    Ok(())
}

/// "true"/"8" gibi metinleri eski değerin türüne çevirir.
pub fn coerce(old: &Value, value: Value) -> Value {
    match (old, &value) {
        (Value::Bool(_), Value::String(s)) => match s.to_lowercase().as_str() {
            "true" | "on" | "yes" | "açık" | "1" => Value::Bool(true),
            "false" | "off" | "no" | "kapalı" | "0" => Value::Bool(false),
            _ => value,
        },
        (Value::Number(_), Value::String(s)) => s.parse::<i64>().map(Value::from).unwrap_or(value),
        (_, Value::String(s)) if s == "null" || s == "none" => Value::Null,
        _ => value,
    }
}
