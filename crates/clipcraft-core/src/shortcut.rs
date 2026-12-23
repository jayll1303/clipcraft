//! Keyboard shortcuts that work in any app: what they do, how they are written
//! in the settings file and to the user, and which ones ClipCraft refuses.

/// What a shortcut that works in any app does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutAction {
    OpenWindow,
    OpenPinned,
    /// Paste the paste stack's next entry.
    PasteNext,
}

impl ShortcutAction {
    pub const ALL: [ShortcutAction; 3] =
        [ShortcutAction::OpenWindow, ShortcutAction::OpenPinned, ShortcutAction::PasteNext];

    pub fn title(self) -> &'static str {
        match self {
            ShortcutAction::OpenWindow => "Open the window",
            ShortcutAction::OpenPinned => "Open the Pinned tab",
            ShortcutAction::PasteNext => "Paste the next stack entry",
        }
    }

    pub const fn default_shortcut(self) -> Shortcut {
        let (shift, key) = match self {
            ShortcutAction::OpenWindow => (false, V),
            // Win+V Panel Tweaks opens its Pinned tab with Win+Alt+V and keeps
            // it, so ClipCraft adds Shift to its own shortcut.
            ShortcutAction::OpenPinned => (true, V),
            ShortcutAction::PasteNext => (false, N),
        };
        Shortcut { ctrl: true, alt: true, shift, win: false, key }
    }
}

/// The keys a shortcut can end with: the name in the settings file, and the
/// name people know. Punctuation is left out, as its place and meaning change
/// with the keyboard layout.
const KEYS: [(&str, &str); 71] = [
    ("KeyA", "A"), ("KeyB", "B"), ("KeyC", "C"), ("KeyD", "D"), ("KeyE", "E"), ("KeyF", "F"), ("KeyG", "G"),
    ("KeyH", "H"), ("KeyI", "I"), ("KeyJ", "J"), ("KeyK", "K"), ("KeyL", "L"), ("KeyM", "M"), ("KeyN", "N"),
    ("KeyO", "O"), ("KeyP", "P"), ("KeyQ", "Q"), ("KeyR", "R"), ("KeyS", "S"), ("KeyT", "T"), ("KeyU", "U"),
    ("KeyV", "V"), ("KeyW", "W"), ("KeyX", "X"), ("KeyY", "Y"), ("KeyZ", "Z"),
    ("Digit0", "0"), ("Digit1", "1"), ("Digit2", "2"), ("Digit3", "3"), ("Digit4", "4"), ("Digit5", "5"),
    ("Digit6", "6"), ("Digit7", "7"), ("Digit8", "8"), ("Digit9", "9"),
    ("F1", "F1"), ("F2", "F2"), ("F3", "F3"), ("F4", "F4"), ("F5", "F5"), ("F6", "F6"), ("F7", "F7"), ("F8", "F8"),
    ("F9", "F9"), ("F10", "F10"), ("F11", "F11"), ("F12", "F12"), ("F13", "F13"), ("F14", "F14"), ("F15", "F15"),
    ("F16", "F16"), ("F17", "F17"), ("F18", "F18"), ("F19", "F19"), ("F20", "F20"), ("F21", "F21"), ("F22", "F22"),
    ("F23", "F23"), ("F24", "F24"),
    ("Space", "Space"), ("Insert", "Insert"), ("Delete", "Delete"), ("Home", "Home"), ("End", "End"),
    ("PageUp", "PageUp"), ("PageDown", "PageDown"), ("ArrowUp", "Up"), ("ArrowDown", "Down"), ("ArrowLeft", "Left"),
    ("ArrowRight", "Right"),
];
/// Why Win+V, which Windows gives to no app, cannot be chosen.
pub const WIN_V_REFUSED: &str = "Win+V has a setting of its own: Open ClipCraft with Win+V.";
const N: u8 = 13;
const V: u8 = 21;

fn key_index(name: &str) -> Option<u8> {
    let is_key = |(code, shown): &(&str, &str)| code.eq_ignore_ascii_case(name) || shown.eq_ignore_ascii_case(name);
    KEYS.iter().position(is_key).and_then(|index| u8::try_from(index).ok())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// Index into [`KEYS`].
    key: u8,
}

impl Shortcut {
    /// A shortcut of `key` alone, by either of its names; `None` for a key
    /// that shortcuts cannot use.
    pub fn key(name: &str) -> Option<Shortcut> {
        Some(Shortcut { ctrl: false, alt: false, shift: false, win: false, key: key_index(name)? })
    }

    /// The same key and Windows key with these other keys held.
    pub fn with(self, ctrl: bool, alt: bool, shift: bool) -> Shortcut {
        Shortcut { ctrl, alt, shift, ..self }
    }

    /// Whether the key is a digit above the letters.
    pub fn is_digit(self) -> bool {
        KEYS[usize::from(self.key)].0.starts_with("Digit")
    }

    /// Reads `ctrl+alt+KeyV`. `None` if it is not a shortcut or is one that
    /// ClipCraft refuses.
    pub fn parse(text: &str) -> Option<Shortcut> {
        let mut parts = text.split('+').map(str::trim).rev();
        let mut shortcut = Shortcut::key(parts.next()?)?;
        for part in parts {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => shortcut.ctrl = true,
                "alt" => shortcut.alt = true,
                "shift" => shortcut.shift = true,
                "win" | "super" | "meta" => shortcut.win = true,
                _ => return None,
            }
        }
        shortcut.problem().is_none().then_some(shortcut)
    }

    /// The text `parse` reads back, also understood by `CLIPCRAFT_HOTKEY`.
    pub fn to_text(self) -> String {
        self.join(["super", "ctrl", "alt", "shift"], KEYS[usize::from(self.key)].0)
    }

    fn join(self, names: [&str; 4], key: &str) -> String {
        let held = [self.win, self.ctrl, self.alt, self.shift];
        let mut parts: Vec<&str> = names.into_iter().zip(held).filter_map(|(name, held)| held.then_some(name)).collect();
        parts.push(key);
        parts.join("+")
    }

    /// Why ClipCraft does not take this shortcut from every app, or `None` if
    /// it can.
    pub fn problem(self) -> Option<String> {
        let key = KEYS[usize::from(self.key)].1;
        // F13 to F24 are on no usual keyboard, only on programmable ones.
        let spare_key = key.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| n > 12);
        let function_key = key.len() > 1 && key.starts_with('F');
        if spare_key {
            None
        } else if self.win && !(self.ctrl || self.alt || self.shift) {
            Some(match key {
                "V" => WIN_V_REFUSED.into(),
                _ => format!("{self} belongs to Windows. Add Ctrl, Alt or Shift."),
            })
        } else if !(self.ctrl || self.alt || self.win) {
            Some(format!("{self} would no longer work in other apps. Add Ctrl, Alt or Win."))
        } else if self.ctrl && !(self.alt || self.shift || self.win || function_key) {
            Some(format!("{self} belongs to the app you are using. Add Alt, Shift or Win."))
        } else {
            self.use_in_apps(key).map(|used| format!("{self} {used}. Choose another shortcut."))
        }
    }

    /// What this shortcut does in most apps, or in ClipCraft's own window, if
    /// people would miss it.
    fn use_in_apps(self, key: &str) -> Option<&'static str> {
        match (self.ctrl, self.alt, self.shift, self.win, key) {
            (false, true, false, false, "F4") => Some("closes windows"),
            (true, false, false, false, "F4") => Some("closes tabs and documents"),
            (false, true, false, false, "Left" | "Right") => Some("goes back or forward in browsers and folders"),
            (true, false, true, false, "Left" | "Right" | "Up" | "Down" | "Home" | "End") => {
                Some("selects text in other apps")
            }
            (false, true, false, false, _) if key.parse::<u8>().is_ok_and(|n| n > 0) => {
                Some("already pastes an entry in ClipCraft's window")
            }
            _ => None,
        }
    }
}

/// As people write it: "Ctrl+Alt+V".
impl std::fmt::Display for Shortcut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.join(["Win", "Ctrl", "Alt", "Shift"], KEYS[usize::from(self.key)].1))
    }
}

#[cfg(test)]
mod tests {
    use super::{KEYS, Shortcut, ShortcutAction};

    #[test]
    fn defaults_are_the_documented_shortcuts() {
        let shown = ShortcutAction::ALL.map(|action| action.default_shortcut().to_string());
        assert_eq!(shown, ["Ctrl+Alt+V", "Ctrl+Alt+Shift+V", "Ctrl+Alt+N"]);
        assert!(ShortcutAction::ALL.iter().all(|action| action.default_shortcut().problem().is_none()));
    }

    #[test]
    fn every_key_round_trips_through_text() {
        for (code, shown) in KEYS {
            let shortcut = Shortcut { ctrl: true, win: true, ..Shortcut::key(shown).unwrap() };
            assert_eq!(shortcut.to_text(), format!("super+ctrl+{code}"));
            assert_eq!(Shortcut::parse(&shortcut.to_text()), Some(shortcut));
            assert_eq!(Shortcut::parse(&shortcut.to_string()), Some(shortcut), "as shown");
        }
    }

    #[test]
    fn text_that_is_no_shortcut_is_refused() {
        for text in ["", "ctrl", "ctrl+alt", "KeyV+ctrl", "ctrl+KeyV+KeyN", "hyper+KeyV", "ctrl+alt+Tab", "ctrl++KeyV"] {
            assert_eq!(Shortcut::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn shortcuts_other_apps_need_are_refused_with_a_reason() {
        let of = |ctrl, alt, shift, win, key| Shortcut { ctrl, alt, shift, win, ..Shortcut::key(key).unwrap() };
        for (shortcut, reason) in [
            (of(false, false, false, false, "V"), "V would no longer work in other apps"),
            (of(false, false, true, false, "F10"), "Shift+F10 would no longer work"),
            (of(true, false, false, false, "V"), "Ctrl+V belongs to the app"),
            (of(true, false, false, false, "0"), "Ctrl+0 belongs to the app"),
            (of(false, false, false, true, "V"), "a setting of its own"),
            (of(false, false, false, true, "E"), "Win+E belongs to Windows"),
            (of(false, true, false, false, "F4"), "Alt+F4 closes windows"),
            (of(false, true, false, false, "1"), "Alt+1 already pastes"),
            (of(true, false, false, false, "F4"), "Ctrl+F4 closes tabs"),
            (of(false, true, false, false, "Left"), "Alt+Left goes back"),
            (of(false, true, false, false, "Right"), "Alt+Right goes back or forward"),
            (of(true, false, true, false, "Left"), "Ctrl+Shift+Left selects text"),
            (of(true, false, true, false, "Right"), "selects text"),
            (of(true, false, true, false, "Up"), "selects text"),
            (of(true, false, true, false, "Down"), "selects text"),
            (of(true, false, true, false, "Home"), "selects text"),
            (of(true, false, true, false, "End"), "selects text"),
        ] {
            let problem = shortcut.problem().unwrap_or_else(|| panic!("{shortcut} is allowed"));
            assert!(problem.contains(reason), "{problem}");
            assert_eq!(Shortcut::parse(&shortcut.to_text()), None, "{shortcut}");
        }
        for text in ["ctrl+shift+KeyV", "alt+KeyV", "alt+Digit0", "super+alt+KeyV", "ctrl+F9", "F13", "alt+Space"] {
            assert!(Shortcut::parse(text).is_some(), "{text}");
        }
        for text in ["ctrl+alt+Left", "alt+Up", "ctrl+shift+PageUp", "ctrl+shift+F4", "ctrl+alt+KeyE", "alt+shift+Insert"] {
            assert!(Shortcut::parse(text).is_some(), "{text}");
        }
    }
}
