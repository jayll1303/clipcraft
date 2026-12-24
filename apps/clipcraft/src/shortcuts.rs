//! The shortcuts that work in any app: which ones are wanted, by an
//! environment variable or else by the settings, and which ones Windows gave
//! to ClipCraft.

use clipcraft_core::{Settings, Shortcut, ShortcutAction};
use clipcraft_ui::ShortcutInfo;
use global_hotkey::hotkey::HotKey;
use global_hotkey::{Error, GlobalHotKeyManager};

/// Pastes the next stack entry when another app has the default shortcut.
const SPARE_NEXT: &str = "ctrl+alt+shift+KeyN";

/// Takes shortcuts from every app and gives them back.
pub trait Registrar {
    fn register(&self, hotkey: HotKey) -> global_hotkey::Result<()>;
    fn unregister(&self, hotkey: HotKey) -> global_hotkey::Result<()>;
}

impl Registrar for GlobalHotKeyManager {
    fn register(&self, hotkey: HotKey) -> global_hotkey::Result<()> {
        GlobalHotKeyManager::register(self, hotkey)
    }

    fn unregister(&self, hotkey: HotKey) -> global_hotkey::Result<()> {
        GlobalHotKeyManager::unregister(self, hotkey)
    }
}

/// The shortcut wanted for one action.
struct Wanted {
    shown: String,
    /// `None` if it is turned off or cannot be read.
    hotkey: Option<HotKey>,
    /// The environment variable that sets it, instead of the settings.
    variable: Option<&'static str>,
    turned_off: bool,
}

impl Wanted {
    fn from_settings(shortcut: Shortcut) -> Wanted {
        let hotkey = shortcut.to_text().parse().ok();
        Wanted { shown: shortcut.to_string(), hotkey, variable: None, turned_off: false }
    }

    fn from_variable(variable: &'static str, text: &str, can_be_off: bool) -> Wanted {
        let turned_off = can_be_off && text.trim().is_empty();
        let shown = if turned_off { "Off".to_owned() } else { pretty_shortcut(text) };
        Wanted { shown, hotkey: text.parse().ok(), variable: Some(variable), turned_off }
    }
}

pub struct Shortcuts {
    /// `None` where the system offers no such shortcuts.
    registrar: Option<Box<dyn Registrar>>,
    /// In the order of [`ShortcutAction::ALL`], as is `held`.
    wanted: [Wanted; 3],
    /// What Windows gave to ClipCraft, and how it is shown.
    held: [Option<(HotKey, String)>; 3],
}

impl Shortcuts {
    /// `variable` reads an environment variable. A variable that is set wins
    /// over the setting.
    pub fn new(
        registrar: Option<Box<dyn Registrar>>,
        settings: &Settings,
        variable: impl Fn(&str) -> Option<String>,
    ) -> Shortcuts {
        let wanted = ShortcutAction::ALL.map(|action| {
            let from_variable = |name, can_be_off| Some(Wanted::from_variable(name, &variable(name)?, can_be_off));
            match action {
                ShortcutAction::OpenWindow => from_variable("CLIPCRAFT_HOTKEY", false),
                ShortcutAction::OpenPinned => from_variable("CLIPCRAFT_PINNED_HOTKEY", true),
                ShortcutAction::PasteNext => None,
            }
            .unwrap_or_else(|| Wanted::from_settings(settings.shortcut(action)))
        });
        Shortcuts { registrar, wanted, held: [None, None, None] }
    }

    /// Takes the shortcuts that open the window; returns what to tell the user
    /// about those that do not work.
    pub fn start(&mut self) -> Option<String> {
        let mut problems = Vec::new();
        for action in [ShortcutAction::OpenWindow, ShortcutAction::OpenPinned] {
            let wanted = &self.wanted[action as usize];
            if wanted.turned_off {
                continue;
            }
            let (shown, variable) = (wanted.shown.clone(), wanted.variable);
            let taken = match wanted.hotkey {
                Some(hotkey) => self.take(hotkey, &shown),
                None => Err(format!("{shown} is not a shortcut.")),
            };
            match taken {
                Ok(()) => self.held[action as usize] = wanted.hotkey.map(|hotkey| (hotkey, shown)),
                Err(problem) => {
                    let effect = match action {
                        ShortcutAction::OpenWindow => "ClipCraft opens from the tray icon.",
                        _ => "The Pinned tab has no shortcut.",
                    };
                    let remedy = match variable {
                        Some(name) => format!("The variable {name} sets this shortcut."),
                        None => "Choose another shortcut in Settings.".to_owned(),
                    };
                    problems.push(format!("{problem} {effect} {remedy}"));
                }
            }
        }
        (!problems.is_empty()).then(|| problems.join(" "))
    }

    /// Takes a free shortcut from every app.
    fn take(&self, hotkey: HotKey, shown: &str) -> Result<(), String> {
        if let Some(action) = self.action_of(hotkey.id()) {
            return Err(already_used(shown, action));
        }
        let registrar = self.registrar.as_ref().ok_or("Shortcuts for every app are not available here.")?;
        registrar.register(hotkey).map_err(|e| match e {
            Error::AlreadyRegistered(_) => format!("{shown} is already used by Windows or another app."),
            e => format!("{shown} cannot be used: {e}."),
        })
    }

    fn give_back(&self, hotkey: HotKey) {
        if let Some(Err(e)) = self.registrar.as_ref().map(|registrar| registrar.unregister(hotkey)) {
            eprintln!("ClipCraft shortcut: {e}");
        }
    }

    /// Takes the shortcut wanted for `action`, or its spare one if another app
    /// has the default; returns which. The error is about the wanted one.
    fn take_wanted(&self, action: ShortcutAction, wanted: &Wanted) -> Result<(HotKey, String), String> {
        let hotkey = wanted.hotkey.ok_or_else(|| format!("{} is not a shortcut.", wanted.shown))?;
        let problem = match self.take(hotkey, &wanted.shown) {
            Ok(()) => return Ok((hotkey, wanted.shown.clone())),
            Err(problem) => problem,
        };
        let default = Wanted::from_settings(ShortcutAction::PasteNext.default_shortcut()).hotkey;
        if action == ShortcutAction::PasteNext && wanted.hotkey == default {
            let shown = pretty_shortcut(SPARE_NEXT);
            if let Some(spare) = SPARE_NEXT.parse().ok().filter(|spare| self.take(*spare, &shown).is_ok()) {
                return Ok((spare, shown));
            }
        }
        Err(problem)
    }

    /// Changes the shortcut of `action` at once. On an error, which is what to
    /// tell the user, the previous one keeps working.
    pub fn change(&mut self, action: ShortcutAction, shortcut: Shortcut) -> Result<(), String> {
        if let Some(name) = self.wanted[action as usize].variable {
            return Err(format!("The variable {name} sets this shortcut."));
        }
        if let Some(problem) = shortcut.problem() {
            return Err(problem);
        }
        let wanted = Wanted::from_settings(shortcut);
        let hotkey = wanted.hotkey.ok_or_else(|| format!("{shortcut} is not a shortcut."))?;
        let index = action as usize;
        // The spare one may be held for the wanted one.
        let unchanged = self.wanted[index].hotkey == Some(hotkey);
        if self.held[index].as_ref().is_some_and(|(held, _)| unchanged || *held == hotkey) {
            self.wanted[index] = wanted;
            return Ok(());
        }
        // Also one that is not held: the stack's is taken only while needed.
        let clash = |other: &ShortcutAction| *other != action && self.wanted[*other as usize].hotkey == Some(hotkey);
        if let Some(other) = ShortcutAction::ALL.into_iter().find(clash) {
            return Err(already_used(&wanted.shown, other));
        }
        let (taken, shown) = self.take_wanted(action, &wanted)?;
        if action == ShortcutAction::PasteNext && self.held[index].is_none() {
            // It is free; no stack needs it yet.
            self.give_back(taken);
        } else if let Some((old, _)) = self.held[index].replace((taken, shown)) {
            self.give_back(old);
        }
        self.wanted[index] = wanted;
        Ok(())
    }

    /// Changes every shortcut that differs between the settings at once, so that
    /// two of them can be swapped. Returns `new` with the shortcuts that could
    /// be changed, and what to tell the user about the others. The stack's is
    /// not held afterwards.
    pub fn change_all(&mut self, old: &Settings, new: Settings) -> (Settings, Option<String>) {
        let mut settings = new;
        let differs = |action: &ShortcutAction| old.shortcut(*action) != new.shortcut(*action);
        // A variable wins over the setting, which is only kept.
        let changed: Vec<ShortcutAction> =
            ShortcutAction::ALL.into_iter().filter(differs).filter(|a| self.wanted[*a as usize].variable.is_none()).collect();
        for action in &changed {
            self.release(*action);
        }
        let mut refused = Vec::new();
        let mut problems = Vec::new();
        for action in changed {
            if let Err(problem) = self.change(action, new.shortcut(action)) {
                refused.push(action);
                problems.push(problem);
            }
        }
        for action in refused {
            let back = old.shortcut(action);
            settings.set_shortcut(action, back);
            if self.change(action, back).is_err() {
                self.wanted[action as usize] = Wanted::from_settings(back);
            }
        }
        (settings, (!problems.is_empty()).then(|| problems.join(" ")))
    }

    /// Gives the shortcut of `action` back and forgets which one it was.
    fn release(&mut self, action: ShortcutAction) {
        if let Some((hotkey, _)) = self.held[action as usize].take() {
            self.give_back(hotkey);
        }
        self.wanted[action as usize].hotkey = None;
    }

    /// Takes the stack's shortcut, or gives it back.
    pub fn hold_next(&mut self, hold: bool) {
        let index = ShortcutAction::PasteNext as usize;
        if !hold {
            if let Some((hotkey, _)) = self.held[index].take() {
                self.give_back(hotkey);
            }
            return;
        }
        if self.held[index].is_some() {
            return;
        }
        self.held[index] = self.take_wanted(ShortcutAction::PasteNext, &self.wanted[index]).ok();
    }

    /// What the shortcut that Windows reported does.
    pub fn action_of(&self, id: u32) -> Option<ShortcutAction> {
        let is_held = |action: &ShortcutAction| self.held[*action as usize].as_ref().is_some_and(|(h, _)| h.id() == id);
        ShortcutAction::ALL.into_iter().find(is_held)
    }

    /// The shortcut of `action`, if it works now.
    pub fn working(&self, action: ShortcutAction) -> Option<&str> {
        self.held[action as usize].as_ref().map(|(_, shown)| shown.as_str())
    }

    /// What Settings shows, in the order of [`ShortcutAction::ALL`].
    pub fn info(&self) -> [ShortcutInfo; 3] {
        ShortcutAction::ALL.map(|action| {
            let wanted = &self.wanted[action as usize];
            let needed = !wanted.turned_off && action != ShortcutAction::PasteNext;
            ShortcutInfo {
                shown: wanted.shown.clone(),
                variable: wanted.variable,
                works: !needed || self.held[action as usize].is_some(),
            }
        })
    }
}

/// Tells that a shortcut of ClipCraft's own already does something else.
pub fn already_used(shown: &str, action: ShortcutAction) -> String {
    format!("{shown} is already ClipCraft's shortcut for “{}”.", action.title())
}

/// "ctrl+alt+KeyV" as people write it: "Ctrl+Alt+V".
fn pretty_shortcut(text: &str) -> String {
    text.split('+')
        .map(|part| {
            let part = part.trim();
            if part.eq_ignore_ascii_case("super") || part.eq_ignore_ascii_case("win") {
                return "Win".to_owned();
            }
            let key = part.strip_prefix("Key").or_else(|| part.strip_prefix("Digit")).unwrap_or(part);
            let mut chars = key.chars();
            chars.next().map(|c| c.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join("+")
}

#[cfg(test)]
pub mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use clipcraft_core::{Settings, Shortcut, ShortcutAction};
    use global_hotkey::Error;
    use global_hotkey::hotkey::HotKey;

    use super::{Registrar, Shortcuts, pretty_shortcut};

    /// Stands for Windows: gives each shortcut to one owner only.
    #[derive(Clone, Default)]
    pub struct FakeWindows {
        pub ours: Rc<RefCell<Vec<HotKey>>>,
        pub others: Rc<RefCell<Vec<HotKey>>>,
    }

    impl FakeWindows {
        /// Lets another app have `text`.
        pub fn give_away(&self, text: &str) {
            self.others.borrow_mut().push(text.parse().unwrap());
        }

        /// Whether ClipCraft holds exactly these.
        pub fn holds(&self, texts: &[&str]) -> bool {
            let ours = self.ours.borrow();
            ours.len() == texts.len() && texts.iter().all(|text| ours.contains(&text.parse().unwrap()))
        }
    }

    impl Registrar for FakeWindows {
        fn register(&self, hotkey: HotKey) -> global_hotkey::Result<()> {
            if self.ours.borrow().contains(&hotkey) || self.others.borrow().contains(&hotkey) {
                return Err(Error::AlreadyRegistered(hotkey));
            }
            self.ours.borrow_mut().push(hotkey);
            Ok(())
        }

        fn unregister(&self, hotkey: HotKey) -> global_hotkey::Result<()> {
            let mut ours = self.ours.borrow_mut();
            let index = ours.iter().position(|h| *h == hotkey).ok_or(Error::FailedToUnRegister(hotkey))?;
            ours.remove(index);
            Ok(())
        }
    }

    const OPEN: &str = "ctrl+alt+KeyV";
    const PINNED: &str = "ctrl+alt+shift+KeyV";

    fn started(windows: &FakeWindows, settings: &Settings, variables: &[(&str, &str)]) -> (Shortcuts, Option<String>) {
        let variable = |name: &str| variables.iter().find(|(n, _)| *n == name).map(|(_, value)| (*value).to_owned());
        let mut shortcuts = Shortcuts::new(Some(Box::new(windows.clone())), settings, variable);
        let problems = shortcuts.start();
        (shortcuts, problems)
    }

    fn shortcut(text: &str) -> Shortcut {
        Shortcut::parse(text).unwrap()
    }

    #[test]
    fn a_change_takes_the_new_shortcut_and_gives_the_old_one_back() {
        let windows = FakeWindows::default();
        let (mut shortcuts, problems) = started(&windows, &Settings::default(), &[]);
        assert_eq!(problems, None);
        assert!(windows.holds(&[OPEN, PINNED]));

        shortcuts.change(ShortcutAction::OpenWindow, shortcut("super+alt+KeyC")).unwrap();
        assert!(windows.holds(&["super+alt+KeyC", PINNED]));
        assert_eq!(shortcuts.working(ShortcutAction::OpenWindow), Some("Win+Alt+C"));
        let id = "super+alt+KeyC".parse::<HotKey>().unwrap().id();
        assert_eq!(shortcuts.action_of(id), Some(ShortcutAction::OpenWindow));
        assert_eq!(shortcuts.action_of(OPEN.parse::<HotKey>().unwrap().id()), None);

        shortcuts.change(ShortcutAction::OpenWindow, ShortcutAction::OpenWindow.default_shortcut()).unwrap();
        assert!(windows.holds(&[OPEN, PINNED]));
    }

    #[test]
    fn a_refused_change_says_why_and_keeps_the_previous_shortcut() {
        let windows = FakeWindows::default();
        windows.give_away("ctrl+shift+KeyK");
        let (mut shortcuts, _) = started(&windows, &Settings::default(), &[]);
        let ctrl_v = Shortcut::key("V").unwrap().with(true, false, false);
        for (wanted, reason) in [
            (ctrl_v, "belongs to the app"),
            (shortcut("ctrl+shift+KeyK"), "Ctrl+Shift+K is already used by Windows or another app"),
            (shortcut(PINNED), "“Open the Pinned tab”"),
            (shortcut("ctrl+alt+KeyN"), "“Paste the next stack entry”"),
        ] {
            let problem = shortcuts.change(ShortcutAction::OpenWindow, wanted).unwrap_err();
            assert!(problem.contains(reason), "{problem}");
            assert!(windows.holds(&[OPEN, PINNED]), "{wanted}");
            assert_eq!(shortcuts.working(ShortcutAction::OpenWindow), Some("Ctrl+Alt+V"));
        }
        shortcuts.change(ShortcutAction::OpenWindow, shortcut(OPEN)).unwrap();
        assert!(windows.holds(&[OPEN, PINNED]), "choosing the same one changes nothing");
    }

    #[test]
    fn the_stacks_shortcut_is_checked_at_once_but_held_only_when_needed() {
        let next = ShortcutAction::PasteNext;
        let windows = FakeWindows::default();
        windows.give_away("ctrl+shift+KeyK");
        let (mut shortcuts, _) = started(&windows, &Settings::default(), &[]);
        assert!(shortcuts.change(next, shortcut("ctrl+shift+KeyK")).is_err());
        shortcuts.change(next, shortcut("ctrl+shift+KeyM")).unwrap();
        assert!(windows.holds(&[OPEN, PINNED]));

        shortcuts.hold_next(true);
        assert!(windows.holds(&[OPEN, PINNED, "ctrl+shift+KeyM"]));
        shortcuts.change(next, shortcut("ctrl+shift+KeyJ")).unwrap();
        assert!(windows.holds(&[OPEN, PINNED, "ctrl+shift+KeyJ"]), "changed while a stack is active");
        shortcuts.hold_next(false);
        assert!(windows.holds(&[OPEN, PINNED]));
    }

    #[test]
    fn only_the_default_stack_shortcut_has_a_spare_one() {
        let next = ShortcutAction::PasteNext;
        let windows = FakeWindows::default();
        let (mut shortcuts, _) = started(&windows, &Settings::default(), &[]);
        shortcuts.change(next, shortcut("ctrl+shift+KeyM")).unwrap();
        windows.give_away("ctrl+shift+KeyM");
        shortcuts.hold_next(true);
        assert_eq!(shortcuts.working(next), None);

        shortcuts.change(next, next.default_shortcut()).unwrap();
        windows.give_away("ctrl+alt+KeyN");
        shortcuts.hold_next(true);
        assert_eq!(shortcuts.working(next), Some("Ctrl+Alt+Shift+N"));
        let problem = shortcuts.change(ShortcutAction::OpenWindow, shortcut(super::SPARE_NEXT)).unwrap_err();
        assert!(problem.contains("“Paste the next stack entry”"), "{problem}");
    }

    #[test]
    fn the_stacks_shortcut_goes_back_to_the_default_while_another_app_has_it() {
        let next = ShortcutAction::PasteNext;
        for stack_active in [false, true] {
            let windows = FakeWindows::default();
            let (mut shortcuts, _) = started(&windows, &Settings::default(), &[]);
            shortcuts.change(next, shortcut("ctrl+shift+KeyM")).unwrap();
            shortcuts.hold_next(stack_active);
            windows.give_away("ctrl+alt+KeyN");

            shortcuts.change(next, next.default_shortcut()).unwrap();
            assert_eq!(shortcuts.info()[next as usize].shown, "Ctrl+Alt+N");
            if !stack_active {
                assert!(windows.holds(&[OPEN, PINNED]), "nothing is held without a stack");
                shortcuts.hold_next(true);
            }
            assert!(windows.holds(&[OPEN, PINNED, super::SPARE_NEXT]));
            shortcuts.change(next, next.default_shortcut()).unwrap();
            assert_eq!(shortcuts.working(next), Some("Ctrl+Alt+Shift+N"), "again changes nothing");

            shortcuts.change(next, shortcut("ctrl+shift+KeyM")).unwrap();
            windows.give_away(super::SPARE_NEXT);
            let problem = shortcuts.change(next, next.default_shortcut()).unwrap_err();
            assert!(problem.starts_with("Ctrl+Alt+N is already used"), "{problem}");
            assert!(windows.holds(&[OPEN, PINNED, "ctrl+shift+KeyM"]), "neither is free: the previous one stays");
        }
    }

    #[test]
    fn a_variable_wins_over_the_setting_and_cannot_be_changed_here() {
        let windows = FakeWindows::default();
        let mut settings = Settings::default();
        settings.set_shortcut(ShortcutAction::OpenWindow, shortcut("ctrl+shift+KeyJ"));
        let variables = [("CLIPCRAFT_HOTKEY", "ctrl+shift+Comma"), ("CLIPCRAFT_PINNED_HOTKEY", " ")];
        let (mut shortcuts, problems) = started(&windows, &settings, &variables);
        assert_eq!(problems, None);
        assert!(windows.holds(&["ctrl+shift+Comma"]), "an empty variable turns the Pinned shortcut off");
        let [open, pinned, next] = shortcuts.info();
        assert_eq!((open.shown.as_str(), open.variable, open.works), ("Ctrl+Shift+Comma", Some("CLIPCRAFT_HOTKEY"), true));
        assert_eq!((pinned.shown.as_str(), pinned.variable, pinned.works), ("Off", Some("CLIPCRAFT_PINNED_HOTKEY"), true));
        assert_eq!((next.shown.as_str(), next.variable), ("Ctrl+Alt+N", None));
        let problem = shortcuts.change(ShortcutAction::OpenWindow, shortcut(OPEN)).unwrap_err();
        assert!(problem.contains("CLIPCRAFT_HOTKEY"), "{problem}");
        assert!(windows.holds(&["ctrl+shift+Comma"]));
    }

    #[test]
    fn shortcuts_that_do_not_work_at_start_are_reported() {
        let windows = FakeWindows::default();
        windows.give_away(OPEN);
        let (mut shortcuts, problems) = started(&windows, &Settings::default(), &[("CLIPCRAFT_PINNED_HOTKEY", "nope")]);
        let problems = problems.unwrap();
        for part in ["Ctrl+Alt+V is already used", "in Settings", "Nope is not a shortcut", "CLIPCRAFT_PINNED_HOTKEY"] {
            assert!(problems.contains(part), "{problems}");
        }
        assert_eq!(shortcuts.info().map(|info| info.works), [false, false, true]);
        shortcuts.change(ShortcutAction::OpenWindow, shortcut("ctrl+shift+KeyJ")).unwrap();
        assert!(windows.holds(&["ctrl+shift+KeyJ"]), "nothing had to be given back");

        let mut same = Settings::default();
        same.pinned_shortcut = same.open_shortcut;
        let windows = FakeWindows::default();
        let (_, problems) = started(&windows, &same, &[]);
        assert!(problems.unwrap().contains("“Open the window”"));
        assert!(windows.holds(&[OPEN]), "the first of two equal shortcuts works");
    }

    #[test]
    fn variables_read_like_windows() {
        assert_eq!(pretty_shortcut("ctrl+alt+KeyV"), "Ctrl+Alt+V");
        assert_eq!(pretty_shortcut("shift+super+Digit1"), "Shift+Win+1");
        assert_eq!(pretty_shortcut("ctrl+alt+shift+KeyV"), "Ctrl+Alt+Shift+V");
    }
}
