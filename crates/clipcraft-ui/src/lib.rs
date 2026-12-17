//! The ClipCraft history panel: a borderless rounded window with a search
//! box, underlined tabs, one compact row per entry with its Alt+N key, and a
//! footer of key hints. The panel only reports what the user asked for as
//! [`PanelAction`]s; the app applies them to the store and the clipboard.

pub mod theme;

use std::collections::HashMap;

use clipcraft_core::{Entry, EntryKind, Tab, TextFlavor, filter_entries, text_flavor};
use egui::{
    Align, Button, Color32, CornerRadius, CursorIcon, FontId, Frame, Key, Layout, Margin, Modifiers, Popup, Rect,
    ResizeDirection, RichText, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, UiBuilder, Vec2,
    ViewportCommand, load::SizedTexture,
};
pub use theme::install as install_theme;
use theme::{Icon, Palette, palette};

const QUICK_KEYS: [Key; 9] =
    [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
const WINDOW_RADIUS: u8 = 14;
const WINDOW_PADDING: f32 = 14.0;
const FOOTER_HEIGHT: f32 = 44.0;
const ROW_HEIGHT: f32 = 46.0;
const IMAGE_ROW_HEIGHT: f32 = 84.0;
const LEADING_WIDTH: f32 = 30.0;
const THUMBNAIL_MAX: Vec2 = Vec2::new(116.0, 66.0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelAction {
    Paste(i64),
    TogglePin(i64),
    SetLabel(i64, String),
    Delete(i64),
    ClearUnpinned,
    SetPaused(bool),
    Hide,
    Quit,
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
    /// How the window is opened, e.g. "Ctrl+Alt+V", for the empty state.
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
        // Registered first, so every widget drawn later sits on top of it:
        // dragging any empty part of the panel moves the window.
        let background = ui.interact(window, ui.scope_id().with("window-drag"), Sense::drag());
        if background.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let radius = CornerRadius::same(WINDOW_RADIUS);
        ui.painter().rect(window, radius, p.window, Stroke::new(1.0, p.window_border), StrokeKind::Inside);

        let body = window.shrink(WINDOW_PADDING);
        let footer_top = window.bottom() - FOOTER_HEIGHT;
        let content = UiBuilder::new()
            .max_rect(Rect::from_min_max(body.min, egui::pos2(body.right(), footer_top - 6.0)))
            .layout(Layout::top_down(Align::Min));
        ui.scope_builder(content, |ui| {
            self.search(ui, p, paused, &mut actions);
            divider(ui, p);
            self.tabs(ui, p, visible.len());
            self.status_bar(ui, p);
            self.rename_bar(ui, p);
            self.list(ui, p, &visible, thumbnails, &mut actions);
        });
        footer(ui, p, Rect::from_min_max(egui::pos2(window.left(), footer_top), window.max));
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

    fn search(&mut self, ui: &mut Ui, p: Palette, paused: bool, actions: &mut Vec<PanelAction>) {
        let before = self.query.clone();
        let id = ui.scope_id().with("search");
        let focused = ui.memory(|m| m.has_focus(id));
        let border = if focused { p.accent.gamma_multiply(0.7) } else { p.input_border };
        let frame = Frame::new()
            .fill(p.input)
            .stroke(Stroke::new(1.0, border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin { left: 12, right: 6, top: 7, bottom: 7 });
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(Icon::Search.text(16.0).color(p.text_secondary));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let more = ui.add(icon_button(Icon::More, 14.0, p.text_secondary)).on_hover_text("More");
                    Popup::menu(&more).show(|ui| window_menu(ui, paused, actions));
                    if paused {
                        pill(ui, "Paused", p.accent);
                    }
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut self.query)
                            .id(id)
                            .hint_text(RichText::new("Search clipboard").color(p.text_secondary))
                            .frame(Frame::NONE)
                            .desired_width(f32::INFINITY)
                            .font(FontId::proportional(16.0)),
                    );
                    let nothing_focused = ui.memory(|m| m.focused().is_none());
                    if self.focus_search || (self.renaming.is_none() && nothing_focused) {
                        edit.request_focus();
                        self.focus_search = false;
                    }
                });
            });
        });
        if before != self.query {
            self.selected = 0;
            self.scroll_to_selected = true;
        }
    }

    fn tabs(&mut self, ui: &mut Ui, p: Palette, count: usize) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            ui.add_space(4.0);
            for tab in Tab::ALL {
                let selected = self.tab == tab;
                let color = if selected { p.text } else { p.text_secondary };
                let inner = ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if tab == Tab::Pinned {
                        ui.label(Icon::Pin.text(13.0).color(color));
                    }
                    let title = RichText::new(tab.title()).size(14.5).color(color);
                    ui.add(egui::Label::new(if selected { title.strong() } else { title }).selectable(false));
                });
                let rect = inner.response.rect;
                let response = ui.interact(rect, ui.scope_id().with(("tab", tab.title())), Sense::click());
                if response.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if selected {
                    let bar = Rect::from_min_size(egui::pos2(rect.left() - 2.0, rect.bottom() + 5.0), Vec2::new(rect.width() + 4.0, 3.0));
                    ui.painter().rect_filled(bar, CornerRadius::same(2), p.accent);
                }
                if response.clicked() && !selected {
                    self.tab = tab;
                    self.selected = 0;
                    self.scroll_to_selected = true;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(count.to_string()).color(p.text_secondary).size(12.0));
            });
        });
        ui.add_space(6.0);
    }

    fn status_bar(&mut self, ui: &mut Ui, p: Palette) {
        let Some(status) = self.status.clone() else { return };
        let frame = Frame::new().fill(p.danger_fill).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(12, 8));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if ui.add(Button::new(RichText::new("✕").color(p.danger)).frame_when_inactive(false)).on_hover_text("Dismiss").clicked() {
                        self.status = None;
                    }
                    ui.add(egui::Label::new(RichText::new(status).color(p.danger).size(12.5)).wrap());
                });
            });
        });
    }

    fn rename_bar(&mut self, ui: &mut Ui, p: Palette) {
        let Some((_, label)) = &mut self.renaming else { return };
        let frame = Frame::new()
            .fill(p.input)
            .stroke(Stroke::new(1.0, p.accent))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(12, 7));
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(Icon::Tag.text(14.0).color(p.accent));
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
            empty_state(ui, p, &self.query, self.shortcut.as_deref());
            return;
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (index, entry) in visible.iter().enumerate() {
                self.row(ui, p, index, entry, thumbnails, actions);
            }
        });
        self.scroll_to_selected = false;
    }

    fn row(
        &mut self,
        ui: &mut Ui,
        p: Palette,
        index: usize,
        entry: &Entry,
        thumbnails: ThumbnailSource<'_>,
        actions: &mut Vec<PanelAction>,
    ) {
        let height = if entry.kind == EntryKind::Image { IMAGE_ROW_HEIGHT } else { ROW_HEIGHT };
        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
        let selected = index == self.selected;
        if selected && self.scroll_to_selected {
            response.scroll_to_me(None);
        }
        if response.clicked() {
            actions.push(PanelAction::Paste(entry.id));
        }
        if !ui.is_rect_visible(rect) {
            return;
        }
        // The pointer may be over the row's own buttons, which take the hover.
        let pointer_inside = ui.rect_contains_pointer(rect);
        let fill = if selected {
            p.row_selected
        } else if pointer_inside {
            p.row_hover
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
        if selected {
            let bar = Rect::from_min_max(egui::pos2(rect.left(), rect.top() + 10.0), egui::pos2(rect.left() + 3.0, rect.bottom() - 10.0));
            ui.painter().rect_filled(bar, CornerRadius::same(2), p.accent);
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }

        let layout = Layout::left_to_right(Align::Center);
        let mut row = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(Vec2::new(14.0, 6.0))).layout(layout));
        row.spacing_mut().item_spacing.x = 12.0;
        self.leading(&mut row, p, entry, thumbnails);
        row.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if index < QUICK_KEYS.len() {
                keycap(ui, p, &format!("Alt {}", index + 1));
            }
            if selected || pointer_inside {
                let more = ui.add(icon_button(Icon::More, 14.0, p.text)).on_hover_text("More");
                Popup::menu(&more).show(|ui| entry_menu(ui, entry, actions, &mut self.renaming));
                let (icon, color, tip) = if entry.pinned {
                    (Icon::Pinned, p.accent, "Unpin (Ctrl+P)")
                } else {
                    (Icon::Pin, p.text, "Pin (Ctrl+P)")
                };
                if ui.add(icon_button(icon, 14.0, color)).on_hover_text(tip).clicked() {
                    actions.push(PanelAction::TogglePin(entry.id));
                }
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let pin_space = if entry.pinned && !(selected || pointer_inside) { 22.0 } else { 0.0 };
                ui.scope(|ui| {
                    ui.set_max_width((ui.available_width() - pin_space).max(0.0));
                    ui.add(egui::Label::new(title(entry)).truncate().selectable(false));
                });
                if pin_space > 0.0 {
                    ui.label(Icon::Pinned.text(13.0).color(p.accent));
                }
            });
        });
        response.on_hover_text_at_pointer(details(entry)).context_menu(|ui| entry_menu(ui, entry, actions, &mut self.renaming));
    }

    /// The icon, colour swatch or thumbnail at the start of a row.
    fn leading(&mut self, ui: &mut Ui, p: Palette, entry: &Entry, thumbnails: ThumbnailSource<'_>) {
        match (entry.kind, entry.color()) {
            (EntryKind::Image, _) => {
                let texture = self
                    .thumbnails
                    .entry(entry.id)
                    .or_insert_with(|| load_thumbnail(ui.ctx(), entry.id, thumbnails))
                    .clone();
                let (rect, _) = ui.allocate_exact_size(THUMBNAIL_MAX, Sense::hover());
                match texture {
                    Some(texture) => {
                        // Small images keep their own size instead of the
                        // enlarged thumbnail's.
                        let natural = entry.image.map_or(texture.size_vec2(), |i| Vec2::new(i.width as f32, i.height as f32));
                        let size = fit(natural, THUMBNAIL_MAX);
                        let image_rect = Rect::from_center_size(rect.center(), size);
                        egui::Image::from_texture(SizedTexture::new(texture.id(), size))
                            .corner_radius(CornerRadius::same(6))
                            .paint_at(ui, image_rect);
                    }
                    None => {
                        ui.painter().rect_filled(rect, CornerRadius::same(6), p.row_hover);
                    }
                }
            }
            (EntryKind::Color, Some(color)) => {
                let (slot, _) = ui.allocate_exact_size(Vec2::splat(LEADING_WIDTH), Sense::hover());
                let fill = Color32::from_rgba_unmultiplied(color.r, color.g, color.b, color.a);
                let swatch = Rect::from_center_size(slot.center(), Vec2::splat(28.0));
                ui.painter().rect(swatch, CornerRadius::same(7), fill, Stroke::new(1.0, p.window_border), StrokeKind::Inside);
            }
            _ => {
                let icon = match (&entry.label, text_flavor(&entry.text)) {
                    (Some(_), _) => Icon::Tag,
                    (None, TextFlavor::Link) => Icon::Link,
                    (None, TextFlavor::Code) => Icon::Code,
                    (None, TextFlavor::Plain) => Icon::Text,
                };
                ui.add_sized([LEADING_WIDTH, LEADING_WIDTH], egui::Label::new(icon.text(18.0).color(p.text_secondary)));
            }
        }
    }
}

/// The row's main text: the label if there is one, else the content.
fn title(entry: &Entry) -> RichText {
    if let Some(label) = &entry.label {
        return RichText::new(label).size(15.0);
    }
    match (entry.kind, entry.image) {
        (EntryKind::Image, Some(image)) => RichText::new(format!("{} × {}", image.width, image.height)).size(15.0),
        (EntryKind::Color, _) => RichText::new(entry.text.trim()).size(15.0),
        _ => {
            let line = entry.preview_line(240);
            match text_flavor(&entry.text) {
                TextFlavor::Code => RichText::new(line).monospace().size(14.0),
                _ => RichText::new(line).size(15.0),
            }
        }
    }
}

/// What the row tooltip shows: everything the compact row leaves out.
fn details(entry: &Entry) -> String {
    let mut lines = Vec::new();
    if entry.label.is_some() || entry.kind == EntryKind::Text {
        let preview: String = entry.text.lines().take(8).collect::<Vec<_>>().join("\n").chars().take(400).collect();
        if !preview.trim().is_empty() {
            lines.push(preview);
        }
    }
    if let Some(color) = entry.color() {
        lines.push(format!("{} · {} · {}", color.to_hex(), color.to_rgb_string(), color.to_hsl_string()));
    }
    if let Some(image) = entry.image {
        lines.push(format!("{} × {} PNG · {}", image.width, image.height, human_bytes(image.bytes)));
    }
    if entry.kind == EntryKind::Text {
        lines.push(format!("{} characters", entry.text.chars().count()));
    }
    lines.join("\n")
}

fn icon_button(icon: Icon, size: f32, color: Color32) -> Button<'static> {
    Button::new(icon.text(size).color(color)).frame_when_inactive(false).min_size(Vec2::splat(28.0))
}

fn keycap(ui: &mut Ui, p: Palette, text: &str) {
    chip(ui, text, 12.5, p.text, Color32::TRANSPARENT, Stroke::new(1.0, p.keycap_border), 5);
}

fn pill(ui: &mut Ui, text: &str, color: Color32) {
    chip(ui, text, 12.0, color, color.gamma_multiply(0.18), Stroke::NONE, 10);
}

/// A text chip sized to its text. Painted by hand because a `Frame` in a
/// row layout grows to the row's full height.
fn chip(ui: &mut Ui, text: &str, size: f32, color: Color32, fill: Color32, stroke: Stroke, radius: u8) {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(size), color);
    let padding = Vec2::new(7.0, 3.0);
    let (rect, _) = ui.allocate_exact_size(galley.size() + padding * 2.0, Sense::hover());
    ui.painter().rect(rect, CornerRadius::same(radius), fill, stroke, StrokeKind::Inside);
    ui.painter().galley(rect.min + padding, galley, color);
}

fn divider(ui: &mut Ui, p: Palette) {
    ui.add_space(4.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, p.divider));
    ui.add_space(4.0);
}

fn window_menu(ui: &mut Ui, paused: bool, actions: &mut Vec<PanelAction>) {
    ui.set_min_width(190.0);
    let pause = if paused { "Resume capture" } else { "Pause capture" };
    if ui.button(pause).clicked() {
        actions.push(PanelAction::SetPaused(!paused));
    }
    if ui.button("Clear unpinned items").clicked() {
        actions.push(PanelAction::ClearUnpinned);
    }
    ui.separator();
    if ui.add(Button::new("Hide").shortcut_text("Esc")).clicked() {
        actions.push(PanelAction::Hide);
    }
    if ui.button("Quit ClipCraft").clicked() {
        actions.push(PanelAction::Quit);
    }
}

fn entry_menu(ui: &mut Ui, entry: &Entry, actions: &mut Vec<PanelAction>, renaming: &mut Option<(i64, String)>) {
    ui.set_min_width(170.0);
    if ui.add(Button::new("Paste").shortcut_text("Enter")).clicked() {
        actions.push(PanelAction::Paste(entry.id));
    }
    let pin = if entry.pinned { "Unpin" } else { "Pin" };
    if ui.add(Button::new(pin).shortcut_text("Ctrl+P")).clicked() {
        actions.push(PanelAction::TogglePin(entry.id));
    }
    if ui.add(Button::new("Edit label").shortcut_text("F2")).clicked() {
        *renaming = Some((entry.id, entry.label.clone().unwrap_or_default()));
    }
    ui.separator();
    if ui.add(Button::new("Delete").shortcut_text("Ctrl+Del")).clicked() {
        actions.push(PanelAction::Delete(entry.id));
    }
}

fn footer(ui: &mut Ui, p: Palette, rect: Rect) {
    ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, p.divider));
    let inner = rect.shrink2(Vec2::new(WINDOW_PADDING + 2.0, 0.0));
    let mut footer = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)));
    footer.spacing_mut().item_spacing.x = 6.0;
    let hint = |ui: &mut Ui, text: &str| {
        ui.add_space(2.0);
        ui.label(RichText::new(text).color(p.text_secondary).size(13.0));
    };
    keycap(&mut footer, p, "↑");
    keycap(&mut footer, p, "↓");
    hint(&mut footer, "Navigate");
    footer.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        hint(ui, "Close");
        keycap(ui, p, "Esc");
        ui.add_space(16.0);
        hint(ui, "Paste");
        keycap(ui, p, "Enter");
    });
}

fn empty_state(ui: &mut Ui, p: Palette, query: &str, shortcut: Option<&str>) {
    ui.add_space(48.0);
    ui.vertical_centered(|ui| {
        ui.label(Icon::Clipboard.text(34.0).color(p.text_secondary));
        ui.add_space(4.0);
        if query.trim().is_empty() {
            ui.label(RichText::new("Nothing here yet").size(16.0).strong());
            ui.label(RichText::new("Copy text, a colour or an image and it shows up here.").color(p.text_secondary));
            if let Some(shortcut) = shortcut {
                ui.label(RichText::new(format!("Press {shortcut} anywhere to open ClipCraft.")).color(p.text_secondary));
            }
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
    if response.hovered() {
        for (dx, dy) in [(6.0, 10.0), (10.0, 10.0), (10.0, 6.0)] {
            ui.painter().circle_filled(window.right_bottom() - Vec2::new(dx, dy), 1.0, p.text_secondary);
        }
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

fn human_bytes(bytes: u64) -> String {
    match bytes {
        b if b >= 1024 * 1024 => format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)),
        b if b >= 1024 => format!("{} KB", b / 1024),
        b => format!("{b} B"),
    }
}

#[cfg(test)]
mod tests {
    use clipcraft_core::{Captured, Entry, EntryKind, ImageMeta};

    use super::{details, human_bytes};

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
        }
    }

    #[test]
    fn details_cover_what_the_row_hides() {
        assert_eq!(details(&entry("#FF6842")), "#FF6842 · RGB(255, 104, 66) · HSL(12, 100%, 63%)");
        assert_eq!(details(&entry("hello")), "hello\n5 characters");
        let mut labelled = entry("me@work.example");
        labelled.label = Some("Work email".into());
        assert!(details(&labelled).starts_with("me@work.example"));
        let mut image = entry("");
        image.kind = EntryKind::Image;
        image.image = Some(ImageMeta { width: 1920, height: 1080, bytes: 24 * 1024 });
        assert_eq!(details(&image), "1920 × 1080 PNG · 24 KB");
    }

    #[test]
    fn formats_sizes() {
        assert_eq!(human_bytes(10), "10 B");
        assert_eq!(human_bytes(2048), "2 KB");
        assert_eq!(human_bytes(3 * 1024 * 1024 / 2), "1.5 MB");
    }
}
