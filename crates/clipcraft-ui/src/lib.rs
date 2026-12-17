//! The ClipCraft history panel, styled like the Windows 11 clipboard panel:
//! a borderless rounded window with a search box, kind tabs and a list of
//! cards. The panel only reports what the user asked for as [`PanelAction`]s;
//! the app applies them to the store and the clipboard.

pub mod theme;

use std::collections::HashMap;

use clipcraft_core::{Entry, EntryKind, Tab, filter_entries};
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Button, Color32, CornerRadius, CursorIcon, FontId, Frame, Key, Layout, Margin, Modifiers, Popup, Rect,
    ResizeDirection, RichText, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, UiBuilder, Vec2,
    ViewportCommand, load::SizedTexture,
};
pub use theme::install as install_theme;
use theme::{Icon, Palette, palette};

const QUICK_KEYS: [Key; 9] =
    [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
const WINDOW_PADDING: f32 = 12.0;
const FOOTER_HEIGHT: f32 = 26.0;
const TEXT_PREVIEW_ROWS: usize = 3;
const THUMBNAIL_MAX: Vec2 = Vec2::new(200.0, 112.0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelAction {
    Paste(i64),
    TogglePin(i64),
    SetLabel(i64, String),
    Delete(i64),
    ClearUnpinned,
    SetPaused(bool),
    Hide,
}

/// Loads the PNG thumbnail of an image entry.
pub type ThumbnailSource<'a> = &'a mut dyn FnMut(i64) -> Option<Vec<u8>>;

#[derive(Default)]
pub struct HistoryPanel {
    query: String,
    tab: Tab,
    selected: usize,
    scroll_to_selected: bool,
    focus_search: bool,
    /// The entry being labelled and the label typed so far.
    renaming: Option<(i64, String)>,
    /// A problem to show above the list, such as a failed paste.
    status: Option<String>,
    /// How the window is opened, e.g. "Ctrl+Alt+V", for the footer.
    shortcut: Option<String>,
    thumbnails: HashMap<i64, Option<TextureHandle>>,
}

impl HistoryPanel {
    /// Prepares the panel for being shown again: search focused, first row
    /// selected.
    pub fn reset_for_show(&mut self) {
        self.query.clear();
        self.selected = 0;
        self.renaming = None;
        self.focus_search = true;
        self.scroll_to_selected = true;
    }

    pub fn set_status(&mut self, status: Option<String>) {
        self.status = status;
    }

    pub fn set_shortcut(&mut self, shortcut: Option<String>) {
        self.shortcut = shortcut;
    }

    /// Drops cached thumbnails of entries no longer in the history.
    pub fn retain_thumbnails(&mut self, entries: &[Entry]) {
        self.thumbnails.retain(|id, _| entries.iter().any(|e| e.id == *id));
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        entries: &[Entry],
        paused: bool,
        thumbnails: ThumbnailSource<'_>,
    ) -> Vec<PanelAction> {
        let mut actions = Vec::new();
        let visible = filter_entries(entries, self.tab, &self.query);
        self.selected = self.selected.min(visible.len().saturating_sub(1));
        let selected_id = visible.get(self.selected).map(|e| e.id);
        if self.renaming.is_some() {
            self.rename_keys(ui, &mut actions);
        } else {
            self.list_keys(ui, &visible, selected_id, &mut actions);
        }

        let p = palette(ui);
        let window = ui.max_rect();
        ui.painter().rect(window, CornerRadius::same(8), p.window, Stroke::new(1.0, p.window_border), StrokeKind::Inside);
        let content = UiBuilder::new().max_rect(window.shrink(WINDOW_PADDING)).layout(Layout::top_down(Align::Min));
        ui.scope_builder(content, |ui| {
            header(ui, p, paused, &mut actions);
            self.search(ui, p);
            self.tabs(ui, p, visible.len());
            self.status_bar(ui, p);
            self.rename_bar(ui, p);
            let list_height = (ui.available_height() - FOOTER_HEIGHT).max(0.0);
            ui.allocate_ui(Vec2::new(ui.available_width(), list_height), |ui| {
                self.list(ui, p, &visible, thumbnails, &mut actions);
            });
            self.footer(ui, &mut actions);
        });
        resize_grip(ui, window, p);
        actions
    }

    fn list_keys(&mut self, ui: &mut Ui, visible: &[&Entry], selected: Option<i64>, actions: &mut Vec<PanelAction>) {
        ui.input_mut(|input| {
            if input.consume_key(Modifiers::NONE, Key::ArrowDown) && self.selected + 1 < visible.len() {
                self.selected += 1;
                self.scroll_to_selected = true;
            }
            if input.consume_key(Modifiers::NONE, Key::ArrowUp) && self.selected > 0 {
                self.selected -= 1;
                self.scroll_to_selected = true;
            }
            if input.consume_key(Modifiers::COMMAND, Key::Tab) {
                self.tab = self.tab.next();
                self.selected = 0;
            }
            if input.consume_key(Modifiers::NONE, Key::Escape) {
                if self.query.is_empty() {
                    actions.push(PanelAction::Hide);
                } else {
                    self.query.clear();
                }
            }
            for (index, key) in QUICK_KEYS.iter().enumerate() {
                if input.consume_key(Modifiers::ALT, *key)
                    && let Some(entry) = visible.get(index)
                {
                    actions.push(PanelAction::Paste(entry.id));
                }
            }
            let Some(id) = selected else { return };
            if input.consume_key(Modifiers::NONE, Key::Enter) {
                actions.push(PanelAction::Paste(id));
            }
            if input.consume_key(Modifiers::COMMAND, Key::P) {
                actions.push(PanelAction::TogglePin(id));
            }
            if input.consume_key(Modifiers::COMMAND, Key::Delete) {
                actions.push(PanelAction::Delete(id));
            }
            if input.consume_key(Modifiers::NONE, Key::F2) {
                let label = visible[self.selected].label.clone().unwrap_or_default();
                self.renaming = Some((id, label));
            }
        });
    }

    fn rename_keys(&mut self, ui: &mut Ui, actions: &mut Vec<PanelAction>) {
        let (enter, escape) = ui.input_mut(|input| {
            (input.consume_key(Modifiers::NONE, Key::Enter), input.consume_key(Modifiers::NONE, Key::Escape))
        });
        if enter && let Some((id, label)) = self.renaming.take() {
            actions.push(PanelAction::SetLabel(id, label));
        }
        if escape {
            self.renaming = None;
        }
        if enter || escape {
            self.focus_search = true;
        }
    }

    fn search(&mut self, ui: &mut Ui, p: Palette) {
        let before = self.query.clone();
        let frame = Frame::new()
            .fill(p.input)
            .stroke(Stroke::new(1.0, p.card_border))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(10, 7));
        let shown = frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(Icon::Search.text(ui, 14.0).color(p.text_secondary));
                ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text(RichText::new("Search clipboard").color(p.text_secondary))
                        .frame(Frame::NONE)
                        .desired_width(f32::INFINITY)
                        .font(FontId::proportional(15.0)),
                )
            })
            .inner
        });
        let edit = shown.inner;
        let nothing_focused = ui.memory(|m| m.focused().is_none());
        if self.focus_search || (self.renaming.is_none() && nothing_focused) {
            edit.request_focus();
            self.focus_search = false;
        }
        if edit.has_focus() {
            let rect = shown.response.rect;
            let y = rect.bottom() - 1.0;
            ui.painter().hline(rect.x_range().shrink(5.0), y, Stroke::new(2.0, p.accent));
        }
        if before != self.query {
            self.selected = 0;
            self.scroll_to_selected = true;
        }
    }

    fn tabs(&mut self, ui: &mut Ui, p: Palette, count: usize) {
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for tab in Tab::ALL {
                let selected = self.tab == tab;
                let (fill, color) = if selected { (p.accent, p.on_accent) } else { (Color32::TRANSPARENT, p.text) };
                let chip = Button::new(RichText::new(tab.title()).color(color).size(13.0))
                    .fill(fill)
                    .corner_radius(CornerRadius::same(14))
                    .min_size(Vec2::new(0.0, 28.0));
                if ui.add(chip).clicked() && !selected {
                    self.tab = tab;
                    self.selected = 0;
                    self.scroll_to_selected = true;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(format!("{count}")).color(p.text_secondary).size(12.0));
            });
        });
    }

    fn status_bar(&mut self, ui: &mut Ui, p: Palette) {
        let Some(status) = self.status.clone() else { return };
        let frame = Frame::new().fill(p.danger_fill).corner_radius(CornerRadius::same(6)).inner_margin(Margin::symmetric(10, 8));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let close = ui.add(icon_button(ui, Icon::Close, 11.0, p.danger));
                if close.on_hover_text("Dismiss").clicked() {
                    self.status = None;
                }
                ui.add(egui::Label::new(RichText::new(status).color(p.danger).size(12.5)).wrap());
            });
        });
    }

    fn rename_bar(&mut self, ui: &mut Ui, p: Palette) {
        let Some((_, label)) = &mut self.renaming else { return };
        let frame = Frame::new()
            .fill(p.input)
            .stroke(Stroke::new(1.0, p.accent))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(10, 7));
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(Icon::Edit.text(ui, 13.0).color(p.accent));
                let edit = egui::TextEdit::singleline(label)
                    .hint_text(RichText::new("Label · Enter to save · Esc to cancel").color(p.text_secondary))
                    .frame(Frame::NONE)
                    .desired_width(f32::INFINITY);
                ui.add(edit).request_focus();
            });
        });
    }

    fn list(
        &mut self,
        ui: &mut Ui,
        p: Palette,
        visible: &[&Entry],
        thumbnails: ThumbnailSource<'_>,
        actions: &mut Vec<PanelAction>,
    ) {
        if visible.is_empty() {
            empty_state(ui, p, &self.query);
            return;
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for (index, entry) in visible.iter().enumerate() {
                self.card(ui, p, index, entry, thumbnails, actions);
            }
        });
        self.scroll_to_selected = false;
    }

    fn card(
        &mut self,
        ui: &mut Ui,
        p: Palette,
        index: usize,
        entry: &Entry,
        thumbnails: ThumbnailSource<'_>,
        actions: &mut Vec<PanelAction>,
    ) {
        let selected = index == self.selected;
        let builder = UiBuilder::new().id_salt(("card", entry.id)).sense(Sense::click());
        let card = ui.scope_builder(builder, |ui| {
            let hovered = ui.response().hovered();
            let stroke = if selected { Stroke::new(2.0, p.card_selected) } else { Stroke::new(1.0, p.card_border) };
            let frame = Frame::new()
                .fill(if hovered { p.card_hover } else { p.card })
                .stroke(stroke)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin { left: 10, right: 40, top: 10, bottom: 10 });
            let rect = frame
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_top(|ui| {
                        number_badge(ui, p, index);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            if let Some(label) = &entry.label {
                                label_chip(ui, p, label);
                            }
                            self.card_body(ui, p, entry, thumbnails);
                        });
                    });
                })
                .response
                .rect;
            card_buttons(ui, p, rect, entry, actions, &mut self.renaming);
        });
        let response = card.response;
        if selected && self.scroll_to_selected {
            response.scroll_to_me(None);
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if response.clicked() {
            actions.push(PanelAction::Paste(entry.id));
        }
        response.context_menu(|ui| entry_menu(ui, entry, actions, &mut self.renaming));
    }

    fn card_body(&mut self, ui: &mut Ui, p: Palette, entry: &Entry, thumbnails: ThumbnailSource<'_>) {
        match (entry.kind, entry.image, entry.color()) {
            (EntryKind::Image, Some(image), _) => {
                let texture = self
                    .thumbnails
                    .entry(entry.id)
                    .or_insert_with(|| load_thumbnail(ui.ctx(), entry.id, thumbnails))
                    .clone();
                if let Some(texture) = texture {
                    let size = fit(texture.size_vec2(), THUMBNAIL_MAX.min(Vec2::new(ui.available_width(), f32::INFINITY)));
                    ui.add(
                        egui::Image::from_texture(SizedTexture::new(texture.id(), size))
                            .corner_radius(CornerRadius::same(4)),
                    );
                }
                let detail = format!("{} × {} · {}", image.width, image.height, human_bytes(image.bytes));
                ui.label(RichText::new(detail).color(p.text_secondary).size(12.0));
            }
            (EntryKind::Color, _, Some(color)) => {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                    let fill = Color32::from_rgba_unmultiplied(color.r, color.g, color.b, color.a);
                    ui.painter().rect(rect, CornerRadius::same(6), fill, Stroke::new(1.0, p.card_border), StrokeKind::Inside);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new(entry.text.trim()).size(15.0).strong());
                        let detail = format!("{} · {}", color.to_rgb_string(), color.to_hsl_string());
                        ui.label(RichText::new(detail).color(p.text_secondary).size(12.0));
                    });
                });
            }
            _ => {
                let mut job = LayoutJob::single_section(
                    text_preview(&entry.text),
                    TextFormat::simple(FontId::proportional(14.0), p.text),
                );
                job.wrap.max_width = ui.available_width();
                job.wrap.max_rows = TEXT_PREVIEW_ROWS;
                job.wrap.overflow_character = Some('…');
                ui.add(egui::Label::new(job).selectable(false));
            }
        }
    }

    fn footer(&mut self, ui: &mut Ui, actions: &mut Vec<PanelAction>) {
        let p = palette(ui);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let open = self.shortcut.as_deref().map(|s| format!("{s} open · ")).unwrap_or_default();
            let hint = format!("{open}Enter paste · Alt+1–9 · F2 label · Ctrl+P pin");
            ui.add(egui::Label::new(RichText::new(hint).color(p.text_secondary).size(11.5)).truncate());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let clear = Button::new(RichText::new("Clear all").size(12.0)).min_size(Vec2::new(0.0, 22.0));
                if ui.add(clear).on_hover_text("Remove everything except pinned items").clicked() {
                    actions.push(PanelAction::ClearUnpinned);
                }
            });
        });
    }
}

fn header(ui: &mut Ui, p: Palette, paused: bool, actions: &mut Vec<PanelAction>) {
    let (rect, drag) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click_and_drag());
    if drag.drag_started() {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    let mut header = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)));
    header.label(Icon::Clipboard.text(&header, 16.0).color(p.accent));
    header.label(RichText::new("Clipboard").size(18.0).strong());
    header.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if ui.add(icon_button(ui, Icon::Close, 12.0, p.text)).on_hover_text("Hide (Esc)").clicked() {
            actions.push(PanelAction::Hide);
        }
        let (icon, tip, color) = if paused {
            (Icon::Play, "Capture is paused. Click to resume.", p.accent)
        } else {
            (Icon::Pause, "Pause capture", p.text)
        };
        if ui.add(icon_button(ui, icon, 13.0, color)).on_hover_text(tip).clicked() {
            actions.push(PanelAction::SetPaused(!paused));
        }
        if paused {
            ui.label(RichText::new("Paused").color(p.accent).size(12.0));
        }
    });
}

fn icon_button(ui: &Ui, icon: Icon, size: f32, color: Color32) -> Button<'static> {
    Button::new(icon.text(ui, size).color(color)).frame_when_inactive(false).min_size(Vec2::splat(30.0))
}

fn number_badge(ui: &mut Ui, p: Palette, index: usize) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
    if index >= QUICK_KEYS.len() {
        return;
    }
    ui.painter().rect_filled(rect, CornerRadius::same(4), p.chip);
    let text = (index + 1).to_string();
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, FontId::proportional(11.0), p.text_secondary);
}

fn label_chip(ui: &mut Ui, p: Palette, label: &str) {
    Frame::new()
        .fill(p.accent.gamma_multiply(0.18))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(label).color(p.accent).size(12.0).strong()).truncate());
        });
}

/// The "more" menu at the card's top right and the pin at its bottom right,
/// as on the Windows clipboard panel.
fn card_buttons(
    ui: &mut Ui,
    p: Palette,
    card: Rect,
    entry: &Entry,
    actions: &mut Vec<PanelAction>,
    renaming: &mut Option<(i64, String)>,
) {
    let size = Vec2::splat(28.0);
    let more_rect = Rect::from_min_size(card.right_top() + Vec2::new(-size.x - 6.0, 6.0), size);
    let more = ui.put(more_rect, icon_button(ui, Icon::More, 13.0, p.text)).on_hover_text("More");
    Popup::menu(&more).show(|ui| entry_menu(ui, entry, actions, renaming));

    let pin_rect = Rect::from_min_size(card.right_bottom() + Vec2::new(-size.x - 6.0, -size.y - 6.0), size);
    let (icon, color, tip) = if entry.pinned {
        (Icon::Pinned, p.accent, "Unpin (Ctrl+P)")
    } else {
        (Icon::Pin, p.text_secondary, "Pin (Ctrl+P)")
    };
    if ui.put(pin_rect, icon_button(ui, icon, 13.0, color)).on_hover_text(tip).clicked() {
        actions.push(PanelAction::TogglePin(entry.id));
    }
}

fn entry_menu(ui: &mut Ui, entry: &Entry, actions: &mut Vec<PanelAction>, renaming: &mut Option<(i64, String)>) {
    ui.set_min_width(150.0);
    if ui.button("Paste").clicked() {
        actions.push(PanelAction::Paste(entry.id));
    }
    if ui.button(if entry.pinned { "Unpin" } else { "Pin" }).clicked() {
        actions.push(PanelAction::TogglePin(entry.id));
    }
    if ui.button("Edit label").clicked() {
        *renaming = Some((entry.id, entry.label.clone().unwrap_or_default()));
    }
    ui.separator();
    if ui.button("Delete").clicked() {
        actions.push(PanelAction::Delete(entry.id));
    }
}

fn empty_state(ui: &mut Ui, p: Palette, query: &str) {
    ui.add_space(48.0);
    ui.vertical_centered(|ui| {
        ui.label(Icon::Clipboard.text(ui, 36.0).color(p.text_secondary));
        ui.add_space(4.0);
        if query.trim().is_empty() {
            ui.label(RichText::new("Nothing here yet").size(16.0).strong());
            ui.label(RichText::new("Copy text, a colour or an image and it shows up here.").color(p.text_secondary));
        } else {
            ui.label(RichText::new("No matches").size(16.0).strong());
            ui.label(RichText::new(format!("Nothing in this tab contains “{}”.", query.trim())).color(p.text_secondary));
        }
    });
}

/// A small corner handle that resizes the borderless window.
fn resize_grip(ui: &mut Ui, window: Rect, p: Palette) {
    let rect = Rect::from_min_max(window.right_bottom() - Vec2::splat(16.0), window.right_bottom());
    let response = ui.interact(rect, ui.scope_id().with("resize-grip"), Sense::drag());
    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeSouthEast);
    }
    if response.drag_started() {
        ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(ResizeDirection::SouthEast));
    }
    for (dx, dy) in [(5.0, 9.0), (9.0, 9.0), (9.0, 5.0)] {
        ui.painter().circle_filled(window.right_bottom() - Vec2::new(dx, dy), 1.0, p.text_secondary);
    }
}

fn fit(size: Vec2, bounds: Vec2) -> Vec2 {
    let scale = (bounds.x / size.x).min(bounds.y / size.y).min(1.0);
    size * scale
}

fn load_thumbnail(ctx: &egui::Context, id: i64, thumbnails: ThumbnailSource<'_>) -> Option<TextureHandle> {
    let png = thumbnails(id)?;
    let decoded = image::load_from_memory(&png).ok()?.to_rgba8();
    let size = [decoded.width() as usize, decoded.height() as usize];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, decoded.as_raw());
    Some(ctx.load_texture(format!("clipcraft-thumb-{id}"), image, TextureOptions::LINEAR))
}

/// The start of a text entry: blank lines dropped, indentation kept short,
/// at most a few hundred characters for the layout to wrap.
fn text_preview(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).take(TEXT_PREVIEW_ROWS + 1).collect();
    lines.join("\n").chars().take(400).collect()
}

fn human_bytes(bytes: u64) -> String {
    match bytes {
        b if b >= 1024 * 1024 => format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)),
        b if b >= 1024 => format!("{} KB", b / 1024),
        b => format!("{b} B"),
    }
}

#[cfg(test)]
mod tests {
    use super::{human_bytes, text_preview};

    #[test]
    fn preview_drops_blank_lines_and_caps_length() {
        assert_eq!(text_preview("\n\nfirst  \n\n  second\nthird\nfourth\nfifth"), "first\n  second\nthird\nfourth");
        assert_eq!(text_preview(&"x".repeat(1000)).len(), 400);
    }

    #[test]
    fn formats_sizes() {
        assert_eq!(human_bytes(10), "10 B");
        assert_eq!(human_bytes(2048), "2 KB");
        assert_eq!(human_bytes(3 * 1024 * 1024 / 2), "1.5 MB");
    }
}
