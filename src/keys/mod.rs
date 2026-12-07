//! The key presses: the overlays, and the dispatch to the handler of the view mode.

pub(crate) mod fullscreen;
pub(crate) mod gallery;
pub(crate) mod mouse;
#[cfg(feature = "video")]
pub(crate) mod video;

use crate::app::{App, ViewMode};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use fullscreen::handle_fullscreen_key;
use gallery::{handle_gallery_key, handle_search_key};
use mouse::handle_mouse;
use std::io;
use std::time::Instant;
use tuilibr::frame::PrefixKey;
#[cfg(feature = "video")]
use video::handle_video_key;

pub(crate) fn handle_event(app: &mut App, event: &Event) -> io::Result<bool> {
    handle_event_at(app, event, Instant::now())
}

/// `handle_event` with the double-click clock. A test needs no sleep.
pub(crate) fn handle_event_at(app: &mut App, event: &Event, now: Instant) -> io::Result<bool> {
    match event {
        Event::Key(key) if key.kind == KeyEventKind::Press => handle_key(app, *key),
        Event::Mouse(mouse) => {
            app.key_prefix = None;
            handle_mouse(app, *mouse, now)
        }
        Event::Resize(_, _) => {
            app.mark_dirty();
            Ok(false)
        }
        _ => Ok(false),
    }
}

/// The keys after `g` (go), `o` (open outside) and `z` (view toggles) in the grid, by the keymap
/// rule of tuilibr. `handle_key` and the which-key hint of the bar read the same rows.
const GALLERY_PREFIX_KEYS: &[PrefixKey<'static>] = &[
    PrefixKey {
        prefix: "g",
        key: "g",
        label: "first",
    },
    #[cfg(feature = "video")]
    PrefixKey {
        prefix: "o",
        key: "m",
        label: "mpv window",
    },
    PrefixKey {
        prefix: "z",
        key: "i",
        label: "info pane",
    },
];

/// The prefix keys of the fullscreen view.
const FULLSCREEN_PREFIX_KEYS: &[PrefixKey<'static>] = &[
    #[cfg(feature = "video")]
    PrefixKey {
        prefix: "o",
        key: "m",
        label: "mpv window",
    },
    PrefixKey {
        prefix: "z",
        key: "i",
        label: "info pane",
    },
];

/// The prefix keys of the player: it has no info pane.
#[cfg(feature = "video")]
const VIDEO_PREFIX_KEYS: &[PrefixKey<'static>] = &[PrefixKey {
    prefix: "o",
    key: "m",
    label: "mpv window",
}];

/// The prefix keys that `mode` takes.
pub(crate) const fn prefix_keys(mode: ViewMode) -> &'static [PrefixKey<'static>] {
    match mode {
        ViewMode::Gallery => GALLERY_PREFIX_KEYS,
        ViewMode::Fullscreen => FULLSCREEN_PREFIX_KEYS,
        #[cfg(feature = "video")]
        ViewMode::Video => VIDEO_PREFIX_KEYS,
    }
}

/// Route a key press. The overlays win over a waiting prefix, and a prefix wins over the view mode.
fn handle_key(app: &mut App, key: KeyEvent) -> io::Result<bool> {
    if app.help_visible {
        app.help_visible = false;
        app.needs_render = true;
        return Ok(false);
    }
    // `draw_pass` draws the bar on every pass, so the hint needs no picture write.
    if let Some(prefix) = app.key_prefix.take() {
        return prefixed_key(app, prefix, key);
    }
    if let Some(prefix) = starts_prefix(app, key) {
        app.key_prefix = Some(prefix);
        return Ok(false);
    }
    view_key(app, key)
}

/// The key handler of the view mode.
fn view_key(app: &mut App, key: KeyEvent) -> io::Result<bool> {
    match app.mode {
        ViewMode::Fullscreen => handle_fullscreen_key(app, key),
        #[cfg(feature = "video")]
        ViewMode::Video => handle_video_key(app, key),
        ViewMode::Gallery if app.gallery.search_active => {
            handle_search_key(app, key);
            Ok(false)
        }
        ViewMode::Gallery => handle_gallery_key(app, key),
    }
}

/// The prefix that `key` starts in this view. The search line takes every letter.
fn starts_prefix(app: &App, key: KeyEvent) -> Option<&'static str> {
    let KeyCode::Char(c) = key.code else {
        return None;
    };
    let searching = app.mode == ViewMode::Gallery && app.gallery.search_active;
    if key.modifiers != KeyModifiers::NONE || searching {
        return None;
    }
    let mut buf = [0; 4];
    let name: &str = c.encode_utf8(&mut buf);
    prefix_keys(app.mode)
        .iter()
        .find(|row| row.prefix == name)
        .map(|row| row.prefix)
}

/// The second key after `prefix`. A key that the table of the view does not list only ends the
/// prefix. `gg` and `zi` reuse the `Home` and `Tab` arms of the view.
fn prefixed_key(app: &mut App, prefix: &str, key: KeyEvent) -> io::Result<bool> {
    let KeyCode::Char(c) = key.code else {
        return Ok(false);
    };
    let mut buf = [0; 4];
    let name: &str = c.encode_utf8(&mut buf);
    let listed = prefix_keys(app.mode)
        .iter()
        .any(|row| row.prefix == prefix && row.key == name);
    if !listed {
        return Ok(false);
    }
    match (prefix, c) {
        ("g", 'g') => view_key(app, KeyEvent::from(KeyCode::Home)),
        ("z", 'i') => view_key(app, KeyEvent::from(KeyCode::Tab)),
        #[cfg(feature = "video")]
        ("o", 'm') => {
            open_in_mpv(app)?;
            Ok(false)
        }
        _ => Ok(false),
    }
}

/// `om`: the mpv window, with sound, from each view. The fullscreen view shows a file that plays
/// after a failed open of its player, and on the still of a Live Photo before a running slideshow
/// plays its motion. The player view waits for the window and plays the file again after it.
#[cfg(feature = "video")]
fn open_in_mpv(app: &mut App) -> io::Result<()> {
    match app.mode {
        ViewMode::Gallery if app.selected_is_video() => {
            app.graphics_delete_all()?;
            app.enter_fullscreen_selected();
            app.request_video_window();
        }
        ViewMode::Fullscreen if app.opens_in_player(app.current) => {
            app.enter_video(app.current);
            app.request_video_window_from_player();
        }
        ViewMode::Video if !app.watches_video_window() => app.request_video_window_from_player(),
        _ => {}
    }
    Ok(())
}

/// The steps that the fullscreen view and the player share. A step restarts the slideshow
/// countdown.
fn step_key(app: &mut App, code: KeyCode) {
    match code {
        // `h` and `j` step back, `k` and `l` forward, for either hand position.
        KeyCode::Left | KeyCode::Char('h' | 'j') => app.prev(),
        KeyCode::Right | KeyCode::Char('k' | 'l') => app.next(),
        KeyCode::Home => app.first(),
        KeyCode::End => app.last(),
        _ => return,
    }
    app.slideshow_touch();
}

#[cfg(test)]
mod tests {
    use super::handle_event;
    use crate::app::ViewMode;
    use crate::test_support::{char_key, fullscreen_app, gallery_app, press};
    use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
    use std::fs;

    #[test]
    fn resize_marks_pictures_dirty() {
        let mut app = gallery_app(3);
        app.graphics_storage_dirty = false;

        assert!(!handle_event(&mut app, &Event::Resize(80, 24)).unwrap());

        assert!(app.graphics_storage_dirty);
        assert!(app.needs_render);
    }

    /// A mouse event ends a waiting prefix, so the bar drops its hint and the next key acts alone.
    #[test]
    fn mouse_ends_the_prefix() {
        let mut app = gallery_app(3);
        char_key(&mut app, 'o');
        assert_eq!(app.key_prefix, Some("o"));
        crate::test_support::mouse(
            &mut app,
            crossterm::event::MouseEventKind::ScrollDown,
            (0, 0),
        );
        assert_eq!(app.key_prefix, None);
        assert!(char_key(&mut app, 'q'), "q quits again");
    }

    #[test]
    fn releases_and_other_events_change_nothing() {
        let mut app = gallery_app(3);
        let release = KeyEvent::new_with_kind(
            KeyCode::Char('q'),
            KeyModifiers::NONE,
            KeyEventKind::Release,
        );

        assert!(!handle_event(&mut app, &Event::Key(release)).unwrap());
        assert!(!handle_event(&mut app, &Event::FocusGained).unwrap());
        assert!(!app.needs_render);
    }

    #[test]
    fn handlers_write_to_app_output() {
        const DELETE_ALL: &[u8] = b"\x1b_Ga=d,d=A,q=2\x1b\\";
        // The help deletes the pictures only without a terminal ground.
        let _ground = tuilibr::frame::test_ground(None);
        let mut app = gallery_app(3);
        app.screen.record(5, 16);

        char_key(&mut app, '?');
        assert_eq!(app.graphics_out.take_bytes(), DELETE_ALL);
        assert_eq!(app.screen.stored_count(), 0);
        char_key(&mut app, 'x');
        assert!(
            app.graphics_out.take_bytes().is_empty(),
            "no picture change"
        );
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.graphics_out.take_bytes(), DELETE_ALL);
        assert_eq!(app.mode, ViewMode::Fullscreen);
    }

    #[test]
    fn any_key_only_closes_help() {
        // The help deletes the pictures only without a terminal ground.
        let _ground = tuilibr::frame::test_ground(None);
        let mut app = gallery_app(3);

        assert!(!char_key(&mut app, '?'));
        assert!(app.help_visible);
        assert!(!char_key(&mut app, 'q'), "q only closes the help");
        assert!(!app.help_visible);
        assert!(app.needs_render);
        assert_eq!(app.mode, ViewMode::Gallery);
    }

    #[test]
    fn t_is_text_in_search() {
        let mut app = gallery_app(2);
        char_key(&mut app, '/');

        char_key(&mut app, 't');

        assert_eq!(app.gallery.search_query.text(), "t");
    }

    #[test]
    fn t_is_no_key_outside_search() {
        for mut app in [gallery_app(2), fullscreen_app(2, 0)] {
            let mode = app.mode;
            app.graphics_out.take_bytes();

            assert!(!char_key(&mut app, 't'));

            assert_eq!(app.mode, mode);
            assert!(app.graphics_out.take_bytes().is_empty());
        }
    }

    #[test]
    fn d_keys_change_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let photo = dir.path().join("a.jpg");
        fs::write(&photo, b"not an image").unwrap();
        for mut app in [gallery_app(0), fullscreen_app(0, 0)] {
            app.images = vec![photo.clone()];
            app.filenames = vec!["a.jpg".to_owned()];
            app.gallery.filtered_indices = vec![0];
            let mode = app.mode;
            app.graphics_out.take_bytes();

            for key in ['d', 'D', 'y'] {
                assert!(!char_key(&mut app, key));
            }

            assert_eq!(app.mode, mode);
            assert_eq!(app.images, std::slice::from_ref(&photo));
            assert!(app.selection.is_empty());
            assert!(app.graphics_out.take_bytes().is_empty());
            assert_eq!(fs::read(&photo).unwrap(), b"not an image");
        }
    }
}
