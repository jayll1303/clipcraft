//! Starting ClipCraft when the user signs in, through the user's own `Run` key
//! in the Windows registry. That needs no administrator rights. ClipCraft only
//! ever writes and deletes its one value there; Task Manager keeps the user's
//! on/off choice in a separate key, which ClipCraft reads and never changes.

use std::path::{Path, PathBuf};

use clipcraft_core::StartupState;

/// Names ClipCraft's value among those of other apps. Another app is called
/// ClipCraft too, so the plain name could overwrite its value.
const VALUE_NAME: &str = "jayll1303.ClipCraft";
/// Windows does not run longer commands from the `Run` key.
const MAX_COMMAND: usize = 260;
const HIDDEN: &str = "--hidden";

/// ClipCraft's place in the list of apps Windows starts at sign-in.
pub struct Startup {
    /// Holds the `Run` and `Explorer\StartupApproved\Run` keys, under
    /// `HKEY_CURRENT_USER`.
    #[cfg_attr(not(windows), allow(dead_code))]
    key: String,
    /// The program to start: this one.
    exe: Option<PathBuf>,
}

impl Default for Startup {
    fn default() -> Self {
        Startup { key: r"Software\Microsoft\Windows\CurrentVersion".into(), exe: std::env::current_exe().ok() }
    }
}

impl Startup {
    pub fn new() -> Startup {
        Startup::default()
    }

    /// Uses another key of the current user, so tests leave the real list
    /// alone.
    pub fn at(key: &str, exe: &Path) -> Startup {
        Startup { key: key.into(), exe: Some(exe.into()) }
    }

    /// What Windows will do at the next sign-in. Read anew each time, as the
    /// user can change it outside ClipCraft.
    pub fn state(&self) -> StartupState {
        let Some(exe) = &self.exe else { return StartupState::Unavailable };
        match self.read() {
            Err(_) => StartupState::Unavailable,
            Ok(None) => StartupState::Off,
            Ok(Some(entry)) if entry.turned_off => StartupState::TurnedOffInWindows,
            Ok(Some(entry)) => {
                let program = program_of(&entry.command);
                if !same_file(Path::new(program), exe) {
                    StartupState::OtherPath(program.to_owned())
                } else if is_gone(exe) {
                    StartupState::Missing(program.to_owned())
                } else {
                    StartupState::On
                }
            }
        }
    }

    /// Adds this program to the list, or takes ClipCraft out of it.
    pub fn set(&self, on: bool) -> Result<(), String> {
        if !on {
            return self.delete().map_err(|e| e.to_string());
        }
        let exe = self.exe.as_ref().ok_or("the path of clipcraft.exe is unknown")?;
        if is_gone(exe) {
            return Err("clipcraft.exe was moved or deleted; open ClipCraft from its new place first".into());
        }
        let command = command_for(exe)?;
        self.write(&command).map_err(|e| e.to_string())
    }
}

/// ClipCraft's value as it is in the registry.
struct Entry {
    command: String,
    turned_off: bool,
}

fn command_for(exe: &Path) -> Result<String, String> {
    let exe = exe.to_str().ok_or("the path of clipcraft.exe has characters Windows cannot start it by")?;
    let command = format!("\"{exe}\" {HIDDEN}");
    if command.encode_utf16().count() > MAX_COMMAND {
        return Err("the path of clipcraft.exe is too long for Windows; move it to a shorter one".into());
    }
    Ok(command)
}

/// The program in a command line, without its quotes and arguments.
fn program_of(command: &str) -> &str {
    let command = command.trim();
    match command.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(rest),
        None => command.strip_suffix(HIDDEN).unwrap_or(command).trim_end(),
    }
}

/// Windows ignores case in paths, and one file can have several paths.
fn same_file(a: &Path, b: &Path) -> bool {
    let lower = |path: &Path| path.to_string_lossy().to_lowercase();
    lower(a) == lower(b) || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Whether the program was moved or deleted. A path that cannot be checked
/// counts as there.
fn is_gone(exe: &Path) -> bool {
    matches!(exe.try_exists(), Ok(false))
}

#[cfg(windows)]
mod imp {
    use std::io::{ErrorKind, Result};

    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};

    use super::{Entry, Startup, VALUE_NAME};

    /// `None` instead of an error when the key or value does not exist.
    fn if_found<T>(result: Result<T>) -> Result<Option<T>> {
        match result {
            Ok(value) => Ok(Some(value)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    impl Startup {
        fn run_key(&self) -> String {
            format!(r"{}\Run", self.key)
        }

        pub(super) fn read(&self) -> Result<Option<Entry>> {
            let user = RegKey::predef(HKEY_CURRENT_USER);
            let Some(run) = if_found(user.open_subkey(self.run_key()))? else { return Ok(None) };
            let Some(command) = if_found(run.get_value::<String, _>(VALUE_NAME))? else { return Ok(None) };
            let approved = format!(r"{}\Explorer\StartupApproved\Run", self.key);
            let choice = match if_found(user.open_subkey(approved))? {
                Some(key) => if_found(key.get_raw_value(VALUE_NAME))?,
                None => None,
            };
            // Without a value the app starts. An odd first byte means the
            // user turned it off.
            let turned_off = choice.is_some_and(|value| value.bytes.first().is_some_and(|byte| byte & 1 == 1));
            Ok(Some(Entry { command, turned_off }))
        }

        pub(super) fn write(&self, command: &str) -> Result<()> {
            let (run, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey_with_flags(self.run_key(), KEY_SET_VALUE)?;
            run.set_value(VALUE_NAME, &command)
        }

        pub(super) fn delete(&self) -> Result<()> {
            let user = RegKey::predef(HKEY_CURRENT_USER);
            let Some(run) = if_found(user.open_subkey_with_flags(self.run_key(), KEY_SET_VALUE))? else {
                return Ok(());
            };
            if_found(run.delete_value(VALUE_NAME)).map(drop)
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::io::{Error, ErrorKind, Result};

    use super::{Entry, Startup};

    impl Startup {
        pub(super) fn read(&self) -> Result<Option<Entry>> {
            Err(ErrorKind::Unsupported.into())
        }

        pub(super) fn write(&self, _command: &str) -> Result<()> {
            Err(Error::other("ClipCraft can only start with Windows"))
        }

        pub(super) fn delete(&self) -> Result<()> {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{command_for, program_of};

    #[test]
    fn the_command_starts_the_program_hidden_and_names_it_again() {
        let command = command_for(Path::new(r"C:\Program Files\Đồ hoạ\clipcraft.exe")).unwrap();
        assert_eq!(command, r#""C:\Program Files\Đồ hoạ\clipcraft.exe" --hidden"#);
        assert_eq!(program_of(&command), r"C:\Program Files\Đồ hoạ\clipcraft.exe");
        assert_eq!(program_of(r"C:\My apps\clipcraft.exe --hidden"), r"C:\My apps\clipcraft.exe", "without quotes");
    }

    #[test]
    fn a_path_too_long_for_windows_is_refused() {
        let long = format!(r"C:\{}\clipcraft.exe", "a".repeat(240));
        assert!(command_for(Path::new(&long)).unwrap_err().contains("too long"));
    }
}

/// These use a key of their own under `HKEY_CURRENT_USER\Software`, never the
/// real list of startup apps.
#[cfg(all(test, windows))]
mod registry_tests {
    use std::path::{Path, PathBuf};

    use clipcraft_core::StartupState;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_ALL_ACCESS, REG_BINARY, REG_OPTION_VOLATILE};
    use winreg::{RegKey, RegValue};

    use super::{Startup, VALUE_NAME};

    /// A key that is deleted after the test, and by Windows at sign-out if the
    /// test is killed. Its programs are empty files in a folder of its own.
    struct TestKey {
        path: String,
        key: RegKey,
        folder: PathBuf,
    }

    impl TestKey {
        fn new(name: &str) -> TestKey {
            let path = format!(r"Software\clipcraft-test-{name}-{}", std::process::id());
            let user = RegKey::predef(HKEY_CURRENT_USER);
            let (key, _) = user.create_subkey_with_options_flags(&path, REG_OPTION_VOLATILE, KEY_ALL_ACCESS).unwrap();
            let folder = std::env::temp_dir().join(format!("clipcraft-startup-{name}-{}", std::process::id()));
            TestKey { path, key, folder }
        }

        fn subkey(&self, name: &str) -> RegKey {
            self.key.create_subkey_with_options_flags(name, REG_OPTION_VOLATILE, KEY_ALL_ACCESS).unwrap().0
        }

        /// The path of a program that exists.
        fn exe(&self, folder: &str) -> String {
            let folder = self.folder.join(folder);
            std::fs::create_dir_all(&folder).unwrap();
            let exe = folder.join("clipcraft.exe");
            std::fs::write(&exe, "").unwrap();
            exe.to_str().unwrap().to_owned()
        }

        fn startup(&self, exe: &str) -> Startup {
            Startup::at(&self.path, Path::new(exe))
        }
    }

    impl Drop for TestKey {
        fn drop(&mut self) {
            let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&self.path);
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    fn names(key: &RegKey) -> Vec<String> {
        key.enum_values().map(|value| value.unwrap().0).collect()
    }

    #[test]
    fn turning_it_off_removes_only_what_turning_it_on_added() {
        let test = TestKey::new("on-off");
        let run = test.subkey("Run");
        run.set_value("ClipCraft", &"another app").unwrap();
        let exe = test.exe("app");
        let startup = test.startup(&exe);
        assert_eq!(startup.state(), StartupState::Off, "the other ClipCraft is not this one");

        startup.set(true).unwrap();
        assert_eq!(startup.state(), StartupState::On);
        assert_eq!(run.get_value::<String, _>(VALUE_NAME).unwrap(), format!("\"{exe}\" --hidden"));

        startup.set(false).unwrap();
        assert_eq!(startup.state(), StartupState::Off);
        assert_eq!(names(&run), ["ClipCraft"]);
        assert_eq!(run.get_value::<String, _>("ClipCraft").unwrap(), "another app");
        startup.set(false).unwrap();
    }

    #[test]
    fn a_missing_list_is_off_and_can_be_turned_off() {
        let test = TestKey::new("missing");
        let startup = test.startup(&test.exe("app"));
        assert_eq!(startup.state(), StartupState::Off);
        startup.set(false).unwrap();
    }

    #[test]
    fn the_choice_made_in_task_manager_shows_and_is_kept() {
        let test = TestKey::new("task-manager");
        test.subkey("Run");
        test.subkey("Explorer");
        test.subkey(r"Explorer\StartupApproved");
        let approved = test.subkey(r"Explorer\StartupApproved\Run");
        let choose = |byte: u8| {
            let mut bytes = vec![0; 12];
            bytes[0] = byte;
            approved.set_raw_value(VALUE_NAME, &RegValue { bytes, vtype: REG_BINARY }).unwrap();
        };
        let startup = test.startup(&test.exe("app"));
        choose(3);
        assert_eq!(startup.state(), StartupState::Off, "not on the list at all");
        startup.set(true).unwrap();
        assert_eq!(startup.state(), StartupState::TurnedOffInWindows);
        assert_eq!(approved.get_raw_value(VALUE_NAME).unwrap().bytes[0], 3, "still the user's choice");
        choose(2);
        assert_eq!(startup.state(), StartupState::On);
        choose(7);
        assert_eq!(startup.state(), StartupState::TurnedOffInWindows);
        startup.set(false).unwrap();
        assert_eq!(startup.state(), StartupState::Off);
    }

    #[test]
    fn a_moved_program_shows_the_old_path_until_it_is_turned_on_again() {
        let test = TestKey::new("moved");
        test.subkey("Run");
        let (old, new) = (test.exe("old"), test.exe("new"));
        test.startup(&old).set(true).unwrap();
        assert_eq!(test.startup(&old.to_uppercase()).state(), StartupState::On, "case does not matter");

        let moved = test.startup(&new);
        assert_eq!(moved.state(), StartupState::OtherPath(old.clone()));
        moved.set(true).unwrap();
        assert_eq!(moved.state(), StartupState::On);
        assert_eq!(test.startup(&old).state(), StartupState::OtherPath(new));
    }

    #[test]
    fn a_program_moved_while_it_runs_is_not_on_and_cannot_be_turned_on() {
        let test = TestKey::new("gone");
        let run = test.subkey("Run");
        let exe = test.exe("app");
        let startup = test.startup(&exe);
        startup.set(true).unwrap();
        std::fs::remove_file(&exe).unwrap();
        assert_eq!(startup.state(), StartupState::Missing(exe.clone()));
        assert!(startup.set(true).unwrap_err().contains("moved or deleted"));
        startup.set(false).unwrap();
        assert_eq!(startup.state(), StartupState::Off);
        startup.set(true).unwrap_err();
        assert!(names(&run).is_empty(), "a path without a program is not registered");
    }

    #[test]
    fn another_path_to_the_same_file_is_this_program() {
        let test = TestKey::new("same-file");
        test.subkey("Run");
        let exe = std::env::current_exe().unwrap();
        let folder = exe.parent().unwrap();
        let detour = folder.join("..").join(folder.file_name().unwrap()).join(exe.file_name().unwrap());
        test.startup(detour.to_str().unwrap()).set(true).unwrap();
        assert_eq!(test.startup(exe.to_str().unwrap()).state(), StartupState::On);
    }
}
