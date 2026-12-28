//! Pieces every layout shares: icons, what kind of entry a row shows, key
//! hints, and image textures cropped to fill their frame.

use std::collections::HashMap;
use std::sync::atomic::Ordering;

use clipcraft_core::{Entry, EntryKind, TextFlavor, text_flavor};
use egui::{
    Button, Color32, CornerRadius, FontFamily, FontId, Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Ui, Vec2, load::SizedTexture,
};

use crate::theme::{ICON_FAMILY, ICONS_LOADED, KeyStyle, Look};
use crate::{ImageDetail, ImageSource};

/// Longest side of the image shown in the preview pane.
const PREVIEW_SIZE: u32 = 1280;

/// Fluent icons with a plain-text stand-in for when the icon font is missing.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Icon {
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
    Palette,
    Terminal,
    Dropper,
    Document,
    Enter,
    Folder,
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
            Icon::Code => ('\u{0}', "</>"),
            Icon::Text => ('\u{E8E4}', "≡"),
            Icon::Image => ('\u{EB9F}', "▧"),
            Icon::Palette => ('\u{E790}', "◐"),
            Icon::Terminal => ('\u{E756}', ">_"),
            Icon::Dropper => ('\u{EF3C}', "●"),
            Icon::Document => ('\u{E8A5}', "▯"),
            Icon::Enter => ('\u{E751}', "⏎"),
            Icon::Folder => ('\u{E8B7}', "▣"),
        }
    }

    /// The icon font, or plain text for icons drawn as text such as `</>`.
    pub fn font(self, size: f32) -> FontId {
        if matches!(self, Icon::Code) {
            return FontId::proportional(size * 0.82);
        }
        if ICONS_LOADED.load(Ordering::Relaxed) {
            FontId::new(size, FontFamily::Name(ICON_FAMILY.into()))
        } else {
            FontId::proportional(size)
        }
    }

    pub fn as_str(self) -> String {
        let (fluent, fallback) = self.glyph();
        if fluent != '\u{0}' && ICONS_LOADED.load(Ordering::Relaxed) { fluent.to_string() } else { fallback.to_owned() }
    }

    pub fn text(self, size: f32) -> RichText {
        RichText::new(self.as_str()).font(self.font(size))
    }

    /// Paints the icon centred in `rect`.
    pub fn paint(self, ui: &Ui, rect: Rect, size: f32, color: Color32) {
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, self.as_str(), self.font(size), color);
    }
}

/// What an entry is, as the rows and cards show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Image,
    Color,
    Link,
    /// Text the user gave a label to.
    Label,
    Code,
    Text,
}

impl Kind {
    pub fn of(entry: &Entry) -> Kind {
        match entry.kind {
            EntryKind::Image => Kind::Image,
            EntryKind::Color if entry.color().is_some() => Kind::Color,
            _ if entry.label.is_some() => Kind::Label,
            _ => match text_flavor(&entry.text) {
                TextFlavor::Link => Kind::Link,
                TextFlavor::Code => Kind::Code,
                TextFlavor::Plain => Kind::Text,
            },
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Kind::Image => Icon::Image,
            Kind::Color => Icon::Dropper,
            Kind::Link => Icon::Link,
            Kind::Label => Icon::Tag,
            Kind::Code => Icon::Code,
            Kind::Text => Icon::Text,
        }
    }

    /// Three-letter tag for the terminal theme.
    pub fn tag(self, pinned: bool) -> &'static str {
        match self {
            Kind::Image => "IMG",
            Kind::Color => "HEX",
            Kind::Link => "URL",
            Kind::Label | Kind::Code | Kind::Text if pinned => "PIN",
            Kind::Label => "TAG",
            Kind::Code => "CMD",
            Kind::Text => "TXT",
        }
    }

    /// Colour of the kind's icon in themes with coloured icons.
    pub fn tint(self) -> Color32 {
        match self {
            Kind::Image => Color32::from_rgb(0x1F, 0x7A, 0xE0),
            Kind::Color => Color32::from_rgb(0xE9, 0x77, 0x52),
            Kind::Link => Color32::from_rgb(0x24, 0x29, 0x2F),
            Kind::Label => Color32::from_rgb(0x0F, 0x6C, 0xBD),
            Kind::Code => Color32::from_rgb(0x2B, 0x2D, 0x31),
            Kind::Text => Color32::from_rgb(0x2F, 0x80, 0xED),
        }
    }

    /// Fill of the kind's tile in themes with app-like tiles.
    pub fn tile(self) -> Color32 {
        match self {
            Kind::Image => Color32::from_rgb(0x2F, 0x8C, 0xF5),
            Kind::Color => Color32::from_rgb(0xE9, 0x77, 0x52),
            Kind::Link => Color32::from_rgb(0x24, 0x29, 0x2F),
            Kind::Label => Color32::from_rgb(0x1A, 0x7C, 0xF5),
            Kind::Code => Color32::from_rgb(0x23, 0x25, 0x2B),
            Kind::Text => Color32::from_rgb(0x8B, 0x5C, 0xF6),
        }
    }
}

/// An entry's colour as egui paints it.
pub(crate) fn entry_color(entry: &Entry) -> Option<Color32> {
    entry.color().map(|c| Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a))
}

/// Black or white, whichever reads better on `fill`.
pub(crate) fn readable_on(fill: Color32) -> Color32 {
    let [r, g, b, _] = fill.to_srgba_unmultiplied();
    let luma = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
    if luma > 150.0 { Color32::from_rgb(0x11, 0x11, 0x11) } else { Color32::WHITE }
}

/// The main text of a row or card: the label while it masks the entry,
/// else the content.
pub(crate) fn title(entry: &Entry, max_chars: usize, masked: bool) -> String {
    if masked && let Some(label) = &entry.label {
        return label.clone();
    }
    match (entry.kind, entry.image) {
        (EntryKind::Image, Some(image)) => format!("{} × {}", image.width, image.height),
        (EntryKind::Color, _) => entry.text.trim().to_uppercase(),
        _ => entry.preview_line(max_chars),
    }
}

/// What the tooltip shows besides the title. A masking label keeps the
/// content hidden here too.
pub(crate) fn details(entry: &Entry, masked: bool) -> String {
    let mut lines = Vec::new();
    if masked {
        lines.push("Label hides this text. Use Show original in its menu to see it.".to_owned());
    } else if entry.label.is_some() || entry.kind == EntryKind::Text {
        let preview: String = entry.text.lines().take(8).collect::<Vec<_>>().join("\n").chars().take(400).collect();
        if !preview.trim().is_empty() {
            lines.push(preview);
        }
    }
    lines.extend(meta(entry));
    lines.join("\n")
}

/// One line of facts about the entry: size, format, colour values.
pub(crate) fn meta(entry: &Entry) -> Option<String> {
    if let Some(color) = entry.color() {
        return Some(format!("{} · {} · {}", color.to_hex(), color.to_rgb_string(), color.to_hsl_string()));
    }
    if let Some(image) = entry.image {
        return Some(format!("{} × {} PNG · {}", image.width, image.height, human_bytes(image.bytes)));
    }
    let formatted = if entry.rich { " · formatted" } else { "" };
    (entry.kind == EntryKind::Text).then(|| format!("{} characters{formatted}", entry.text.chars().count()))
}

pub(crate) fn human_bytes(bytes: u64) -> String {
    match bytes {
        b if b >= 1024 * 1024 => format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)),
        b if b >= 1024 => format!("{} KB", b / 1024),
        b => format!("{b} B"),
    }
}

pub(crate) fn icon_button(icon: Icon, size: f32, color: Color32) -> Button<'static> {
    Button::new(icon.text(size).color(color)).frame_when_inactive(false).min_size(Vec2::splat(28.0))
}

/// The "Alt N" hint in the theme's key style.
pub(crate) fn key_hint(ui: &mut Ui, look: &Look, text: &str, on_selected: bool) {
    let rect = key_rect(ui, look, text);
    paint_key(ui, look, rect, text, on_selected);
}

/// Allocates room for a key hint without painting it.
pub(crate) fn key_rect(ui: &mut Ui, look: &Look, text: &str) -> Rect {
    let size = key_size(ui, look, text);
    ui.allocate_exact_size(size, Sense::hover()).0
}

pub(crate) fn key_size(ui: &Ui, look: &Look, text: &str) -> Vec2 {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), key_font(look), Color32::WHITE);
    galley.size() + key_padding(look) * 2.0
}

pub(crate) fn paint_key(ui: &Ui, look: &Look, rect: Rect, text: &str, on_selected: bool) {
    let color = if on_selected { look.selected_text } else { look.key_text };
    let (fill, stroke, radius) = match look.keys {
        KeyStyle::Outline => (Color32::TRANSPARENT, Stroke::new(1.0, look.key_border), 6),
        KeyStyle::Plain => (Color32::TRANSPARENT, Stroke::NONE, 0),
        KeyStyle::Pill => (look.key_fill, Stroke::new(1.0, look.key_border), 10),
        KeyStyle::Box => (look.key_fill, Stroke::new(2.0, look.key_border), 0),
    };
    ui.painter().rect(rect, CornerRadius::same(radius), fill, stroke, StrokeKind::Inside);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), key_font(look), color);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
}

fn key_font(look: &Look) -> FontId {
    match look.keys {
        KeyStyle::Plain => look.font(15.0),
        KeyStyle::Box => look.bold(14.0),
        _ => look.font(13.5),
    }
}

fn key_padding(look: &Look) -> Vec2 {
    match look.keys {
        KeyStyle::Plain => Vec2::new(2.0, 2.0),
        KeyStyle::Box => Vec2::new(8.0, 3.0),
        _ => Vec2::new(8.0, 3.0),
    }
}

/// The size of [`paint_badge`] for a position in the paste stack.
pub(crate) const BADGE: f32 = 22.0;

/// An entry's position in the paste stack, on a disc centred at `center`.
/// The ring keeps it apart from whatever it covers.
pub(crate) fn paint_badge(ui: &Ui, look: &Look, center: egui::Pos2, position: usize) {
    let text = position.to_string();
    let size = if text.len() > 2 { 10.0 } else { 12.5 };
    ui.painter().circle(center, BADGE / 2.0 - 1.0, look.accent, Stroke::new(2.0, look.window));
    ui.painter().text(center, egui::Align2::CENTER_CENTER, text, look.bold(size), look.on_accent);
}

/// A small rounded label such as "Paused".
pub(crate) fn pill(ui: &mut Ui, look: &Look, text: &str) {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), look.font(12.0), look.accent);
    let padding = Vec2::new(8.0, 3.0);
    let (rect, _) = ui.allocate_exact_size(galley.size() + padding * 2.0, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(10), look.accent.gamma_multiply(0.18));
    ui.painter().galley(rect.min + padding, galley, look.accent);
}

/// Paints the texture so it fills `rect`, cropping what does not fit.
pub(crate) fn paint_cover(ui: &Ui, rect: Rect, texture: &TextureHandle, radius: u8) {
    let size = texture.size_vec2();
    let (tex, frame) = (size.x / size.y.max(1.0), rect.width() / rect.height().max(1.0));
    let uv = if tex > frame {
        let w = frame / tex;
        Rect::from_min_max(egui::pos2((1.0 - w) / 2.0, 0.0), egui::pos2((1.0 + w) / 2.0, 1.0))
    } else {
        let h = tex / frame;
        Rect::from_min_max(egui::pos2(0.0, (1.0 - h) / 2.0), egui::pos2(1.0, (1.0 + h) / 2.0))
    };
    egui::Image::from_texture(SizedTexture::new(texture.id(), rect.size()))
        .uv(uv)
        .corner_radius(CornerRadius::same(radius))
        .paint_at(ui, rect);
}

/// Paints the texture whole, as large as fits in `bounds`, at its top.
pub(crate) fn paint_contain(ui: &Ui, bounds: Rect, texture: &TextureHandle, radius: u8) -> Rect {
    let size = texture.size_vec2();
    let scale = (bounds.width() / size.x).min(bounds.height() / size.y);
    let rect = Rect::from_center_size(egui::pos2(bounds.center().x, bounds.top() + size.y * scale / 2.0), size * scale);
    egui::Image::from_texture(SizedTexture::new(texture.id(), rect.size()))
        .corner_radius(CornerRadius::same(radius))
        .paint_at(ui, rect);
    rect
}

/// Image textures, loaded once per entry.
#[derive(Default)]
pub(crate) struct Images {
    /// Thumbnails, keyed by entry and whether they are greyscale.
    thumbnails: HashMap<(i64, bool), Option<TextureHandle>>,
    /// The full-size image of the entry in the preview pane.
    preview: Option<(i64, Option<TextureHandle>)>,
}

impl Images {
    pub fn thumbnail(&mut self, ui: &Ui, id: i64, gray: bool, source: ImageSource<'_>) -> Option<TextureHandle> {
        self.thumbnails
            .entry((id, gray))
            .or_insert_with(|| load(ui.ctx(), id, ImageDetail::Thumbnail, gray, source))
            .clone()
    }

    pub fn preview(&mut self, ui: &Ui, id: i64, source: ImageSource<'_>) -> Option<TextureHandle> {
        if self.preview.as_ref().is_none_or(|(cached, _)| *cached != id) {
            self.preview = Some((id, load(ui.ctx(), id, ImageDetail::Full, false, source)));
        }
        self.preview.as_ref().and_then(|(_, texture)| texture.clone())
    }

    /// Drops textures of entries no longer in the history.
    pub fn retain(&mut self, entries: &[Entry]) {
        self.thumbnails.retain(|(id, _), _| entries.iter().any(|e| e.id == *id));
        if self.preview.as_ref().is_some_and(|(id, _)| !entries.iter().any(|e| e.id == *id)) {
            self.preview = None;
        }
    }
}

fn load(ctx: &egui::Context, id: i64, detail: ImageDetail, gray: bool, source: ImageSource<'_>) -> Option<TextureHandle> {
    let png = source(id, detail)?;
    let mut decoded = image::load_from_memory(&png).ok()?;
    if detail == ImageDetail::Full && decoded.width().max(decoded.height()) > PREVIEW_SIZE {
        decoded = decoded.resize(PREVIEW_SIZE, PREVIEW_SIZE, image::imageops::FilterType::Triangle);
    }
    if gray {
        decoded = image::DynamicImage::ImageLumaA8(decoded.to_luma_alpha8());
    }
    let rgba = decoded.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    Some(ctx.load_texture(format!("clipcraft-image-{id}-{detail:?}-{gray}"), image, TextureOptions::LINEAR))
}

#[cfg(test)]
mod tests {
    use clipcraft_core::{Captured, Entry, EntryKind, ImageMeta};

    use super::{Kind, details, human_bytes, readable_on, title};

    fn entry(text: &str) -> Entry {
        Entry {
            id: 1,
            kind: Captured::Text(text.to_owned()).kind(),
            text: text.to_owned(),
            label: None,
            pinned: false,
            created_at: 0,
            used_at: 0,
            image: None,
            rich: false,
            image_text: String::new(),
        }
    }

    #[test]
    fn details_cover_what_the_row_hides() {
        assert_eq!(details(&entry("#FF6842"), false), "#FF6842 · rgb(255, 104, 66) · hsl(12, 100%, 63%)");
        assert_eq!(
            details(&entry("#FF684280"), false),
            "#FF684280 · rgba(255, 104, 66, 0.5) · hsla(12, 100%, 63%, 0.5)"
        );
        assert_eq!(details(&entry("hello"), false), "hello\n5 characters");
        let mut rich = entry("hello");
        rich.rich = true;
        assert_eq!(details(&rich, false), "hello\n5 characters · formatted");
        let mut image = entry("");
        image.kind = EntryKind::Image;
        image.image = Some(ImageMeta { width: 1920, height: 1080, bytes: 24 * 1024 });
        assert_eq!(details(&image, false), "1920 × 1080 PNG · 24 KB");
        assert_eq!(title(&image, 80, false), "1920 × 1080");
    }

    #[test]
    fn labels_mask_the_content_until_revealed() {
        let mut labelled = entry("sk-live-secret");
        labelled.label = Some("Stripe key".into());
        assert_eq!(title(&labelled, 80, true), "Stripe key");
        assert!(!details(&labelled, true).contains("sk-live"));
        assert_eq!(title(&labelled, 80, false), "sk-live-secret");
        assert!(details(&labelled, false).starts_with("sk-live-secret"));
    }

    #[test]
    fn kinds_follow_the_content() {
        assert_eq!(Kind::of(&entry("#e97752")), Kind::Color);
        assert_eq!(Kind::of(&entry("github.com/jayll1303")), Kind::Link);
        assert_eq!(Kind::of(&entry("git status")), Kind::Code);
        assert_eq!(Kind::of(&entry("Meet at 10 tomorrow")), Kind::Text);
        let mut labelled = entry("me@work.example");
        labelled.label = Some("Work email".into());
        assert_eq!(Kind::of(&labelled), Kind::Label);
        assert_eq!(Kind::Label.tag(true), "PIN");
        assert_eq!(Kind::Code.tag(false), "CMD");
    }

    #[test]
    fn text_on_colours_stays_readable() {
        assert_eq!(readable_on(egui::Color32::WHITE), egui::Color32::from_rgb(0x11, 0x11, 0x11));
        assert_eq!(readable_on(egui::Color32::from_rgb(0x3A, 0x0F, 0x57)), egui::Color32::WHITE);
    }

    #[test]
    fn formats_sizes() {
        assert_eq!(human_bytes(10), "10 B");
        assert_eq!(human_bytes(2048), "2 KB");
        assert_eq!(human_bytes(3 * 1024 * 1024 / 2), "1.5 MB");
    }
}
