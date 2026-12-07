//! The start of a video: the terminal player, or the mpv window, and the way back.

mod prestart;
mod window;

use crate::app::{App, ViewMode, WindowExit};
use crate::config::{Config, VideoPlayer};
use crate::mpv;
use crate::player::Player;
use crate::run_loop::LoopState;
pub(crate) use prestart::{VideoPrestart, prestart_timeout};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::TryRecvError;
use std::time::Instant;
use tuilibr::pictures::kitty::Transfer;
use tuilibr::pictures::motion::decoder::{Decoder, SystemDecoder};
use tuilibr::pictures::motion::first_frame::cube_dirs;
use tuilibr::pictures::motion::frame_box::frame_limit;
use tuilibr::programs::find_on_path;
pub(crate) use window::poll_mpv_window;

const MPV_MISSING_NOTE: &str = "mpv not found on PATH";

/// The video player of the session, after the PATH lookups for mpv and ffmpeg.
pub(crate) struct VideoState {
    pub(crate) player: VideoPlayer,
    pub(crate) mpv: Option<PathBuf>,
    pub(crate) ffmpeg: Option<PathBuf>,
    /// Holds the ffprobe program. The tests put a fake here.
    pub(crate) decoder: Rc<dyn Decoder>,
}

impl VideoState {
    /// Look up mpv once at the start. A missing mpv then costs no video start.
    pub(crate) fn new(config: &Config) -> Self {
        let tools = crate::video::session_tools();
        Self {
            player: config.video_player,
            mpv: find_on_path("mpv", std::env::var_os("PATH").as_deref()),
            ffmpeg: tools.ffmpeg.clone(),
            decoder: Rc::new(SystemDecoder::new(tools.ffprobe.clone())),
        }
    }
}

/// Start the player for the current video, when the view waits for one.
///
/// The terminal player needs the temp file medium, ffmpeg and ffprobe. Without them, the
/// video goes to the mpv window with a note. A rest of the gallery cursor on a file that plays
/// starts the player ahead of Enter, see [`prestart`].
pub(crate) fn play_videos(app: &mut App, state: &mut LoopState, runner: &mut impl mpv::Runner) {
    app.replay_finished();
    start_video_view(app, state, runner);
    prestart::tick_prestart(app, state, Instant::now());
}

fn start_video_view(app: &mut App, state: &mut LoopState, runner: &mut impl mpv::Runner) {
    // A probe for a player view that is gone keeps no busy poll alive.
    if app.mode != ViewMode::Video {
        app.open_probe = None;
    }
    // The player view waits for the mpv window of its video with the last frame.
    if app.mode != ViewMode::Video || app.video.is_some() || app.watches_video_window() {
        return;
    }
    // The open can forget the motion, so the pair comes first. The files are read after the open.
    let live_pair = app.plays_motion().then(|| {
        (
            app.current_path().to_path_buf(),
            app.video_path().to_path_buf(),
        )
    });
    if app.take_video_window_request() {
        let keep_player =
            app.take_window_keeps_player() && terminal_player_program(app, state).is_ok();
        open_window(app, state, runner, keep_player, None);
    } else {
        // The note of a failed motion goes to `state`, so the program path is a copy.
        match terminal_player_program(app, state).map(Path::to_path_buf) {
            // The next pass opens the player and gives the note one time.
            Ok(program) => {
                if open_terminal_player(app, state, &program) {
                    return;
                }
            }
            Err(Blocker::Configured) => open_window(app, state, runner, false, None),
            Err(Blocker::Missing(reason)) => open_window(app, state, runner, false, Some(reason)),
        }
    }
    if let Some(note) = live_pair.and_then(|(still, motion)| identifier_note(&still, &motion)) {
        state.status = Some(match state.status.take() {
            Some(other) => format!("{note}; {other}"),
            None => note,
        });
    }
}

/// The note for a Live Photo pair whose content identifiers differ. The motion plays anyway:
/// the base name paired it. The read of both files costs less than 1 ms.
fn identifier_note(still: &Path, motion: &Path) -> Option<String> {
    crate::scanner::identifiers_differ(still, motion).then(|| {
        format!(
            "{} and {} carry different Live Photo identifiers",
            mpv::file_name(still),
            mpv::file_name(motion)
        )
    })
}

enum Blocker {
    /// The configuration asks for the window. No note.
    Configured,
    /// The note names the missing part.
    Missing(&'static str),
}

fn terminal_player_program<'a>(app: &App, state: &'a LoopState) -> Result<&'a Path, Blocker> {
    if state.video.player == VideoPlayer::Window {
        return Err(Blocker::Configured);
    }
    if app.graphics.transfer() != Transfer::TempFile {
        return Err(Blocker::Missing("the terminal has no temp file medium"));
    }
    let Some(program) = state.video.ffmpeg.as_deref() else {
        return Err(Blocker::Missing("ffmpeg not found on PATH"));
    };
    if !state.video.decoder.has_ffprobe() {
        return Err(Blocker::Missing("ffprobe not found on PATH"));
    }
    Ok(program)
}

/// Open the current video in the terminal player, or take its prestarted player. Outside a
/// running slideshow, the clip loops. A failed open shows its error in the fullscreen view
/// ([`App::leave_failed_player`]). Returns `true` while the open waits for the probe thread.
fn open_terminal_player(app: &mut App, state: &mut LoopState, program: &Path) -> bool {
    let path = app.video_path().to_path_buf();
    let repeat = !app.slideshow_advancing();
    let limit = frame_limit(app.fullscreen_box, app.cell_px);
    // A grid cell prestarts a loop. A slideshow run plays once and takes no prestart.
    let prestarted = if repeat {
        prestart::take_prestart(app, &path, limit, Instant::now())
    } else {
        None
    };
    if prestarted.is_none() && !probe_done(app, state, &path) {
        return true;
    }
    // A new run ends the prestarted ffmpeg first: two waiting ffmpeg runs of a 4K HLG clip hold
    // about 900 MB.
    app.video_prestart.drop_player();
    let started = match prestarted {
        Some(player) => Ok(player),
        None => Player::open(
            Rc::clone(&state.video.decoder),
            program,
            &path,
            limit,
            &cube_dirs(&app.disk_cache_dir).paths(),
            repeat,
        ),
    };
    match started {
        Ok(mut player) => {
            // A slideshow holds an animation for its interval. A short loop then does not flash.
            if let Some(interval) = app.slideshow_interval_running()
                && player.is_animation()
            {
                player.play_at_least(interval);
            }
            app.video = Some(player);
        }
        // The decode of a still clears `app.error`, so the note keeps the error of an animation
        // and of a Live Photo motion.
        Err(error) if app.is_video(app.current) => app.leave_failed_player(Some(error.to_string())),
        Err(error) => {
            state.status = Some(error.to_string());
            app.leave_failed_player(None);
        }
    }
    false
}

/// The UI thread runs no ffprobe and writes no color cube: a thread does both for a file that the
/// probe cache does not hold. `false` while the thread runs, so the next pass asks again. A
/// failed probe is done too, and the open shows its error.
fn probe_done(app: &mut App, state: &LoopState, path: &Path) -> bool {
    let decoder = &state.video.decoder;
    if decoder.cached_probe(path).is_some() {
        app.open_probe = None;
        return true;
    }
    if app
        .open_probe
        .as_ref()
        .is_none_or(|(probed, _)| probed != path)
    {
        let dirs = Vec::from(
            cube_dirs(&app.disk_cache_dir)
                .paths()
                .map(Path::to_path_buf),
        );
        app.open_probe = Some((path.to_path_buf(), decoder.prepare_on_thread(path, dirs)));
    }
    let waits = app
        .open_probe
        .as_ref()
        .is_some_and(|(_, receiver)| matches!(receiver.try_recv(), Err(TryRecvError::Empty)));
    if !waits {
        app.open_probe = None;
    }
    !waits
}

/// Open the current video in the mpv window, and show the view behind it
/// ([`App::leave_for_window`]).
///
/// `reason` is the note of a fallback from the terminal player. A running slideshow plays
/// the video once and waits for the window. Each other playback loops until the user quits.
/// Without the window, the player view plays the video again, and the grid stops the slideshow.
fn open_window(
    app: &mut App,
    state: &mut LoopState,
    runner: &mut impl mpv::Runner,
    keep_player: bool,
    reason: Option<&str>,
) {
    let path = app.video_path().to_path_buf();
    let name = mpv::file_name(&path);
    let once = app.slideshow_advancing();
    let playback = if once {
        mpv::Playback::Once
    } else {
        mpv::Playback::Loop
    };
    let prefix = reason.map_or_default(|reason| format!("{reason}: "));
    let Some(program) = state.video.mpv.as_deref() else {
        leave_without_window(app, state, keep_player);
        state.status = Some(format!("{prefix}{MPV_MISSING_NOTE}"));
        return;
    };
    // Only a slideshow needs the end reason: the socket tells the quit of the app from the end.
    let socket = once
        .then(|| mpv::socket_for_window(&app.disk_cache_dir))
        .flatten();
    match runner.spawn(
        program,
        &mpv::window_args(&path, playback, socket.as_deref()),
        socket.as_deref(),
    ) {
        Ok(exit) => {
            // The watch comes first: the still behind the window forgets the motion that mpv plays.
            app.watch_video_window(exit, once);
            leave_for_window(app, keep_player);
            if !once && app.mode != ViewMode::Video {
                app.stop_slideshow();
            }
            state.status = Some(if once {
                format!("{prefix}{name} plays in an mpv window, the slideshow waits for its end")
            } else {
                format!("{prefix}{name} plays in an mpv window")
            });
        }
        Err(error) => {
            leave_without_window(app, state, keep_player);
            state.status = Some(format!("{prefix}mpv did not start ({error})"));
        }
    }
}

/// Show the view behind the mpv window, with the gallery cursor on the video.
fn leave_for_window(app: &mut App, keep_player: bool) {
    app.leave_for_window(keep_player);
    app.focus_gallery_on_current();
}

/// The window did not open: the player view plays on. When no player can play, an animation and
/// a Live Photo show their still, and a running slideshow shows it for its interval. Else a file
/// goes to the grid, and the grid stops the slideshow.
fn leave_without_window(app: &mut App, state: &LoopState, keep_player: bool) {
    if !keep_player && terminal_player_program(app, state).is_err() && app.show_still() {
        app.focus_gallery_on_current();
        return;
    }
    leave_for_window(app, keep_player);
    if app.mode == ViewMode::Gallery {
        app.stop_slideshow();
    }
}

/// A failed playback of the played file, or a step past the list end.
fn mpv_note(app: &App, exit: &WindowExit) -> Option<String> {
    let path = &exit.path;
    let Some(step) = mpv::step(exit.code) else {
        return mpv::exit_note(exit.code, &exit.played);
    };
    // A step that moved nothing hit an end of the list.
    (app.current_path() == path).then(|| {
        let end = match step {
            mpv::Step::Next => "last",
            mpv::Step::Previous => "first",
        };
        format!("{} is the {end} file", mpv::file_name(path))
    })
}

#[cfg(test)]
mod tests;
