//! User settings kept in a small `key = value` text file next to the
//! history. Unknown keys and unreadable values fall back to the defaults, so
//! an old or hand-edited file never stops ClipCraft from starting.

use crate::{Shortcut, ShortcutAction};

/// Longest label kept, in characters, as in Win+V Panel Tweaks.
pub const MAX_LABEL_CHARS: usize = 160;

/// Upper bound of the item and line counts.
const MAX_COUNT: u8 = 100;
const MIN_CONTENT_SCALE: u16 = 50;
const MAX_CONTENT_SCALE: u16 = 200;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// Alt+1–9 pastes the first nine visible entries and their hints show.
    pub quick_paste: bool,
    /// Lines reserved for each text entry in list layouts.
    pub min_text_lines: u8,
    /// Lines a long text entry may wrap to in list layouts.
    pub max_text_lines: u8,
    /// Entries the window keeps room for when it fits its height.
    pub min_visible_items: u8,
    /// Entries the window fits its height to before scrolling; 0 leaves the
    /// height to the user.
    pub max_visible_items: u8,
    /// Size of everything in the window, in percent.
    pub content_scale: u16,
    /// Keep Chrome and Edge copies that are marked only as "not for
    /// clipboard history", such as copies from private windows.
    pub include_browser_private: bool,
    /// Read the text in copied images, so that search finds it.
    pub read_images: bool,
    /// Win+V opens ClipCraft instead of Windows' clipboard panel while
    /// ClipCraft runs.
    pub win_v: bool,
    /// Shortcuts that work in any app; see [`Settings::shortcut`].
    pub open_shortcut: Shortcut,
    pub pinned_shortcut: Shortcut,
    pub next_shortcut: Shortcut,
    /// The window's size in points when it was last hidden; `None` uses the
    /// theme's size.
    pub window_size: Option<(f32, f32)>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            quick_paste: true,
            min_text_lines: 1,
            max_text_lines: 1,
            min_visible_items: 1,
            max_visible_items: 0,
            content_scale: 100,
            include_browser_private: false,
            read_images: true,
            win_v: false,
            open_shortcut: ShortcutAction::OpenWindow.default_shortcut(),
            pinned_shortcut: ShortcutAction::OpenPinned.default_shortcut(),
            next_shortcut: ShortcutAction::PasteNext.default_shortcut(),
            window_size: None,
        }
    }
}

impl Settings {
    /// Reads a settings file. Lines are `key = value`; `#` starts a comment.
    pub fn parse(text: &str) -> Settings {
        let mut settings = Settings::default();
        let mut width = None;
        let mut height = None;
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            match key.trim() {
                "quick_paste" => set(&mut settings.quick_paste, parse_bool(value)),
                "min_text_lines" => set(&mut settings.min_text_lines, value.parse().ok()),
                "max_text_lines" => set(&mut settings.max_text_lines, value.parse().ok()),
                "min_visible_items" => set(&mut settings.min_visible_items, value.parse().ok()),
                "max_visible_items" => set(&mut settings.max_visible_items, value.parse().ok()),
                "content_scale" => set(&mut settings.content_scale, value.parse().ok()),
                "include_browser_private" => set(&mut settings.include_browser_private, parse_bool(value)),
                "read_images" => set(&mut settings.read_images, parse_bool(value)),
                "win_v" => set(&mut settings.win_v, parse_bool(value)),
                "open_shortcut" => set(&mut settings.open_shortcut, Shortcut::parse(value)),
                "pinned_shortcut" => set(&mut settings.pinned_shortcut, Shortcut::parse(value)),
                "next_shortcut" => set(&mut settings.next_shortcut, Shortcut::parse(value)),
                "window_width" => width = value.parse::<f32>().ok(),
                "window_height" => height = value.parse::<f32>().ok(),
                _ => {}
            }
        }
        settings.window_size = width.zip(height);
        settings.clamped()
    }

    /// The file text `parse` reads back.
    pub fn to_text(&self) -> String {
        let mut text = format!(
            "quick_paste = {}\nmin_text_lines = {}\nmax_text_lines = {}\nmin_visible_items = {}\n\
             max_visible_items = {}\ncontent_scale = {}\ninclude_browser_private = {}\nread_images = {}\nwin_v = {}\n\
             open_shortcut = {}\npinned_shortcut = {}\nnext_shortcut = {}\n",
            self.quick_paste,
            self.min_text_lines,
            self.max_text_lines,
            self.min_visible_items,
            self.max_visible_items,
            self.content_scale,
            self.include_browser_private,
            self.read_images,
            self.win_v,
            self.open_shortcut.to_text(),
            self.pinned_shortcut.to_text(),
            self.next_shortcut.to_text(),
        );
        if let Some((width, height)) = self.window_size {
            text.push_str(&format!("window_width = {width:.0}\nwindow_height = {height:.0}\n"));
        }
        text
    }

    pub fn shortcut(&self, action: ShortcutAction) -> Shortcut {
        match action {
            ShortcutAction::OpenWindow => self.open_shortcut,
            ShortcutAction::OpenPinned => self.pinned_shortcut,
            ShortcutAction::PasteNext => self.next_shortcut,
        }
    }

    pub fn set_shortcut(&mut self, action: ShortcutAction, shortcut: Shortcut) {
        match action {
            ShortcutAction::OpenWindow => self.open_shortcut = shortcut,
            ShortcutAction::OpenPinned => self.pinned_shortcut = shortcut,
            ShortcutAction::PasteNext => self.next_shortcut = shortcut,
        }
    }

    /// Keeps every value in range. A maximum below its minimum becomes the
    /// minimum, except a `max_visible_items` of 0, which turns fitting off.
    pub fn clamped(mut self) -> Settings {
        self.min_text_lines = self.min_text_lines.clamp(1, MAX_COUNT);
        self.max_text_lines = self.max_text_lines.clamp(self.min_text_lines, MAX_COUNT);
        self.min_visible_items = self.min_visible_items.clamp(1, MAX_COUNT);
        if self.max_visible_items > 0 {
            self.max_visible_items = self.max_visible_items.clamp(self.min_visible_items, MAX_COUNT);
        }
        self.content_scale = self.content_scale.clamp(MIN_CONTENT_SCALE, MAX_CONTENT_SCALE);
        self.window_size = self.window_size.filter(|(w, h)| w.is_finite() && h.is_finite() && *w >= 100.0 && *h >= 100.0);
        self
    }
}

fn set<T>(field: &mut T, value: Option<T>) {
    if let Some(value) = value {
        *field = value;
    }
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "true" | "on" | "yes" | "1" => Some(true),
        "false" | "off" | "no" | "0" => Some(false),
        _ => None,
    }
}

/// Cuts a label to [`MAX_LABEL_CHARS`] characters.
pub fn limit_label(label: &str) -> &str {
    match label.char_indices().nth(MAX_LABEL_CHARS) {
        Some((end, _)) => &label[..end],
        None => label,
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_LABEL_CHARS, Settings, limit_label};
    use crate::{Shortcut, ShortcutAction};

    #[test]
    fn round_trips_through_text() {
        let settings = Settings {
            quick_paste: false,
            min_text_lines: 2,
            max_text_lines: 4,
            min_visible_items: 3,
            max_visible_items: 8,
            content_scale: 125,
            include_browser_private: true,
            read_images: false,
            win_v: true,
            open_shortcut: Shortcut::parse("ctrl+shift+KeyV").unwrap(),
            pinned_shortcut: Shortcut::parse("super+alt+KeyP").unwrap(),
            next_shortcut: Shortcut::parse("F13").unwrap(),
            window_size: Some((640.0, 720.0)),
        };
        assert_eq!(Settings::parse(&settings.to_text()), settings);
        assert_eq!(Settings::parse(&Settings::default().to_text()), Settings::default());
    }

    #[test]
    fn bad_or_unknown_lines_keep_defaults() {
        let text = "# comment\nquick_paste = maybe\nnope\ncolour = red\ncontent_scale = big\nwindow_width = 500\n";
        assert_eq!(Settings::parse(text), Settings::default());
        assert!(!Settings::parse("quick_paste = off # inline").quick_paste);
    }

    #[test]
    fn a_file_from_before_shortcuts_could_be_changed_still_loads() {
        let settings = Settings::parse("quick_paste = false\nwin_v = true\nwindow_width = 600\nwindow_height = 700\n");
        assert_eq!((settings.quick_paste, settings.win_v, settings.window_size), (false, true, Some((600.0, 700.0))));
        for action in ShortcutAction::ALL {
            assert_eq!(settings.shortcut(action), action.default_shortcut());
        }
        let refused = Settings::parse("open_shortcut = ctrl+KeyV\nnext_shortcut = nonsense\n");
        assert_eq!(refused, Settings::default());
    }

    #[test]
    fn values_are_clamped() {
        let settings = Settings::parse(
            "min_text_lines = 0\nmax_text_lines = 250\nmin_visible_items = 5\nmax_visible_items = 2\ncontent_scale = 10",
        );
        assert_eq!((settings.min_text_lines, settings.max_text_lines), (1, 100));
        assert_eq!((settings.min_visible_items, settings.max_visible_items), (5, 5));
        assert_eq!(settings.content_scale, 50);
        let off = Settings::parse("min_visible_items = 5\nmax_visible_items = 0");
        assert_eq!(off.max_visible_items, 0);
        let lines = Settings::parse("min_text_lines = 3\nmax_text_lines = 2");
        assert_eq!(lines.max_text_lines, 3);
        assert_eq!(Settings::parse("window_width = 20\nwindow_height = 600").window_size, None);
    }

    #[test]
    fn labels_are_cut_by_characters() {
        let long = "ồ".repeat(MAX_LABEL_CHARS + 5);
        assert_eq!(limit_label(&long).chars().count(), MAX_LABEL_CHARS);
        assert_eq!(limit_label("short"), "short");
    }
}
