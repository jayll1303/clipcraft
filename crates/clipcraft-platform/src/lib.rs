//! The system clipboard: noticing new content, skipping what other apps mark
//! as private, writing an entry back and pressing Ctrl+V in the target app.
//! Also whether ClipCraft starts when the user signs in.

use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use clipcraft_core::{Captured, RgbaImage};

mod marker;
mod startup;

pub use startup::Startup;

/// How often the clipboard is checked for a change.
const POLL_INTERVAL: Duration = Duration::from_millis(300);
/// Text longer than this is not kept.
pub const MAX_TEXT_BYTES: usize = 1024 * 1024;
/// Images with more pixels than this are not kept.
pub const MAX_IMAGE_PIXELS: u64 = 64 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error("clipboard: {0}")]
    Clipboard(#[from] arboard::Error),
    #[error("keyboard input: {0}")]
    Input(String),
}

pub type Result<T> = std::result::Result<T, PlatformError>;

/// Shared access to the system clipboard. Cloning shares the same state.
#[derive(Clone, Default)]
pub struct SystemClipboard {
    paused: Arc<AtomicBool>,
    /// Keep Chrome and Edge copies marked only as "not for history".
    include_browser_private: Arc<AtomicBool>,
    /// The change marker of the clipboard content last seen or written by
    /// ClipCraft; held while reading or writing so our own writes are never
    /// captured as new content.
    last_seen: Arc<Mutex<Option<u64>>>,
}

impl SystemClipboard {
    pub fn new() -> SystemClipboard {
        SystemClipboard::default()
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    /// While paused nothing is captured, and content copied meanwhile is not
    /// picked up on resume.
    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    /// Whether Chrome and Edge copies marked only as "not for clipboard
    /// history" (private windows mark their copies so) are kept. Explicit
    /// exclusions, such as password managers set, are always honoured.
    pub fn set_include_browser_private(&self, include: bool) {
        self.include_browser_private.store(include, Ordering::Relaxed);
    }

    /// Calls `on_capture` from a background thread for each new clipboard
    /// content that may be kept, and whether it is marked private all the same;
    /// see [`SystemClipboard::set_include_browser_private`]. Content already on the clipboard
    /// at start is skipped.
    pub fn watch(&self, mut on_capture: impl FnMut(Captured, bool) + Send + 'static) {
        let this = self.clone();
        *this.lock_last_seen() = marker::current();
        thread::Builder::new()
            .name("clipcraft-watch".into())
            .spawn(move || {
                loop {
                    thread::sleep(POLL_INTERVAL);
                    if let Some((captured, private)) = this.poll() {
                        on_capture(captured, private);
                    }
                }
            })
            .expect("spawning the clipboard watcher thread");
    }

    fn lock_last_seen(&self) -> std::sync::MutexGuard<'_, Option<u64>> {
        self.last_seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn poll(&self) -> Option<(Captured, bool)> {
        let mut last_seen = self.lock_last_seen();
        let current = marker::current()?;
        if *last_seen == Some(current) {
            return None;
        }
        if self.is_paused() {
            *last_seen = Some(current);
            return None;
        }
        let private = match marker::privacy(self.include_browser_private.load(Ordering::Relaxed)) {
            marker::Privacy::Busy => return None,
            marker::Privacy::Private => {
                *last_seen = Some(current);
                return None;
            }
            marker::Privacy::Allowed => false,
            marker::Privacy::KeptPrivate => true,
        };
        let captured = read_content();
        *last_seen = Some(current);
        Some((captured?, private))
    }

    /// Puts `content` on the clipboard without capturing it as new.
    pub fn write(&self, content: &Captured) -> Result<()> {
        let mut last_seen = self.lock_last_seen();
        let mut clipboard = arboard::Clipboard::new()?;
        match content {
            Captured::Text(text) => clipboard.set_text(text.as_str())?,
            Captured::Rich { text, html } => clipboard.set_html(html.as_str(), Some(text.as_str()))?,
            Captured::Image(image) => clipboard.set_image(arboard::ImageData {
                width: image.width as usize,
                height: image.height as usize,
                bytes: Cow::Borrowed(&image.rgba),
            })?,
        }
        *last_seen = marker::current();
        Ok(())
    }
}

fn read_content() -> Option<Captured> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    // Text wins when both are present: spreadsheet and document apps put a
    // picture of the selection next to its text.
    if let Ok(text) = clipboard.get_text()
        && !text.trim().is_empty()
    {
        if text.len() > MAX_TEXT_BYTES {
            return None;
        }
        // Formatting is kept, as Windows' clipboard history does, unless it
        // is too large to keep.
        return Some(match clipboard.get().html() {
            Ok(html) if !html.trim().is_empty() && html.len() <= MAX_TEXT_BYTES => Captured::Rich { text, html },
            _ => Captured::Text(text),
        });
    }
    let image = clipboard.get_image().ok()?;
    let pixels = image.width as u64 * image.height as u64;
    if pixels == 0 || pixels > MAX_IMAGE_PIXELS {
        return None;
    }
    Some(Captured::Image(RgbaImage {
        width: u32::try_from(image.width).ok()?,
        height: u32::try_from(image.height).ok()?,
        rgba: image.bytes.into_owned(),
    }))
}

/// Presses Ctrl+V (Cmd+V on macOS) in whichever app has keyboard focus.
pub fn send_paste_keystroke() -> Result<()> {
    use enigo::{Direction, Enigo, Key, Keyboard, Settings};
    let input_error = |e: &dyn std::fmt::Display| PlatformError::Input(e.to_string());
    let mut enigo = Enigo::new(&Settings::default()).map_err(|e| input_error(&e))?;
    let modifier = if cfg!(target_os = "macos") { Key::Meta } else { Key::Control };
    enigo.key(modifier, Direction::Press).map_err(|e| input_error(&e))?;
    let pressed = enigo.key(Key::Unicode('v'), Direction::Click);
    enigo.key(modifier, Direction::Release).map_err(|e| input_error(&e))?;
    pressed.map_err(|e| input_error(&e))
}

/// The mouse pointer in physical screen pixels, to open the window where the
/// user is working.
pub fn cursor_position() -> Option<(i32, i32)> {
    use enigo::{Enigo, Mouse, Settings};
    Enigo::new(&Settings::default()).ok()?.location().ok()
}
