//! `App`, the whole view state, and its construction.

mod cell_shape;
mod directory;
mod folder_prefetch;
mod folders;
mod fullscreen;
pub(crate) mod grid_loops;
mod grid_zoom;
mod info_panel;
mod marks;
mod meta;
pub(crate) mod mouse;
mod scan;
mod slideshow;
pub(crate) mod thumbnails;
mod video;
mod zoom;

pub(crate) use mouse::{Drag, MouseState, ScreenLayout};
pub(crate) use slideshow::Slideshow;

use crate::config::{self, Config};
use crate::gallery::GalleryState;
use crate::image_list::SharedImageList;
use crate::info::ImageInfo;
use crate::kitty_output::GridIcons;
use crate::prefetch::Prefetcher;
use crate::scanner::LivePhotos;
use lru::LruCache;
use ratatui::layout::Rect;
use std::collections::{HashMap, HashSet};
use std::io::{self, Write};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Duration;
use tuilibr::frame::Layout;
use tuilibr::pictures::decode::ScreenImage;
use tuilibr::pictures::jobs::thumbnail_cache::ThumbnailCache;
use tuilibr::pictures::kitty::screen::Screen;
use tuilibr::pictures::kitty::{GraphicsOutput, KittyBackend};
#[cfg(feature = "video")]
use video::VideoWindow;
#[cfg(feature = "video")]
pub(crate) use video::WindowExit;

const INFO_CACHE_CAPACITY: NonZeroUsize = NonZeroUsize::new(64).unwrap();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ViewMode {
    Gallery,
    Fullscreen,
    #[cfg(feature = "video")]
    Video,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "App is the whole view state; each flag is an independent toggle"
)]
pub(crate) struct App {
    /// The folders first, then the files. The fullscreen view, the slideshow, the prefetch and the
    /// thumbnails never touch the folders.
    pub(crate) images: Vec<PathBuf>,
    pub(crate) filenames: Vec<String>,
    /// The first `folder_count` entries of `images` are folders, `..` first.
    pub(crate) folder_count: usize,
    pub(crate) mode: ViewMode,
    pub(crate) cell_px: (u32, u32),
    pub(crate) graphics: KittyBackend,
    /// A test app writes to a buffer.
    pub(crate) graphics_out: GraphicsOutput,

    pub(crate) info_visible: bool,
    /// The frame of the info pane and the main pane. `B` switches it for the session.
    pub(crate) pane_layout: Layout,
    info_cache: LruCache<PathBuf, ImageInfo>,

    /// Tests point it into a temp directory.
    pub(crate) state_file: PathBuf,
    /// The thread that writes the state file. Its drop flushes the queued writes.
    pub(crate) state_writer: config::StateWriter,
    /// Tests point it into a temp directory.
    pub(crate) disk_cache_dir: PathBuf,

    pub(crate) slideshow: Option<Slideshow>,
    pub(crate) slideshow_interval: Duration,
    pub(crate) slideshow_loop: bool,
    /// `--slideshow`: start after the scan lists the images.
    pub(crate) slideshow_autostart: bool,

    pub(crate) gallery: GalleryState,
    pub(crate) thumb_cache: ThumbnailCache,
    pub(crate) selection: HashSet<PathBuf>,

    pub(crate) current_dir: Option<PathBuf>,
    pub(crate) initial_dir: Option<PathBuf>,
    /// The start paths are a plain file list: the status row shows no folder path.
    pub(crate) file_list: bool,
    /// The home folder that the status row shows as `~`. `main` sets it, so no test reads `HOME`.
    pub(crate) home_dir: Option<PathBuf>,
    /// The cursor target of the next scan end: the folder that the user came from.
    return_to: Option<PathBuf>,
    folder_prefetch: folder_prefetch::FolderPrefetch,
    meta: meta::MetaState,

    pub(crate) current: usize,
    pub(crate) prefetcher: Prefetcher,
    /// The fullscreen image or zoom crop on the screen, RGB when every pixel is opaque.
    pub(crate) loaded: Option<ScreenImage>,
    pub(crate) error: Option<String>,
    /// The read errors of the scan. The next key press clears them, a decode does not.
    pub(crate) scan_error: Option<String>,
    pub(crate) needs_render: bool,
    pub(crate) image_rect: Rect,
    /// Each draw sets it, in the gallery too: the pre-decode of the hovered cell needs the size.
    pub(crate) fullscreen_box: Rect,
    pub(crate) help_visible: bool,
    /// The prefix key (`g`, `o`, `z`) that waits for its second key. The bar shows its hint.
    pub(crate) key_prefix: Option<&'static str>,
    pub(crate) layout: ScreenLayout,
    pub(crate) mouse: MouseState,
    loaded_for_rect: Rect,
    fullscreen_decode: Option<fullscreen::FullscreenDecode>,
    /// The fullscreen view waits for the running prefetch of its file, not for a second decode.
    awaits_prefetch: bool,

    /// 1.0 for the fitted image.
    pub(crate) zoom: f64,
    zoom_state: zoom::ZoomState,

    #[cfg(feature = "video")]
    pub(crate) video: Option<crate::player::Player>,
    /// The motion of the Live Photo that the player plays. `current` stays on the still.
    #[cfg(feature = "video")]
    motion: Option<PathBuf>,
    /// `om` asked for the mpv window. The run loop takes the request.
    #[cfg(feature = "video")]
    video_window_request: bool,
    /// The player view asked for the window: it waits with its last frame and plays again after.
    #[cfg(feature = "video")]
    window_keeps_player: bool,
    /// The last frame of the player that asked for the window, until the window takes it.
    #[cfg(feature = "video")]
    window_frame: Option<crate::player::Frame>,
    /// `om` in the grid asked for the window: its steps keep the grid.
    #[cfg(feature = "video")]
    window_from_grid: bool,
    #[cfg(feature = "video")]
    video_window: Option<VideoWindow>,
    /// The first frame of a new video removes the other pictures first.
    #[cfg(feature = "video")]
    pub(crate) clear_before_video: bool,
    /// The terminal player that starts while the gallery cursor rests on a video.
    #[cfg(feature = "video")]
    pub(crate) video_prestart: crate::video_handoff::VideoPrestart,
    /// The thread that probes the file of the player view before the player opens.
    #[cfg(feature = "video")]
    pub(crate) open_probe: Option<(PathBuf, mpsc::Receiver<bool>)>,

    shared_list: SharedImageList,
    known_len: usize,
    pub(crate) scan_complete: bool,
    /// `[gallery] live_photos`: a directory switch hides the motion of each Live Photo still.
    live_photos: bool,
    /// The motion of each Live Photo still of the scanned folder.
    live: Arc<LivePhotos>,

    /// The header read for the cell shape and its start. The thumbnail decodes wait for it.
    shape_rx: Option<(mpsc::Receiver<f64>, std::time::Instant)>,
    /// True after the header read started for this scan.
    shape_requested: bool,

    filter_rx: Option<mpsc::Receiver<Vec<usize>>>,
    /// The pending filter runs the same query on a longer list: the cursor stays on its file.
    filter_keeps_cursor: bool,
    /// Scan batches came while the filter ran: it runs again on the longer list.
    filter_stale: bool,
    filter_worker: crate::search::FilterWorker,

    thumb_jobs: thumbnails::ThumbnailJobs,
    /// The Kitty ids of previews that a sharp thumbnail replaced, for the next grid write.
    pub(crate) stale_image_ids: Vec<(usize, u32)>,
    /// The animation flag of each file that a thumbnail job read. The draw reads no file header.
    pub(crate) animated: HashMap<PathBuf, bool>,

    /// The pictures that the terminal stores and the placements of the grid.
    pub(crate) screen: Screen,
    /// The SVG icons of the cells without a thumbnail, as Kitty images.
    pub(crate) grid_icons: GridIcons,
    pub(crate) grid_loops: grid_loops::GridLoops,
    /// True after the thumbnail cache dropped its pictures while the terminal still stores them.
    /// The next redraw then sends a full `d=A`.
    pub(crate) graphics_storage_dirty: bool,
}

impl App {
    /// A test app. The state file and the disk cache sit below `/dev/null`.
    #[cfg(test)]
    pub(crate) fn new(cell_px: (u32, u32), shared_list: SharedImageList) -> Self {
        Self::new_with_config(cell_px, shared_list, &Config::default())
    }

    /// A test app with `config`. The Kitty sequences go to a buffer.
    #[cfg(test)]
    pub(crate) fn new_with_config(
        cell_px: (u32, u32),
        shared_list: SharedImageList,
        config: &Config,
    ) -> Self {
        let mut app = Self::with_config(
            cell_px,
            shared_list,
            config,
            PathBuf::from("/dev/null/phewr/state.toml"),
            PathBuf::from("/dev/null/phewr/cache"),
        );
        app.graphics_out = GraphicsOutput::buffer();
        app
    }

    pub(crate) fn with_config(
        cell_px: (u32, u32),
        shared_list: SharedImageList,
        config: &Config,
        state_file: PathBuf,
        disk_cache_dir: PathBuf,
    ) -> Self {
        let mut gallery = GalleryState::with_zoom_rows(0, usize::from(config.visible_rows));
        gallery.default_zoom_rows = usize::from(config.configured_visible_rows).clamp(
            usize::from(config::MIN_VISIBLE_ROWS),
            usize::from(config::MAX_VISIBLE_ROWS),
        );
        gallery.set_cell_shape(tuilibr::pictures::shape::DEFAULT_IMAGE_ASPECT, cell_px);
        #[expect(
            clippy::manual_clamp,
            reason = "clamp keeps a NaN, and Duration::from_secs_f64 panics on NaN and on a huge value"
        )]
        let slideshow_interval = Duration::from_secs_f64(
            config
                .slideshow_interval
                .max(slideshow::MIN_SLIDESHOW_INTERVAL)
                .min(slideshow::MAX_SLIDESHOW_INTERVAL),
        );
        Self {
            images: Vec::new(),
            filenames: Vec::new(),
            folder_count: 0,
            mode: ViewMode::Gallery,
            cell_px,
            graphics: KittyBackend::default(),
            graphics_out: GraphicsOutput::Stdout,
            info_visible: config.info_panel,
            pane_layout: config.layout,
            info_cache: LruCache::new(INFO_CACHE_CAPACITY),
            state_file,
            state_writer: config::StateWriter::default(),
            disk_cache_dir,
            slideshow: None,
            slideshow_interval,
            slideshow_loop: config.slideshow_loop,
            slideshow_autostart: false,
            gallery,
            thumb_cache: ThumbnailCache::new(thumbnails::THUMB_CACHE_LIMITS),
            selection: HashSet::new(),
            current_dir: None,
            initial_dir: None,
            file_list: false,
            home_dir: None,
            return_to: None,
            meta: meta::MetaState::default(),
            current: 0,
            prefetcher: Prefetcher::new(),
            loaded: None,
            error: None,
            scan_error: None,
            needs_render: true,
            image_rect: Rect::default(),
            fullscreen_box: Rect::default(),
            help_visible: false,
            key_prefix: None,
            layout: ScreenLayout::default(),
            mouse: MouseState::default(),
            loaded_for_rect: Rect::default(),
            fullscreen_decode: None,
            awaits_prefetch: false,
            zoom: 1.0,
            zoom_state: zoom::ZoomState::default(),
            #[cfg(feature = "video")]
            video: None,
            #[cfg(feature = "video")]
            motion: None,
            #[cfg(feature = "video")]
            video_window_request: false,
            #[cfg(feature = "video")]
            window_keeps_player: false,
            #[cfg(feature = "video")]
            window_frame: None,
            #[cfg(feature = "video")]
            window_from_grid: false,
            #[cfg(feature = "video")]
            video_window: None,
            #[cfg(feature = "video")]
            clear_before_video: false,
            #[cfg(feature = "video")]
            video_prestart: crate::video_handoff::VideoPrestart::default(),
            #[cfg(feature = "video")]
            open_probe: None,
            shared_list,
            known_len: 0,
            scan_complete: false,
            live_photos: config.live_photos,
            live: Arc::default(),
            shape_rx: None,
            shape_requested: false,
            folder_prefetch: folder_prefetch::FolderPrefetch::default(),
            filter_rx: None,
            filter_keeps_cursor: false,
            filter_stale: false,
            filter_worker: crate::search::FilterWorker::default(),
            thumb_jobs: thumbnails::ThumbnailJobs::new(),
            stale_image_ids: Vec::new(),
            animated: HashMap::new(),
            screen: Screen::default(),
            grid_icons: GridIcons::default(),
            grid_loops: grid_loops::GridLoops::new(config.animate),
            graphics_storage_dirty: false,
        }
    }

    /// Run `write` with a handle on the graphics output. The output and the app can both change.
    pub(crate) fn with_graphics_out(
        &mut self,
        write: impl FnOnce(&mut Self, &mut GraphicsOutput) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut out = self.graphics_out.clone();
        write(self, &mut out)
    }

    /// Delete every image in the terminal and forget the stored images and the placements.
    pub(crate) fn graphics_delete_all(&mut self) -> io::Result<()> {
        self.with_graphics_out(|app, out| {
            app.graphics_delete_all_to(out)?;
            out.flush()
        })
    }

    /// Open the help box. With a known terminal ground, the box covers the pictures and the
    /// pictures stay under the cells. Without it, Kitty draws them above the box, so they go.
    pub(crate) fn open_help(&mut self) -> io::Result<()> {
        // Before the first frame of a new video, the picture of the last view sits above the
        // cells, and no frame can cover it.
        #[cfg(feature = "video")]
        let old_picture = self.mode == ViewMode::Video && self.clear_before_video;
        #[cfg(not(feature = "video"))]
        let old_picture = false;
        if old_picture || tuilibr::frame::ground().is_none() {
            self.graphics_delete_all()?;
        }
        self.help_visible = true;
        self.needs_render = true;
        Ok(())
    }

    /// True while the help box shows and the terminal gave no ground to cover the pictures.
    pub(crate) fn help_hides_pictures(&self) -> bool {
        self.help_visible && tuilibr::frame::ground().is_none()
    }

    pub(crate) fn graphics_delete_all_to<W: Write>(&mut self, out: &mut W) -> io::Result<()> {
        self.screen.wipe(out)?;
        self.grid_icons.forget_images();
        self.grid_loops.player.forget_placements();
        Ok(())
    }

    pub(crate) fn current_path(&self) -> &Path {
        &self.images[self.current]
    }

    /// The prefetch counts, because only `Prefetcher::poll` starts its waiting jobs. A loop job
    /// counts too: a 10 ms poll shows the first loop of a cold grid about 140 ms sooner.
    pub(crate) fn has_pending_work(&self) -> bool {
        #[cfg(feature = "video")]
        let probes_for_the_player = self.open_probe.is_some();
        #[cfg(not(feature = "video"))]
        let probes_for_the_player = false;
        self.fullscreen_decode.is_some()
            || self.zoom_state.source_rx.is_some()
            || self.thumbnails_pending()
            || self.prefetcher.has_jobs()
            || self.filter_rx.is_some()
            || self.shape_rx.is_some()
            || !self.scan_complete
            || self.meta_pending()
            || self.grid_loops_pending()
            || probes_for_the_player
    }

    /// Drop the shown image, the thumbnails and the prefetch after a new list or cell size.
    pub(crate) fn mark_dirty(&mut self) {
        self.loaded = None;
        self.forget_thumbnails();
        self.prefetcher.invalidate();
        self.graphics_storage_dirty = true;
        self.needs_render = true;
    }
}

#[cfg(test)]
mod tests {

    use crate::test_support::{app, app_with};

    #[test]
    fn new_never_writes_real_files() {
        let mut app = app_with(&["a.png"]);
        assert!(app.state_file.starts_with("/dev/null"));
        assert!(app.disk_cache_dir.starts_with("/dev/null"));
        app.thumb_zoom_in();
        assert!(!app.state_file.exists());
        app.thumb_zoom_reset();
    }

    #[test]
    fn delete_all_forgets_transmitted_ids() {
        let mut app = app();
        app.screen.record(7, 16);
        let mut out = Vec::new();
        app.graphics_delete_all_to(&mut out).unwrap();
        assert!(!out.is_empty());
        assert_eq!(app.screen.stored_count(), 0);

        app.screen.record(8, 16);
        app.graphics_delete_all().unwrap();
        assert_eq!(
            app.graphics_out.take_bytes(),
            out,
            "the test buffer, not stdout"
        );
        assert_eq!(app.screen.stored_count(), 0);
        assert_eq!(app.screen.stored_bytes(), 0);
    }
}
