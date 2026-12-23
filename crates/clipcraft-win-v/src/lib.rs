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

/// How often the hook is checked, in milliseconds. Microsoft documents that
/// Windows may remove a hook that answers too late, as on an overloaded
/// computer, without a way to find out. So the hook is installed again if it
/// saw no key since the last check; see [`Keys::may_be_lost`].
const CHECK_EVERY: u32 = 10_000;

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
    /// A Windows key is held, not counting this event.
    pub win: bool,
    /// Ctrl, Alt or Shift is held: Win+Shift+V and the like stay with Windows.
    pub modifiers: bool,
    /// When it happened, in milliseconds; wraps around.
    pub time: u32,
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

/// Longest wait for the next repeat of a held key. The keyboard settings go up
/// to one second.
const REPEAT_GAP: u32 = 1500;

/// A V that went down and has not been seen going up. Its release is not
/// always seen: Windows shows the hook no keys while the screen is locked or an
/// app running as administrator has focus. So a V that comes long after the
/// last one is a new press, not a repeat.
#[derive(Debug, Clone, Copy)]
struct HeldV {
    /// Windows never got it, so it must not get the release either.
    swallowed: bool,
    last: u32,
}

/// The keys the hook has seen, deciding what happens to each one. Whether the
/// Windows key is held is asked from Windows each time instead, for the same
/// reason: a missed release would turn every later V into Win+V.
#[derive(Debug, Default)]
pub struct Keys {
    /// V as typed, and as sent by a program.
    typed_v: Option<HeldV>,
    sent_v: Option<HeldV>,
    /// Win+V was pressed; ClipCraft opens when Win goes up.
    open_on_release: bool,
    /// ClipCraft was just asked to open, so a sent Alt tap is expected.
    opening: bool,
    /// The sent Alt went down; its release is to be masked.
    alt_sent: bool,
    /// A key came since the last [`Keys::may_be_lost`].
    seen: bool,
}

impl Keys {
    pub const fn new() -> Keys {
        Keys { typed_v: None, sent_v: None, open_on_release: false, opening: false, alt_sent: false, seen: false }
    }

    /// Whether to install the hook again. A key seen since the last call shows
    /// that the hook is there, and that someone is typing, when a key could get
    /// lost between the old hook and the new one. For the same reason it waits
    /// while Windows says that one of the hook's keys is `held`. A held V that
    /// Windows never got is not among those, but it repeats, so it is seen.
    pub fn may_be_lost(&mut self, held: bool) -> bool {
        let seen = std::mem::take(&mut self.seen);
        !seen && !held
    }

    pub fn key(&mut self, key: Key) -> Verdict {
        self.seen = true;
        if key.down && !key.injected {
            // A typed key ends the wait for the focus Alt tap.
            self.opening = false;
            self.alt_sent = false;
        }
        match key.code {
            vk::LWIN | vk::RWIN if key.down => {
                if !key.win {
                    // A new press: the release after an earlier Win+V was missed.
                    self.open_on_release = false;
                }
                Verdict::Pass
            }
            vk::LWIN | vk::RWIN if std::mem::take(&mut self.open_on_release) => {
                self.opening = true;
                Verdict::PassAndOpen
            }
            vk::V if key.down => self.v_down(key),
            vk::V => {
                let held = if key.injected { &mut self.sent_v } else { &mut self.typed_v };
                if held.take().is_some_and(|v| v.swallowed) { Verdict::Swallow } else { Verdict::Pass }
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

    fn v_down(&mut self, key: Key) -> Verdict {
        let win_v = key.win && !key.modifiers;
        let still_held = |v: Option<HeldV>| v.filter(|v| key.time.wrapping_sub(v.last) <= REPEAT_GAP);
        let typed = still_held(self.typed_v);
        let repeated = if key.injected { still_held(self.sent_v) } else { typed };
        let verdict = match repeated {
            Some(v) if v.swallowed => Verdict::Swallow,
            // Win+Shift+V whose Shift went up first, or Win+Alt+V after the
            // program below let go of Alt: neither is a new Win+V.
            Some(_) if win_v && !key.injected => Verdict::Swallow,
            Some(_) => Verdict::Pass,
            // V is held in a combination that was left to other programs, and
            // one of them answers it with Win+V to open Windows' panel. Win+V
            // Panel Tweaks does so for Win+Alt+V.
            None if win_v && key.injected && typed.is_some_and(|v| !v.swallowed) => Verdict::Pass,
            None if win_v => {
                self.open_on_release = true;
                Verdict::SwallowAndMask
            }
            None => Verdict::Pass,
        };
        let swallowed = repeated.map_or(verdict != Verdict::Pass, |v| v.swallowed);
        let held = if key.injected { &mut self.sent_v } else { &mut self.typed_v };
        *held = Some(HeldV { swallowed, last: key.time });
        verdict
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
            (true, None) => *hook = Some(imp::Hook::start(Arc::clone(&self.on_press), CHECK_EVERY)?),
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
        CallNextHookEx, DispatchMessageW, GetMessageW, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, PostThreadMessageW,
        SetTimer, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_QUIT,
        WM_SYSKEYDOWN, WM_TIMER,
    };

    use super::{Key, Keys, OnPress, Verdict, vk};

    static KEYS: Mutex<Keys> = Mutex::new(Keys::new());
    static ON_PRESS: Mutex<Option<OnPress>> = Mutex::new(None);

    /// Marks the keys the hook sends itself, so it lets them through.
    const OWN_KEY: usize = 0x436C_6970;

    #[cfg(test)]
    const LOSE_HOOK: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP;

    pub struct Hook {
        thread_id: u32,
        thread: JoinHandle<()>,
    }

    impl Hook {
        pub fn start(on_press: OnPress, check_every: u32) -> Result<Hook, String> {
            *KEYS.lock().unwrap_or_else(PoisonError::into_inner) = Keys::new();
            *ON_PRESS.lock().unwrap_or_else(PoisonError::into_inner) = Some(on_press);
            let (started, result) = mpsc::channel();
            let thread = std::thread::Builder::new()
                .name("clipcraft-win-v".into())
                .spawn(move || run(&started, check_every))
                .map_err(|e| e.to_string())?;
            match result.recv() {
                Ok(Ok(thread_id)) => Ok(Hook { thread_id, thread }),
                Ok(Err(message)) => Err(message),
                Err(_) => Err("the keyboard hook thread stopped".into()),
            }
        }

        /// Removes the hook behind its thread's back, as Windows may.
        #[cfg(test)]
        pub fn lose(&self) {
            // SAFETY: as in `stop`.
            unsafe { PostThreadMessageW(self.thread_id, LOSE_HOOK, 0, 0) };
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
    fn run(started: &mpsc::Sender<Result<u32, String>>, check_every: u32) {
        stop_raw_keyboard_input();
        // SAFETY: plain Win32 calls; the hook is removed on this same thread
        // before it ends, and the timer ends with the thread.
        unsafe {
            let mut hook = install();
            if hook.is_null() {
                let _ = started.send(Err(format!("SetWindowsHookExW failed: {}", std::io::Error::last_os_error())));
                return;
            }
            let _ = started.send(Ok(GetCurrentThreadId()));
            SetTimer(std::ptr::null_mut(), 0, check_every, None);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if msg.message == WM_TIMER && may_be_lost() {
                    // The new hook is there before the old one goes. Microsoft
                    // does not say what happens to a key pressed at this very
                    // moment, so it could be missed.
                    let renewed = install();
                    if !renewed.is_null() {
                        UnhookWindowsHookEx(hook);
                        hook = renewed;
                    }
                }
                #[cfg(test)]
                if msg.message == LOSE_HOOK {
                    UnhookWindowsHookEx(hook);
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            UnhookWindowsHookEx(hook);
        }
    }

    fn may_be_lost() -> bool {
        let held = [VK_LWIN, VK_RWIN, VK_MENU, vk::V as u16].into_iter().any(held);
        KEYS.lock().unwrap_or_else(PoisonError::into_inner).may_be_lost(held)
    }

    fn install() -> HHOOK {
        // SAFETY: `hook_proc` matches HOOKPROC and lives as long as the process.
        unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), std::ptr::null_mut(), 0) }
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
                    win: matches!(event.vkCode, vk::V | vk::LWIN | vk::RWIN) && (held(VK_LWIN) || held(VK_RWIN)),
                    modifiers: event.vkCode == vk::V && (held(VK_CONTROL) || held(VK_MENU) || held(VK_SHIFT)),
                    time: event.time,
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
        pub fn start(_on_press: OnPress, _check_every: u32) -> Result<Hook, String> {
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

    const SHIFT: u32 = 0xA0;
    const L: u32 = 0x4C;

    /// The hook together with Windows' own record of the held keys, which
    /// swallowed keys do not change but missed ones do.
    #[derive(Default)]
    struct Keyboard {
        keys: Keys,
        held: Vec<u32>,
        time: u32,
    }

    impl Keyboard {
        /// A key the hook does not get to see.
        fn missed(&mut self, code: u32, down: bool) {
            self.held.retain(|held| *held != code);
            if down {
                self.held.push(code);
            }
        }

        fn event(&mut self, code: u32, down: bool, injected: bool) -> Verdict {
            self.time = self.time.wrapping_add(30);
            let any = |codes: &[u32]| codes.iter().any(|code| self.held.contains(code));
            let (win, modifiers) = (any(&[vk::LWIN, vk::RWIN]), any(&[SHIFT, vk::LALT]));
            let verdict = self.keys.key(Key { code, down, injected, win, modifiers, time: self.time });
            if matches!(verdict, Verdict::Pass | Verdict::PassAndOpen) {
                self.missed(code, down);
            }
            verdict
        }

        fn down(&mut self, code: u32) -> Verdict {
            self.event(code, true, false)
        }

        fn up(&mut self, code: u32) -> Verdict {
            self.event(code, false, false)
        }

        fn send(&mut self, code: u32, down: bool) -> Verdict {
            self.event(code, down, true)
        }

        fn wait(&mut self, milliseconds: u32) {
            self.time = self.time.wrapping_add(milliseconds);
        }
    }

    #[test]
    fn win_v_swallows_v_and_opens_when_win_goes_up() {
        let mut keys = Keyboard { time: u32::MAX - 100, ..Keyboard::default() };
        assert_eq!(keys.down(vk::LWIN), Verdict::Pass);
        assert_eq!(keys.down(vk::V), Verdict::SwallowAndMask);
        assert_eq!(keys.down(vk::V), Verdict::Swallow, "auto-repeat");
        assert_eq!(keys.up(vk::V), Verdict::Swallow);
        assert_eq!(keys.down(vk::V), Verdict::SwallowAndMask, "pressed again with Win held");
        assert_eq!(keys.up(vk::V), Verdict::Swallow);
        assert_eq!(keys.up(vk::LWIN), Verdict::PassAndOpen, "opens once");
        assert_eq!(keys.down(vk::V), Verdict::Pass, "plain V types");
        assert_eq!(keys.up(vk::V), Verdict::Pass);
        assert_eq!(keys.down(vk::LWIN), Verdict::Pass);
        assert_eq!(keys.up(vk::LWIN), Verdict::Pass, "Win alone stays with Windows");
    }

    #[test]
    fn right_win_works_and_other_combinations_stay_with_windows() {
        let mut keys = Keyboard::default();
        keys.down(vk::RWIN);
        keys.down(SHIFT);
        assert_eq!(keys.down(vk::V), Verdict::Pass, "Win+Shift+V and the like");
        assert_eq!(keys.down(vk::V), Verdict::Pass);
        assert_eq!(keys.up(vk::V), Verdict::Pass);
        keys.up(SHIFT);
        assert_eq!(keys.down(0x43), Verdict::Pass, "Win+C");
        assert_eq!(keys.down(vk::V), Verdict::SwallowAndMask);
        assert_eq!(keys.up(vk::RWIN), Verdict::PassAndOpen);
    }

    #[test]
    fn v_released_after_win_is_still_swallowed() {
        let mut keys = Keyboard::default();
        keys.down(vk::LWIN);
        assert_eq!(keys.down(vk::V), Verdict::SwallowAndMask);
        assert_eq!(keys.up(vk::LWIN), Verdict::PassAndOpen);
        assert_eq!(keys.down(vk::V), Verdict::Swallow, "auto-repeat does not type into ClipCraft");
        assert_eq!(keys.up(vk::V), Verdict::Swallow);
        assert_eq!(keys.up(vk::V), Verdict::Pass);
    }

    #[test]
    fn letting_go_of_shift_first_does_not_turn_win_shift_v_into_win_v() {
        let mut keys = Keyboard::default();
        keys.down(vk::LWIN);
        keys.down(SHIFT);
        assert_eq!(keys.down(vk::V), Verdict::Pass);
        keys.up(SHIFT);
        assert_eq!(keys.down(vk::V), Verdict::Swallow, "a repeat, not a new Win+V");
        assert_eq!(keys.up(vk::V), Verdict::Pass, "Windows saw it go down");
        assert_eq!(keys.up(vk::LWIN), Verdict::Pass, "ClipCraft does not open");
    }

    #[test]
    fn a_win_release_missed_on_the_lock_screen_does_not_eat_a_typed_v() {
        let mut keys = Keyboard::default();
        keys.down(vk::LWIN);
        keys.down(L);
        keys.missed(L, false);
        keys.missed(vk::LWIN, false);
        assert_eq!(keys.down(vk::V), Verdict::Pass);
        assert_eq!(keys.up(vk::V), Verdict::Pass);
    }

    #[test]
    fn a_win_press_missed_in_an_administrators_app_still_counts() {
        let mut keys = Keyboard::default();
        keys.missed(vk::LWIN, true);
        assert_eq!(keys.down(vk::V), Verdict::SwallowAndMask);
        assert_eq!(keys.up(vk::V), Verdict::Swallow);
        assert_eq!(keys.up(vk::LWIN), Verdict::PassAndOpen);
    }

    #[test]
    fn releases_missed_after_win_v_change_nothing_later() {
        let mut keys = Keyboard::default();
        keys.down(vk::LWIN);
        assert_eq!(keys.down(vk::V), Verdict::SwallowAndMask);
        keys.missed(vk::LWIN, false);
        keys.wait(5000);
        assert_eq!(keys.down(vk::V), Verdict::Pass, "a new V, not a repeat");
        assert_eq!(keys.up(vk::V), Verdict::Pass);
        assert_eq!(keys.down(vk::LWIN), Verdict::Pass);
        assert_eq!(keys.up(vk::LWIN), Verdict::Pass, "Win alone opens Start, not ClipCraft");
    }

    /// The keys Win+V Panel Tweaks sends when it gets Win+Alt+V: a silent tap,
    /// Alt up, then Win+V, all while the user still holds the real keys.
    #[test]
    fn a_program_that_answers_win_alt_v_with_win_v_gets_windows_panel() {
        let mut keys = Keyboard::default();
        keys.down(vk::LWIN);
        keys.down(vk::LALT);
        assert_eq!(keys.down(vk::V), Verdict::Pass);
        keys.send(vk::SILENT, true);
        keys.send(vk::SILENT, false);
        assert_eq!(keys.send(vk::LALT, false), Verdict::Pass);
        assert_eq!(keys.send(vk::V, true), Verdict::Pass);
        assert_eq!(keys.send(vk::V, false), Verdict::Pass);
        assert_eq!(keys.down(vk::V), Verdict::Swallow, "the held V does not open anything else");
        assert_eq!(keys.up(vk::V), Verdict::Pass);
        assert_eq!(keys.up(vk::LALT), Verdict::Pass);
        assert_eq!(keys.up(vk::LWIN), Verdict::Pass, "ClipCraft stays closed");

        keys.down(vk::LWIN);
        assert_eq!(keys.down(vk::V), Verdict::SwallowAndMask, "Win+V itself is still ClipCraft's");
    }

    #[test]
    fn win_v_from_a_macro_or_the_on_screen_keyboard_opens_clipcraft() {
        let mut keys = Keyboard::default();
        keys.send(vk::LWIN, true);
        assert_eq!(keys.send(vk::V, true), Verdict::SwallowAndMask);
        assert_eq!(keys.send(vk::V, false), Verdict::Swallow);
        assert_eq!(keys.send(vk::LWIN, false), Verdict::PassAndOpen);
    }

    #[test]
    fn focus_alt_tap_after_opening_is_masked_once() {
        let mut keys = Keyboard::default();
        keys.down(vk::LWIN);
        keys.down(vk::V);
        keys.up(vk::V);
        assert_eq!(keys.up(vk::LWIN), Verdict::PassAndOpen);
        assert_eq!(keys.send(vk::LALT, true), Verdict::Pass, "Windows needs the Alt press to allow focus");
        assert_eq!(keys.send(vk::LALT, false), Verdict::MaskAltRelease);
        assert_eq!(keys.send(vk::LALT, true), Verdict::Pass);
        assert_eq!(keys.send(vk::LALT, false), Verdict::Pass, "only the first tap after opening");
    }

    #[test]
    fn the_hook_is_installed_again_only_after_a_quiet_time_with_no_key_held() {
        let mut keys = Keyboard::default();
        assert!(keys.keys.may_be_lost(false), "it saw nothing");
        keys.down(L);
        assert!(!keys.keys.may_be_lost(false), "someone types, and the hook works");
        assert!(keys.keys.may_be_lost(false), "nothing since then");
        assert!(!keys.keys.may_be_lost(true));

        keys.down(vk::LWIN);
        assert_eq!(keys.down(vk::V), Verdict::SwallowAndMask);
        assert!(!keys.keys.may_be_lost(false));
        assert_eq!(keys.down(vk::V), Verdict::Swallow);
        assert!(!keys.keys.may_be_lost(false), "a held V repeats");
    }

    #[test]
    fn typed_alt_and_alt_without_opening_are_left_alone() {
        let mut keys = Keyboard::default();
        assert_eq!(keys.send(vk::LALT, true), Verdict::Pass);
        assert_eq!(keys.send(vk::LALT, false), Verdict::Pass, "no Win+V before");

        keys.down(vk::LWIN);
        keys.down(vk::V);
        keys.up(vk::LWIN);
        assert_eq!(keys.down(vk::LALT), Verdict::Pass);
        assert_eq!(keys.up(vk::LALT), Verdict::Pass, "the user's own Alt");
        assert_eq!(keys.send(vk::LALT, true), Verdict::Pass);
        assert_eq!(keys.send(vk::LALT, false), Verdict::Pass, "typing ended the wait");
    }
}

/// These press real keys, so they run only on a computer nobody is using.
#[cfg(all(test, windows))]
#[allow(unsafe_code)]
mod live_tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
    };

    use super::{imp::Hook, vk};

    /// Sends one key as another program would.
    fn send(code: u32, down: bool) {
        let ki = KEYBDINPUT {
            wVk: code as u16,
            wScan: 0,
            dwFlags: if down { 0 } else { KEYEVENTF_KEYUP },
            time: 0,
            dwExtraInfo: 0,
        };
        let input = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } };
        // SAFETY: one valid INPUT with its size.
        assert_eq!(unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) }, 1, "no desktop to press keys on");
        std::thread::sleep(Duration::from_millis(20));
    }

    fn press_win_v() {
        for (code, down) in [(vk::LWIN, true), (vk::V, true), (vk::V, false), (vk::LWIN, false)] {
            send(code, down);
        }
    }

    #[test]
    #[ignore = "presses real keys; run it on a desktop nobody is using"]
    fn win_v_opens_clipcraft_again_after_the_hook_was_removed() {
        let presses = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&presses);
        let on_press = move || {
            count.fetch_add(1, Ordering::SeqCst);
        };
        let hook = Hook::start(Arc::new(on_press), 3000).unwrap();
        let opens = || {
            let before = presses.load(Ordering::SeqCst);
            press_win_v();
            std::thread::sleep(Duration::from_millis(200));
            presses.load(Ordering::SeqCst) > before
        };
        assert!(opens(), "Win+V is taken");

        hook.lose();
        assert!(!opens(), "the hook is gone");
        let start = Instant::now();
        while !opens() {
            assert!(start.elapsed() < Duration::from_secs(10), "Win+V never came back");
        }
        hook.stop();
        assert!(!opens(), "Windows has Win+V again");
    }
}
