//! Basit çeviri: Türkçe metin anahtardır.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

static ENGLISH: AtomicBool = AtomicBool::new(false);
static MAP: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();

fn map() -> &'static HashMap<&'static str, &'static str> {
    MAP.get_or_init(|| crate::i18n_en::EN.iter().copied().collect())
}

pub fn resolve(setting: &str) -> &'static str {
    match setting {
        "tr" => "tr",
        "en" => "en",
        _ => {
            if system_is_turkish() {
                "tr"
            } else {
                "en"
            }
        }
    }
}

fn system_is_turkish() -> bool {
    #[cfg(any(windows, wincheck))]
    {
        let lang = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
        return (lang & 0x3ff) == 0x1f;
    }
    #[allow(unreachable_code)]
    std::env::var("LANG").map(|l| l.to_lowercase().starts_with("tr")).unwrap_or(false)
}

pub fn set_language(setting: &str) {
    ENGLISH.store(resolve(setting) == "en", Ordering::Relaxed);
}

pub fn is_english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// Türkçe metni etkin dile çevirir.
pub fn tr(text: &str) -> String {
    if is_english() {
        if let Some(v) = map().get(text) {
            return (*v).to_string();
        }
    }
    text.to_string()
}

/// "{}" yer tutucularını sırayla doldurur.
pub fn trf(text: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut s = tr(text);
    for a in args {
        if let Some(p) = s.find("{}") {
            s.replace_range(p..p + 2, &a.to_string());
        }
    }
    s
}
