//! The Studio theme's preview pane: the selected entry large, its title and
//! facts, and Pin and Paste buttons.

use clipcraft_core::Entry;
use egui::{Align2, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, text::LayoutJob};

use crate::widgets::{Icon, Kind, entry_color, meta, paint_contain, readable_on};
use crate::{PanelAction, Shared, icon_text};

const INFO_HEIGHT: f32 = 92.0;
const BUTTON_HEIGHT: f32 = 50.0;

pub(crate) fn show(ui: &mut Ui, s: &mut Shared<'_, '_>, entry: Option<&Entry>) {
    let Some(entry) = entry else { return };
    let area = ui.max_rect();
    let stage = Rect::from_min_max(area.min, egui::pos2(area.right(), area.bottom() - INFO_HEIGHT));
    let kind = Kind::of(entry);
    // The facts sit right under a wide image instead of at the bottom.
    let used = match kind {
        Kind::Image => image_stage(ui, s, stage, entry),
        Kind::Color => color_stage(ui, s, stage, entry),
        _ => text_stage(ui, s, stage, entry, kind),
    };
    let top = used.bottom().min(stage.bottom()) + 18.0;
    info(ui, s, Rect::from_min_max(egui::pos2(area.left(), top), egui::pos2(area.right(), top + INFO_HEIGHT)), entry);
}

fn image_stage(ui: &mut Ui, s: &mut Shared<'_, '_>, stage: Rect, entry: &Entry) -> Rect {
    match s.images.preview(ui, entry.id, &mut *s.source) {
        Some(texture) => paint_contain(ui, stage, &texture, 12),
        None => {
            ui.painter().rect_filled(stage, CornerRadius::same(12), s.look.input);
            stage
        }
    }
}

fn color_stage(ui: &Ui, s: &Shared<'_, '_>, stage: Rect, entry: &Entry) -> Rect {
    let fill = entry_color(entry).unwrap_or(s.look.input);
    ui.painter().rect(stage, CornerRadius::same(12), fill, Stroke::new(1.0, s.look.divider), StrokeKind::Inside);
    let text = s.title(entry, 40);
    ui.painter().text(stage.center(), Align2::CENTER_CENTER, text, s.look.bold(34.0), readable_on(fill));
    stage
}

fn text_stage(ui: &Ui, s: &Shared<'_, '_>, stage: Rect, entry: &Entry, kind: Kind) -> Rect {
    let look = &s.look;
    ui.painter().rect(stage, CornerRadius::same(12), look.input, Stroke::new(1.0, look.divider), StrokeKind::Inside);
    let inner = stage.shrink(18.0);
    let font = if kind == Kind::Code { egui::FontId::monospace(15.0) } else { look.font(16.0) };
    // A masking label keeps the content hidden in the preview too.
    let text: String = if s.masked(entry) {
        entry.label.clone().unwrap_or_default()
    } else {
        entry.text.chars().take(4000).collect()
    };
    let mut job = LayoutJob::simple(text, font, look.text, inner.width());
    job.wrap.max_rows = ((inner.height() / 22.0) as usize).max(1);
    job.wrap.break_anywhere = kind == Kind::Link;
    let galley = ui.painter().layout_job(job);
    ui.painter().with_clip_rect(inner).galley(inner.min, galley, look.text);
    stage
}

/// The title, its facts, and the Pin and Paste buttons.
fn info(ui: &mut Ui, s: &mut Shared<'_, '_>, area: Rect, entry: &Entry) {
    let look = s.look;
    let paste = Rect::from_min_size(egui::pos2(area.right() - 150.0, area.top() + 4.0), Vec2::new(150.0, BUTTON_HEIGHT));
    let pin = Rect::from_min_size(egui::pos2(paste.left() - 12.0 - 56.0, paste.top()), Vec2::new(56.0, BUTTON_HEIGHT));
    let text_width = (pin.left() - area.left() - 16.0).max(40.0);

    let heading = if entry.image.is_some() && entry.label.is_none() { "Image".to_owned() } else { s.title(entry, 120) };
    let mut job = LayoutJob::simple_singleline(heading, look.bold(22.0), look.text);
    job.wrap.max_width = text_width;
    job.wrap.max_rows = 1;
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(area.min, galley, look.text);
    let facts = match entry.image {
        Some(image) => Some(format!("{} × {}     PNG", image.width, image.height)),
        None => meta(entry),
    };
    if let Some(facts) = facts {
        let mut job = LayoutJob::simple_singleline(facts, look.font(15.0), look.text_secondary);
        job.wrap.max_width = text_width;
        job.wrap.max_rows = 1;
        let galley = ui.painter().layout_job(job);
        ui.painter().galley(area.min + Vec2::new(0.0, 36.0), galley, look.text_secondary);
    }

    let pin_response = ui.interact(pin, ui.scope_id().with(("preview-pin", entry.id)), Sense::click());
    let pin_fill = if pin_response.hovered() { look.row_hover } else { egui::Color32::TRANSPARENT };
    ui.painter().rect(pin, CornerRadius::same(8), pin_fill, Stroke::new(1.0, look.input_border), StrokeKind::Inside);
    let (pin_icon, pin_color) = if entry.pinned { (Icon::Pinned, look.accent) } else { (Icon::Pin, look.text) };
    pin_icon.paint(ui, pin, 20.0, pin_color);
    if pin_response.on_hover_text(if entry.pinned { "Unpin (Ctrl+P)" } else { "Pin (Ctrl+P)" }).clicked() {
        s.actions.push(PanelAction::TogglePin(entry.id));
    }

    let paste_response = ui.interact(paste, ui.scope_id().with(("preview-paste", entry.id)), Sense::click());
    let paste_fill = if paste_response.hovered() { look.accent.gamma_multiply(0.85) } else { look.accent };
    ui.painter().rect_filled(paste, CornerRadius::same(8), paste_fill);
    let mut job = icon_text(None, "Paste", look.bold(18.0), look.on_accent);
    job.append(&Icon::Enter.as_str(), 10.0, egui::TextFormat::simple(Icon::Enter.font(16.0), look.on_accent));
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(paste.center() - galley.size() / 2.0, galley, look.on_accent);
    if paste_response.on_hover_text("Paste (Enter)").clicked() {
        s.actions.push(PanelAction::Paste(entry.id));
    }
}
