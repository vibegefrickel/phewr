//! The slideshow: start, pause, the interval, the clock and the autostart from the CLI.

use super::{App, ViewMode};
use std::time::{Duration, Instant};

/// The step of `[` and `]`.
const SLIDESHOW_INTERVAL_STEP: f64 = 0.5;
pub(super) const MIN_SLIDESHOW_INTERVAL: f64 = 0.5;
pub(super) const MAX_SLIDESHOW_INTERVAL: f64 = 600.0;

pub(crate) struct Slideshow {
    pub(crate) interval: Duration,
    pub(crate) paused: bool,
    /// A running decode pushes it back.
    pub(crate) next_at: Instant,
    /// The Live Photo still whose motion this slide started. A failed or finished motion does not
    /// start again.
    #[cfg(feature = "video")]
    pub(super) motion_for: Option<usize>,
}

impl Slideshow {
    pub(crate) const fn new(interval: Duration, paused: bool, next_at: Instant) -> Self {
        Self {
            interval,
            paused,
            next_at,
            #[cfg(feature = "video")]
            motion_for: None,
        }
    }
}

impl App {
    pub(crate) const fn slideshow_running(&self) -> bool {
        self.slideshow.is_some()
    }

    pub(crate) fn toggle_slideshow(&mut self) {
        if self.slideshow.is_some() {
            self.stop_slideshow();
        } else {
            self.start_slideshow();
        }
    }

    pub(crate) fn start_slideshow(&mut self) {
        if !self.has_files() {
            return;
        }
        let interval = self.slideshow_interval;
        self.slideshow = Some(Slideshow::new(interval, false, Instant::now() + interval));
        // The first slide shows the still of a Live Photo before its motion.
        #[cfg(feature = "video")]
        if self.mode == ViewMode::Video && self.slideshow_shows_still(self.current) {
            self.jump_to(self.current);
        }
        // A looping player plays its clip one time from the start, then the slideshow moves on.
        #[cfg(feature = "video")]
        self.replay_after_toggle();
        self.needs_render = true;
    }

    /// A running slideshow that is not paused. It plays a video or a Live Photo motion once and
    /// then moves on.
    pub(crate) fn slideshow_advancing(&self) -> bool {
        self.slideshow.as_ref().is_some_and(|show| !show.paused)
    }

    /// The interval of a running slideshow that is not paused, for the hold of an animation.
    #[cfg(feature = "video")]
    pub(crate) fn slideshow_interval_running(&self) -> Option<Duration> {
        self.slideshow
            .as_ref()
            .filter(|show| !show.paused)
            .map(|show| show.interval)
    }

    pub(crate) const fn stop_slideshow(&mut self) {
        if self.slideshow.take().is_some() {
            self.needs_render = true;
        }
    }

    pub(crate) fn slideshow_toggle_pause(&mut self) {
        let Some(show) = self.slideshow.as_mut() else {
            return;
        };
        show.paused = !show.paused;
        if !show.paused {
            show.next_at = Instant::now() + show.interval;
        }
        // The loop draws the badge on each pass. A new picture write sends the whole image again.
        #[cfg(feature = "video")]
        self.replay_after_toggle();
    }

    /// The new interval is the default for the next slideshow of this session.
    pub(crate) fn slideshow_adjust_interval(&mut self, steps: f64) {
        let current = self
            .slideshow
            .as_ref()
            .map_or(self.slideshow_interval, |show| show.interval)
            .as_secs_f64();
        let next = (current + steps * SLIDESHOW_INTERVAL_STEP)
            .clamp(MIN_SLIDESHOW_INTERVAL, MAX_SLIDESHOW_INTERVAL);
        let interval = Duration::from_secs_f64(next);
        self.slideshow_interval = interval;
        if let Some(show) = self.slideshow.as_mut() {
            show.interval = interval;
            show.next_at = Instant::now() + interval;
        }
    }

    /// Restart the countdown, for example after a step of the user.
    pub(crate) fn slideshow_touch(&mut self) {
        if let Some(show) = self.slideshow.as_mut() {
            show.next_at = Instant::now() + show.interval;
        }
    }

    /// How long the run loop can sleep before the slideshow needs attention.
    pub(crate) fn slideshow_timeout(&self) -> Option<Duration> {
        let show = self.slideshow.as_ref()?;
        // In the video view, the end of the clip moves the slideshow on, not the clock.
        if show.paused || self.in_video_view() {
            return None;
        }
        Some(show.next_at.saturating_duration_since(Instant::now()))
    }

    /// Advance when the interval elapsed. The step waits for the decode of the current image.
    pub(crate) fn slideshow_tick(&mut self) {
        if !self.slideshow_advancing() {
            return;
        }
        #[cfg(feature = "video")]
        if self.slideshow_video_holds() || self.slideshow_starts_motion() {
            return;
        }
        // The grid has no slideshow. Its clock would wake the run loop at once, again and again.
        if self.mode == ViewMode::Gallery {
            self.stop_slideshow();
            return;
        }
        let Some(show) = self.slideshow.as_ref() else {
            return;
        };
        if self.mode != ViewMode::Fullscreen || Instant::now() < show.next_at {
            return;
        }
        // A failed decode moves on like a shown image.
        if self.loaded.is_none() && self.error.is_none() && !self.fullscreen_on_video() {
            // Look again soon and do not skip the slide.
            self.slideshow_check_again_soon();
            return;
        }
        self.slideshow_step();
    }

    /// True while the slide waits for the motion of its Live Photo still, or starts it now. The
    /// still shows first. The finished motion moves the slideshow on without the interval.
    #[cfg(feature = "video")]
    fn slideshow_starts_motion(&mut self) -> bool {
        let current = self.current;
        if self.mode != ViewMode::Fullscreen || !self.slideshow_motion_waits() {
            return false;
        }
        // The decode of the still is under way. A failed decode starts the motion anyway.
        if self.loaded.is_none() && self.error.is_none() {
            self.slideshow_check_again_soon();
            return true;
        }
        if let Some(show) = self.slideshow.as_mut() {
            show.motion_for = Some(current);
        }
        self.enter_video(current);
        true
    }

    /// True on a Live Photo still whose motion this slide did not start yet. A failed open
    /// leaves the still on the screen, and its motion does not start again.
    #[cfg(feature = "video")]
    pub(super) fn slideshow_motion_waits(&self) -> bool {
        self.is_live(self.current)
            && self
                .slideshow
                .as_ref()
                .is_some_and(|show| show.motion_for != Some(self.current))
    }

    /// True when a step onto the file `index` shows its still: a running slideshow shows the
    /// still of a Live Photo, then plays its motion one time. Each other view plays the motion.
    #[cfg(feature = "video")]
    pub(super) fn slideshow_shows_still(&self, index: usize) -> bool {
        self.slideshow_advancing() && self.is_live(index)
    }

    /// Push the next check 100 ms out, while a decode or a video holds the slide.
    pub(super) fn slideshow_check_again_soon(&mut self) {
        if let Some(show) = self.slideshow.as_mut() {
            show.next_at = Instant::now() + Duration::from_millis(100);
        }
    }

    /// Go to the next file, wrap with the loop setting, or stop at the end.
    pub(super) fn slideshow_step(&mut self) {
        if let Some(next) = self.neighbor_file(true) {
            self.jump_to(next);
        } else if self.slideshow_loop
            && let Some(&first) = self.step_files().first()
        {
            self.jump_to(first);
        } else {
            self.stop_slideshow();
            return;
        }
        if let Some(show) = self.slideshow.as_mut() {
            show.next_at = Instant::now() + show.interval;
        }
    }

    /// Start the slideshow of `--slideshow` after the scan, at the first image in the sorted order.
    pub(crate) fn maybe_autostart_slideshow(&mut self) {
        if !self.slideshow_autostart || !self.scan_complete {
            return;
        }
        self.slideshow_autostart = false;
        if !self.has_files() {
            return;
        }
        if self.mode == ViewMode::Gallery {
            self.enter_fullscreen_at(self.first_file());
        }
        if self.in_slideshow_view() {
            self.start_slideshow();
        }
    }
}

#[cfg(test)]
mod tests {

    use crate::app::ViewMode;
    use crate::test_support::{app, app_with, overdue};
    use image::RgbaImage;

    use super::Slideshow;

    /// `[`, `]` and Space change only the badge: the picture does not go out again.
    #[test]
    fn interval_and_pause_keys_write_no_picture() {
        let mut app = app_with(&["a.png", "b.png"]);
        app.enter_fullscreen_at(0);
        app.start_slideshow();
        app.needs_render = false;
        app.slideshow_adjust_interval(1.0);
        app.slideshow_toggle_pause();
        app.slideshow_toggle_pause();
        assert!(!app.needs_render);
    }
    use std::time::{Duration, Instant};

    #[test]
    fn advances_wraps_and_stops_without_loop() {
        use super::{App, Slideshow};
        use crate::image_list::SharedImageList;
        use std::path::PathBuf;
        use std::time::{Duration, Instant};

        let mut app = App::new((8, 16), SharedImageList::new());
        app.images = vec![PathBuf::from("a.png"), PathBuf::from("b.png")];
        app.filenames = vec!["a.png".into(), "b.png".into()];
        app.mode = ViewMode::Fullscreen;
        app.current = 0;
        app.loaded = Some(RgbaImage::new(1, 1).into());

        app.start_slideshow();
        app.slideshow = Some(Slideshow::new(
            Duration::from_millis(10),
            false,
            Instant::now()
                .checked_sub(Duration::from_millis(1))
                .unwrap(),
        ));
        app.slideshow_tick();
        assert_eq!(app.current, 1);

        app.loaded = Some(RgbaImage::new(1, 1).into());
        app.slideshow.as_mut().unwrap().next_at = Instant::now()
            .checked_sub(Duration::from_millis(1))
            .unwrap();
        app.slideshow_tick();
        assert_eq!(app.current, 0);
        assert!(app.slideshow_running());

        app.slideshow_loop = false;
        app.current = 1;
        app.loaded = Some(RgbaImage::new(1, 1).into());
        app.slideshow.as_mut().unwrap().next_at = Instant::now()
            .checked_sub(Duration::from_millis(1))
            .unwrap();
        app.slideshow_tick();
        assert_eq!(app.current, 1);
        assert!(!app.slideshow_running());
    }

    #[test]
    fn waits_for_pending_decode() {
        use super::{App, Slideshow};
        use crate::image_list::SharedImageList;
        use std::path::PathBuf;
        use std::time::{Duration, Instant};

        let mut app = App::new((8, 16), SharedImageList::new());
        app.images = vec![PathBuf::from("a.png"), PathBuf::from("b.png")];
        app.filenames = vec!["a.png".into(), "b.png".into()];
        app.mode = ViewMode::Fullscreen;
        app.loaded = None;
        app.slideshow = Some(Slideshow::new(
            Duration::from_millis(10),
            false,
            Instant::now()
                .checked_sub(Duration::from_millis(1))
                .unwrap(),
        ));
        app.slideshow_tick();
        assert_eq!(app.current, 0, "must not advance while decoding");
        assert!(app.slideshow_timeout().is_some());
    }

    #[test]
    fn broken_image_does_not_block_the_slideshow() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::test_support::app_with_files(dir.path(), &["a.png", "b.png"]);
        std::fs::write(&app.images[0], b"not a jpeg").unwrap();
        app.image_rect = ratatui::layout::Rect::new(0, 0, 4, 4);
        app.enter_fullscreen_selected();
        app.load_if_needed();
        crate::test_support::wait_until(|| app.poll_fullscreen() || app.error.is_some());
        assert!(app.loaded.is_none() && app.error.is_some());

        app.start_slideshow();
        app.slideshow.as_mut().unwrap().next_at = overdue();
        app.slideshow_tick();
        assert_eq!(app.current, 1, "the failed decode moves on");
    }

    #[test]
    fn config_interval_is_clamped() {
        use super::{App, MAX_SLIDESHOW_INTERVAL, MIN_SLIDESHOW_INTERVAL};
        use crate::config::Config;
        use crate::image_list::SharedImageList;

        for (interval, expected) in [
            (1e20, MAX_SLIDESHOW_INTERVAL),
            (0.001, MIN_SLIDESHOW_INTERVAL),
            (f64::NAN, MIN_SLIDESHOW_INTERVAL),
        ] {
            let config = Config {
                slideshow_interval: interval,
                ..Config::default()
            };
            let app = App::new_with_config((8, 16), SharedImageList::new(), &config);
            assert_eq!(app.slideshow_interval.as_secs_f64(), expected, "{interval}");
        }
    }

    #[test]
    fn interval_adjusts_in_steps_and_clamps() {
        use super::App;
        use crate::image_list::SharedImageList;

        let mut app = App::new((8, 16), SharedImageList::new());
        assert_eq!(app.slideshow_interval.as_secs_f64(), 3.0);
        app.slideshow_adjust_interval(1.0);
        assert_eq!(app.slideshow_interval.as_secs_f64(), 3.5);
        app.slideshow_adjust_interval(-10.0);
        assert_eq!(app.slideshow_interval.as_secs_f64(), 0.5);
    }

    #[test]
    fn starts_pauses_and_stops() {
        let mut app = app();
        app.start_slideshow();
        assert!(!app.slideshow_running(), "no images, no slideshow");
        app.toggle_slideshow();
        assert!(!app.slideshow_running());

        let mut app = app_with(&["a.png", "b.png"]);
        app.toggle_slideshow();
        assert!(app.slideshow_running());
        assert!(app.slideshow_timeout().unwrap() <= app.slideshow_interval);

        app.slideshow_toggle_pause();
        assert!(app.slideshow.as_ref().unwrap().paused);
        assert_eq!(app.slideshow_timeout(), None);
        app.slideshow_toggle_pause();
        assert!(!app.slideshow.as_ref().unwrap().paused);
        assert!(app.slideshow_timeout().is_some());

        app.slideshow.as_mut().unwrap().next_at = overdue();
        app.slideshow_touch();
        assert!(app.slideshow_timeout().unwrap() > Duration::from_secs(1));

        app.slideshow_adjust_interval(2.0);
        assert_eq!(
            app.slideshow.as_ref().unwrap().interval,
            Duration::from_secs(4)
        );
        assert_eq!(app.slideshow_interval, Duration::from_secs(4));

        app.toggle_slideshow();
        assert!(!app.slideshow_running());
        app.needs_render = false;
        app.stop_slideshow();
        assert!(!app.needs_render, "a second stop changes nothing");

        app.slideshow_toggle_pause();
        app.slideshow_touch();
        assert_eq!(app.slideshow_timeout(), None);
    }

    #[test]
    fn tick_waits_for_its_turn() {
        let mut app = app_with(&["a.png", "b.png"]);
        app.slideshow_tick();
        assert_eq!(app.current, 0, "no slideshow");

        app.loaded = Some(RgbaImage::new(1, 1).into());
        app.start_slideshow();
        app.slideshow.as_mut().unwrap().next_at = overdue();
        app.slideshow_tick();
        assert_eq!(app.current, 0, "the gallery does not advance");
        assert!(!app.slideshow_running(), "the grid stops the slideshow");
        assert_eq!(app.slideshow_timeout(), None);

        app.mode = ViewMode::Fullscreen;
        app.start_slideshow();
        app.slideshow_toggle_pause();
        app.slideshow.as_mut().unwrap().next_at = overdue();
        app.slideshow_tick();
        assert_eq!(app.current, 0, "a paused show does not advance");

        app.slideshow_toggle_pause();
        app.slideshow_tick();
        assert_eq!(app.current, 0, "the interval did not elapse");

        app.slideshow.as_mut().unwrap().next_at = overdue();
        app.slideshow_tick();
        assert_eq!(app.current, 1);
        assert!(app.slideshow_timeout().unwrap() > Duration::from_secs(1));
    }

    #[test]
    fn autostart_waits_for_scan() {
        let mut app = app_with(&["a.png", "b.png"]);
        app.slideshow_autostart = true;
        app.maybe_autostart_slideshow();
        assert!(!app.slideshow_running(), "the scan is still running");

        app.scan_complete = true;
        app.gallery.cursor = 1;
        app.maybe_autostart_slideshow();
        assert!(!app.slideshow_autostart);
        assert_eq!(app.mode, ViewMode::Fullscreen);
        assert_eq!(app.current, 0);
        assert!(app.slideshow_running());

        let mut empty = app_with(&[]);
        empty.slideshow_autostart = true;
        empty.scan_complete = true;
        empty.maybe_autostart_slideshow();
        assert!(!empty.slideshow_autostart);
        assert!(!empty.slideshow_running());
    }

    #[cfg(feature = "video")]
    #[test]
    fn live_photo_starts_motion_in_running_slideshow() {
        use crate::test_support::live::{LIVE_ID, slideshow_on_still};
        let dir = tempfile::tempdir().unwrap();
        let mut app = slideshow_on_still(dir.path(), LIVE_ID);
        let still = app.current;
        app.loaded = Some(RgbaImage::new(1, 1).into());

        app.slideshow_tick();

        assert_eq!(app.current, still, "the motion holds the slide");
        assert_eq!(app.mode, ViewMode::Video);
        assert!(app.plays_motion());
        assert_eq!(
            app.slideshow_timeout(),
            None,
            "the motion drives the slideshow"
        );
    }

    #[cfg(feature = "video")]
    #[test]
    fn live_photo_waits_for_its_still() {
        use crate::test_support::live::{LIVE_ID, slideshow_on_still};
        let dir = tempfile::tempdir().unwrap();
        let mut app = slideshow_on_still(dir.path(), LIVE_ID);
        app.loaded = None;

        app.slideshow_tick();

        assert_eq!(app.mode, ViewMode::Fullscreen);
        assert!(!app.plays_motion());
    }

    #[test]
    fn struct_reports_interval() {
        let show = Slideshow::new(Duration::from_secs(2), true, Instant::now());
        let mut app = app_with(&["a.png"]);
        app.slideshow = Some(show);
        assert_eq!(app.slideshow_timeout(), None);
        app.slideshow_adjust_interval(-1.0);
        assert_eq!(
            app.slideshow.as_ref().unwrap().interval,
            Duration::from_millis(1500)
        );
    }
}
