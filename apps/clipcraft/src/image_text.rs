//! Reading the text in copied images, one at a time on a thread of its own, so
//! that copying and the window never wait for it.

use std::{panic, thread};

use crate::{AppEvent, ClipCraft};

/// Reads the text in a PNG.
pub type ReadImage = fn(&[u8]) -> Result<String, String>;

pub fn read(png: &[u8]) -> Result<String, String> {
    clipcraft_ocr::read_text(png).map_err(|e| e.to_string())
}

impl ClipCraft {
    /// Starts reading the next image, unless one is being read or it is turned
    /// off in Settings.
    pub(crate) fn read_next_image(&mut self) {
        if self.reading_image.is_some() || self.quitting || !self.panel.settings().read_images {
            return;
        }
        let next = self.store.next_unread_image();
        let Some(Some(image)) = self.report("Could not read history", next) else { return };
        // Counts as read from now on: should an image ever crash ClipCraft, it
        // must not do so again at every start.
        let begun = self.store.set_image_text(&image.hash, Some(""));
        if self.report("Could not update history", begun).is_none() {
            return;
        }
        self.reading_image = Some(image.hash);
        let (read_image, sender) = (self.read_image, self.sender.clone());
        thread::spawn(move || {
            // Without an answer, no other image would be read until a restart.
            let text = panic::catch_unwind(|| read_image(&image.png)).unwrap_or_else(|_| Err("reading it failed".into()));
            sender.send(AppEvent::ImageRead(image.hash, text));
        });
    }

    pub(crate) fn image_read(&mut self, hash: [u8; 32], text: Result<String, String>) {
        if !self.panel.settings().read_images {
            // Turned off meanwhile.
            self.stop_reading_image();
            return;
        }
        self.reading_image = None;
        match text {
            Ok(text) => {
                let kept = self.store.set_image_text(&hash, Some(&text));
                if self.report("Could not update history", kept).is_some() {
                    self.reload();
                }
            }
            // The image itself is fine to paste, so do not bother the user.
            Err(e) => eprintln!("Text in an image: {e}"),
        }
        self.read_next_image();
    }

    /// Leaves the image being read, if any, for another time.
    pub(crate) fn stop_reading_image(&mut self) {
        if let Some(hash) = self.reading_image.take() {
            let left = self.store.set_image_text(&hash, None);
            self.report("Could not update history", left);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};
    use std::sync::{Mutex, PoisonError};
    use std::time::{Duration, Instant};

    use clipcraft_core::{Captured, RgbaImage, Settings, Tab, filter_entries};
    use clipcraft_ui::PanelAction;
    use eframe::egui::Context;

    use crate::tests::{frame, hidden_app};
    use crate::{AppEvent, ClipCraft, EventSender};

    fn dot(shade: u8) -> Captured {
        Captured::Image(RgbaImage { width: 1, height: 1, rgba: vec![shade, 0, 0, 255] })
    }

    /// Lets the test pass on the events that threads send.
    fn events(app: &mut ClipCraft, ctx: &Context) -> Receiver<AppEvent> {
        let (sender, receiver) = channel();
        app.sender = EventSender { sender, ctx: ctx.clone() };
        receiver
    }

    fn finish(app: &mut ClipCraft, ctx: &Context, events: &Receiver<AppEvent>) {
        while app.reading_image.is_some() {
            let event = events.recv_timeout(Duration::from_secs(60)).expect("the text");
            frame(app, ctx, vec![event]);
        }
    }

    fn turn(app: &mut ClipCraft, ctx: &Context, on: bool) {
        let settings = Settings { read_images: on, ..app.panel.settings() };
        app.handle_action(ctx, PanelAction::SetSettings(settings));
    }

    fn texts(app: &ClipCraft) -> Vec<&str> {
        app.entries.iter().map(|e| e.image_text.as_str()).collect()
    }

    #[test]
    fn a_copied_screenshot_is_found_by_its_vietnamese_text() {
        let ctx = Context::default();
        let (mut app, dir) = hidden_app(&ctx, "ocr");
        app.read_image = super::read;
        let events = events(&mut app, &ctx);
        let png = include_bytes!("../../../crates/clipcraft-ocr/tests/images/vietnamese-light.png");
        let picture = image::load_from_memory(png).unwrap().to_rgba8();
        let (width, height) = picture.dimensions();
        let picture = Captured::Image(RgbaImage { width, height, rgba: picture.into_raw() });
        frame(&mut app, &ctx, vec![AppEvent::Captured(picture), AppEvent::Captured(Captured::Text("other".into()))]);
        finish(&mut app, &ctx, &events);
        for query in ["chuyển khoản", "chuyen khoan", "before friday"] {
            assert_eq!(filter_entries(&app.entries, Tab::All, query).len(), 1, "{query}");
        }
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn copies_are_kept_at_once_while_an_image_is_read() {
        static GATE: Mutex<()> = Mutex::new(());
        let ctx = Context::default();
        let (mut app, dir) = hidden_app(&ctx, "ocr-busy");
        app.read_image = |_| {
            drop(GATE.lock().unwrap_or_else(PoisonError::into_inner));
            Ok("Đã đọc".into())
        };
        let events = events(&mut app, &ctx);
        let closed = GATE.lock().unwrap();
        frame(&mut app, &ctx, vec![AppEvent::Captured(dot(1))]);
        assert!(app.reading_image.is_some());
        let started = Instant::now();
        frame(&mut app, &ctx, vec![AppEvent::Captured(dot(2)), AppEvent::Captured(Captured::Text("new".into()))]);
        assert!(started.elapsed() < Duration::from_secs(5), "waits for no image");
        assert_eq!(app.entries.len(), 3);
        assert_eq!(app.reading_image, Some(dot(1).content_hash()), "one at a time");
        assert_eq!(texts(&app), ["", "", ""]);
        drop(closed);
        finish(&mut app, &ctx, &events);
        assert_eq!(texts(&app).iter().filter(|text| **text == "da doc").count(), 2);
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn private_images_are_never_read() {
        let ctx = Context::default();
        let (mut app, dir) = hidden_app(&ctx, "ocr-private");
        app.read_image = |_| panic!("read a private image");
        frame(&mut app, &ctx, vec![AppEvent::CapturedPrivate(dot(1))]);
        assert_eq!((app.entries.len(), app.reading_image), (1, None));
        turn(&mut app, &ctx, false);
        turn(&mut app, &ctx, true);
        assert_eq!(app.reading_image, None);
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn nothing_is_read_while_turned_off() {
        let ctx = Context::default();
        let (mut app, dir) = hidden_app(&ctx, "ocr-off");
        app.read_image = |_| Ok("text".into());
        let events = events(&mut app, &ctx);
        assert!(app.panel.settings().read_images, "on by default");
        frame(&mut app, &ctx, vec![AppEvent::Captured(dot(1))]);
        turn(&mut app, &ctx, false);
        finish(&mut app, &ctx, &events);
        assert_eq!(texts(&app), [""], "the one being read is dropped");
        frame(&mut app, &ctx, vec![AppEvent::Captured(dot(2))]);
        assert_eq!(app.reading_image, None);
        assert!(!crate::load_settings(&dir).read_images, "kept");

        turn(&mut app, &ctx, true);
        finish(&mut app, &ctx, &events);
        assert_eq!(texts(&app), ["text", "text"], "reads what was copied meanwhile");
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_panic_while_reading_does_not_stop_the_images_after_it() {
        let ctx = Context::default();
        let (mut app, dir) = hidden_app(&ctx, "ocr-panic");
        app.read_image = |png| {
            let shade = image::load_from_memory(png).unwrap().to_rgba8().get_pixel(0, 0).0[0];
            assert_ne!(shade, 1, "expected by this test");
            Ok("after".into())
        };
        let events = events(&mut app, &ctx);
        frame(&mut app, &ctx, vec![AppEvent::Captured(dot(1)), AppEvent::Captured(dot(2))]);
        finish(&mut app, &ctx, &events);
        let mut read = texts(&app);
        read.sort_unstable();
        assert_eq!(read, ["", "after"]);
        assert_eq!(app.store.next_unread_image().unwrap(), None, "the bad one is not tried again");
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_image_that_fails_is_not_tried_again_but_one_cut_short_by_quitting_is() {
        let ctx = Context::default();
        let (mut app, dir) = hidden_app(&ctx, "ocr-fails");
        app.read_image = |_| Err("no".into());
        let events = events(&mut app, &ctx);
        frame(&mut app, &ctx, vec![AppEvent::Captured(dot(1))]);
        finish(&mut app, &ctx, &events);
        assert_eq!(app.store.next_unread_image().unwrap(), None);
        frame(&mut app, &ctx, vec![AppEvent::Captured(dot(2)), AppEvent::Quit]);
        assert_eq!(app.store.next_unread_image().unwrap().unwrap().hash, dot(2).content_hash());
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }
}
