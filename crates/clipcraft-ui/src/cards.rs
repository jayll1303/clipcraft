//! The card layouts: two columns of cards (Neo-brutalism, Paper) and a shelf
//! of tall cards that scrolls sideways (Shelf). Each card is coloured by
//! what it holds and shows its Alt+N hint in a corner.

use std::sync::Arc;

use clipcraft_core::Entry;
use egui::{
    Align2, Color32, CornerRadius, FontId, Galley, Pos2, Rect, Sense, Shadow, Stroke, StrokeKind, Ui, Vec2,
    text::LayoutJob,
};

use crate::theme::{CardStyle, Look};
use crate::widgets::{BADGE, Icon, Kind, entry_color, key_size, paint_badge, paint_cover, paint_key, readable_on};
use crate::{QUICK_KEYS, Shared};

const GRID_GAP: f32 = 16.0;
const SHELF_GAP: f32 = 14.0;
/// Offset of the Neo-brutalism hard shadow.
const HARD_SHADOW: f32 = 6.0;
/// Least room between a link and the Alt+N hint beside it.
const KEY_GAP: f32 = 8.0;

pub(crate) fn grid(ui: &mut Ui, s: &mut Shared<'_, '_>, visible: &[&Entry]) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let shadow = if s.look.card == CardStyle::Brutal { HARD_SHADOW } else { 2.0 };
        let column = ((ui.available_width() - shadow - GRID_GAP) / 2.0).max(80.0);
        for (pair_index, pair) in visible.chunks(2).enumerate() {
            let has_image = pair.iter().any(|e| Kind::of(e) == Kind::Image);
            let height = if has_image { (column * 0.56).max(150.0) } else { (column * 0.40).max(112.0) };
            let (band, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height + shadow), Sense::hover());
            for (offset, entry) in pair.iter().enumerate() {
                let min = band.min + Vec2::new(offset as f32 * (column + GRID_GAP), 0.0);
                card(ui, s, pair_index * 2 + offset, entry, Rect::from_min_size(min, Vec2::new(column, height)));
            }
            ui.add_space(GRID_GAP);
        }
    });
}

pub(crate) fn shelf(ui: &mut Ui, s: &mut Shared<'_, '_>, visible: &[&Entry]) {
    egui::ScrollArea::horizontal().auto_shrink([false, false]).show(ui, |ui| {
        let height = (ui.available_height() - 6.0).max(120.0);
        let width = (height * 0.6).clamp(150.0, 240.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = SHELF_GAP;
            ui.add_space(3.0);
            for (index, entry) in visible.iter().enumerate() {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
                card(ui, s, index, entry, rect.shrink2(Vec2::new(0.0, 3.0)));
            }
        });
    });
}

/// What a card painter needs to know.
struct Card<'e> {
    entry: &'e Entry,
    kind: Kind,
    rect: Rect,
    index: usize,
    selected: bool,
    fill: Color32,
    ink: Color32,
}

fn card(ui: &mut Ui, s: &mut Shared<'_, '_>, index: usize, entry: &Entry, rect: Rect) {
    let response = ui.interact(rect, ui.scope_id().with(("card", entry.id)), Sense::click());
    s.respond(index, entry, &response);
    if !ui.is_rect_visible(rect.expand(HARD_SHADOW)) {
        return;
    }
    let look = s.look;
    let kind = Kind::of(entry);
    let fill = card_fill(&look, kind, entry);
    let ink = match kind {
        Kind::Color | Kind::Code => readable_on(fill),
        _ => look.text,
    };
    let card = Card { entry, kind, rect, index, selected: index == s.selected, fill, ink };
    frame(ui, &look, &card, response.hovered());
    match look.card {
        CardStyle::Brutal => brutal(ui, s, &card),
        CardStyle::Paper => paper(ui, s, &card),
        CardStyle::Shelf => shelf_card(ui, s, &card),
    }
    let hint = if has_key(s, index) { key(ui, &look, &card) } else { key_rect(&look, &card, Vec2::new(0.0, BADGE)) };
    if let Some(position) = s.stack.position(entry.id) {
        // Beside the Alt+N hint, on the side away from the card's edge.
        let side = if look.card == CardStyle::Shelf { hint.right() + 16.0 } else { hint.left() - 16.0 };
        paint_badge(ui, &look, Pos2::new(side, hint.center().y), position);
    }
    response.on_hover_text_at_pointer(s.details(entry));
}

fn card_fill(look: &Look, kind: Kind, entry: &Entry) -> Color32 {
    if let Some(color) = entry_color(entry) {
        return color;
    }
    let hex = match (look.card, kind) {
        (CardStyle::Brutal, Kind::Link) => 0x7CC8F8,
        (CardStyle::Brutal, Kind::Label) => 0xF990D2,
        (CardStyle::Brutal, Kind::Code) => 0xFFF06A,
        (CardStyle::Brutal, Kind::Text) => 0xDCC9F7,
        (CardStyle::Brutal, _) => 0xFFFFFF,
        (CardStyle::Paper, Kind::Label) => 0xFAEABF,
        (CardStyle::Paper, Kind::Code) => 0x2B2B2E,
        (CardStyle::Paper, _) => 0xFCF9F4,
        (CardStyle::Shelf, Kind::Label) => 0xEBDDFB,
        (CardStyle::Shelf, Kind::Code) => 0x3F0A55,
        (CardStyle::Shelf, _) => 0xFFFFFF,
    };
    let [_, r, g, b] = u32::to_be_bytes(hex);
    Color32::from_rgb(r, g, b)
}

/// The card's shadow, fill and border, with the selection ring.
fn frame(ui: &Ui, look: &Look, card: &Card<'_>, hovered: bool) {
    let painter = ui.painter();
    let rect = card.rect;
    match look.card {
        CardStyle::Brutal => {
            let lift = if hovered { Vec2::splat(-2.0) } else { Vec2::ZERO };
            let rect = rect.translate(lift);
            painter.rect_filled(rect.translate(Vec2::splat(HARD_SHADOW)), CornerRadius::ZERO, look.window_border);
            painter.rect(rect, CornerRadius::ZERO, card.fill, Stroke::new(3.0, look.window_border), StrokeKind::Inside);
            if card.selected {
                painter.rect_stroke(rect.shrink(3.0), CornerRadius::ZERO, Stroke::new(6.0, look.accent), StrokeKind::Inside);
            }
        }
        CardStyle::Paper | CardStyle::Shelf => {
            let radius = CornerRadius::same(if look.card == CardStyle::Paper { 12 } else { 18 });
            let shade = if look.card == CardStyle::Paper { Color32::from_black_alpha(34) } else { look.accent.gamma_multiply(0.22) };
            let shadow = Shadow { offset: [0, if hovered { 5 } else { 2 }], blur: if hovered { 16 } else { 10 }, spread: 0, color: shade };
            painter.add(shadow.as_shape(rect, radius));
            let border = if look.card == CardStyle::Paper { look.divider } else { Color32::from_white_alpha(200) };
            painter.rect(rect, radius, card.fill, Stroke::new(1.0, border), StrokeKind::Inside);
            if card.selected {
                let width = if look.card == CardStyle::Paper { 2.5 } else { 3.5 };
                painter.rect_stroke(rect, radius, Stroke::new(width, look.accent), StrokeKind::Outside);
            }
        }
    }
}

/// Where a key hint of this size goes: the corner the theme puts it in.
fn key_rect(look: &Look, card: &Card<'_>, size: Vec2) -> Rect {
    let inset = 10.0;
    let rect = card.rect;
    let min = match look.card {
        CardStyle::Brutal => Pos2::new(rect.right() - inset - size.x, rect.top() + inset),
        CardStyle::Paper => Pos2::new(rect.right() - inset - size.x, rect.bottom() - inset - size.y),
        CardStyle::Shelf => Pos2::new(rect.left() + 12.0, rect.top() + 12.0),
    };
    Rect::from_min_size(min, size)
}

/// Whether the card at `index` shows an Alt+N hint.
fn has_key(s: &Shared<'_, '_>, index: usize) -> bool {
    s.settings.quick_paste && index < QUICK_KEYS.len()
}

fn key_text(card: &Card<'_>) -> String {
    format!("Alt {}", card.index + 1)
}

/// Paints the Alt+N hint; returns where.
fn key(ui: &Ui, look: &Look, card: &Card<'_>) -> Rect {
    let text = key_text(card);
    let rect = key_rect(look, card, key_size(ui, look, &text));
    // On dark shelf cards the chip turns translucent with white text.
    if look.card == CardStyle::Shelf && card.ink == Color32::WHITE && card.kind != Kind::Image {
        ui.painter().rect_filled(rect, CornerRadius::same(10), Color32::from_white_alpha(46));
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, &text, look.font(13.5), Color32::WHITE);
        return rect;
    }
    paint_key(ui, look, rect, &text, false);
    rect
}

/// Wrapped text cut to `rows` lines with an ellipsis.
fn text_block(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32, rows: usize) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.trim().to_owned(), font, color, width.max(10.0));
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = !text.contains(' ');
    ui.painter().layout_job(job)
}

fn image(ui: &mut Ui, s: &mut Shared<'_, '_>, card: &Card<'_>, rect: Rect, radius: u8) {
    match s.thumbnail(ui, card.entry.id) {
        Some(texture) => paint_cover(ui, rect, &texture, radius),
        None => {
            ui.painter().rect_filled(rect, CornerRadius::same(radius), s.look.row_hover);
        }
    }
}

/// Loud flat cards: big icon, heavy text, image with a caption strip.
fn brutal(ui: &mut Ui, s: &mut Shared<'_, '_>, card: &Card<'_>) {
    let look = s.look;
    let inner = card.rect.shrink(16.0);
    let text = s.title(card.entry, 200);
    match card.kind {
        Kind::Image => {
            let photo = card.rect.shrink(9.0);
            let caption_height = 34.0;
            let picture = Rect::from_min_max(photo.min, Pos2::new(photo.right(), photo.bottom() - caption_height));
            image(ui, s, card, picture, 0);
            let caption = Rect::from_min_max(Pos2::new(photo.left(), picture.bottom()), photo.max);
            ui.painter().rect(caption, CornerRadius::ZERO, Color32::WHITE, Stroke::new(2.0, look.window_border), StrokeKind::Inside);
            ui.painter().rect_stroke(picture, CornerRadius::ZERO, Stroke::new(2.0, look.window_border), StrokeKind::Inside);
            let galley = text_block(ui, &text, look.bold(16.0), look.text, caption.width() - 20.0, 1);
            ui.painter().galley(Pos2::new(caption.left() + 10.0, caption.center().y - galley.size().y / 2.0), galley, look.text);
        }
        Kind::Color => {
            let galley = text_block(ui, &text, look.bold(30.0), card.ink, inner.width(), 1);
            ui.painter().galley(Pos2::new(inner.left(), inner.bottom() - galley.size().y), galley, card.ink);
        }
        Kind::Code => {
            let line = format!(">_ {}", card.entry.preview_line(120));
            let galley = text_block(ui, &line, FontId::monospace(19.0), card.ink, inner.width(), 2);
            ui.painter().galley(Pos2::new(inner.left(), inner.center().y - galley.size().y / 2.0 + 10.0), galley, card.ink);
        }
        Kind::Link | Kind::Label => {
            let icon = if card.kind == Kind::Link { Icon::Link } else { Icon::Pin };
            ui.painter().text(inner.left_top() + Vec2::new(0.0, 4.0), Align2::LEFT_TOP, icon.as_str(), icon.font(36.0), card.ink);
            let galley = text_block(ui, &text, look.bold(20.0), card.ink, inner.width(), 2);
            ui.painter().galley(Pos2::new(inner.left(), inner.bottom() - galley.size().y), galley, card.ink);
        }
        Kind::Text => {
            let icon = Rect::from_min_size(Pos2::new(inner.left(), inner.center().y - 20.0), Vec2::splat(40.0));
            Icon::Document.paint(ui, icon, 34.0, card.ink);
            let width = inner.width() - 56.0;
            let galley = text_block(ui, &text, look.bold(20.0), card.ink, width, 2);
            ui.painter().galley(Pos2::new(icon.right() + 14.0, inner.center().y - galley.size().y / 2.0 + 8.0), galley, card.ink);
        }
    }
}

/// Paper notes: full-bleed photos, a dark code card with a line number, and
/// handwriting on ruled lines.
fn paper(ui: &mut Ui, s: &mut Shared<'_, '_>, card: &Card<'_>) {
    let look = s.look;
    let inner = card.rect.shrink(22.0);
    let text = s.title(card.entry, 200);
    match card.kind {
        Kind::Image => image(ui, s, card, card.rect.shrink(1.0), 11),
        Kind::Color => {
            let galley = text_block(ui, &text, look.font(28.0), card.ink, inner.width(), 1);
            ui.painter().galley(Pos2::new(inner.left(), inner.center().y - galley.size().y / 2.0), galley, card.ink);
        }
        Kind::Code => {
            let mono = FontId::monospace(18.0);
            let gutter = Pos2::new(inner.left(), inner.center().y);
            let dim = Color32::from_gray(140);
            ui.painter().text(gutter, Align2::LEFT_CENTER, "1", mono.clone(), dim);
            ui.painter().vline(inner.left() + 24.0, (gutter.y - 16.0)..=(gutter.y + 16.0), Stroke::new(1.0, Color32::from_gray(80)));
            let line = card.entry.preview_line(120);
            let (word, rest) = line.split_once(' ').map_or((line.as_str(), ""), |(w, r)| (w, r));
            let mut job = LayoutJob::default();
            job.append(word, 0.0, egui::TextFormat::simple(mono.clone(), Color32::from_rgb(0xC6, 0x8C, 0xF2)));
            job.append(rest, 10.0, egui::TextFormat::simple(mono, Color32::from_gray(236)));
            job.wrap.max_width = inner.width() - 40.0;
            job.wrap.max_rows = 1;
            let galley = ui.painter().layout_job(job);
            ui.painter().galley(Pos2::new(inner.left() + 40.0, gutter.y - galley.size().y / 2.0), galley, card.ink);
        }
        Kind::Link => {
            let icon = Rect::from_center_size(Pos2::new(inner.center().x, inner.top() + inner.height() * 0.32), Vec2::splat(56.0));
            Icon::Link.paint(ui, icon, 46.0, card.ink);
            let mut galley = text_block(ui, &text, look.font(20.0), card.ink, inner.width(), 1);
            let mut rect = Align2::CENTER_TOP.anchor_size(Pos2::new(inner.center().x, icon.bottom() + 8.0), galley.size());
            let hint = key_rect(&look, card, key_size(ui, &look, &key_text(card)));
            if has_key(s, card.index) && rect.expand(KEY_GAP).intersects(hint) {
                // Left of the hint, and shorter if the link does not fit there.
                let right = hint.left() - KEY_GAP;
                galley = text_block(ui, &text, look.font(20.0), card.ink, right - inner.left(), 1);
                rect = Align2::RIGHT_TOP.anchor_size(Pos2::new(right, rect.top()), galley.size());
            }
            ui.painter().galley(rect.min, galley, card.ink);
        }
        Kind::Label => {
            let icon = Rect::from_min_size(Pos2::new(inner.left(), inner.center().y - 20.0), Vec2::splat(40.0));
            Icon::Pin.paint(ui, icon, 30.0, card.ink);
            let galley = text_block(ui, &text, look.font(24.0), card.ink, inner.width() - 56.0, 2);
            ui.painter().galley(Pos2::new(icon.right() + 14.0, inner.center().y - galley.size().y / 2.0), galley, card.ink);
        }
        Kind::Text => {
            // Taller page than the other cards' inner box: room for two lines.
            let page = Rect::from_min_max(card.rect.min + Vec2::new(22.0, 10.0), card.rect.max - Vec2::new(22.0, 34.0));
            handwriting(ui, &look, card, page, &text);
        }
    }
}

/// The note in Ink Free, each line on a ruled line. Text past the last ruled
/// line is cut with an ellipsis.
fn handwriting(ui: &Ui, look: &Look, card: &Card<'_>, inner: Rect, text: &str) {
    const LINE: f32 = 36.0;
    let rows = (inner.height() / LINE).floor().max(1.0) as usize;
    let mut format = egui::TextFormat::simple(Look::hand(22.0), card.ink);
    format.line_height = Some(LINE);
    let mut job = LayoutJob::single_section(text.trim().to_owned(), format);
    job.wrap.max_width = inner.width();
    job.wrap.max_rows = rows;
    let galley = ui.painter().layout_job(job);
    for row in 1..=rows {
        let y = inner.top() + LINE * row as f32;
        ui.painter().hline(inner.x_range(), y, Stroke::new(1.0, look.text_secondary.gamma_multiply(0.45)));
    }
    ui.painter().galley(Pos2::new(inner.left() + 4.0, inner.top() - 4.0), galley, card.ink);
}

/// Tall shelf cards: a photo filling the card, a big centred glyph, or the
/// text itself.
fn shelf_card(ui: &mut Ui, s: &mut Shared<'_, '_>, card: &Card<'_>) {
    let look = s.look;
    let inner = card.rect.shrink(18.0);
    let text = s.title(card.entry, 200);
    let bottom_text = |ui: &Ui, font: FontId, rows: usize| {
        let galley = text_block(ui, &text, font, card.ink, inner.width(), rows);
        ui.painter().galley(Pos2::new(inner.left(), inner.bottom() - galley.size().y), galley, card.ink);
    };
    let glyph = |ui: &Ui, icon: Icon| {
        let center = Pos2::new(inner.center().x, inner.top() + inner.height() * 0.42);
        ui.painter().text(center, Align2::CENTER_CENTER, icon.as_str(), icon.font(inner.width().min(110.0) * 0.62), card.ink);
    };
    match card.kind {
        Kind::Image => image(ui, s, card, card.rect, 18),
        Kind::Color => bottom_text(ui, look.bold(22.0), 1),
        Kind::Link => {
            glyph(ui, Icon::Link);
            bottom_text(ui, look.bold(19.0), 3);
        }
        Kind::Label => {
            glyph(ui, Icon::Pinned);
            bottom_text(ui, look.bold(20.0), 2);
        }
        Kind::Code => {
            let galley = text_block(ui, &card.entry.preview_line(160), FontId::monospace(19.0), card.ink, inner.width(), 4);
            ui.painter().galley(inner.center() - galley.size() / 2.0, galley, card.ink);
        }
        Kind::Text => {
            let top = Pos2::new(inner.left(), inner.top() + inner.height() * 0.3);
            let mut galley = text_block(ui, &text, look.font(21.0), card.ink, inner.width(), 5);
            // The paste stack's bar leaves less room at the smallest height.
            let room = inner.bottom() - top.y;
            if galley.size().y > room {
                let line = galley.size().y / galley.rows.len() as f32;
                let rows = ((room / line) as usize).max(1);
                galley = text_block(ui, &text, look.font(21.0), card.ink, inner.width(), rows);
            }
            ui.painter().galley(top, galley, card.ink);
        }
    }
}
