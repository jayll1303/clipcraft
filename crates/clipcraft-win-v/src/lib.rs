//! Lets ClipCraft open with Win+V instead of Windows' clipboard panel.
//!
//! Windows keeps Win+V for itself, so `RegisterHotKey` cannot have it. A
//! low-level keyboard hook sees keys before Windows acts on them: while the
//! takeover is on, the hook swallows V (and its auto-repeat and release)
//! when the Windows key is held, presses an unassigned key so releasing Win
//! does not open Start, and opens ClipCraft when Win goes up. Nothing outside
//! this process changes and no administrator rights are needed: turning the
//! takeover off removes the hook, and the hook ends with the process, so
//! Windows' own Win+V comes back when ClipCraft quits or crashes.

use std::sync::{Arc, Mutex, PoisonError};

/// Runs on the hook's thread for each Win+V; must return quickly.
pub type OnPress = Arc<dyn Fn() + Send + Sync>;

/// Virtual-key codes the hook looks at.
pub mod vk {
    pub const LWIN: u32 = 0x5B;
    pub const RWIN: u32 = 0x5C;
    pub const V: u32 = 0x56;
    pub const LALT: u32 = 0xA4;
    /// Unassigned; pressed between other keys so Windows and apps do not
    /// take a lone Win or Alt tap as a command.
    pub const SILENT: u32 = 0xE8;
}

/// One key event as the hook sees it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Key {
    pub code: u32,
    pub down: bool,
    /// Sent by a program rather than typed.
    pub injected: bool,
    /// Ctrl, Alt or Shift is held: Win+Shift+V and the like stay with Windows.
    pub modifiers: bool,
}

/// What the hook does with a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Windows and other apps get the key as usual.
    Pass,
    /// The key never reaches Windows.
    Swallow,
    /// A new Win+V press: swallowed, and the silent key is tapped so
    /// releasing Win does not open Start.
    SwallowAndMask,
    /// Win goes up after Win+V: Windows gets it, and ClipCraft opens.
    PassAndOpen,
    /// The Alt release ClipCraft's window sends to take focus: swallowed and
    /// sent again after a silent tap, so the app that had focus does not
    /// take the lone Alt tap as "open the menu bar".
    MaskAltRelease,
}

/// The keys the hook has seen, deciding what happens to each one.
#[derive(Debug, Default)]
pub struct Keys {
    win: bool,
    /// V went down with Win held and was swallowed; its repeats and its
    /// release are swallowed too.
    v_swallowed: bool,
    /// Win+V was pressed; ClipCraft opens when Win goes up.
    open_on_release: bool,
    /// ClipCraft was just asked to open, so a sent Alt tap is expected.
    opening: bool,
    /// The sent Alt went down; its release is to be masked.
    alt_sent: bool,
}

impl Keys {
    pub const fn new() -> Keys {
        Keys { win: false, v_swallowed: false, open_on_release: false, opening: false, alt_sent: false }
    }

    pub fn key(&mut self, key: Key) -> Verdict {
        if key.down && !key.injected {
            // A typed key ends the wait for the focus Alt tap.
            self.opening = false;
            self.alt_sent = false;
        }
        match key.code {
            vk::LWIN | vk::RWIN => {
                self.win = key.down;
                if !key.down && std::mem::take(&mut self.open_on_release) {
                    self.opening = true;
                    Verdict::PassAndOpen
                } else {
                    Verdict::Pass
                }
            }
            vk::V if key.down && self.v_swallowed => Verdict::Swallow,
            vk::V if key.down && self.win && !key.modifiers => {
                self.v_swallowed = true;
                self.open_on_release = true;
                Verdict::SwallowAndMask
            }
            vk::V if !key.down && self.v_swallowed => {
                self.v_swallowed = false;
                Verdict::Swallow
            }
            vk::LALT if key.injected && key.down && self.opening => {
                self.alt_sent = true;
                Verdict::Pass
            }
            vk::LALT if key.injected && !key.down && self.alt_sent => {
                self.opening = false;
                self.alt_sent = false;
                Verdict::MaskAltRelease
            }
            _ => Verdict::Pass,
        }
    }
}

/// The Win+V takeover. Off until [`WinV::set_enabled`] turns it on.
pub struct WinV {
    on_press: OnPress,
    hook: Mutex<Option<imp::Hook>>,
}

impl WinV {
    pub fn new(on_press: impl Fn() + Send + Sync + 'static) -> WinV {
        WinV { on_press: Arc::new(on_press), hook: Mutex::new(None) }
    }

    /// Takes Win+V over by installing the hook, or gives it back to Windows
    /// by removing it.
    pub fn set_enabled(&self, enabled: bool) -> Result<(), String> {
        let mut hook = self.hook.lock().unwrap_or_else(PoisonError::into_inner);
        match (enabled, hook.take()) {
            (true, Some(running)) => *hook = Some(running),
            (true, None) => *hook = Some(imp::Hook::start(Arc::clone(&self.on_press))?),
            (false, Some(running)) => running.stop(),
            (false, None) => {}
        }
        Ok(())
    }

    pub fn is_enabled(&self) -> bool {
        self.hook.lock().unwrap_or_else(PoisonError::into_inner).is_some()
    }
}

impl Drop for WinV {
    fn drop(&mut self) {
        if let Some(hook) = self.hook.lock().unwrap_or_else(PoisonError::into_inner).take() {
            hook.stop();
        }
    }
}

/// Whether Ctrl, Alt, Shift or Win is held down in any app. Always false on
/// other systems.
pub fn modifiers_held() -> bool {
    imp::modifiers_held()
}

/// Whether a Windows key is held down in any app. Always false on other
/// systems.
pub fn win_held() -> bool {
    imp::win_held()
}

/// Whether a digit of the number pad is held down in any app. Windows treats
/// it as another key than the same digit above the letters. Always false on
/// other systems.
pub fn numpad_digit_held() -> bool {
    imp::numpad_digit_held()
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod imp {
    //! The Win32 side: the hook's thread, its message loop and the hook
    //! procedure. Only one hook runs at a time; [`super::WinV`] owns it.

    use std::sync::mpsc;
    use std::sync::{Mutex, PoisonError};
    use std::thread::JoinHandle;

    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_CLEAR, VK_CONTROL,
        VK_LWIN, VK_MENU, VK_NUMPAD0, VK_NUMPAD9, VK_RWIN, VK_SHIFT,
    };
    use windows_sys::Win32::UI::Input::{RAWINPUTDEVICE, RIDEV_REMOVE, RegisterRawInputDevices};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetMessageW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, PostThreadMessageW,
        SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_QUIT, WM_SYSKEYDOWN,
    };

    use super::{Key, Keys, OnPress, Verdict, vk};

    static KEYS: Mutex<Keys> = Mutex::new(Keys::new());
    static ON_PRESS: Mutex<Option<OnPress>> = Mutex::new(None);

    /// Marks the keys the hook sends itself, so it lets them through.
    const OWN_KEY: usize = 0x436C_6970;

    pub struct Hook {
        thread_id: u32,
        thread: JoinHandle<()>,
    }

    impl Hook {
        pub fn start(on_press: OnPress) -> Result<Hook, String> {
            *KEYS.lock().unwrap_or_else(PoisonError::into_inner) = Keys::new();
            *ON_PRESS.lock().unwrap_or_else(PoisonError::into_inner) = Some(on_press);
            let (started, result) = mpsc::channel();
            let thread = std::thread::Builder::new()
                .name("clipcraft-win-v".into())
                .spawn(move || run(&started))
                .map_err(|e| e.to_string())?;
            match result.recv() {
                Ok(Ok(thread_id)) => Ok(Hook { thread_id, thread }),
                Ok(Err(message)) => Err(message),
                Err(_) => Err("the keyboard hook thread stopped".into()),
            }
        }

        pub fn stop(self) {
            // SAFETY: posting to a thread id is safe even if the thread has
            // already ended; the call then just fails.
            unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) };
            let _ = self.thread.join();
            *ON_PRESS.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
    }

    /// Installs the hook and pumps messages until `WM_QUIT`, as a
    /// low-level hook needs its thread to keep reading messages.
    fn run(started: &mpsc::Sender<Result<u32, String>>) {
        stop_raw_keyboard_input();
        // SAFETY: plain Win32 calls; `hook_proc` matches HOOKPROC and the
        // hook is removed on this same thread before it ends.
        unsafe {
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), std::ptr::null_mut(), 0);
            if hook.is_null() {
                let _ = started.send(Err(format!("SetWindowsHookExW failed: {}", std::io::Error::last_os_error())));
                return;
            }
            let _ = started.send(Ok(GetCurrentThreadId()));
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            UnhookWindowsHookEx(hook);
        }
    }

    /// The window library registers this process for raw keyboard input,
    /// and while one of its windows has focus Windows then skips the
    /// process's own low-level hook: Win+V pressed with ClipCraft open
    /// would reach Windows. ClipCraft does not use raw keyboard input (only
    /// raw mouse motion), so the registration is dropped. Raw mouse input
    /// is a separate registration and stays.
    fn stop_raw_keyboard_input() {
        let keyboard = RAWINPUTDEVICE {
            usUsagePage: 0x01, // generic desktop controls
            usUsage: 0x06,     // keyboard
            dwFlags: RIDEV_REMOVE,
            hwndTarget: std::ptr::null_mut(),
        };
        // SAFETY: one valid RAWINPUTDEVICE with its size. Failure only
        // means Win+V is not taken over while ClipCraft has focus.
        unsafe { RegisterRawInputDevices(&keyboard, 1, size_of::<RAWINPUTDEVICE>() as u32) };
    }

    fn held(key: u16) -> bool {
        // SAFETY: GetAsyncKeyState only reads key state.
        unsafe { GetAsyncKeyState(i32::from(key)) < 0 }
    }

    pub fn modifiers_held() -> bool {
        win_held() || [VK_CONTROL, VK_MENU, VK_SHIFT].into_iter().any(held)
    }

    pub fn win_held() -> bool {
        held(VK_LWIN) || held(VK_RWIN)
    }

    pub fn numpad_digit_held() -> bool {
        // The 5 is VK_CLEAR while Num Lock is off.
        (VK_NUMPAD0..=VK_NUMPAD9).any(held) || held(VK_CLEAR)
    }

    /// Sends key events marked as the hook's own.
    pub(super) fn send(keys: &[(u32, bool)]) {
        let inputs: Vec<INPUT> = keys
            .iter()
            .map(|&(code, down)| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: code as u16,
                        wScan: 0,
                        dwFlags: if down { 0 } else { KEYEVENTF_KEYUP },
                        time: 0,
                        dwExtraInfo: OWN_KEY,
                    },
                },
            })
            .collect();
        // SAFETY: `inputs` is a valid array of INPUT for the given length.
        unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) };
    }

    fn open() {
        let on_press = ON_PRESS.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(on_press) = on_press {
            // A panic must not unwind into Windows.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| on_press()));
        }
    }

    unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 {
            // SAFETY: for WH_KEYBOARD_LL with code >= 0, lparam points to a
            // KBDLLHOOKSTRUCT for the duration of the call.
            let event = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
            if event.dwExtraInfo != OWN_KEY {
                let key = Key {
                    code: event.vkCode,
                    down: matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN),
                    injected: event.flags & LLKHF_INJECTED != 0,
                    modifiers: event.vkCode == vk::V && (held(VK_CONTROL) || held(VK_MENU) || held(VK_SHIFT)),
                };
                let verdict = KEYS.lock().unwrap_or_else(PoisonError::into_inner).key(key);
                match verdict {
                    Verdict::Pass => {}
                    Verdict::Swallow => return 1,
                    Verdict::SwallowAndMask => {
                        send(&[(vk::SILENT, true), (vk::SILENT, false)]);
                        return 1;
                    }
                    Verdict::PassAndOpen => open(),
                    Verdict::MaskAltRelease => {
                        send(&[(vk::SILENT, true), (vk::SILENT, false), (vk::LALT, false)]);
                        return 1;
                    }
                }
            }
        }
        // SAFETY: passes the event on unchanged.
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::OnPress;

    pub struct Hook;

    impl Hook {
        pub fn start(_on_press: OnPress) -> Result<Hook, String> {
            Err("Win+V can only be taken over on Windows".into())
        }

        pub fn stop(self) {}
    }

    pub fn modifiers_held() -> bool {
        false
    }

    pub fn win_held() -> bool {
        false
    }

    pub fn numpad_digit_held() -> bool {
        false
    }
}

#[cfg(all(test, windows))]
mod number_pad_tests {
    /// Presses real keys, so it runs only where nobody uses the keyboard.
    #[test]
    #[ignore = "presses keys of the number pad and above the letters"]
    fn digits_of_the_number_pad_are_told_from_those_above_the_letters() {
        let held_with = |code: u32| {
            super::imp::send(&[(code, true)]);
            std::thread::sleep(std::time::Duration::from_millis(50));
            let held = super::numpad_digit_held();
            super::imp::send(&[(code, false)]);
            std::thread::sleep(std::time::Duration::from_millis(50));
            (held, super::numpad_digit_held())
        };
        assert_eq!(held_with(0x61), (true, false), "1 of the number pad");
        assert_eq!(held_with(0x31), (false, false), "1 above the letters");
    }
}

#[cfg(test)]
mod tests {
    use super::{Key, Keys, Verdict, vk};

    fn typed(code: u32, down: bool) -> Key {
        Key { code, down, ..Key::default() }
    }

    fn sent(code: u32, down: bool) -> Key {
        Key { code, down, injected: true, ..Key::default() }
    }

    #[test]
    fn win_v_swallows_v_and_opens_when_win_goes_up() {
        let mut keys = Keys::new();
        assert_eq!(keys.key(typed(vk::LWIN, true)), Verdict::Pass);
        assert_eq!(keys.key(typed(vk::V, true)), Verdict::SwallowAndMask);
        assert_eq!(keys.key(typed(vk::V, true)), Verdict::Swallow, "auto-repeat");
        assert_eq!(keys.key(typed(vk::V, false)), Verdict::Swallow);
        assert_eq!(keys.key(typed(vk::V, true)), Verdict::SwallowAndMask, "pressed again with Win held");
        assert_eq!(keys.key(typed(vk::V, false)), Verdict::Swallow);
        assert_eq!(keys.key(typed(vk::LWIN, false)), Verdict::PassAndOpen, "opens once");
        assert_eq!(keys.key(typed(vk::V, true)), Verdict::Pass, "plain V types");
        assert_eq!(keys.key(typed(vk::LWIN, true)), Verdict::Pass);
        assert_eq!(keys.key(typed(vk::LWIN, false)), Verdict::Pass, "Win alone stays with Windows");
    }

    #[test]
    fn right_win_works_and_other_combinations_stay_with_windows() {
        let mut keys = Keys::new();
        keys.key(typed(vk::RWIN, true));
        let shift_v = Key { modifiers: true, ..typed(vk::V, true) };
        assert_eq!(keys.key(shift_v), Verdict::Pass, "Win+Shift+V and the like");
        assert_eq!(keys.key(Key { down: false, ..shift_v }), Verdict::Pass);
        assert_eq!(keys.key(typed(0x43, true)), Verdict::Pass, "Win+C");
        assert_eq!(keys.key(typed(vk::V, true)), Verdict::SwallowAndMask);
        assert_eq!(keys.key(typed(vk::RWIN, false)), Verdict::PassAndOpen);
    }

    #[test]
    fn v_released_after_win_is_still_swallowed() {
        let mut keys = Keys::new();
        keys.key(typed(vk::LWIN, true));
        assert_eq!(keys.key(typed(vk::V, true)), Verdict::SwallowAndMask);
        assert_eq!(keys.key(typed(vk::LWIN, false)), Verdict::PassAndOpen);
        assert_eq!(keys.key(typed(vk::V, false)), Verdict::Swallow);
        assert_eq!(keys.key(typed(vk::V, false)), Verdict::Pass);
    }

    #[test]
    fn focus_alt_tap_after_opening_is_masked_once() {
        let mut keys = Keys::new();
        keys.key(typed(vk::LWIN, true));
        keys.key(typed(vk::V, true));
        keys.key(typed(vk::V, false));
        assert_eq!(keys.key(typed(vk::LWIN, false)), Verdict::PassAndOpen);
        assert_eq!(keys.key(sent(vk::LALT, true)), Verdict::Pass, "Windows needs the Alt press to allow focus");
        assert_eq!(keys.key(sent(vk::LALT, false)), Verdict::MaskAltRelease);
        assert_eq!(keys.key(sent(vk::LALT, true)), Verdict::Pass);
        assert_eq!(keys.key(sent(vk::LALT, false)), Verdict::Pass, "only the first tap after opening");
    }

    #[test]
    fn typed_alt_and_alt_without_opening_are_left_alone() {
        let mut keys = Keys::new();
        assert_eq!(keys.key(sent(vk::LALT, true)), Verdict::Pass);
        assert_eq!(keys.key(sent(vk::LALT, false)), Verdict::Pass, "no Win+V before");

        keys.key(typed(vk::LWIN, true));
        keys.key(typed(vk::V, true));
        keys.key(typed(vk::LWIN, false));
        assert_eq!(keys.key(typed(vk::LALT, true)), Verdict::Pass);
        assert_eq!(keys.key(typed(vk::LALT, false)), Verdict::Pass, "the user's own Alt");
        assert_eq!(keys.key(sent(vk::LALT, true)), Verdict::Pass);
        assert_eq!(keys.key(sent(vk::LALT, false)), Verdict::Pass, "typing ended the wait");
    }
}
