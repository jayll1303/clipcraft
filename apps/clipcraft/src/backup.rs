//! Backing up to a file the user chooses, and restoring one after showing what
//! it changes.

use std::thread;

use clipcraft_core::Settings;
use clipcraft_storage::{Backup, BackupInfo, Store};
use clipcraft_ui::{RestorePreview, ThemeId, settings_changes};
use eframe::egui::{self, ViewportCommand};

use crate::files::FileRequest;
use crate::{AppEvent, ClipCraft, HISTORY_FILE, now};

/// Ends the name of a backup file.
pub const EXTENSION: &str = "clipcraft";

impl ClipCraft {
    /// Asks for a file and does the slow part, all on another thread; the
    /// result arrives as an event. One request at a time.
    pub(crate) fn ask_for_file(&mut self, request: FileRequest, frame: &eframe::Frame) {
        if self.choosing_file {
            return;
        }
        self.choosing_file = true;
        let answer = (self.ask_for_file)(&request, frame);
        let sender = self.sender.clone();
        let history = self.dir.join(HISTORY_FILE);
        let settings = self.panel.settings().to_text();
        let theme = self.panel.theme().slug().to_owned();
        thread::spawn(move || {
            let path = answer();
            sender.send(match request {
                FileRequest::SaveBackup(_) => AppEvent::BackedUp(path.map(|path| {
                    let info =
                        BackupInfo { made_at: now(), app_version: env!("CARGO_PKG_VERSION").into(), settings, theme };
                    // A connection of its own: the app keeps using the history.
                    let count = Store::open(&history).and_then(|store| store.back_up(&path, &info));
                    count.map(|count| (count, path)).map_err(|e| e.to_string())
                })),
                FileRequest::OpenBackup => {
                    if path.is_some() {
                        sender.send(AppEvent::CheckingBackup);
                    }
                    AppEvent::BackupChosen(path.map(|path| Backup::open(&path).map(Box::new).map_err(|e| e.to_string())))
                }
            });
        });
    }

    pub(crate) fn suggested_backup(&self) -> FileRequest {
        let date = self.store.local_date(now()).unwrap_or_default();
        FileRequest::SaveBackup(format!("ClipCraft {date}.{EXTENSION}"))
    }

    /// The file dialog is gone and its work done: shows the window again.
    fn file_chosen(&mut self, ctx: &egui::Context) {
        self.choosing_file = false;
        if self.visible {
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        } else {
            self.show(ctx, self.panel.tab());
        }
    }

    pub(crate) fn backed_up(&mut self, ctx: &egui::Context, result: Option<Result<(usize, std::path::PathBuf), String>>) {
        self.file_chosen(ctx);
        let Some(result) = result else { return };
        if let Some((count, path)) = self.report("Could not back up", result) {
            let entries = if count == 1 { "1 entry".to_owned() } else { format!("{count} entries") };
            self.panel.set_notice(format!("Backed up {entries} to {}. The file is not encrypted.", path.display()));
        }
    }

    pub(crate) fn backup_chosen(&mut self, ctx: &egui::Context, result: Option<Result<Box<Backup>, String>>) {
        self.file_chosen(ctx);
        let Some(result) = result else { return };
        if let Some(backup) = self.report("Could not open the backup", result) {
            self.panel.set_status(None);
            self.restoring = Some(backup);
            self.show_restore();
        }
    }

    pub(crate) fn cancel_restore(&mut self) {
        self.restoring = None;
        self.panel.set_restore(None);
    }

    /// What the settings become; the window keeps its size.
    fn restored_settings(&self, backup: &Backup) -> (Settings, ThemeId) {
        let mut settings = Settings::parse(&backup.info.settings);
        settings.window_size = self.panel.settings().window_size;
        (settings, ThemeId::from_slug(&backup.info.theme).unwrap_or(self.panel.theme()))
    }

    /// Shows what restoring the chosen backup would change by now: the history
    /// and the settings may change while the user thinks about it.
    pub(crate) fn show_restore(&mut self) {
        let Some(backup) = &self.restoring else { return };
        let preview = self.store.plan_restore(backup, &self.retention, now()).and_then(|plan| {
            let (settings, theme) = self.restored_settings(backup);
            Ok(RestorePreview {
                file: backup.path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                made: self.store.local_date(backup.info.made_at)?,
                summary: plan.summary,
                settings: settings_changes((&self.panel.settings(), self.panel.theme()), (&settings, theme)),
            })
        });
        match self.report("Could not read the backup", preview) {
            Some(preview) => self.panel.set_restore(Some(preview)),
            None => self.cancel_restore(),
        }
    }

    /// Restores the backup whose changes are shown.
    pub(crate) fn restore(&mut self, ctx: &egui::Context) {
        let Some(backup) = self.restoring.take() else { return };
        self.panel.set_restore(None);
        let restored = self.store.restore(&backup, &self.retention, now());
        if self.report("Could not restore, so nothing was changed", restored).is_none() {
            return;
        }
        // Replaced by any problem with the settings.
        self.panel.set_notice("The backup is restored.".into());
        let (_, theme) = self.restored_settings(&backup);
        self.set_theme(ctx, theme);
        let (settings, _) = self.restored_settings(&backup);
        let (settings, problem) = self.shortcuts.change_all(&self.panel.settings(), settings);
        self.set_settings(ctx, settings);
        if problem.is_some() {
            self.panel.set_status(problem);
        }
        self.show_shortcuts();
        self.reload();
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use clipcraft_core::{Captured, Settings, Shortcut, ShortcutAction};
    use clipcraft_ui::{PanelAction, ThemeId};
    use eframe::egui::{Context, RawInput};

    use crate::files::{Answer, FileRequest};
    use crate::shortcuts::Shortcuts;
    use crate::shortcuts::tests::FakeWindows;
    use crate::tests::{frame, hidden_app};
    use crate::{AppEvent, ClipCraft, EventSender, load_settings, load_theme};

    /// Does what the menu item asks for, with `answer` in the place of the
    /// user choosing a file, until the result is shown.
    fn choose(app: &mut ClipCraft, ctx: &Context, action: PanelAction, answer: Option<&Path>) {
        // Applies a changed content size, as the next frame of a window does.
        ctx.run_ui(RawInput::default(), |_| {}).textures_delta.clear();
        let (sender, receiver) = channel();
        app.sender = EventSender { sender, ctx: ctx.clone() };
        let answer = answer.map(PathBuf::from);
        app.ask_for_file = Box::new(move |_, _| -> Answer {
            let answer = answer.clone();
            Box::new(move || answer)
        });
        app.handle_action(ctx, action);
        let request = app.file_request.take().expect("a file dialog");
        app.ask_for_file(request, &eframe::Frame::_new_kittest());
        while app.choosing_file {
            let event = receiver.recv_timeout(Duration::from_secs(30)).expect("the result");
            frame(app, ctx, vec![event]);
        }
    }

    fn copy(text: &str) -> AppEvent {
        AppEvent::Captured(Captured::Text(text.into()))
    }

    fn texts(app: &ClipCraft) -> Vec<&str> {
        app.entries.iter().map(|e| e.text.as_str()).collect()
    }

    /// Two entries, a theme and settings of the user's own, backed up.
    fn backed_up(ctx: &Context, name: &str) -> (ClipCraft, PathBuf, PathBuf) {
        let (mut app, dir) = hidden_app(ctx, name);
        let path = dir.join("my.clipcraft");
        frame(&mut app, ctx, vec![copy("one"), copy("two")]);
        app.handle_action(ctx, PanelAction::SetTheme(ThemeId::Paper));
        let settings = Settings { quick_paste: false, content_scale: 110, ..app.panel.settings() };
        app.handle_action(ctx, PanelAction::SetSettings(settings));
        choose(&mut app, ctx, PanelAction::BackUp, Some(&path));
        let status = app.panel.status().unwrap();
        assert!(status.starts_with("Backed up 2 entries to ") && status.contains("not encrypted"), "{status}");
        (app, dir, path)
    }

    #[test]
    fn restoring_shows_the_changes_first_and_then_makes_them() {
        let ctx = Context::default();
        let (mut app, dir, path) = backed_up(&ctx, "restore");
        app.handle_action(&ctx, PanelAction::ClearUnpinned);
        app.handle_action(&ctx, PanelAction::SetTheme(ThemeId::Oled));
        let settings = Settings { quick_paste: true, ..app.panel.settings() };
        app.handle_action(&ctx, PanelAction::SetSettings(settings));

        choose(&mut app, &ctx, PanelAction::ChooseBackup, Some(&path));
        let preview = app.panel.restore().expect("the question").clone();
        assert_eq!((preview.file.as_str(), preview.summary.added), ("my.clipcraft", 2));
        assert_eq!(preview.settings, ["Theme: OLED → Paper", "Quick-paste with Alt+1 to Alt+9: on → off"]);
        assert!(app.entries.is_empty(), "nothing has changed yet");
        assert_eq!((app.panel.theme(), load_settings(&dir)), (ThemeId::Oled, app.panel.settings()));

        frame(&mut app, &ctx, vec![copy("two")]);
        assert_eq!(app.panel.restore().unwrap().summary.added, 1, "a new copy changes the answer");
        app.handle_action(&ctx, PanelAction::CancelRestore);
        assert_eq!((app.panel.restore(), texts(&app)), (None, vec!["two"]));

        choose(&mut app, &ctx, PanelAction::ChooseBackup, Some(&path));
        app.handle_action(&ctx, PanelAction::Restore);
        assert_eq!(texts(&app).len(), 2);
        assert_eq!(app.panel.restore(), None);
        assert_eq!(app.panel.status(), Some("The backup is restored."));
        assert_eq!((app.panel.theme(), load_theme(&dir)), (ThemeId::Paper, ThemeId::Paper));
        let settings = load_settings(&dir);
        assert_eq!((settings.quick_paste, settings.content_scale), (false, 110));
        assert_eq!(settings, app.panel.settings());
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn restored_shortcuts_work_at_once_even_when_two_are_swapped() {
        let ctx = Context::default();
        let (mut app, dir, path) = backed_up(&ctx, "restore-shortcuts");
        let windows = FakeWindows::default();
        let mut swapped = app.panel.settings();
        let (open, pinned) = (swapped.open_shortcut, swapped.pinned_shortcut);
        (swapped.open_shortcut, swapped.pinned_shortcut) = (pinned, open);
        swapped.next_shortcut = Shortcut::parse("ctrl+shift+KeyM").unwrap();
        app.panel.set_settings(swapped);
        app.shortcuts = Shortcuts::new(Some(Box::new(windows.clone())), &swapped, |_| None);
        assert_eq!(app.shortcuts.start(), None);
        windows.give_away("ctrl+alt+KeyN");
        windows.give_away("ctrl+alt+shift+KeyN");

        choose(&mut app, &ctx, PanelAction::ChooseBackup, Some(&path));
        assert_eq!(app.panel.restore().unwrap().settings.len(), 3);
        app.handle_action(&ctx, PanelAction::Restore);
        assert!(windows.holds(&["ctrl+alt+KeyV", "ctrl+alt+shift+KeyV"]));
        assert_eq!(app.shortcuts.working(ShortcutAction::OpenWindow), Some("Ctrl+Alt+V"));
        let settings = load_settings(&dir);
        assert_eq!((settings.open_shortcut, settings.pinned_shortcut), (open, pinned));
        assert_eq!(settings.next_shortcut, swapped.next_shortcut, "another app has the backup's");
        assert!(app.panel.status().unwrap().starts_with("Ctrl+Alt+N is already used"));
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn cancelled_dialogs_and_wrong_files_change_nothing() {
        let ctx = Context::default();
        let (mut app, dir) = hidden_app(&ctx, "restore-nothing");
        frame(&mut app, &ctx, vec![copy("one")]);
        for action in [PanelAction::BackUp, PanelAction::ChooseBackup] {
            choose(&mut app, &ctx, action, None);
            assert_eq!((app.panel.status(), app.panel.restore()), (None, None));
            assert!(app.visible && !app.choosing_file);
        }
        let wrong = dir.join("wrong.clipcraft");
        std::fs::write(&wrong, "hello").unwrap();
        choose(&mut app, &ctx, PanelAction::ChooseBackup, Some(&wrong));
        assert_eq!(app.panel.status(), Some("Could not open the backup: this file is not a ClipCraft backup"));
        choose(&mut app, &ctx, PanelAction::BackUp, Some(&dir.join("missing").join("a.clipcraft")));
        assert!(app.panel.status().unwrap().starts_with("Could not back up"));
        assert_eq!((app.panel.restore(), texts(&app)), (None, vec!["one"]));
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_window_stays_open_behind_the_file_dialog() {
        let ctx = Context::default();
        let (mut app, dir) = hidden_app(&ctx, "file-dialog");
        // The user has not answered yet.
        let (_answer, waiting) = channel::<PathBuf>();
        let waiting = std::sync::Arc::new(std::sync::Mutex::new(waiting));
        app.ask_for_file = Box::new(move |_, _| {
            let waiting = waiting.clone();
            Box::new(move || waiting.lock().unwrap().recv().ok())
        });
        let FileRequest::SaveBackup(name) = app.suggested_backup() else { panic!("a name") };
        assert!(name.starts_with("ClipCraft 2") && name.ends_with(".clipcraft"), "{name}");
        app.visible = true;
        for (choosing, stays) in [(true, true), (false, false)] {
            if choosing {
                app.ask_for_file(FileRequest::OpenBackup, &eframe::Frame::_new_kittest());
            }
            app.choosing_file = choosing;
            app.was_focused = true;
            frame(&mut app, &ctx, vec![]);
            assert_eq!(app.visible, stays, "without focus, choosing a file: {choosing}");
        }
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }
}
