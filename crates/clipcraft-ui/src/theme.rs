//! The Windows 11 (Fluent) look: Segoe UI text, Segoe Fluent icons, and light
//! and dark palettes that follow the system theme. On systems without those
//! fonts egui's own fonts and plain glyphs are used instead.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, RichText, Stroke,
    Theme, Ui, Vec2, Visuals,
};

const ICON_FAMILY: &str = "fluent-icons";
/// Whether the Fluent icon font was found; otherwise icons use plain glyphs.
static ICONS_LOADED: AtomicBool = AtomicBool::new(false);

/// Colours of one theme, named after the Fluent roles they play.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub window: Color32,
    pub window_border: Color32,
    pub card: Color32,
    pub card_hover: Color32,
    pub card_border: Color32,
    pub card_selected: Color32,
    pub input: Color32,
    pub text: Color32,
    pub text_secondary: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub chip: Color32,
    pub danger: Color32,
    pub danger_fill: Color32,
}

pub const DARK: Palette = Palette {
    window: Color32::from_rgb(0x20, 0x20, 0x20),
    window_border: Color32::from_rgb(0x3A, 0x3A, 0x3A),
    card: Color32::from_rgb(0x2B, 0x2B, 0x2B),
    card_hover: Color32::from_rgb(0x32, 0x32, 0x32),
    card_border: Color32::from_rgb(0x36, 0x36, 0x36),
    card_selected: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    input: Color32::from_rgb(0x1A, 0x1A, 0x1A),
    text: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    text_secondary: Color32::from_rgb(0xA8, 0xA8, 0xA8),
    accent: Color32::from_rgb(0x4C, 0xC2, 0xFF),
    on_accent: Color32::from_rgb(0x00, 0x00, 0x00),
    chip: Color32::from_rgb(0x3B, 0x3B, 0x3B),
    danger: Color32::from_rgb(0xFF, 0x99, 0xA4),
    danger_fill: Color32::from_rgb(0x44, 0x27, 0x26),
};

pub const LIGHT: Palette = Palette {
    window: Color32::from_rgb(0xF3, 0xF3, 0xF3),
    window_border: Color32::from_rgb(0xD5, 0xD5, 0xD5),
    card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    card_hover: Color32::from_rgb(0xF9, 0xF9, 0xF9),
    card_border: Color32::from_rgb(0xE3, 0xE3, 0xE3),
    card_selected: Color32::from_rgb(0x1A, 0x1A, 0x1A),
    input: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    text: Color32::from_rgb(0x1A, 0x1A, 0x1A),
    text_secondary: Color32::from_rgb(0x5F, 0x5F, 0x5F),
    accent: Color32::from_rgb(0x00, 0x5F, 0xB8),
    on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    chip: Color32::from_rgb(0xEB, 0xEB, 0xEB),
    danger: Color32::from_rgb(0xC4, 0x2B, 0x1C),
    danger_fill: Color32::from_rgb(0xFD, 0xE7, 0xE9),
};

pub fn palette(ui: &Ui) -> Palette {
    if ui.visuals().dark_mode { DARK } else { LIGHT }
}

/// Fluent icons with a plain-text stand-in for when the icon font is missing.
#[derive(Debug, Clone, Copy)]
pub enum Icon {
    Clipboard,
    Search,
    Pin,
    Pinned,
    More,
    Close,
    Pause,
    Play,
    Delete,
    Edit,
    Paste,
}

impl Icon {
    fn glyph(self) -> (char, &'static str) {
        match self {
            Icon::Clipboard => ('\u{E77F}', "▤"),
            Icon::Search => ('\u{E721}', "⌕"),
            Icon::Pin => ('\u{E718}', "☆"),
            Icon::Pinned => ('\u{E840}', "★"),
            Icon::More => ('\u{E712}', "…"),
            Icon::Close => ('\u{E8BB}', "✕"),
            Icon::Pause => ('\u{E769}', "⏸"),
            Icon::Play => ('\u{E768}', "▶"),
            Icon::Delete => ('\u{E74D}', "🗑"),
            Icon::Edit => ('\u{E70F}', "✏"),
            Icon::Paste => ('\u{E77F}', "📋"),
        }
    }

    pub fn text(self, ui: &Ui, size: f32) -> RichText {
        let (fluent, fallback) = self.glyph();
        let _ = ui;
        if ICONS_LOADED.load(Ordering::Relaxed) {
            RichText::new(fluent.to_string()).font(FontId::new(size, FontFamily::Name(ICON_FAMILY.into())))
        } else {
            RichText::new(fallback).size(size)
        }
    }
}

/// Installs fonts and both theme styles. Call once at start-up.
pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let text_font = read_first(&["segoeui.ttf"]);
    if let Some(bytes) = text_font {
        fonts.font_data.insert("segoe-ui".into(), Arc::new(FontData::from_owned(bytes)));
        if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
            family.insert(0, "segoe-ui".into());
        }
    }
    let icon_font = read_first(&["SegoeIcons.ttf", "segmdl2.ttf"]);
    let icons_loaded = icon_font.is_some();
    if let Some(bytes) = icon_font {
        fonts.font_data.insert(ICON_FAMILY.into(), Arc::new(FontData::from_owned(bytes)));
        fonts.families.insert(FontFamily::Name(ICON_FAMILY.into()), vec![ICON_FAMILY.into()]);
    }
    ctx.set_fonts(fonts);
    ICONS_LOADED.store(icons_loaded, Ordering::Relaxed);

    for (theme, palette) in [(Theme::Dark, DARK), (Theme::Light, LIGHT)] {
        ctx.set_visuals_of(theme, visuals(theme, palette));
        ctx.style_mut_of(theme, |style| {
            style.spacing.item_spacing = Vec2::new(8.0, 8.0);
            style.spacing.button_padding = Vec2::new(10.0, 5.0);
            style.spacing.interact_size.y = 28.0;
            style.spacing.menu_margin = Margin::same(6);
            style.text_styles.insert(egui::TextStyle::Body, FontId::proportional(14.0));
            style.text_styles.insert(egui::TextStyle::Button, FontId::proportional(14.0));
            style.text_styles.insert(egui::TextStyle::Small, FontId::proportional(12.0));
        });
    }
}

fn visuals(theme: Theme, p: Palette) -> Visuals {
    let mut v = match theme {
        Theme::Dark => Visuals::dark(),
        Theme::Light => Visuals::light(),
    };
    let radius = CornerRadius::same(6);
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = p.card;
    v.window_stroke = Stroke::new(1.0, p.card_border);
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(8);
    v.extreme_bg_color = p.input;
    v.text_edit_bg_color = Some(p.input);
    v.faint_bg_color = p.chip;
    v.override_text_color = Some(p.text);
    v.weak_text_color = Some(p.text_secondary);
    v.hyperlink_color = p.accent;
    v.error_fg_color = p.danger;
    v.selection.bg_fill = p.accent.gamma_multiply(0.45);
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.text_cursor.stroke = Stroke::new(1.5, p.accent);
    for widget in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        widget.corner_radius = radius;
        widget.expansion = 0.0;
        widget.fg_stroke = Stroke::new(1.0, p.text);
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.card_border);
    v.widgets.inactive.weak_bg_fill = p.chip;
    v.widgets.inactive.bg_fill = p.chip;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.hovered.weak_bg_fill = p.card_hover;
    v.widgets.hovered.bg_fill = p.card_hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.card_border);
    v.widgets.active.weak_bg_fill = p.chip;
    v.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    v
}

/// Reads the first font found in the Windows font folder.
fn read_first(names: &[&str]) -> Option<Vec<u8>> {
    let dir = std::env::var_os("WINDIR").map(|w| std::path::PathBuf::from(w).join("Fonts"))?;
    names.iter().find_map(|name| std::fs::read(dir.join(name)).ok())
}
