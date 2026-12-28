//! Themes and accents, the same set as DocOpen has always had.
use egui::epaint::text::VariationCoords;
use egui::*;
use std::sync::Arc;

/// Height of the top bar and of the find bar.
pub const BAR_HEIGHT: f32 = 40.0;

pub struct Palette {
    pub dark: bool,
    /// Behind the text.
    pub bg: Color32,
    /// Top bar and window caption.
    pub bar: Color32,
    /// Menus and dialogs.
    pub raised: Color32,
    pub button: Color32,
    pub hover: Color32,
    pub press: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub warn: Color32,
}

const fn hex(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

const DARK: Palette = Palette {
    dark: true, bg: hex(0x0d0e12), bar: hex(0x181b21), raised: hex(0x181b21), button: hex(0x1f232b), hover: hex(0x272c35),
    press: hex(0x3a3f4b), border: hex(0x1f222a), border_strong: hex(0x3a3f4b), text: hex(0xdde1e8), muted: hex(0x9aa0ac),
    faint: hex(0x747a87), warn: hex(0xe8b765),
};
const LIGHT: Palette = Palette {
    dark: false, bg: hex(0xffffff), bar: hex(0xeaeaee), raised: hex(0xffffff), button: hex(0xe8e8ec), hover: hex(0xdcdce1),
    press: hex(0xc6c6cd), border: hex(0xdcdce1), border_strong: hex(0xb1b1ba), text: hex(0x2a2a2e), muted: hex(0x5f5f67),
    faint: hex(0x74747c), warn: hex(0x9a6408),
};
const BLACK: Palette = Palette {
    bg: hex(0x000000), bar: hex(0x141416), raised: hex(0x121214), button: hex(0x1b1b1e), hover: hex(0x27272b),
    press: hex(0x3a3a40), border: hex(0x1b1b1e), border_strong: hex(0x3a3a40), ..DARK
};
const MIDNIGHT: Palette = Palette {
    bg: hex(0x131826), bar: hex(0x1f2636), raised: hex(0x1d2331), button: hex(0x273042), hover: hex(0x323c52),
    press: hex(0x3e4a63), border: hex(0x242c3d), border_strong: hex(0x3e4a63), text: hex(0xd5dbe7), muted: hex(0x8b94a8),
    faint: hex(0x7a849a), ..DARK
};
const MOCHA: Palette = Palette {
    bg: hex(0x1b1613), bar: hex(0x2a231f), raised: hex(0x28221e), button: hex(0x342c27), hover: hex(0x453a33),
    press: hex(0x52453c), border: hex(0x2e2722), border_strong: hex(0x52453c), text: hex(0xe4dad1), muted: hex(0xa3968b),
    faint: hex(0x8b7f74), ..DARK
};

pub const THEMES: [(&str, &str); 6] = [
    ("dark", "Dark"), ("light", "Light"), ("black", "Black"), ("midnight", "Midnight"), ("mocha", "Mocha"), ("system", "Match Windows"),
];

pub const ACCENTS: [(&str, &str); 9] = [
    ("#6e62f2", "Violet"), ("#fa2d48", "Red"), ("#e8458b", "Pink"), ("#f97316", "Orange"), ("#eab308", "Gold"),
    ("#22c55e", "Green"), ("#14b8a6", "Teal"), ("#3b82f6", "Blue"), ("#8b5cf6", "Purple"),
];

pub fn palette(theme: &str, system_dark: bool) -> &'static Palette {
    match theme {
        "light" => &LIGHT,
        "black" => &BLACK,
        "midnight" => &MIDNIGHT,
        "mocha" => &MOCHA,
        "system" if !system_dark => &LIGHT,
        _ => &DARK,
    }
}

pub fn accent(s: &str) -> Color32 {
    Color32::from_hex(s).unwrap_or(hex(0x6e62f2))
}

/// Text that stays readable on the accent (dark on gold).
pub fn on_accent(c: Color32) -> Color32 {
    let l = 0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32;
    if l > 0.6 * 255.0 { hex(0x111111) } else { Color32::WHITE }
}

pub fn apply(ctx: &Context, p: &Palette, accent: Color32) {
    ctx.set_theme(if p.dark { Theme::Dark } else { Theme::Light });
    let mut v = if p.dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.raised;
    v.window_stroke = Stroke::new(1.0, p.border_strong);
    v.window_corner_radius = 10.into();
    v.menu_corner_radius = 10.into();
    let shade = Color32::from_black_alpha(if p.dark { 110 } else { 45 });
    v.window_shadow = Shadow { offset: [0, 4], blur: 28, spread: 0, color: shade };
    v.popup_shadow = Shadow { offset: [0, 2], blur: 16, spread: 0, color: shade };
    v.extreme_bg_color = p.bg;
    v.faint_bg_color = p.button;
    v.weak_text_color = Some(p.muted);
    v.hyperlink_color = accent;
    v.warn_fg_color = p.warn;
    v.selection.bg_fill = p.bg.lerp_to_gamma(accent, 0.42);
    v.selection.stroke = Stroke::new(1.0, p.text);
    v.handle_shape = style::HandleShape::Circle;
    v.text_cursor.stroke = Stroke::new(1.5, p.bg.lerp_to_gamma(accent, 0.8).lerp_to_gamma(p.text, 0.35));
    let set = |w: &mut style::WidgetVisuals, fill: Color32, stroke: Color32, text: Color32| {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0, stroke);
        w.fg_stroke = Stroke::new(1.0, text);
        w.corner_radius = 6.into();
        w.expansion = 0.0;
    };
    set(&mut v.widgets.noninteractive, p.raised, p.border, p.text);
    set(&mut v.widgets.inactive, p.button, Color32::TRANSPARENT, p.text);
    set(&mut v.widgets.hovered, p.hover, p.border_strong, p.text);
    set(&mut v.widgets.active, p.press, p.border_strong, p.text);
    set(&mut v.widgets.open, p.hover, p.border_strong, p.text);
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.spacing.button_padding = vec2(10.0, 5.0);
        s.spacing.item_spacing = vec2(6.0, 6.0);
        s.spacing.menu_margin = Margin::same(5);
        s.spacing.interact_size.y = 28.0;
        s.always_scroll_the_only_direction = true;
        for (style, id) in &mut s.text_styles {
            id.size = match style {
                TextStyle::Small => 11.5,
                TextStyle::Heading => 17.0,
                _ => 13.5,
            };
        }
    });
}

/// Makes the window's own title bar match the top bar (Windows 11; ignored before that).
pub fn color_caption(hwnd: isize, p: &Palette) {
    use windows_sys::Win32::Graphics::Dwm::*;
    let bgr = |c: Color32| u32::from_le_bytes([c.r(), c.g(), c.b(), 0]);
    for (attr, value) in [
        (DWMWA_USE_IMMERSIVE_DARK_MODE, p.dark as u32),
        (DWMWA_CAPTION_COLOR, bgr(p.bar)),
        (DWMWA_TEXT_COLOR, bgr(p.muted)),
    ] {
        unsafe { DwmSetWindowAttribute(hwnd as _, attr as u32, &value as *const u32 as _, 4) };
    }
}

/// Icons from the font Windows itself uses.
pub fn icon(c: char) -> RichText {
    RichText::new(c).family(FontFamily::Name("icons".into())).size(15.0)
}

pub mod icons {
    pub const OPEN: char = '\u{e838}';
    pub const NEW: char = '\u{e710}';
    pub const CAMERA: char = '\u{e722}';
    pub const MORE: char = '\u{e712}';
    pub const CLOSE: char = '\u{e711}';
    pub const UP: char = '\u{e70e}';
    pub const DOWN: char = '\u{e70d}';
    pub const SELECT: char = '\u{ef20}';
    pub const BRUSH: char = '\u{e771}';
    pub const ERASER: char = '\u{e75c}';
    pub const PICKER: char = '\u{ef3c}';
    pub const TEXT: char = '\u{e8d2}';
    pub const RECT: char = '\u{e739}';
    pub const ELLIPSE: char = '\u{ea3a}';
    pub const FILL: char = '\u{eb42}';
    pub const CROP: char = '\u{e7a8}';
    pub const ROTATE: char = '\u{e7ad}';
    pub const UNDO: char = '\u{e7a7}';
    pub const REDO: char = '\u{e7a6}';
    pub const CHECK: char = '\u{e73e}';
    pub const COPY: char = '\u{e8c8}';
    pub const CUT: char = '\u{e8c6}';
    pub const PASTE: char = '\u{e77f}';
    pub const SAVE: char = '\u{e74e}';
    pub const SAVE_AS: char = '\u{e792}';
    pub const RECENT: char = '\u{e81c}';
    pub const FIND: char = '\u{e721}';
    pub const REPLACE: char = '\u{e8ab}';
    pub const SETTINGS: char = '\u{e713}';
    pub const DOCUMENT: char = '\u{e8a5}';
    pub const PICTURE: char = '\u{e8b9}';
    pub const SCREEN: char = '\u{e7f4}';
    pub const SCREENS: char = '\u{e8a9}';
    pub const UPDATE: char = '\u{e895}';
    pub const FIT: char = '\u{e9a6}';
    pub const ZOOM_IN: char = '\u{e8a3}';
    pub const ZOOM_OUT: char = '\u{e71f}';

    /// For a file in a list.
    pub fn of(path: &std::path::Path) -> char {
        if crate::picture::is_picture(path) { PICTURE } else { DOCUMENT }
    }
}

fn load_font(file: &str) -> Option<FontData> {
    let windows = std::env::var_os("WINDIR").unwrap_or("C:\\Windows".into());
    let mut data = FontData::from_owned(std::fs::read(std::path::Path::new(&windows).join("Fonts").join(file)).ok()?);
    data.tweak.coords = VariationCoords::new([(b"wght", 350.0)]); // light on dark looks bolder than it is; static fonts ignore this
    Some(data)
}

/// Adds a Windows font while running. Usable from the next frame on.
pub fn add_font(ctx: &Context, family: FontFamily, file: &str) {
    if let Some(data) = load_font(file).or_else(|| load_font("segoeui.ttf")) {
        let families = vec![epaint::text::InsertFontFamily { family, priority: epaint::text::FontPriority::Highest }];
        ctx.add_font(epaint::text::FontInsert::new(file, data, families));
    }
}

/// Uses the fonts Windows ships, so none have to be bundled. Characters they lack come
/// from eframe's system font fallback.
pub fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::empty();
    let mut add = |family: FontFamily, files: &[&str]| {
        for name in files {
            if !fonts.font_data.contains_key(*name) {
                let Some(data) = load_font(name) else { continue };
                fonts.font_data.insert(name.to_string(), Arc::new(data));
            }
            fonts.families.entry(family.clone()).or_default().push(name.to_string());
        }
    };
    add(FontFamily::Proportional, &["segoeui.ttf", "seguisym.ttf"]);
    add(FontFamily::Monospace, &["CascadiaMono.ttf", "consola.ttf", "segoeui.ttf", "seguisym.ttf"]);
    add(FontFamily::Name("icons".into()), &["SegoeIcons.ttf", "segmdl2.ttf", "segoeui.ttf"]);
    ctx.set_fonts(fonts);
}
