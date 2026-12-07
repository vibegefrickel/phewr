//! The results of the directory scan, the sort at its end and the filename filter.

use super::App;
use super::cell_shape::SHAPE_SAMPLE;
use std::path::{Path, PathBuf};

/// `scanner::name_key`, the key of the scanner batches: the end of the scan keeps the order of
/// the first screen. The folder prefetch sorts the same way.
pub(super) fn sort_by_name(media: &mut [(PathBuf, String)]) {
    media.sort_by_cached_key(|(path, _)| crate::scanner::name_key(path));
}

impl App {
    pub(crate) fn refresh_from_scanner(&mut self) {
        let scan_errors = self.shared_list.drain_errors();
        if !scan_errors.is_empty() {
            self.scan_error = Some(scan_errors.join("; "));
            self.needs_render = true;
        }

        // Read the flag before the entries. The scanner marks the list complete after its last
        // push, so a complete list then gives every entry in this poll.
        let complete = self.shared_list.is_complete();
        if self.shared_list.len() > self.known_len {
            // The scanner sets the pairs before the first entry.
            if self.known_len == 0 {
                self.live = self.shared_list.live_photos();
            }
            let batch = self.shared_list.batch_since(self.known_len);
            let old_len = self.images.len();
            self.images.extend(batch.paths);
            self.filenames.extend(batch.filenames);
            self.folder_count = self.shared_list.folder_count();

            if self.gallery.search_query.is_empty() {
                self.gallery
                    .filtered_indices
                    .extend(old_len..self.images.len());
            } else if self.filter_rx.is_some() {
                // Each run copies all names. The new names wait for the end of the running
                // filter, so a long scan copies the names one time per run, not per batch.
                self.filter_stale = true;
            } else {
                self.update_filter();
                self.filter_keeps_cursor = true;
            }

            self.known_len = batch.len;
            if old_len == 0 {
                self.needs_render = true;
            }
            if self.file_count() >= SHAPE_SAMPLE {
                self.request_cell_shape();
            }
        }

        if !self.scan_complete && complete {
            self.scan_complete = true;
            self.finalize_scan_order();
            self.request_cell_shape();
            // phewr always starts in the grid, even with one image.
            self.return_to_still();
            self.place_cursor_on_return();
        }
    }

    /// Sort the files by name. The folders stay in front. A sorted folder scan keeps the list: no
    /// sort, no copy, no redraw.
    fn finalize_scan_order(&mut self) {
        if self.file_count() < 2
            || crate::scanner::is_sorted_by_name(&self.images[self.first_file()..])
        {
            return;
        }

        let selected_path = self
            .gallery
            .selected_index()
            .and_then(|index| self.images.get(index))
            .cloned();
        let current_path = self.images.get(self.current).cloned();
        // The matches of a search, so they keep their files until the filter answers.
        let matched: Vec<PathBuf> = if self.gallery.search_query.is_empty() {
            Vec::new()
        } else {
            let images = &self.images;
            (self.gallery.filtered_indices.iter())
                .filter_map(|&index| images.get(index).cloned())
                .collect()
        };
        let first_file = self.first_file();
        let mut media: Vec<(PathBuf, String)> = self
            .images
            .drain(first_file..)
            .zip(self.filenames.drain(first_file..))
            .collect();
        sort_by_name(&mut media);
        let (files, names): (Vec<PathBuf>, Vec<String>) = media.into_iter().unzip();
        self.images.extend(files);
        self.filenames.extend(names);

        self.current = current_path
            .as_ref()
            .and_then(|path| self.images.iter().position(|candidate| candidate == path))
            .unwrap_or(0);
        if self.gallery.search_query.is_empty() {
            self.gallery.filtered_indices = (0..self.images.len()).collect();
            self.gallery.cursor = selected_path
                .as_ref()
                .and_then(|path| self.images.iter().position(|candidate| candidate == path))
                .unwrap_or(0);
            self.gallery.ensure_cursor_visible();
        } else {
            let new_index: std::collections::HashMap<&PathBuf, usize> = self
                .images
                .iter()
                .enumerate()
                .map(|(i, path)| (path, i))
                .collect();
            self.gallery.filtered_indices = matched
                .iter()
                .filter_map(|path| new_index.get(path).copied())
                .collect();
            self.update_filter();
            self.filter_keeps_cursor = true;
        }

        // The failed indices belong to the old order.
        self.thumb_jobs.failed.clear();
        self.mark_dirty();
    }

    /// A cursor target on a hidden motion goes to its still: `phewr IMG_1234.MOV` from yazi.
    fn return_to_still(&mut self) {
        if let Some(path) = self.return_to.as_deref()
            && let Some(still) = self.live.still_of(path)
        {
            self.return_to = Some(still.to_path_buf());
        }
    }

    /// The motion of the Live Photo still `index`, or `None` for each other entry.
    pub(crate) fn live_motion(&self, index: usize) -> Option<&Path> {
        self.live.motion(self.images.get(index)?)
    }

    /// The pairs of a test list that no scan filled.
    #[cfg(test)]
    pub(crate) fn set_live_photos(&mut self, live: crate::scanner::LivePhotos) {
        self.live = std::sync::Arc::new(live);
    }

    /// True for a Live Photo still: its cell loops the motion and carries the play triangle.
    pub(crate) fn is_live(&self, index: usize) -> bool {
        self.live_motion(index).is_some()
    }

    pub(crate) const fn is_scanning(&self) -> bool {
        !self.scan_complete
    }

    pub(crate) fn update_filter(&mut self) {
        self.filter_keeps_cursor = false;
        self.filter_stale = false;
        if self.gallery.search_query.is_empty() {
            // The cursor stays on its file. In the full list, the position is the index.
            let selected = self.gallery.selected_index();
            self.gallery.filtered_indices = (0..self.images.len()).collect();
            match selected {
                Some(index) => self.gallery.move_cursor_to(index),
                None => self.gallery.reset_cursor(),
            }
            self.needs_render = true;
            self.filter_rx = None;
            return;
        }

        self.filter_rx = Some(
            self.filter_worker
                .submit(self.gallery.search_query.text(), &self.filenames),
        );
    }

    pub(crate) fn poll_filter(&mut self) {
        let results = self.filter_rx.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(results) = results {
            let selected = self
                .filter_keeps_cursor
                .then(|| self.gallery.selected_index())
                .flatten();
            self.gallery.filtered_indices = results;
            let position = selected.and_then(|index| {
                self.gallery
                    .filtered_indices
                    .iter()
                    .position(|&found| found == index)
            });
            match position {
                Some(position) => self.gallery.move_cursor_to(position),
                None => self.gallery.reset_cursor(),
            }
            self.filter_keeps_cursor = false;
            self.needs_render = true;
            self.filter_rx = None;
            // The names of the batches that came during the run.
            if self.filter_stale {
                self.update_filter();
                self.filter_keeps_cursor = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::app::App;
    use crate::app::ViewMode;
    use crate::test_support::{app_with, wait_until};

    use std::path::{Path, PathBuf};
    use tuilibr::text_field::TextField;

    use crate::image_list::SharedImageList;

    #[test]
    fn sort_forgets_failed_thumbnails() {
        let list = SharedImageList::new();
        let mut app = App::new((8, 16), list.clone());
        list.push_batch(vec![PathBuf::from("/x/b.png"), PathBuf::from("/x/a.png")]);
        app.refresh_from_scanner();
        app.thumb_jobs.failed.insert(0);
        list.mark_complete();
        app.refresh_from_scanner();
        assert_eq!(app.filenames, ["a.png", "b.png"]);
        assert!(
            app.thumb_jobs.failed.is_empty(),
            "index 0 is another file now"
        );
    }

    #[test]
    fn results_extend_then_sort() {
        let list = SharedImageList::new();
        let mut app = App::new((8, 16), list.clone());
        assert!(app.is_scanning());

        list.push_error("synthetic: denied".to_owned());
        list.push_error("other: denied".to_owned());
        list.push_batch(vec![PathBuf::from("/x/b.png"), PathBuf::from("/x/C.png")]);
        app.refresh_from_scanner();
        assert_eq!(
            app.scan_error.as_deref(),
            Some("synthetic: denied; other: denied")
        );
        assert_eq!(app.gallery.filtered_indices, vec![0, 1]);

        list.push_batch(vec![PathBuf::from("/x/a.png")]);
        app.needs_render = false;
        app.refresh_from_scanner();
        assert_eq!(app.images.len(), 3);
        assert!(!app.needs_render, "only the first batch forces a redraw");

        // Hover and show C.png, then let the scan end: the order sorts, both stay on C.png.
        app.gallery.cursor = 1;
        app.current = 1;
        list.mark_complete();
        app.refresh_from_scanner();
        assert!(!app.is_scanning());
        assert_eq!(app.filenames, ["a.png", "b.png", "C.png"]);
        assert_eq!(app.gallery.cursor, 2);
        assert_eq!(app.current, 2);
        assert_eq!(app.current_path(), Path::new("/x/C.png"));
        assert!(app.graphics_storage_dirty);
    }

    #[test]
    fn sorted_scan_keeps_list_and_screen() {
        let list = SharedImageList::new();
        let mut app = App::new((8, 16), list.clone());
        list.push_batch(vec![PathBuf::from("/x/a.png"), PathBuf::from("/x/B.png")]);
        list.push_batch(vec![PathBuf::from("/x/c.png")]);
        app.refresh_from_scanner();
        app.gallery.cursor = 1;
        app.graphics_storage_dirty = false;

        list.mark_complete();
        app.refresh_from_scanner();

        assert!(!app.is_scanning());
        assert_eq!(app.filenames, ["a.png", "B.png", "c.png"]);
        assert_eq!(app.gallery.cursor, 1);
        assert_eq!(app.gallery.filtered_indices, vec![0, 1, 2]);
        assert!(
            !app.graphics_storage_dirty,
            "the sorted list needs no redraw"
        );
    }

    #[test]
    fn single_image_stays_in_grid() {
        let list = SharedImageList::new();
        let mut app = App::new((8, 16), list.clone());
        list.push_batch(vec![PathBuf::from("/x/only.png")]);
        list.mark_complete();
        app.refresh_from_scanner();
        assert_eq!(app.mode, ViewMode::Gallery);
        app.refresh_from_scanner();
        assert_eq!(app.images.len(), 1);
    }

    #[test]
    fn results_respect_active_filter() {
        let list = SharedImageList::new();
        let mut app = App::new((8, 16), list.clone());
        app.gallery.search_query = TextField::from("be");
        list.push_batch(vec![
            PathBuf::from("/x/zebra.png"),
            PathBuf::from("/x/berry.png"),
        ]);
        app.refresh_from_scanner();
        wait_until(|| {
            app.poll_filter();
            app.filter_rx.is_none()
        });
        assert!(app.gallery.filtered_indices.contains(&1));
        assert!(!app.gallery.filtered_indices.contains(&0));

        list.mark_complete();
        app.refresh_from_scanner();
        assert_eq!(app.filenames, ["berry.png", "zebra.png"]);
        assert_eq!(
            app.gallery.filtered_indices,
            vec![0],
            "the match keeps its file before the filter answers"
        );
        wait_until(|| {
            app.poll_filter();
            app.filter_rx.is_none()
        });
        assert_eq!(app.gallery.filtered_indices, vec![0]);
    }

    /// The sort at the end of a scan keeps the cursor of a search on its file.
    #[test]
    fn scan_sort_keeps_the_cursor_of_a_search() {
        let list = SharedImageList::new();
        let mut app = App::new((8, 16), list.clone());
        app.gallery.search_query = TextField::from("jpg");
        list.push_batch(vec![
            PathBuf::from("/x/c.jpg"),
            PathBuf::from("/x/b.jpg"),
            PathBuf::from("/x/a.jpg"),
        ]);
        app.refresh_from_scanner();
        wait_until(|| {
            app.poll_filter();
            app.filter_rx.is_none()
        });
        let on_b = |app: &App| {
            app.gallery
                .selected_index()
                .map(|index| app.filenames[index].clone())
        };
        let position = (app.gallery.filtered_indices.iter())
            .position(|&i| app.filenames[i] == "b.jpg")
            .unwrap();
        app.gallery.move_cursor_to(position);

        list.mark_complete();
        app.refresh_from_scanner();
        assert_eq!(app.filenames, ["a.jpg", "b.jpg", "c.jpg"]);
        assert_eq!(on_b(&app).as_deref(), Some("b.jpg"));
        wait_until(|| {
            app.poll_filter();
            app.filter_rx.is_none()
        });
        assert_eq!(on_b(&app).as_deref(), Some("b.jpg"));
    }

    /// A scan batch filters the query again, and the cursor stays on its match.
    #[test]
    fn scan_batch_keeps_the_cursor_of_a_search() {
        let list = SharedImageList::new();
        let mut app = App::new((8, 16), list.clone());
        app.gallery.search_query = TextField::from("jpg");
        list.push_batch(vec![PathBuf::from("/x/a.jpg"), PathBuf::from("/x/b.jpg")]);
        app.refresh_from_scanner();
        wait_until(|| {
            app.poll_filter();
            app.filter_rx.is_none()
        });
        let position = app
            .gallery
            .filtered_indices
            .iter()
            .position(|&i| i == 1)
            .unwrap();
        app.gallery.move_cursor_to(position);

        list.push_batch(vec![PathBuf::from("/x/c.jpg")]);
        app.refresh_from_scanner();
        wait_until(|| {
            app.poll_filter();
            app.filter_rx.is_none()
        });
        assert_eq!(app.gallery.filtered_indices.len(), 3);
        assert_eq!(
            app.gallery.selected_index(),
            Some(1),
            "the cursor keeps b.jpg"
        );
    }

    /// Batches that come while the filter runs wait for its end, then one more run takes them.
    #[test]
    fn batches_during_a_filter_run_filter_again() {
        let list = SharedImageList::new();
        let mut app = App::new((8, 16), list.clone());
        app.gallery.search_query = TextField::from("jpg");
        list.push_batch(vec![PathBuf::from("/x/a.jpg")]);
        app.refresh_from_scanner();
        assert!(app.filter_rx.is_some());
        list.push_batch(vec![PathBuf::from("/x/b.jpg")]);
        list.push_batch(vec![PathBuf::from("/x/c.jpg")]);
        app.refresh_from_scanner();
        assert!(app.filter_stale, "the running filter keeps its run");

        wait_until(|| {
            app.poll_filter();
            app.filter_rx.is_none()
        });
        let mut found = app.gallery.filtered_indices.clone();
        found.sort_unstable();
        assert_eq!(found, [0, 1, 2]);
        assert!(!app.filter_stale);
    }

    #[test]
    fn filter_runs_in_background_and_resets() {
        let mut app = app_with(&["apple.png", "berry.png", "cherry.png"]);
        app.poll_filter();
        app.gallery.search_query = TextField::from("rry");
        app.gallery.cursor = 1;
        app.update_filter();
        wait_until(|| {
            app.poll_filter();
            app.filter_rx.is_none()
        });
        let mut found = app.gallery.filtered_indices.clone();
        found.sort_unstable();
        assert_eq!(found, vec![1, 2]);
        assert_eq!(app.gallery.cursor, 0);

        let selected = app.gallery.selected_index();
        app.gallery.search_query.clear();
        app.update_filter();
        assert_eq!(app.gallery.filtered_indices, vec![0, 1, 2]);
        assert!(app.filter_rx.is_none());
        assert_eq!(
            app.gallery.selected_index(),
            selected,
            "the cursor keeps its file"
        );
    }

    #[cfg(feature = "video")]
    #[test]
    fn live_photos_off_shows_both_cells() {
        use crate::config::Config;
        use crate::test_support::live::{LIVE_ID, scanned_app, write_live_pair};
        let dir = crate::test_support::test_dir();
        write_live_pair(dir.path(), "IMG_0001", Some(LIVE_ID), Some(LIVE_ID));
        let off = Config {
            live_photos: false,
            ..Config::default()
        };

        let app = scanned_app(dir.path(), &off);
        assert_eq!(
            app.filenames[app.folder_count..],
            ["IMG_0001.JPG", "IMG_0001.MOV"]
        );
        assert!(!app.is_live(app.folder_count));

        let mut app = scanned_app(dir.path(), &Config::default());
        assert_eq!(app.filenames[app.folder_count..], ["IMG_0001.JPG"]);
        assert!(app.is_live(app.folder_count));
        app.live_photos = false;
        app.switch_to_dir(dir.path());
        wait_until(|| {
            app.refresh_from_scanner();
            app.scan_complete
        });
        assert_eq!(
            app.filenames[app.folder_count..],
            ["IMG_0001.JPG", "IMG_0001.MOV"],
            "a directory switch keeps the config"
        );
    }

    /// A `.HEIC` still is a file of the list only with libheif.
    #[cfg(all(feature = "video", feature = "heic"))]
    #[test]
    fn edited_copy_pairs_only_with_its_motion() {
        use crate::config::Config;
        use crate::test_support::live::{
            index_of, scanned_app, write_live_motion, write_live_pair, write_live_still,
        };
        let dir = crate::test_support::test_dir();
        write_live_pair(dir.path(), "IMG_E0001", None, None);
        write_live_still(&dir.path().join("IMG_E0002.HEIC"), None);
        write_live_motion(&dir.path().join("IMG_0002.MOV"), None);

        let app = scanned_app(dir.path(), &Config::default());

        assert_eq!(
            app.filenames[app.folder_count..],
            ["IMG_0002.MOV", "IMG_E0001.JPG", "IMG_E0002.HEIC"]
        );
        assert!(app.is_live(index_of(&app, "IMG_E0001.JPG")));
        assert!(!app.is_live(index_of(&app, "IMG_E0002.HEIC")));
    }

    #[cfg(feature = "video")]
    #[test]
    fn hidden_motion_target_selects_still() {
        use crate::config::Config;
        use crate::image_list::SharedImageList;
        use crate::test_support::live::{LIVE_ID, write_live_pair};
        let dir = crate::test_support::test_dir();
        image::RgbaImage::new(8, 8)
            .save(dir.path().join("a.png"))
            .unwrap();
        let still = write_live_pair(dir.path(), "IMG_0001", Some(LIVE_ID), Some(LIVE_ID));
        let folder = still.parent().unwrap().to_path_buf();
        let list = SharedImageList::new();
        crate::scanner::spawn_with(vec![folder.clone()], list.clone(), true);
        let mut app = App::new_with_config((8, 16), list, &Config::default());
        app.place_cursor_after_scan(folder.join("IMG_0001.MOV"));

        wait_until(|| {
            app.refresh_from_scanner();
            app.scan_complete
        });

        assert_eq!(
            app.gallery.selected_index().map(|index| &app.images[index]),
            Some(&still)
        );
    }

    #[test]
    fn old_query_never_wins() {
        let mut app = app_with(&["apple.png", "berry.png", "cherry.png"]);
        app.gallery.search_query = TextField::from("app");
        app.update_filter();
        app.gallery.search_query = TextField::from("che");
        app.update_filter();
        wait_until(|| {
            app.poll_filter();
            app.filter_rx.is_none()
        });
        assert_eq!(app.gallery.filtered_indices, vec![2]);
    }
}
