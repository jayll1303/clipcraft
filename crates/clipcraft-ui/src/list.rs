//! The list layout: one row per entry with a leading icon, tag, swatch or
//! thumbnail, the title, and the Alt+N hint at the end.

use clipcraft_core::Entry;
use egui::{Align, CornerRadius, FontId, Layout, Popup, Rect, RichText, Sense, Shadow, Stroke, StrokeKind, Ui, UiBuilder, Vec2};

use crate::theme::{Leading, Look, Selection};
use crate::widgets::{Icon, Kind, details, entry_color, icon_button, key_hint, paint_cover, title};
use crate::{QUICK_KEYS, Shared, entry_menu};

const LEADING_SLOT: f32 = 32.0;
const TILE_SIZE: f32 = 42.0;
const TAG_WIDTH: f32 = 64.0;

pub(crate) fn show(ui: &mut Ui, s: &mut Shared<'_, '_>, visible: &[&Entry]) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = s.look.row_gap;
        if s.look.row_cards {
            // Room for the selected card's glow.
            ui.add_space(4.0);
        }
        for (index, entry) in visible.iter().enumerate() {
            row(ui, s, index, entry);
        }
    });
}

/// The state of one row while it is painted.
struct RowState {
    index: usize,
    kind: Kind,
    selected: bool,
    hovered: bool,
    /// The row is painted in `selected_fill`, so its text uses `selected_text`.
    inverted: bool,
}

fn row(ui: &mut Ui, s: &mut Shared<'_, '_>, index: usize, entry: &Entry) {
    let look = s.look;
    let kind = Kind::of(entry);
    let thumbnail = kind == Kind::Image && look.row_thumbnails;
    let height = if thumbnail { look.image_row_height } else { look.row_height };
    let width = ui.available_width() - if look.row_cards { 4.0 } else { 0.0 };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    s.respond(index, entry, &response);
    if !ui.is_rect_visible(rect) {
        return;
    }
    let selected = index == s.selected;
    let state = RowState {
        index,
        kind,
        selected,
        hovered: ui.rect_contains_pointer(rect),
        inverted: selected && look.selection == Selection::Solid,
    };
    background(ui, &look, rect, &state);

    let inner = rect.shrink2(Vec2::new(if look.row_cards { 12.0 } else { 14.0 }, 0.0));
    let mut row_ui = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)));
    row_ui.spacing_mut().item_spacing.x = 16.0;
    leading(&mut row_ui, s, entry, &state, thumbnail);
    row_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        trailing(ui, s, entry, &state);
        ui.add_space(8.0);
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            let color = if state.inverted { look.selected_text } else { look.text };
            let text = RichText::new(title(entry, 240)).font(title_font(&look, kind)).color(color);
            ui.add(egui::Label::new(text).truncate().selectable(false));
        });
    });
    response.on_hover_text_at_pointer(details(entry));
}

fn title_font(look: &Look, kind: Kind) -> FontId {
    if look.mono_ui || (kind == Kind::Code && look.mono_code) {
        FontId::monospace(look.title_size - 0.5)
    } else {
        look.font(look.title_size)
    }
}

fn background(ui: &Ui, look: &Look, rect: Rect, state: &RowState) {
    let painter = ui.painter();
    let radius = CornerRadius::same(look.row_radius);
    if look.row_cards {
        let (fill, border) = if state.selected {
            let glow = Shadow { offset: [0, 4], blur: 18, spread: 0, color: look.accent.gamma_multiply(0.28) };
            painter.add(glow.as_shape(rect, radius));
            (look.row_selected, Stroke::new(1.5, look.accent.gamma_multiply(0.55)))
        } else if state.hovered {
            (look.row_hover, Stroke::new(1.0, look.card_border))
        } else {
            (look.card_fill, Stroke::new(1.0, look.card_border))
        };
        painter.rect(rect, radius, fill, border, StrokeKind::Inside);
        return;
    }
    if look.row_dividers {
        let y = rect.bottom() + look.row_gap / 2.0;
        painter.hline(rect.x_range(), y, Stroke::new(1.0, look.divider));
    }
    if !state.selected {
        if state.hovered {
            painter.rect_filled(rect, radius, look.row_hover);
        }
        return;
    }
    match look.selection {
        Selection::Bar => {
            painter.rect_filled(rect, radius, look.row_selected);
            let inset = (rect.height() * 0.18).round();
            let bar = Rect::from_min_max(
                egui::pos2(rect.left(), rect.top() + inset),
                egui::pos2(rect.left() + 3.5, rect.bottom() - inset),
            );
            painter.rect_filled(bar, CornerRadius::same(2), look.accent);
        }
        Selection::Outline => {
            painter.rect(rect, radius, look.row_selected, Stroke::new(1.5, look.accent), StrokeKind::Inside);
        }
        Selection::Solid => {
            painter.rect_filled(rect, radius, look.selected_fill);
        }
    }
}

/// The thumbnail, swatch, icon or tag at the start of the row.
fn leading(ui: &mut Ui, s: &mut Shared<'_, '_>, entry: &Entry, state: &RowState, thumbnail: bool) {
    let look = s.look;
    if thumbnail {
        let (rect, _) = ui.allocate_exact_size(look.thumbnail, Sense::hover());
        let radius = look.row_radius.clamp(4, 10);
        match s.thumbnail(ui, entry.id) {
            Some(texture) => paint_cover(ui, rect, &texture, radius),
            None => {
                ui.painter().rect_filled(rect, CornerRadius::same(radius), look.row_hover);
            }
        }
        return;
    }
    let ink = if state.inverted { look.selected_text } else { look.text };
    match look.leading {
        Leading::Tags => {
            let (slot, _) = ui.allocate_exact_size(Vec2::new(TAG_WIDTH, look.row_height), Sense::hover());
            let tag = state.kind.tag(entry.pinned);
            let font = FontId::monospace(look.title_size);
            ui.painter().text(slot.left_center(), egui::Align2::LEFT_CENTER, tag, font, ink);
        }
        Leading::Tiles => tile(ui, entry, state.kind),
        Leading::Colored => colored_icon(ui, entry, state.kind),
        Leading::Outline | Leading::OutlineOnly => {
            let (slot, _) = ui.allocate_exact_size(Vec2::splat(LEADING_SLOT), Sense::hover());
            match entry_color(entry) {
                Some(fill) if look.leading == Leading::Outline => {
                    let swatch = Rect::from_center_size(slot.center(), Vec2::splat(28.0));
                    ui.painter().rect(swatch, CornerRadius::same(6), fill, Stroke::new(1.0, look.divider), StrokeKind::Inside);
                }
                // The OLED concept shows a console for commands.
                _ if state.kind == Kind::Code && look.leading == Leading::OutlineOnly => {
                    Icon::Terminal.paint(ui, slot, 21.0, ink);
                }
                _ => state.kind.icon().paint(ui, slot, 21.0, ink),
            }
        }
    }
}

/// A white icon on a rounded tile in the kind's colour, like an app icon.
fn tile(ui: &mut Ui, entry: &Entry, kind: Kind) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(TILE_SIZE), Sense::hover());
    let radius = CornerRadius::same(11);
    let fill = entry_color(entry).unwrap_or_else(|| kind.tile());
    let shadow = Shadow { offset: [0, 2], blur: 6, spread: 0, color: fill.gamma_multiply(0.35) };
    ui.painter().add(shadow.as_shape(rect, radius));
    ui.painter().rect_filled(rect, radius, fill);
    if kind != Kind::Color {
        let icon = if kind == Kind::Code { Icon::Terminal } else { kind.icon() };
        icon.paint(ui, rect, 20.0, egui::Color32::WHITE);
    }
}

/// An icon in the kind's colour; commands get a dark console tile and
/// colours an eyedropper in their own colour.
fn colored_icon(ui: &mut Ui, entry: &Entry, kind: Kind) {
    let (slot, _) = ui.allocate_exact_size(Vec2::splat(LEADING_SLOT), Sense::hover());
    if kind == Kind::Code {
        let console = Rect::from_center_size(slot.center(), Vec2::new(30.0, 26.0));
        ui.painter().rect_filled(console, CornerRadius::same(5), kind.tint());
        Icon::Terminal.paint(ui, console, 15.0, egui::Color32::WHITE);
        return;
    }
    let color = entry_color(entry).unwrap_or_else(|| kind.tint());
    kind.icon().paint(ui, slot, 23.0, color);
}

/// Right to left: the Alt+N hint, then the pin and ⋯ buttons on the
/// selected or hovered row, or a pin mark on a pinned one.
fn trailing(ui: &mut Ui, s: &mut Shared<'_, '_>, entry: &Entry, state: &RowState) {
    let look = s.look;
    if state.index < QUICK_KEYS.len() {
        key_hint(ui, &look, &format!("Alt {}", state.index + 1), state.inverted);
    }
    let ink = if state.inverted { look.selected_text } else { look.text };
    if look.hover_actions && (state.selected || state.hovered) {
        ui.add_space(4.0);
        let more = ui.add(icon_button(Icon::More, 14.0, ink)).on_hover_text("More");
        let (actions, renaming) = (&mut *s.actions, &mut *s.renaming);
        Popup::menu(&more).show(|ui| entry_menu(ui, entry, actions, renaming));
        let (icon, color, tip) =
            if entry.pinned { (Icon::Pinned, look.accent, "Unpin (Ctrl+P)") } else { (Icon::Pin, ink, "Pin (Ctrl+P)") };
        if ui.add(icon_button(icon, 15.0, color)).on_hover_text(tip).clicked() {
            s.actions.push(crate::PanelAction::TogglePin(entry.id));
        }
    } else if entry.pinned && look.leading != Leading::Tags {
        let color = if state.inverted { look.selected_text } else { look.accent };
        ui.add_space(6.0);
        ui.label(Icon::Pinned.text(15.0).color(color));
    }
}
