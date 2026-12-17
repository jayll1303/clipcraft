//! ClipCraft's look: Segoe UI text and Segoe Fluent icons on a deep navy
//! (or soft white) panel with an indigo accent, following the system light or
//! dark theme. On systems without those fonts egui's own fonts and plain
//! glyphs are used instead.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, RichText, Stroke,
    Theme, Ui, Vec2, Visuals,
};

const ICON_FAMILY: &str = "fluent-icons";
/// Whether the Fluent icon font was found; otherwise icons use plain glyphs.
static ICONS_LOADED: AtomicBool = AtomicBool::new(false);

/// Colours of one theme.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub window: Color32,
    pub window_border: Color32,
    pub divider: Color32,
    pub row_hover: Color32,
    pub row_selected: Color32,
    pub input: Color32,
    pub input_border: Color32,
    pub text: Color32,
    pub text_secondary: Color32,
    pub accent: Color32,
    pub keycap_border: Color32,
    pub danger: Color32,
    pub danger_fill: Color32,
}

pub const DARK: Palette = Palette {
    window: Color32::from_rgb(0x16, 0x19, 0x22),
    window_border: Color32::from_rgb(0x2E, 0x33, 0x40),
    divider: Color32::from_rgb(0x27, 0x2B, 0x37),
    row_hover: Color32::from_rgb(0x1E, 0x22, 0x2D),
    row_selected: Color32::from_rgb(0x25, 0x2A, 0x38),
    input: Color32::from_rgb(0x1A, 0x1E, 0x28),
    input_border: Color32::from_rgb(0x35, 0x3B, 0x49),
    text: Color32::from_rgb(0xE8, 0xEA, 0xF0),
    text_secondary: Color32::from_rgb(0x8B, 0x91, 0xA1),
    accent: Color32::from_rgb(0xA5, 0xB4, 0xFC),
    keycap_border: Color32::from_rgb(0x4A, 0x50, 0x60),
    danger: Color32::from_rgb(0xFC, 0xA5, 0xA5),
    danger_fill: Color32::from_rgb(0x3A, 0x22, 0x28),
};

pub const LIGHT: Palette = Palette {
    window: Color32::from_rgb(0xF7, 0xF8, 0xFB),
    window_border: Color32::from_rgb(0xD8, 0xDC, 0xE5),
    divider: Color32::from_rgb(0xE3, 0xE6, 0xEE),
    row_hover: Color32::from_rgb(0xEE, 0xF0, 0xF6),
    row_selected: Color32::from_rgb(0xE5, 0xE8, 0xF6),
    input: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    input_border: Color32::from_rgb(0xD0, 0xD5, 0xDF),
    text: Color32::from_rgb(0x1B, 0x1F, 0x2A),
    text_secondary: Color32::from_rgb(0x5D, 0x64, 0x75),
    accent: Color32::from_rgb(0x4F, 0x46, 0xE5),
    keycap_border: Color32::from_rgb(0xBF, 0xC5, 0xD1),
    danger: Color32::from_rgb(0xB4, 0x23, 0x18),
    danger_fill: Color32::from_rgb(0xFD, 0xEC, 0xEC),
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
    Link,
    Tag,
    Code,
    Text,
    Image,
}

impl Icon {
    fn glyph(self) -> (char, &'static str) {
        match self {
            Icon::Clipboard => ('\u{E77F}', "▤"),
            Icon::Search => ('\u{E721}', "⌕"),
            Icon::Pin => ('\u{E718}', "☆"),
            Icon::Pinned => ('\u{E840}', "★"),
            Icon::More => ('\u{E712}', "…"),
            Icon::Link => ('\u{E71B}', "↗"),
            Icon::Tag => ('\u{E8EC}', "#"),
            Icon::Code => ('\u{E943}', "</>"),
            Icon::Text => ('\u{E8E4}', "≡"),
            Icon::Image => ('\u{EB9F}', "▧"),
        }
    }

    pub fn text(self, size: f32) -> RichText {
        let (fluent, fallback) = self.glyph();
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
    if let Some(bytes) = read_font(&["segoeui.ttf"]) {
        fonts.font_data.insert("segoe-ui".into(), Arc::new(FontData::from_owned(bytes)));
        if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
            family.insert(0, "segoe-ui".into());
        }
    }
    if let Some(bytes) = read_font(&["CascadiaMono.ttf", "consola.ttf"]) {
        fonts.font_data.insert("code".into(), Arc::new(FontData::from_owned(bytes)));
        if let Some(family) = fonts.families.get_mut(&FontFamily::Monospace) {
            family.insert(0, "code".into());
        }
    }
    let icon_font = read_font(&["SegoeIcons.ttf", "segmdl2.ttf"]);
    ICONS_LOADED.store(icon_font.is_some(), Ordering::Relaxed);
    if let Some(bytes) = icon_font {
        fonts.font_data.insert(ICON_FAMILY.into(), Arc::new(FontData::from_owned(bytes)));
        fonts.families.insert(FontFamily::Name(ICON_FAMILY.into()), vec![ICON_FAMILY.into()]);
    }
    ctx.set_fonts(fonts);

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
            style.text_styles.insert(egui::TextStyle::Monospace, FontId::monospace(14.0));
        });
    }
}

fn visuals(theme: Theme, p: Palette) -> Visuals {
    let mut v = match theme {
        Theme::Dark => Visuals::dark(),
        Theme::Light => Visuals::light(),
    };
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = p.window;
    v.window_stroke = Stroke::new(1.0, p.window_border);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(10);
    v.extreme_bg_color = p.input;
    v.text_edit_bg_color = Some(p.input);
    v.faint_bg_color = p.row_hover;
    v.override_text_color = Some(p.text);
    v.weak_text_color = Some(p.text_secondary);
    v.hyperlink_color = p.accent;
    v.error_fg_color = p.danger;
    v.selection.bg_fill = p.accent.gamma_multiply(0.4);
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.text_cursor.stroke = Stroke::new(1.5, p.text);
    for widget in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        widget.corner_radius = CornerRadius::same(6);
        widget.expansion = 0.0;
        widget.fg_stroke = Stroke::new(1.0, p.text);
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.divider);
    v.widgets.inactive.weak_bg_fill = p.row_hover;
    v.widgets.inactive.bg_fill = p.row_hover;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.hovered.weak_bg_fill = p.row_selected;
    v.widgets.hovered.bg_fill = p.row_selected;
    v.widgets.hovered.bg_stroke = Stroke::NONE;
    v.widgets.active.weak_bg_fill = p.row_selected;
    v.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.open.weak_bg_fill = p.row_selected;
    v
}

/// Reads the first font found in the Windows font folder.
fn read_font(names: &[&str]) -> Option<Vec<u8>> {
    let dir = std::env::var_os("WINDIR").map(|w| std::path::PathBuf::from(w).join("Fonts"))?;
    names.iter().find_map(|name| std::fs::read(dir.join(name)).ok())
}
