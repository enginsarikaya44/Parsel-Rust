//! Renkler.

use crate::config::{Fence, General};
use crate::win::gfx::Color;
use crate::win::shell;

pub const ACCENT: Color = Color::rgb(0x4C, 0xC2, 0xFF);
pub const ACCENT_LIGHT: Color = Color::rgb(0x00, 0x5F, 0xB8);
pub const TINTS: &[Option<&str>] = &[
    None, Some("#E74856"), Some("#F7630C"), Some("#FFB900"), Some("#16C60C"), Some("#00B7C3"), Some("#0078D4"),
    Some("#8764B8"), Some("#E3008C"), Some("#7A7574"),
];
pub const ICON_TINTS: &[Option<&str>] =
    &[None, Some("#4CC2FF"), Some("#16C60C"), Some("#F7630C"), Some("#E74856"), Some("#8764B8"), Some("#7A7574")];

pub fn tint_name(c: Option<&str>) -> &'static str {
    match c {
        None => "Yok",
        Some("#E74856") => "Kırmızı",
        Some("#F7630C") => "Turuncu",
        Some("#FFB900") => "Sarı",
        Some("#16C60C") => "Yeşil",
        Some("#00B7C3") => "Turkuaz",
        Some("#0078D4") => "Mavi",
        Some("#8764B8") => "Mor",
        Some("#E3008C") => "Pembe",
        Some("#7A7574") => "Gri",
        Some("#4CC2FF") => "Açık mavi",
        _ => "Özel",
    }
}

pub fn is_dark(g: &General) -> bool {
    match g.color_mode.as_str() {
        "dark" => true,
        "light" => false,
        _ => shell::system_dark(),
    }
}

pub fn title_size(key: &str) -> f32 {
    match key {
        "small" => 11.5,
        "large" => 15.0,
        _ => 13.0,
    }
}

pub struct Palette {
    pub dark: bool,
    pub glass: bool,
    pub bg: Color,
    pub border: Color,
    pub text: Color,
    pub title: Color,
    pub hover: Color,
    pub selected: Color,
    pub indicator: Color,
    pub shadow: Color,
}

pub fn fence_palette(g: &General, f: &Fence, hovered: bool) -> Palette {
    let dark = is_dark(g);
    let glass = g.theme == "glass";
    let mut base = if dark { Color::rgb(24, 24, 32) } else { Color::rgb(246, 246, 250) };
    if let Some(t) = &f.tint {
        base = base.mix(Color::hex(t), if dark { 0.38 } else { 0.28 });
    }
    let transparent = f.opacity == "transparent" && !hovered;
    let alpha = if f.opacity == "solid" {
        236.0
    } else if transparent {
        0.0
    } else {
        let a = if dark { if glass { 70.0 } else { 140.0 } } else if glass { 90.0 } else { 170.0 };
        if hovered { a + 25.0 } else { a }
    };
    let bg = base.alpha(alpha / 255.0);
    let text = if dark { Color::rgb(255, 255, 255) } else { Color::rgb(24, 24, 28) };
    let title = match f.title_color.as_str() {
        "tint" if f.tint.is_some() => {
            let t = Color::hex(f.tint.as_deref().unwrap());
            if dark { t.mix(Color::rgb(255, 255, 255), 0.45) } else { t.mix(Color::rgb(0, 0, 0), 0.25) }
        }
        "white" => Color::rgb(255, 255, 255),
        "black" => Color::rgb(20, 20, 20),
        _ => text,
    };
    let mut border = if dark {
        Color::rgba(255, 255, 255, if glass { 110 } else { 46 })
    } else {
        Color::rgba(0, 0, 0, if glass { 60 } else { 30 })
    };
    if transparent {
        border.a = 0.0;
    }
    let accent = f.tint.as_deref().map(Color::hex).unwrap_or(ACCENT);
    Palette {
        dark,
        glass,
        bg,
        border,
        text,
        title,
        hover: if dark { Color::rgba(255, 255, 255, 34) } else { Color::rgba(0, 0, 0, 22) },
        selected: accent.alpha(80.0 / 255.0),
        indicator: accent,
        shadow: if dark { Color::rgba(0, 0, 0, 170) } else { Color::rgba(255, 255, 255, 0) },
    }
}
