//! The fullscreen view: enter and leave, the steps through the list and the decode.

use super::{App, ViewMode};
use crate::prefetch::{Prefetcher, decode_box};
use ratatui::layout::Rect;
use std::io;
use std::sync::mpsc;
use tuilibr::pictures::decode::screen::load_for_screen;
use tuilibr::pictures::decode::{ScreenImage, spawn_foreground};

/// A panic in a decode becomes an error: the receiver must get a result.
pub(super) fn catch_decode<T>(decode: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(decode))
        .unwrap_or_else(|_| Err(io::Error::other("the decode panicked")))
}

/// The running fullscreen decode: the image, its decode box and the result receiver.
pub(super) struct FullscreenDecode {
    pub(super) index: usize,
    pub(super) rect: Rect,
    rx: mpsc::Receiver<io::Result<ScreenImage>>,
}

impl App {
    pub(crate) fn enter_fullscreen_selected(&mut self) {
        if let Some(index) = self.gallery.selected_index() {
            self.enter_fullscreen_at(index);
        }
    }

    /// Open the file `index`. A folder entry opens nothing.
    pub(crate) fn enter_fullscreen_at(&mut self, index: usize) {
        if index >= self.images.len() || self.is_folder(index) {
            return;
        }
        #[cfg(feature = "video")]
        if self.opens_in_player(index) {
            self.enter_video(index);
            return;
        }
        self.current = index;
        self.mode = ViewMode::Fullscreen;
        self.error = None;
        self.needs_render = true;
        self.fullscreen_decode = None;
        self.loaded = None;
        self.reset_zoom_and_source();
    }

    fn start_fullscreen_decode(&mut self, index: usize, rect: Rect) {
        let path = self.images[index].clone();
        let target = decode_box(rect, self.cell_px);
        let rx = spawn_foreground(move || catch_decode(|| load_for_screen(&path, target)));
        self.fullscreen_decode = Some(FullscreenDecode { index, rect, rx });
    }

    pub(crate) fn poll_fullscreen(&mut self) -> bool {
        let Some(decode) = &self.fullscreen_decode else {
            return false;
        };
        let Ok(result) = decode.rx.try_recv() else {
            return false;
        };
        let (index, rect) = (decode.index, decode.rect);
        self.fullscreen_decode = None;
        if index == self.current && rect == self.image_rect && self.mode == ViewMode::Fullscreen {
            match result {
                Ok(img) => {
                    // A zoom crop is on the screen: the late fit image must not replace it.
                    if !(self.zoom > 1.0 && self.zoom_state.source_for == Some(index)) {
                        self.loaded = Some(img);
                        self.loaded_for_rect = rect;
                    }
                    self.error = None;
                    self.needs_render = true;
                }
                Err(e) => {
                    self.error = Some(e.to_string());
                }
            }
        }
        true
    }

    pub(crate) fn enter_gallery(&mut self) {
        self.slideshow = None;
        self.mode = ViewMode::Gallery;
        // The error belongs to the file of the fullscreen view.
        self.error = None;
        self.loaded = None;
        self.reset_zoom_and_source();
        self.focus_gallery_on_current();
        self.needs_render = true;
    }

    /// The grid cursor follows each step of the fullscreen view and of the player.
    pub(crate) fn focus_gallery_on_current(&mut self) {
        if let Some(position) = self
            .gallery
            .filtered_indices
            .iter()
            .position(|&index| index == self.current)
        {
            self.gallery.cursor = position;
            self.gallery.ensure_cursor_visible();
        }
    }

    /// The steps walk [`App::step_files`]: a search steps through its matches.
    pub(crate) fn next(&mut self) {
        if let Some(next) = self.neighbor_file(true) {
            self.jump_to(next);
        }
    }

    /// The step back stops at the first file. The folders come before it.
    pub(crate) fn prev(&mut self) {
        if let Some(previous) = self.neighbor_file(false) {
            self.jump_to(previous);
        }
    }

    pub(crate) fn first(&mut self) {
        if let Some(&first) = self.step_files().first()
            && self.current != first
        {
            self.jump_to(first);
        }
    }

    pub(crate) fn last(&mut self) {
        if let Some(&last) = self.step_files().last()
            && self.current != last
        {
            self.jump_to(last);
        }
    }

    pub(super) fn jump_to(&mut self, target: usize) {
        // A step away from a video stops the player and forgets the mpv window.
        #[cfg(feature = "video")]
        {
            self.video = None;
            self.motion = None;
            self.video_window = None;
            // The slideshow plays the motion of a Live still that a step lands on.
            if let Some(show) = self.slideshow.as_mut() {
                show.motion_for = None;
            }
        }

        self.park_shown_image();
        self.current = target;
        self.error = None;
        self.needs_render = true;
        self.fullscreen_decode = None;
        self.reset_zoom_and_source();

        // A step onto a file that plays opens the player, except on the still of a slideshow.
        #[cfg(feature = "video")]
        if self.opens_in_player(target) && !self.slideshow_shows_still(target) {
            self.enter_video(target);
            return;
        }

        self.mode = ViewMode::Fullscreen;
        // A prefetch result that arrived since the last pass counts as a hit.
        self.prefetcher.poll();
        if let Some(img) = self
            .prefetcher
            .take_resized(self.current, self.image_rect, self.cell_px)
        {
            self.loaded = Some(img);
            self.loaded_for_rect = self.image_rect;
            self.fullscreen_decode = None;
            self.awaits_prefetch = false;
        } else {
            self.loaded = None;
            self.decode_current();
        }
    }

    /// A running prefetch of the current file wins over a second decode of the same file, which
    /// shares the cores with it.
    fn decode_current(&mut self) {
        self.awaits_prefetch = self.prefetcher.is_pending(self.current);
        if !self.awaits_prefetch {
            self.start_fullscreen_decode(self.current, self.image_rect);
        }
    }

    /// Take the prefetch results. The end of the prefetch that the view waits for draws again:
    /// the image shows, or a failed prefetch starts the decode of the view.
    pub(crate) fn poll_prefetch(&mut self) {
        self.prefetcher.poll();
        if self.awaits_prefetch && !self.prefetcher.is_pending(self.current) {
            self.awaits_prefetch = false;
            self.needs_render = true;
        }
    }

    /// The image on the screen goes back to the prefetch cache: a step back is free.
    pub(super) fn park_shown_image(&mut self) {
        if self.zoom <= 1.0
            && !self.zoom_state.dirty
            && self.loaded_for_rect == self.image_rect
            && let Some(shown) = self.loaded.take()
        {
            self.prefetcher
                .store(self.current, shown, self.image_rect, self.cell_px);
        }
    }

    /// Decode the hovered cell at the size of the fullscreen box. A decode at full size makes
    /// `take_resized` scale the frame on the UI thread.
    pub(crate) fn pre_decode_hovered(&mut self) {
        if let Some(index) = self.gallery.selected_index()
            && !self.is_folder(index)
        {
            self.prefetcher
                .set_target_hint(self.fullscreen_box, self.cell_px);
            let mut prefetcher = std::mem::replace(&mut self.prefetcher, Prefetcher::new());
            prefetcher.kick_gallery(index, &self.images, &|i| self.skips_prefetch(i));
            self.prefetcher = prefetcher;
        }
    }

    /// Decode the neighbors of the fullscreen file, the files only.
    pub(crate) fn prefetch_neighbors(&mut self) {
        self.prefetcher
            .set_target_hint(self.image_rect, self.cell_px);
        let mut prefetcher = std::mem::replace(&mut self.prefetcher, Prefetcher::new());
        // A search prefetches only its matches.
        let walked: Option<std::collections::HashSet<usize>> =
            (!self.gallery.search_query.is_empty())
                .then(|| self.step_files().into_iter().collect());
        prefetcher.kick(self.current, self.first_file(), &self.images, &|i| {
            self.skips_prefetch(i) || walked.as_ref().is_some_and(|walked| !walked.contains(&i))
        });
        self.prefetcher = prefetcher;
    }

    /// A file that opens in the player never shows as a decoded still. A running slideshow shows
    /// the still of a Live Photo. The check reads no file header.
    fn skips_prefetch(&self, index: usize) -> bool {
        let plays = self.is_video(index) || self.is_live(index) || self.is_animated(index);
        #[cfg(feature = "video")]
        let plays = plays && !self.slideshow_shows_still(index);
        plays
    }

    pub(crate) fn load_if_needed(&mut self) {
        if self.fullscreen_on_video() {
            return;
        }
        if self.zoom > 1.0 {
            if self.zoom_state.source_for == Some(self.current) {
                if (self.zoom_state.dirty
                    || self.loaded.is_none()
                    || self.loaded_for_rect != self.image_rect)
                    && let Some(view) = self.build_zoom_view()
                {
                    self.loaded = Some(view);
                    self.error = None;
                    self.loaded_for_rect = self.image_rect;
                    self.zoom_state.dirty = false;
                }
                return;
            }
            if self.zoom_state.source_target != Some(self.current)
                && self.zoom_state.source_failed != Some(self.current)
            {
                self.start_source_decode(self.current);
            }
            self.zoom_state.dirty = false;
            if self.loaded.is_some() {
                return;
            }
        }

        if self.loaded.is_some()
            && self.loaded_for_rect == self.image_rect
            && !self.zoom_state.dirty
        {
            return;
        }
        // A zoom crop is still on the screen: the source gives the fit at once.
        if self.zoom_state.dirty
            && self.zoom_state.source_for == Some(self.current)
            && let Some(view) = self.build_zoom_view()
        {
            self.loaded = Some(view);
            self.error = None;
            self.loaded_for_rect = self.image_rect;
            self.zoom_state.dirty = false;
            return;
        }
        self.zoom_state.dirty = false;

        if let Some(img) = self
            .prefetcher
            .take_resized(self.current, self.image_rect, self.cell_px)
        {
            self.loaded = Some(img);
            self.error = None;
            self.loaded_for_rect = self.image_rect;
            // A decode of the same file that started before the prefetch ended is no longer needed.
            self.fullscreen_decode = None;
            self.awaits_prefetch = false;
            return;
        }

        if self
            .fullscreen_decode
            .as_ref()
            .is_some_and(|decode| decode.index == self.current && decode.rect == self.image_rect)
        {
            return;
        }

        self.decode_current();
    }
}

#[cfg(test)]
mod tests {
    use crate::app::ViewMode;
    use crate::prefetch::decode_box;
    use crate::test_support::{app, app_with, app_with_files, test_dir, wait_until};

    use ratatui::layout::Rect;
    use std::fs;

    use image::DynamicImage;

    #[test]
    fn drops_stale_decode_results() {
        let dir = test_dir();
        let mut app = app_with_files(dir.path(), &["a.png", "b.png"]);
        app.image_rect = Rect::new(0, 0, 4, 4);
        app.enter_fullscreen_selected();
        assert_eq!(app.mode, ViewMode::Fullscreen);
        assert!(!app.poll_fullscreen(), "nothing requested yet");

        app.load_if_needed();
        wait_until(|| app.poll_fullscreen());
        assert!(app.loaded.is_some());
        assert!(app.error.is_none());

        app.load_if_needed();
        assert!(app.fullscreen_decode.is_none());

        // A result for an image that is no longer current goes away.
        app.loaded = None;
        app.load_if_needed();
        // The same request is in flight. A second call starts nothing.
        app.load_if_needed();
        app.current = 1;
        wait_until(|| app.poll_fullscreen());
        assert!(app.loaded.is_none());
    }

    /// Enter while the prefetch of the file still runs: the view waits for it and starts no second
    /// decode. The end of the prefetch draws the image.
    #[test]
    fn enter_waits_for_the_running_prefetch() {
        use crate::prefetch::tests::{gate_decodes, open_gate};

        let dir = test_dir();
        let mut app = app_with_files(dir.path(), &["a.png", "b.png"]);
        app.image_rect = Rect::new(0, 0, 4, 4);
        app.prefetcher.set_target_hint(app.image_rect, app.cell_px);
        let gate = gate_decodes(&mut app.prefetcher);
        let images = app.images.clone();
        app.prefetcher.kick_gallery(0, &images, &|_| false);
        assert!(app.prefetcher.is_pending(0));

        app.enter_fullscreen_selected();
        app.load_if_needed();
        assert!(app.fullscreen_decode.is_none(), "no second decode");
        assert!(app.awaits_prefetch);

        open_gate(&gate.0);
        app.needs_render = false;
        wait_until(|| {
            app.poll_prefetch();
            app.needs_render
        });
        app.load_if_needed();
        assert!(app.loaded.is_some());
    }

    /// The scan sort moves the open file to another index while its decode runs. A new decode
    /// starts for the new index, so the view does not stay blank.
    #[test]
    fn decode_of_a_moved_file_starts_again() {
        let dir = test_dir();
        let mut app = app_with_files(dir.path(), &["a.png", "b.png"]);
        app.image_rect = Rect::new(0, 0, 4, 4);
        app.enter_fullscreen_selected();
        app.load_if_needed();
        app.current = 1;
        app.load_if_needed();
        assert_eq!(
            app.fullscreen_decode.as_ref().map(|decode| decode.index),
            Some(1)
        );
    }

    #[test]
    fn broken_file_reports_decode_error() {
        let dir = test_dir();
        let path = dir.path().join("broken.png");
        fs::write(&path, b"not a png").unwrap();
        let mut app = app_with(&[path.to_str().unwrap()]);
        app.image_rect = Rect::new(0, 0, 4, 4);
        app.enter_fullscreen_at(0);
        app.load_if_needed();
        wait_until(|| app.poll_fullscreen());
        assert!(app.loaded.is_none());
        assert!(app.error.is_some());

        app.enter_fullscreen_at(9);
        assert_eq!(app.current, 0, "an index past the end is ignored");
    }

    #[test]
    fn navigation_stays_inside_list() {
        let dir = test_dir();
        let mut app = app_with_files(dir.path(), &["a.png", "b.png", "c.png"]);
        app.enter_fullscreen_at(0);
        app.prev();
        assert_eq!(app.current, 0);
        app.first();
        assert_eq!(app.current, 0);
        app.next();
        assert_eq!(app.current, 1);
        assert!(app.fullscreen_decode.is_some(), "the move starts a decode");
        app.last();
        assert_eq!(app.current, 2);
        app.next();
        assert_eq!(app.current, 2);
        app.last();
        app.prev();
        assert_eq!(app.current, 1);
        app.first();
        assert_eq!(app.current, 0);

        // A prefetched neighbor shows now.
        app.prefetcher
            .set_target_hint(Rect::new(0, 0, 1, 1), (8, 16));
        app.prefetcher.kick(0, 0, &app.images, &|_| false);
        wait_until(|| {
            app.prefetcher.poll();
            app.prefetcher.pending_count() == 0
        });
        app.next();
        assert!(app.loaded.is_some());
        assert!(app.fullscreen_decode.is_none());

        app.start_slideshow();
        app.enter_gallery();
        assert_eq!(app.mode, ViewMode::Gallery);
        assert!(!app.slideshow_running());
        assert!(app.loaded.is_none());
    }

    #[test]
    fn enter_gallery_drops_zoom_source() {
        let dir = test_dir();
        let mut app = app_with_files(dir.path(), &["a.png"]);
        app.image_rect = Rect::new(0, 0, 2, 2);
        app.enter_fullscreen_at(0);
        app.loaded = Some(image::RgbaImage::new(1, 1).into());
        app.zoom_in();
        app.load_if_needed();
        wait_until(|| app.poll_source());
        assert!(app.zoom_state.source.is_some());

        app.enter_gallery();
        assert!(app.zoom_state.source.is_none());
        assert!(app.zoom_state.source_for.is_none());
    }

    /// The grid does not show the error of the file that the fullscreen view showed.
    #[test]
    fn enter_gallery_drops_the_error() {
        let dir = test_dir();
        let mut app = app_with_files(dir.path(), &["a.png"]);
        app.enter_fullscreen_at(0);
        app.error = Some("broken".to_owned());
        app.enter_gallery();
        assert_eq!(app.error, None);
    }

    #[test]
    fn load_takes_prefetched_image() {
        let dir = test_dir();
        let mut app = app_with_files(dir.path(), &["a.png", "b.png"]);
        app.image_rect = Rect::new(0, 0, 1, 1);
        app.enter_fullscreen_at(0);
        app.gallery.cursor = 1;
        app.pre_decode_hovered();
        wait_until(|| {
            app.prefetcher.poll();
            app.prefetcher.pending_count() == 0
        });
        app.current = 1;
        app.load_if_needed();
        assert!(app.loaded.is_some());
        assert!(app.fullscreen_decode.is_none());
    }

    #[test]
    fn decode_box_stays_below_payload_cap() {
        assert_eq!(
            decode_box(Rect::new(0, 0, 240, 135), (16, 16)),
            (3840, 2160)
        );
        let (width, _) = decode_box(Rect::new(0, 0, 480, 270), (16, 16));
        assert!(width < 7680, "{width}");
    }

    /// A gallery pre-decode before the first fullscreen view has no size hint. A large photo once
    /// showed at its full size, larger than the screen.
    #[test]
    fn pre_decode_fits_fullscreen_box() {
        let dir = test_dir();
        for name in ["large.png", "large.jpg"] {
            let path = dir.path().join(name);
            DynamicImage::new_rgb8(640, 480).save(&path).unwrap();
            let mut app = app();
            app.images.push(path);
            app.filenames.push(name.to_owned());
            app.gallery.filtered_indices = vec![0];
            app.pre_decode_hovered();
            wait_until(|| {
                app.prefetcher.poll();
                app.prefetcher.pending_count() == 0
            });

            app.enter_fullscreen_selected();
            // 10x6 cells of 8x16 px: a box of 80x96 px.
            app.image_rect = Rect::new(0, 0, 10, 6);
            app.load_if_needed();
            let loaded = app
                .loaded
                .as_ref()
                .expect("the prefetched image shows at once");
            assert_eq!(loaded.dimensions(), (80, 60), "{name}");
        }
    }

    /// A zoom crop of 3x3 pixels, easy to tell from the 8x8 fit.
    fn zoomed_app(dir: &std::path::Path) -> crate::app::App {
        let mut app = app_with_files(dir, &["a.png", "b.png"]);
        app.image_rect = Rect::new(0, 0, 4, 4);
        app.enter_fullscreen_selected();
        app.zoom = 1.25;
        app.zoom_state.source = Some(image::RgbaImage::new(16, 16).into());
        app.zoom_state.source_for = Some(0);
        app.loaded = Some(image::RgbaImage::new(3, 3).into());
        app.loaded_for_rect = app.image_rect;
        app
    }

    #[test]
    fn reset_zoom_then_step_parks_no_crop() {
        let dir = test_dir();
        let mut app = zoomed_app(dir.path());
        app.reset_zoom();
        app.next();
        let (rect, cell_px) = (app.image_rect, app.cell_px);
        assert!(app.prefetcher.take_resized(0, rect, cell_px).is_none());
    }

    #[test]
    fn reset_zoom_shows_fit_from_source() {
        let dir = test_dir();
        let mut app = zoomed_app(dir.path());
        app.reset_zoom();
        app.load_if_needed();
        let loaded = app.loaded.as_ref().expect("fit view");
        assert_ne!(loaded.dimensions(), (3, 3), "the crop must go");
        assert!(app.fullscreen_decode.is_none());
    }

    #[test]
    fn late_fit_decode_keeps_zoom_crop() {
        let dir = test_dir();
        let mut app = app_with_files(dir.path(), &["a.png"]);
        app.image_rect = Rect::new(0, 0, 4, 4);
        app.enter_fullscreen_selected();
        app.load_if_needed();
        app.zoom = 1.25;
        app.zoom_state.source_for = Some(0);
        app.loaded = Some(image::RgbaImage::new(3, 3).into());
        wait_until(|| app.poll_fullscreen());
        assert_eq!(app.loaded.as_ref().unwrap().dimensions(), (3, 3));
    }

    #[test]
    fn panicking_decode_gives_an_error() {
        let result = super::catch_decode::<()>(|| panic!("boom"));
        assert!(result.is_err());
    }

    /// Run the prefetch passes until no job is left and give the paths that reached the decode.
    #[cfg(feature = "video")]
    fn decoded_paths(
        app: &mut crate::app::App,
        seen: &std::sync::Mutex<Vec<String>>,
        pass: impl FnOnce(&mut crate::app::App),
    ) -> Vec<String> {
        app.prefetcher.invalidate();
        seen.lock().unwrap().clear();
        pass(app);
        wait_until(|| {
            app.prefetcher.poll();
            !app.prefetcher.has_jobs()
        });
        let mut names = seen.lock().unwrap().clone();
        names.sort();
        names
    }

    #[cfg(feature = "video")]
    #[test]
    fn video_and_live_files_skip_the_prefetch() {
        use crate::scanner::LivePhotos;
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};

        let mut app = app_with(&["a.png", "clip.mp4", "live.jpg", "b.png"]);
        app.set_live_photos(LivePhotos::from_pairs([(
            "live.jpg".into(),
            "live.mov".into(),
        )]));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let spy = Arc::clone(&seen);
        app.prefetcher
            .spy_on_decodes(move |path| spy.lock().unwrap().push(path.display().to_string()));

        let names = decoded_paths(&mut app, &seen, super::super::App::prefetch_neighbors);
        assert_eq!(
            names,
            ["b.png"],
            "a video and a Live still open in the player"
        );

        app.gallery.cursor = 1;
        let names = decoded_paths(&mut app, &seen, super::super::App::pre_decode_hovered);
        assert!(names.is_empty(), "a hovered video never decodes");
        app.gallery.cursor = 2;
        let names = decoded_paths(&mut app, &seen, super::super::App::pre_decode_hovered);
        assert!(names.is_empty(), "a hovered Live still never decodes");

        // A running slideshow shows the still of a Live Photo, so it decodes.
        app.slideshow = Some(crate::app::slideshow::Slideshow::new(
            Duration::from_secs(5),
            false,
            Instant::now(),
        ));
        let names = decoded_paths(&mut app, &seen, super::super::App::prefetch_neighbors);
        assert_eq!(names, ["b.png", "live.jpg"]);
    }

    #[test]
    fn zoom_reset_then_steps_show_the_fit_again() {
        use crate::test_support::char_key;

        let dir = test_dir();
        let mut app = app_with_files(dir.path(), &["a.png", "b.png"]);
        for path in app.images.clone() {
            image::RgbaImage::from_fn(200, 200, |x, y| {
                let center = (50..150).contains(&x) && (50..150).contains(&y);
                image::Rgba(if center {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 255, 255]
                })
            })
            .save(path)
            .unwrap();
        }
        app.cell_px = (1, 1);
        app.image_rect = Rect::new(0, 0, 10, 10);
        app.enter_fullscreen_selected();
        app.load_if_needed();
        wait_until(|| app.poll_fullscreen());
        let fit = app.loaded.clone().expect("the fit");

        for _ in 0..3 {
            char_key(&mut app, '+');
        }
        app.load_if_needed();
        wait_until(|| app.poll_source());
        app.load_if_needed();
        assert_ne!(app.loaded.as_ref(), Some(&fit), "the crop shows");

        // `0`, `l` and `h` come before the fit decode and before any render pass.
        char_key(&mut app, '0');
        char_key(&mut app, 'l');
        assert_eq!(app.current, 1);
        wait_until(|| app.poll_fullscreen());
        char_key(&mut app, 'h');
        assert_eq!(app.current, 0);
        if app.fullscreen_decode.is_some() {
            wait_until(|| app.poll_fullscreen());
        }
        assert_eq!(app.loaded.as_ref(), Some(&fit), "h shows the fit");
    }
}
