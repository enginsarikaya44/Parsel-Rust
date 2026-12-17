//! Masaüstü öğeleri: tür tespiti, görünen ad, sıralama kuralları (platformdan bağımsız).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{OnceLock, RwLock};

use crate::config::Rule;
use crate::i18n::tr;

pub const PROGRAM_EXT: &[&str] = &[".lnk", ".url", ".exe", ".appref-ms", ".bat", ".cmd", ".msc", ".website"];
pub const IMAGE_EXT: &[&str] = &[".png", ".jpg", ".jpeg", ".bmp", ".gif", ".webp", ".ico", ".tif", ".tiff"];
pub const HIDE_EXT: &[&str] = &[".lnk", ".url", ".appref-ms", ".website"];
pub const KINDS: &[&str] = &["program", "folder", "file", "document", "image", "system"];

/// Sistem simgeleri: (GUID, masaüstünde varsayılan olarak görünür mü, yedek ad)
pub const SYSTEM_ITEMS: &[(&str, bool, &str)] = &[
    ("{20D04FE0-3AEA-1069-A2D8-08002B30309D}", false, "Bu bilgisayar"),
    ("{645FF040-5081-101B-9F08-00AA002F954E}", true, "Geri Dönüşüm Kutusu"),
    ("{59031a47-3f72-44a7-89c5-5595fe6b30ee}", false, "Kullanıcı dosyaları"),
    ("{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}", false, "Ağ"),
    ("{5399E694-6CE5-4D6C-8FCE-1D8870FDCBA0}", false, "Denetim Masası"),
];

pub fn kind_names() -> Vec<(&'static str, String)> {
    vec![
        ("program", tr("Programlar ve kısayollar")),
        ("folder", tr("Klasörler")),
        ("file", tr("Tüm dosyalar")),
        ("document", tr("Belgeler")),
        ("image", tr("Resimler")),
        ("system", tr("Sistem simgeleri")),
    ]
}

pub fn is_shell(path: &str) -> bool {
    path.starts_with("shell:")
}

pub fn ext_of(path: &str) -> String {
    Path::new(path).extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default()
}

pub fn kind_of(path: &str) -> &'static str {
    if is_shell(path) {
        return "system";
    }
    if Path::new(path).is_dir() {
        return "folder";
    }
    let ext = ext_of(path);
    if PROGRAM_EXT.contains(&ext.as_str()) {
        "program"
    } else if IMAGE_EXT.contains(&ext.as_str()) {
        "image"
    } else {
        "document"
    }
}

pub fn exists(path: &str) -> bool {
    is_shell(path) || Path::new(path).exists()
}

static SHELL_NAMES: OnceLock<RwLock<HashMap<String, String>>> = OnceLock::new();

fn shell_names() -> &'static RwLock<HashMap<String, String>> {
    SHELL_NAMES.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Platform katmanı sistem simgelerinin gerçek adlarını buraya kaydeder.
pub fn set_shell_name(path: &str, name: &str) {
    shell_names().write().unwrap().insert(path.to_string(), name.to_string());
}

pub fn display_name(path: &str) -> String {
    if is_shell(path) {
        if let Some(n) = shell_names().read().unwrap().get(path) {
            return n.clone();
        }
        let guid = path.trim_start_matches("shell:::");
        return SYSTEM_ITEMS
            .iter()
            .find(|(g, ..)| g.eq_ignore_ascii_case(guid))
            .map(|(_, _, n)| tr(n))
            .unwrap_or_else(|| guid.to_string());
    }
    let p = Path::new(path);
    let base = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| path.to_string());
    let ext = ext_of(path);
    if HIDE_EXT.contains(&ext.as_str()) {
        if let Some(stem) = p.file_stem() {
            let s = stem.to_string_lossy().to_string();
            if !s.is_empty() {
                return s;
            }
        }
    }
    base
}

pub fn same_dir(a: &str, b: &str) -> bool {
    let pa = Path::new(a).parent().map(|p| p.to_string_lossy().to_lowercase());
    let pb = Path::new(b).parent().map(|p| p.to_string_lossy().to_lowercase());
    pa.is_some() && pa == pb
}

// ------------------------------------------------------------------ rules
pub fn rule_matches(rule: &Rule, path: &str) -> bool {
    if !rule.enabled || rule.target.is_none() {
        return false;
    }
    let value = rule.value.trim();
    match rule.field.as_str() {
        "kind" => {
            let k = kind_of(path);
            if value == "file" {
                k == "document" || k == "image"
            } else {
                k == value
            }
        }
        "ext" => {
            if is_shell(path) || Path::new(path).is_dir() {
                return false;
            }
            let ext = ext_of(path);
            value
                .replace(';', ",")
                .split(',')
                .map(|e| e.trim().trim_start_matches('.').to_lowercase())
                .filter(|e| !e.is_empty())
                .any(|e| format!(".{e}") == ext)
        }
        "name" => !value.is_empty() && display_name(path).to_lowercase().contains(&value.to_lowercase()),
        _ => false,
    }
}

pub fn match_rules(rules: &[Rule], path: &str) -> Option<String> {
    rules.iter().find(|r| rule_matches(r, path)).and_then(|r| r.target.clone())
}

// ------------------------------------------------------------------ sorting
pub fn sort_items(items: &mut Vec<String>, how: &str) {
    let mtime = |p: &String| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let size = |p: &String| std::fs::metadata(p).map(|m| if m.is_file() { m.len() } else { 0 }).unwrap_or(0);
    let order = |p: &String| match kind_of(p) {
        "system" => 0,
        "folder" => 1,
        "program" => 2,
        "document" => 3,
        _ => 4,
    };
    let name = |p: &String| display_name(p).to_lowercase();
    match how {
        "name" => items.sort_by_key(|p| name(p)),
        "type" => items.sort_by_key(|p| (order(p), ext_of(p), name(p))),
        "date" => items.sort_by(|a, b| mtime(b).cmp(&mtime(a))),
        "size" => items.sort_by(|a, b| size(b).cmp(&size(a))),
        _ => {}
    }
}

/// Masaüstü klasörlerini tarar. `dirs` ve `system` platform katmanından gelir.
pub fn scan_dirs(dirs: &[String], system: &[String]) -> Vec<String> {
    let mut items = vec![];
    let mut seen = std::collections::HashSet::new();
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(d) else { continue };
        let mut entries: Vec<_> = rd.filter_map(|e| e.ok()).collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let name = e.file_name().to_string_lossy().to_string();
            let low = name.to_lowercase();
            if low == "desktop.ini" || low == "thumbs.db" || name.starts_with("~$") || hidden(&e) {
                continue;
            }
            let full = e.path().to_string_lossy().to_string();
            if seen.insert(full.to_lowercase()) {
                items.push(full);
            }
        }
    }
    items.extend(system.iter().cloned());
    items
}

fn hidden(e: &std::fs::DirEntry) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if let Ok(m) = e.metadata() {
            return m.file_attributes() & (0x2 | 0x4) != 0; // HIDDEN | SYSTEM
        }
        return true;
    }
    #[allow(unreachable_code)]
    e.file_name().to_string_lossy().starts_with('.')
}
