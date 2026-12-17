//! Direct2D + DirectWrite çizim yardımcıları.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;

use windows::core::{Result, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::icons::Icon;
use super::wide;

struct Factories {
    d2d: ID2D1Factory,
    dw: IDWriteFactory,
}
// Fabrikalar yalnızca UI iş parçacığında kullanılır.
unsafe impl Sync for Factories {}
unsafe impl Send for Factories {}

static FACTORIES: OnceLock<Factories> = OnceLock::new();

fn f() -> &'static Factories {
    FACTORIES.get_or_init(|| unsafe {
        Factories {
            d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).expect("D2D"),
            dw: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).expect("DWrite"),
        }
    })
}

pub fn d2d() -> &'static ID2D1Factory {
    &f().d2d
}

pub fn dwrite() -> &'static IDWriteFactory {
    &f().dw
}

// ------------------------------------------------------------------ colors
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
        Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
    }
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
        Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: a as f32 / 255.0 }
    }
    pub fn hex(s: &str) -> Color {
        let s = s.trim_start_matches('#');
        let v = u32::from_str_radix(s, 16).unwrap_or(0x808080);
        Color::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }
    pub fn alpha(self, a: f32) -> Color {
        Color { a, ..self }
    }
    pub fn mix(self, o: Color, t: f32) -> Color {
        Color {
            r: self.r + (o.r - self.r) * t,
            g: self.g + (o.g - self.g) * t,
            b: self.b + (o.b - self.b) * t,
            a: self.a + (o.a - self.a) * t,
        }
    }
    pub fn rgb8(self) -> (u8, u8, u8) {
        ((self.r * 255.0) as u8, (self.g * 255.0) as u8, (self.b * 255.0) as u8)
    }
    fn d2(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r: self.r, g: self.g, b: self.b, a: self.a }
    }
    fn key(self) -> u32 {
        let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u32;
        (c(self.r) << 24) | (c(self.g) << 16) | (c(self.b) << 8) | c(self.a)
    }
}

// ------------------------------------------------------------------ geometry
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    pub fn inset(&self, dx: f32, dy: f32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, (self.w - 2.0 * dx).max(0.0), (self.h - 2.0 * dy).max(0.0))
    }
    pub fn intersects(&self, o: &Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    pub fn translate(&self, dx: f32, dy: f32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.w, self.h)
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
    fn d2(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

// ------------------------------------------------------------------ fonts
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    Ui,
    Icons,
    Mono,
}

#[derive(Clone, Copy, Debug)]
pub struct Font {
    pub family: Family,
    pub size: f32,
    pub bold: bool,
}

impl Font {
    pub const fn ui(size: f32) -> Font {
        Font { family: Family::Ui, size, bold: false }
    }
    pub const fn bold(size: f32) -> Font {
        Font { family: Family::Ui, size, bold: true }
    }
    pub const fn icons(size: f32) -> Font {
        Font { family: Family::Icons, size, bold: false }
    }
}

fn family_name(f: Family) -> &'static str {
    static NAMES: OnceLock<(String, String)> = OnceLock::new();
    let (ui, icons) = NAMES.get_or_init(|| {
        let has = |name: &str| unsafe {
            let mut coll = None;
            if dwrite().GetSystemFontCollection(&mut coll, false).is_err() {
                return false;
            }
            let Some(coll) = coll else { return false };
            let w = wide(name);
            let mut idx = 0u32;
            let mut exists = windows::core::BOOL(0);
            coll.FindFamilyName(PCWSTR(w.as_ptr()), &mut idx, &mut exists).is_ok() && exists.as_bool()
        };
        let ui = ["Segoe UI Variable Text", "Segoe UI"].into_iter().find(|n| has(n)).unwrap_or("Segoe UI");
        let icons = ["Segoe Fluent Icons", "Segoe MDL2 Assets"].into_iter().find(|n| has(n)).unwrap_or("Segoe MDL2 Assets");
        (ui.to_string(), icons.to_string())
    });
    match f {
        Family::Ui => ui,
        Family::Icons => icons,
        Family::Mono => "Cascadia Mono",
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VAlign {
    Top,
    Center,
}

// ------------------------------------------------------------------ canvas
pub struct Canvas {
    pub rt: ID2D1HwndRenderTarget,
    brushes: HashMap<u32, ID2D1SolidColorBrush>,
    formats: HashMap<(Family, u32, bool), IDWriteTextFormat>,
    bitmaps: HashMap<(u64, u32), ID2D1Bitmap>,
    widths: HashMap<(String, u32, bool), f32>,
    /// Hazır metin düzenleri: her çizimde DirectWrite nesnesi yaratmamak için.
    /// Anahtar metin+yazı tipi+kutu karmasıdır; çakışmaya karşı metin de saklanır.
    layouts: HashMap<u64, (String, IDWriteTextLayout, f32)>,
    line_heights: HashMap<(Family, u32, bool), f32>,
    signs: HashMap<(Family, u32, bool), IDWriteInlineObject>,
    pub dpi_scale: f32,
}

fn font_key(font: Font) -> (Family, u32, bool) {
    (font.family, (font.size * 100.0) as u32, font.bold)
}

impl Canvas {
    pub fn new(hwnd: HWND, w: u32, h: u32, scale: f32, transparent: bool) -> Result<Canvas> {
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: if transparent { D2D1_ALPHA_MODE_PREMULTIPLIED } else { D2D1_ALPHA_MODE_IGNORE },
            },
            dpiX: 96.0 * scale,
            dpiY: 96.0 * scale,
            ..Default::default()
        };
        let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U { width: w.max(1), height: h.max(1) },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        let rt = unsafe { d2d().CreateHwndRenderTarget(&props, &hprops)? };
        unsafe {
            rt.SetTextAntialiasMode(if transparent { D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE } else { D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE });
        }
        Ok(Canvas { rt, brushes: HashMap::new(), formats: HashMap::new(), bitmaps: HashMap::new(), widths: HashMap::new(),
            layouts: HashMap::new(),
            line_heights: HashMap::new(),
            signs: HashMap::new(),
            dpi_scale: scale,
        })
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        unsafe {
            let _ = self.rt.Resize(&D2D_SIZE_U { width: w.max(1), height: h.max(1) });
        }
    }

    pub fn set_scale(&mut self, scale: f32) {
        self.dpi_scale = scale;
        unsafe { self.rt.SetDpi(96.0 * scale, 96.0 * scale) };
    }

    pub fn begin(&self) {
        unsafe {
            self.rt.BeginDraw();
            self.rt.SetTransform(&windows_numerics::Matrix3x2::identity());
        }
    }

    /// false dönerse hedef yeniden oluşturulmalı
    pub fn end(&self) -> bool {
        unsafe { self.rt.EndDraw(None, None).is_ok() }
    }

    pub fn clear(&self, c: Color) {
        unsafe { self.rt.Clear(Some(&c.d2())) }
    }

    pub fn brush(&mut self, c: Color) -> ID2D1SolidColorBrush {
        let k = c.key();
        if let Some(b) = self.brushes.get(&k) {
            return b.clone();
        }
        let b = unsafe { self.rt.CreateSolidColorBrush(&c.d2(), None).expect("brush") };
        if self.brushes.len() > 256 {
            self.brushes.clear();
        }
        self.brushes.insert(k, b.clone());
        b
    }

    pub fn fill_rect(&mut self, r: Rect, c: Color) {
        let b = self.brush(c);
        unsafe { self.rt.FillRectangle(&r.d2(), &b) }
    }

    pub fn fill_rrect(&mut self, r: Rect, radius: f32, c: Color) {
        if c.a <= 0.0 {
            return;
        }
        let b = self.brush(c);
        let rr = D2D1_ROUNDED_RECT { rect: r.d2(), radiusX: radius, radiusY: radius };
        unsafe { self.rt.FillRoundedRectangle(&rr, &b) }
    }

    pub fn stroke_rrect(&mut self, r: Rect, radius: f32, c: Color, width: f32) {
        if c.a <= 0.0 {
            return;
        }
        let b = self.brush(c);
        let rr = D2D1_ROUNDED_RECT { rect: r.d2(), radiusX: radius, radiusY: radius };
        unsafe { self.rt.DrawRoundedRectangle(&rr, &b, width, None) }
    }

    pub fn fill_ellipse(&mut self, cx: f32, cy: f32, rx: f32, c: Color) {
        let b = self.brush(c);
        let e = D2D1_ELLIPSE { point: windows_numerics::Vector2 { x: cx, y: cy }, radiusX: rx, radiusY: rx };
        unsafe { self.rt.FillEllipse(&e, &b) }
    }

    pub fn stroke_ellipse(&mut self, cx: f32, cy: f32, rx: f32, c: Color, w: f32) {
        let b = self.brush(c);
        let e = D2D1_ELLIPSE { point: windows_numerics::Vector2 { x: cx, y: cy }, radiusX: rx, radiusY: rx };
        unsafe { self.rt.DrawEllipse(&e, &b, w, None) }
    }

    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, c: Color, w: f32) {
        let b = self.brush(c);
        unsafe {
            self.rt.DrawLine(
                windows_numerics::Vector2 { x: x1, y: y1 },
                windows_numerics::Vector2 { x: x2, y: y2 },
                &b,
                w,
                None,
            )
        }
    }

    /// Dikey degrade ile yuvarlak dikdörtgen
    pub fn fill_rrect_vgradient(&mut self, r: Rect, radius: f32, stops: &[(f32, Color)]) {
        unsafe {
            let st: Vec<D2D1_GRADIENT_STOP> =
                stops.iter().map(|(p, c)| D2D1_GRADIENT_STOP { position: *p, color: c.d2() }).collect();
            let Ok(coll) = self.rt.CreateGradientStopCollection(&st, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: windows_numerics::Vector2 { x: r.x, y: r.y },
                endPoint: windows_numerics::Vector2 { x: r.x, y: r.bottom() },
            };
            let Ok(b) = self.rt.CreateLinearGradientBrush(&props, None, &coll) else { return };
            let rr = D2D1_ROUNDED_RECT { rect: r.d2(), radiusX: radius, radiusY: radius };
            self.rt.FillRoundedRectangle(&rr, &b);
        }
    }

    /// Çapraz degrade (kartlar için)
    pub fn fill_rrect_dgradient(&mut self, r: Rect, radius: f32, stops: &[(f32, Color)]) {
        unsafe {
            let st: Vec<D2D1_GRADIENT_STOP> =
                stops.iter().map(|(p, c)| D2D1_GRADIENT_STOP { position: *p, color: c.d2() }).collect();
            let Ok(coll) = self.rt.CreateGradientStopCollection(&st, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: windows_numerics::Vector2 { x: r.x, y: r.y },
                endPoint: windows_numerics::Vector2 { x: r.right(), y: r.bottom() },
            };
            let Ok(b) = self.rt.CreateLinearGradientBrush(&props, None, &coll) else { return };
            let rr = D2D1_ROUNDED_RECT { rect: r.d2(), radiusX: radius, radiusY: radius };
            self.rt.FillRoundedRectangle(&rr, &b);
        }
    }

    pub fn push_clip(&self, r: Rect) {
        unsafe { self.rt.PushAxisAlignedClip(&r.d2(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) }
    }

    pub fn pop_clip(&self) {
        unsafe { self.rt.PopAxisAlignedClip() }
    }

    pub fn push_opacity(&self, opacity: f32) -> bool {
        if opacity >= 0.999 {
            return false;
        }
        unsafe {
            let Ok(layer) = self.rt.CreateLayer(None) else { return false };
            let p = D2D1_LAYER_PARAMETERS {
                contentBounds: D2D_RECT_F { left: -1e6, top: -1e6, right: 1e6, bottom: 1e6 },
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: windows_numerics::Matrix3x2::identity(),
                opacity,
                layerOptions: D2D1_LAYER_OPTIONS_NONE,
                ..Default::default()
            };
            self.rt.PushLayer(&p, &layer);
        }
        true
    }

    pub fn pop_layer(&self) {
        unsafe { self.rt.PopLayer() }
    }

    // -------------------------------------------------------------- text
    fn format(&mut self, font: Font) -> IDWriteTextFormat {
        let key = font_key(font);
        if let Some(f) = self.formats.get(&key) {
            return f.clone();
        }
        let fam = wide(family_name(font.family));
        let loc = wide("tr-tr");
        let fmt = unsafe {
            dwrite()
                .CreateTextFormat(
                    PCWSTR(fam.as_ptr()),
                    None,
                    if font.bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL },
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    font.size,
                    PCWSTR(loc.as_ptr()),
                )
                .expect("text format")
        };
        self.formats.insert(key, fmt.clone());
        fmt
    }

    pub fn layout(&mut self, text: &str, font: Font, w: f32, h: f32, wrap: bool) -> Option<IDWriteTextLayout> {
        let fmt = self.format(font);
        let t: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let l = dwrite().CreateTextLayout(&t, &fmt, w.max(1.0), h.max(1.0)).ok()?;
            let _ = l.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_EMERGENCY_BREAK } else { DWRITE_WORD_WRAPPING_NO_WRAP });
            if wrap || w < 9000.0 {
                let trimming = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                let k = font_key(font);
                let sign = match self.signs.get(&k) {
                    Some(s) => Some(s.clone()),
                    None => dwrite().CreateEllipsisTrimmingSign(&fmt).ok().inspect(|s| {
                        self.signs.insert(k, s.clone());
                    }),
                };
                if let Some(sign) = sign {
                    let _ = l.SetTrimming(&trimming, &sign);
                }
            }
            Some(l)
        }
    }

    /// Metni çizer. max_lines>0 ise satır sayısını sınırlar.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, text: &str, r: Rect, font: Font, c: Color, ha: HAlign, va: VAlign, max_lines: u32) {
        if text.is_empty() || c.a <= 0.0 {
            return;
        }
        let wrap = max_lines != 1;
        let lh = self.line_height(font);
        let h = if max_lines > 0 { (lh * max_lines as f32 + 0.5).min(r.h.max(lh)) } else { r.h };
        let Some((l, text_h)) = self.cached_layout(text, font, r.w, h, wrap, ha) else { return };
        unsafe {
            let mut y = r.y;
            if va == VAlign::Center {
                y = r.y + (r.h - text_h.min(h)) / 2.0;
            }
            let b = self.brush(c);
            self.rt.DrawTextLayout(
                windows_numerics::Vector2 { x: r.x, y: y },
                &l,
                &b,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
    }

    /// Önbellekten metin düzeni (yoksa oluşturur) ve metin yüksekliği.
    fn cached_layout(&mut self, text: &str, font: Font, w: f32, h: f32, wrap: bool, ha: HAlign) -> Option<(IDWriteTextLayout, f32)> {
        use std::hash::{Hash, Hasher};
        let mut hs = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut hs);
        font_key(font).hash(&mut hs);
        w.to_bits().hash(&mut hs);
        h.to_bits().hash(&mut hs);
        wrap.hash(&mut hs);
        (ha as u8).hash(&mut hs);
        let key = hs.finish();
        if let Some((t, l, th)) = self.layouts.get(&key) {
            if t == text {
                return Some((l.clone(), *th));
            }
        }
        let l = self.layout(text, font, w, h, wrap)?;
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = l.SetTextAlignment(match ha {
                HAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                HAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                HAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            let _ = l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            let _ = l.GetMetrics(&mut m);
        }
        if self.layouts.len() > 1500 {
            self.layouts.clear();
        }
        self.layouts.insert(key, (text.to_string(), l.clone(), m.height));
        Some((l, m.height))
    }

    pub fn text_width(&mut self, text: &str, font: Font) -> f32 {
        let key = (text.to_string(), (font.size * 100.0) as u32 ^ ((font.family as u32) << 24), font.bold);
        if let Some(w) = self.widths.get(&key) {
            return *w;
        }
        let Some(l) = self.layout(text, font, 10000.0, 100.0, false) else { return 0.0 };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = l.GetMetrics(&mut m);
        }
        if self.widths.len() > 4000 {
            self.widths.clear();
        }
        self.widths.insert(key, m.widthIncludingTrailingWhitespace);
        m.widthIncludingTrailingWhitespace
    }

    pub fn line_height(&mut self, font: Font) -> f32 {
        let k = font_key(font);
        if let Some(h) = self.line_heights.get(&k) {
            return *h;
        }
        let h = self.measure_line_height(font);
        self.line_heights.insert(k, h);
        h
    }

    fn measure_line_height(&mut self, font: Font) -> f32 {
        let Some(l) = self.layout("Ag", font, 1000.0, 100.0, false) else { return font.size * 1.33 };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = l.GetMetrics(&mut m);
        }
        m.height
    }

    /// Metin sığmazsa "…" ile kısaltılmış hali
    pub fn elide(&mut self, text: &str, font: Font, max_w: f32) -> String {
        if self.text_width(text, font) <= max_w {
            return text.to_string();
        }
        // sığan en uzun öneki ikili aramayla bul (uzun adlarda onlarca ölçüm yerine birkaç)
        let chars: Vec<char> = text.chars().collect();
        let cut = |n: usize| chars[..n].iter().collect::<String>() + "…";
        let (mut lo, mut hi) = (1usize, chars.len().saturating_sub(1));
        let mut best = None;
        while lo <= hi {
            let mid = (lo + hi) / 2;
            let s = cut(mid);
            if self.text_width(&s, font) <= max_w {
                best = Some(s);
                lo = mid + 1;
            } else {
                hi = mid - 1;
            }
        }
        best.unwrap_or_else(|| "…".into())
    }

    // -------------------------------------------------------------- bitmaps
    pub fn draw_icon(&mut self, icon: &Rc<Icon>, dest: Rect, opacity: f32) {
        let key = (icon.stamp, 0);
        let bmp = match self.bitmaps.get(&key) {
            Some(b) => b.clone(),
            None => {
                let props = D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    dpiX: 96.0,
                    dpiY: 96.0,
                };
                let Ok(b) = (unsafe {
                    self.rt.CreateBitmap(
                        D2D_SIZE_U { width: icon.w, height: icon.h },
                        Some(icon.data.as_ptr() as *const std::ffi::c_void),
                        icon.w * 4,
                        &props,
                    )
                }) else {
                    return;
                };
                if self.bitmaps.len() > 600 {
                    self.bitmaps.clear();
                }
                self.bitmaps.insert(key, b.clone());
                b
            }
        };
        // Aygıt pikseliyle hizalı çiz: simge kendi boyutundaysa 1:1, yarım piksel kayması yok.
        let s = self.dpi_scale.max(0.5);
        let (iw, ih) = (icon.w as f32, icon.h as f32);
        let mut k = (dest.w * s / iw).min(dest.h * s / ih); // aygıt pikseli / simge pikseli
        if (k - 1.0).abs() < 0.08 || (k > 1.0 && dest.w * s - iw < 2.5) {
            k = 1.0;
        }
        let (wd, hd) = ((iw * k).round(), (ih * k).round());
        let x = ((dest.x + dest.w / 2.0) * s - wd / 2.0).round();
        let y = ((dest.y + dest.h / 2.0) * s - hd / 2.0).round();
        let r = Rect::new(x / s, y / s, wd / s, hd / s);
        unsafe {
            self.rt.DrawBitmap(&bmp, Some(&r.d2()), opacity, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
        }
    }

    pub fn clear_bitmaps(&mut self) {
        self.bitmaps.clear();
    }

    /// Basit ok (chevron)
    pub fn chevron(&mut self, cx: f32, cy: f32, up: bool, c: Color) {
        let s = 4.0;
        let d = if up { -1.0 } else { 1.0 };
        self.line(cx - s, cy - d * s / 2.0, cx, cy + d * s / 2.0, c, 1.4);
        self.line(cx, cy + d * s / 2.0, cx + s, cy - d * s / 2.0, c, 1.4);
    }
}
