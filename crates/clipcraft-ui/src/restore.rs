//! The page that says what restoring a backup changes, and asks before it
//! does.

use clipcraft_core::{RestoreSummary, Settings, ShortcutAction};
use egui::style::ScrollStyle;
use egui::{Align, Button, Key, Label, Layout, Modifiers, RichText, ScrollArea, Stroke, Ui, Vec2};

use crate::theme::Look;
use crate::{PanelAction, ThemeId};

/// What the page shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RestorePreview {
    /// The backup's file name.
    pub file: String,
    /// The day it was made.
    pub made: String,
    pub summary: RestoreSummary,
    /// See [`settings_changes`].
    pub settings: Vec<String>,
}

impl RestorePreview {
    fn changes_nothing(&self) -> bool {
        self.summary.changes_nothing() && self.settings.is_empty()
    }

    /// One sentence for each thing that happens to the history.
    fn history(&self) -> Vec<String> {
        let RestoreSummary {
            added,
            added_images,
            pinned,
            labelled,
            relabelled,
            made_private,
            collections,
            collected,
            left_out,
        } = self.summary;
        let mut lines = Vec::new();
        if added > 0 {
            let images = if added_images > 0 { format!(", {added_images} of them images") } else { String::new() };
            lines.push(format!("Adds {}{images}.", entries(added)));
        }
        if pinned > 0 {
            lines.push(format!("Pins {} you already have.", entries(pinned)));
        }
        if labelled > 0 {
            let replaced = if relabelled > 0 { format!(", replacing {relabelled} of your labels") } else { String::new() };
            lines.push(format!("Labels {} you already have{replaced}.", entries(labelled)));
        }
        if made_private > 0 {
            let images = if made_private == 1 { "1 image".to_owned() } else { format!("{made_private} images") };
            lines.push(format!("Marks {images} you already have as private, so their text is not searched."));
        }
        if collections > 0 {
            lines.push(if collections == 1 { "Adds 1 collection.".to_owned() } else { format!("Adds {collections} collections.") });
        }
        if collected > 0 {
            lines.push(format!("Puts {} in collections you already have.", entries(collected)));
        }
        if left_out > 0 {
            lines.push(format!("Leaves out {}: the history has no room for more.", entries(left_out)));
        }
        lines.push(if self.summary.changes_nothing() {
            "Your history stays as it is.".to_owned()
        } else {
            "Deletes and unpins nothing.".to_owned()
        });
        lines
    }
}

fn entries(count: usize) -> String {
    if count == 1 { "1 entry".to_owned() } else { format!("{count} entries") }
}

/// Every setting that differs, as "name: old → new". The window's size is left
/// out, as a restore keeps it.
pub fn settings_changes(old: (&Settings, ThemeId), new: (&Settings, ThemeId)) -> Vec<String> {
    let shown = |(settings, theme): (&Settings, ThemeId)| {
        // Names every field, so a new setting cannot be forgotten here.
        let Settings {
            quick_paste,
            min_text_lines,
            max_text_lines,
            min_visible_items,
            max_visible_items,
            content_scale,
            include_browser_private,
            read_images,
            win_v,
            open_shortcut,
            pinned_shortcut,
            next_shortcut,
            window_size: _,
        } = *settings;
        let on = |on: bool| if on { "on" } else { "off" }.to_owned();
        [
            ("Theme", theme.name().to_owned()),
            ("Open ClipCraft with Win+V", on(win_v)),
            ("Quick-paste with Alt+1 to Alt+9", on(quick_paste)),
            ("Keep Chrome and Edge copies marked not for history", on(include_browser_private)),
            ("Find images by the text in them", on(read_images)),
            (ShortcutAction::OpenWindow.title(), open_shortcut.to_string()),
            (ShortcutAction::OpenPinned.title(), pinned_shortcut.to_string()),
            (ShortcutAction::PasteNext.title(), next_shortcut.to_string()),
            ("Text lines, at least", min_text_lines.to_string()),
            ("Text lines, at most", max_text_lines.to_string()),
            ("Visible items, at least", min_visible_items.to_string()),
            ("Visible items, at most", max_visible_items.to_string()),
            ("Content size", format!("{content_scale} %")),
        ]
    };
    let pairs = shown(old).into_iter().zip(shown(new));
    pairs.filter(|(old, new)| old != new).map(|((name, old), (_, new))| format!("{name}: {old} → {new}")).collect()
}

/// Draws the page in the place of the history.
pub(crate) fn show(ui: &mut Ui, look: &Look, preview: &RestorePreview, actions: &mut Vec<PanelAction>) {
    if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
        actions.push(PanelAction::CancelRestore);
    }
    let line = |ui: &mut Ui, text: &str, font, color| {
        ui.add(Label::new(RichText::new(text).font(font).color(color)).wrap());
    };
    line(ui, "Restore this backup?", look.bold(18.0), look.text);
    line(ui, &format!("{} · made {}", preview.file, preview.made), look.font(13.0), look.text_secondary);
    ui.add_space(6.0);
    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 34.0), Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.spacing_mut().button_padding = Vec2::new(16.0, 7.0);
            let restore = Button::new(RichText::new("Restore").font(look.bold(14.0)).color(look.on_accent)).fill(look.accent);
            if ui.add_enabled(!preview.changes_nothing(), restore).clicked() {
                actions.push(PanelAction::Restore);
            }
            let cancel = Button::new(RichText::new("Cancel").font(look.font(14.0)).color(look.text)).fill(look.input);
            let cancel = cancel.stroke(Stroke::new(1.0, look.input_border));
            if ui.add(cancel).on_hover_text("Esc").clicked() {
                actions.push(PanelAction::CancelRestore);
            }
        });
        ui.add_space(6.0);
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            // Always in sight, so nobody misses the changes below the fold.
            ui.spacing_mut().scroll = ScrollStyle { foreground_color: true, ..ScrollStyle::solid() };
            ui.visuals_mut().widgets.inactive.fg_stroke.color = look.text_secondary;
            ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                line(ui, "History", look.bold(14.0), look.text);
                for text in preview.history() {
                    line(ui, &text, look.font(13.5), look.text);
                }
                ui.add_space(6.0);
                line(ui, "Settings", look.bold(14.0), look.text);
                for text in &preview.settings {
                    line(ui, text, look.font(13.5), look.text);
                }
                if preview.settings.is_empty() {
                    line(ui, "Your settings stay as they are.", look.font(13.5), look.text);
                }
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use clipcraft_core::{RestoreSummary, Settings, Shortcut, ShortcutAction};

    use super::{RestorePreview, settings_changes};
    use crate::ThemeId;

    #[test]
    fn every_changed_setting_is_named_with_its_old_and_new_value() {
        let old = Settings::default();
        assert_eq!(settings_changes((&old, ThemeId::Command), (&old, ThemeId::Command)), [""; 0]);
        let mut new = Settings { win_v: true, content_scale: 125, window_size: Some((500.0, 500.0)), ..old };
        new.set_shortcut(ShortcutAction::OpenWindow, Shortcut::parse("ctrl+shift+KeyJ").unwrap());
        assert_eq!(settings_changes((&old, ThemeId::Command), (&new, ThemeId::Paper)), [
            "Theme: Command → Paper",
            "Open ClipCraft with Win+V: off → on",
            "Open the window: Ctrl+Alt+V → Ctrl+Shift+J",
            "Content size: 100 % → 125 %",
        ]);
    }

    #[test]
    fn the_history_part_says_only_what_happens() {
        let history = |summary| RestorePreview { summary, ..RestorePreview::default() }.history();
        assert_eq!(history(RestoreSummary::default()), ["Your history stays as it is."]);
        let all = RestoreSummary { added: 12, added_images: 3, pinned: 1, labelled: 4, relabelled: 2, made_private: 1, collections: 1, collected: 3, left_out: 5 };
        assert_eq!(history(all), [
            "Adds 12 entries, 3 of them images.",
            "Pins 1 entry you already have.",
            "Labels 4 entries you already have, replacing 2 of your labels.",
            "Marks 1 image you already have as private, so their text is not searched.",
            "Adds 1 collection.",
            "Puts 3 entries in collections you already have.",
            "Leaves out 5 entries: the history has no room for more.",
            "Deletes and unpins nothing.",
        ]);
    }
}
