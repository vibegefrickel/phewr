# Gotchas in detail

The code of the Kitty layer and of the decoders lives in `tuilibr::pictures` since 2026-11-19. A change of these items goes into tuilibr. `tuilibr/docs/pictures.md` is the master of the module.

This page holds the long form of each gotcha in `AGENTS.md`. Each item names the code, the measured numbers and the decisions with their dates. Read the item before you change the code that it names.

- **Terminal player:** ffmpeg runs as a subprocess with VideoToolbox and writes raw frames to a
  pipe, one frame per temp file under the image id `u32::MAX - 1`. The command line, the rates,
  the frame pool and the payload cap are in `docs/video.md` ("Terminal player"). The GPU
  download format follows the frames of VideoToolbox (`download_format`): the chroma layout and
  the depth pick `nv12`, `p010le`, `nv16`, `p210le`, `nv24`, `p410le`, `p416le` or `ayuv64le`.
  ffmpeg 9 gives VideoToolbox no HEVC or VP9 stream above 10 bits, so such a stream starts in
  software (`VideoInfo::hardware`). The software chain keeps its 12 bits up to the cube.
- **Player real time (rule):** the terminal player never plays in slow motion. A 6 s clip
  plays for 6 s, and a slow decode or a slow terminal drops frames. The clock of a run never
  moves to a late frame. A frame more than one interval late drops when a newer frame waits,
  else it shows late. If the frames lag the clock by more than `MAX_LAG` (300 ms),
  `Player::catch_up` starts ffmpeg again `RESTART_LEAD` (0.3 s) ahead of the clock, and the new
  run keeps the clock. A run whose clock passed the length of the clip while its frames lag
  ends at once. A restart without a frame is the end of the clip, not an error. The player has
  no pause and no seek: it plays like an animated image, and `om` opens the mpv window for all
  controls. The help popup holds the player and gets no frame. The run loop waits until the
  next frame is due, 10 ms while ffmpeg has no frame ready. Tests use `FakeDecoder` and never
  start a real ffmpeg or mpv.
- **Video player default:** `[video] player` defaults to `terminal`, and `builtin` maps to
  `terminal`. Without the temp file medium (SSH, a probe that picked `direct` or `png`) or
  without ffmpeg, a video opens in the mpv window with a note. mpv's own Kitty output is gone:
  it played a 4K HLG clip at 2.4 fps in Ghostty and cannot scale a small frame.
- **Every playable file plays like a video** (the rule of the maintainer, 2026-11-19: "mp4, gif,
  live-foto, webm, av1-video, anything like that: in the grid: low-fps loops. in fullscreen:
  plays (silently), in slideshow: plays at least once. p always starts mpv from any view and
  cmd+q in mpv always lands back on previous view"). A video, an animated image and a Live Photo
  never show in `ViewMode::Fullscreen`. Each step onto one (`h` `j` `k` `l`, the arrows, Home,
  End, the slideshow step) and Enter in the grid open the terminal player with a loop
  (`App::opens_in_player`, `App::enter_video`, `jump_to` calls `enter_video`), and a step from
  the player onto a photo returns to the fullscreen view. `VideoReturn` and `return_from_video`
  are gone (2026-11-19): `q` always goes to the grid, and the window rules use `keep_player` and
  the slideshow. Two exceptions show a still in the fullscreen view: the still of a Live Photo in
  a running slideshow before its motion, and the still of an animation or a Live Photo when no
  player can play at all (no ffmpeg and no mpv, or a failed mpv start) with a note. With mpv
  alone, a step opens the mpv window with the grid behind it, like a video. Until 2026-11-18, a video in
  `ViewMode::Fullscreen` was a placeholder with the hint "video: Enter plays, p opens the mpv
  window". The maintainer saw it after Cmd+Q in the mpv window of a slideshow and dropped it.
  Only a failed open of the player (a probe error, an ffmpeg start error) leaves the fullscreen
  view on the video with its error (`App::fullscreen_on_video`). `load_if_needed`, `zoom_in` and
  `slideshow_tick` skip that case, because the image decode cannot read a video. `q`, `Esc` and
  the back click in the player always go to the grid (`leave_player` calls `App::exit_video`),
  because the player has no controls.
- **Animated images:** an animated GIF, WebP, APNG or AVIS plays in the terminal player like a
  video in every view (2026-11-19: before, the fullscreen view showed its still, and Enter or a
  middle click played it), and its grid still carries a play triangle until its loop starts. A
  failed open puts the error into the status note, not into `app.error`, because the still decode
  cleared `app.error` at once. The probe, the routes and
  the stamp are in `docs/video.md` ("Animated images" and "Probe").
- **Omnibox (2026-11-19):** the row under the bar shows the search line, else the error, else the
  note, else nothing, and stays one row high when it is empty, because a row that comes and goes
  moves the panes and writes every picture again. A Kitty placement moves the terminal cursor
  (CUP before `C=1`). The omnibox of tuilibr sets the frame cursor on the search field, and the
  `Update` of each Kitty write saves and restores the cursor. A test with one shared byte stream
  covers it. Until 2026-11-19, `run_loop::draw_pass` put the cursor back after the Kitty writes.
  The reset went when the fullscreen picture and the player frame moved into an `Update`. The help box takes the rows
  above the omnibox, so its right column keeps its padding on a screen of 30 rows.
- **Panes (2026-11-19):** the info pane is the left pane of the tuilibr frame, the grid or the
  picture the main pane, and the status row spans both. The maintainer decided that every app with
  a split view has the minimal and the maximal layout (`[gallery] layout`, `B`), default maximal.
  The layout applies to the info screen only (maintainer, 2026-11-20): the boxes of maximal
  show only with the info pane, so the grid, the fullscreen view and the slideshow have no box
  (`ui::boxed`, the test `maximal_draws_no_box_without_the_info_pane`). The title of the main
  box is then the folder path, and the status row leaves the path out. On 2026-11-19 phewr
  started in minimal for one day.
  Before, the info panel was a right column of 42 cells under no status row. A pane change
  (`App::change_panes`) deletes the pictures. Only the grid calls `mark_dirty`: in the fullscreen
  view a reset dropped the decode, and a 24 MP HEIC stayed empty until a cold decode (pre-review of
  2026-11-19). The layout value is text, parsed after the TOML parse, because `config::load_at`
  drops the whole file to the defaults on a parse error. A click in the info pane does nothing.
- **Slideshow view (2026-11-09):** a running or paused slideshow has no panes (Tab, `B` and the
  right click do nothing there, `App::slideshow_fills_screen`) and no status row
  (`ui::status_rows` gives 0 outside the grid), so `image_rect` covers the whole screen. A badge
  at the bottom right of `image_rect` (`draw_slideshow_badge` in `ui/status/mod.rs`) shows the play
  or pause glyph and the interval, with the status note in front. An error replaces the badge
  text on a red background. The badge is always on (maintainer, 2026-11-09). Kitty draws a
  picture above the text, so the still and the video frame of a slideshow go out with
  `z=-1073741825` (`BELOW_BACKGROUNDS`): Ghostty draws them below every cell with a background
  color, and the cells with the default background show the picture. The badge has a background
  color (`STYLES.badge`, black on ANSI gray, like the active tab of herdr). The image goes out at
  its decoded size, and the terminal scales it to the fill of `image_rect` (`filled_placement` in
  `kitty_output/mod.rs`). A portrait image gets `r=` with the rows of the box, a landscape image
  `c=` with the columns. The terminal takes the other side from the aspect, so the picture never
  stretches. The decode does not upscale: the terminal scale costs no payload and no CPU.
  The start of a slideshow changes `image_rect` by one row, so the current image decodes again
  one time. Outside a slideshow, an image shows at its own size, centered.
- **Slideshow and videos:** a running slideshow that is not paused plays a video one time. The
  terminal player stops playing (`playing()` is false), and the slideshow moves on. Outside a slideshow, the clip
  loops. In the mpv window, mpv gets `--loop-file=no`, `--keep-open=no`, `--idle=no`,
  `--loop-playlist=no` and `--input-commands` that bind `q`, `Q` and `CLOSE_WIN` to `quit 4`.
  Exit code 0 is the end of the file, and the slideshow moves on. Each other exit, also `h` and
  `l`, pauses the slideshow in the player view, and the paused slideshow loops the clip
  (2026-11-18, before it stopped the slideshow on the placeholder). Without the terminal
  player, the grid shows while the window plays, and a quit stops the slideshow.
  `--input-commands` needs mpv 0.38 or later. mpv exits with 0 also on the app quit (Cmd+Q). For
  this reason, a slideshow window starts mpv with `--input-ipc-server` and a socket of its own,
  and a thread reads the `end-file` reason. Exit code 0 with the reason `quit` or `stop` pauses
  the slideshow (`mpv::exit_with_reason`). The reason `eof`, any other reason, no reason and no
  socket continue it. The maintainer tested Cmd+Q on 2026-11-18: it reached phewr as a quit.
- **mpv steps:** each mpv start gets `--input-commands` with `keybind l "quit 10"` and
  `keybind h "quit 11"` (`mpv::NEXT_FILE`, `mpv::PREVIOUS_FILE`). Until 2026-11-18 the keys were
  `n` and `N`. The maintainer wants the same step keys in the player and in the window. `l`
  replaces the default `ab-loop` of mpv 0.41 in this window, `h` is free there. A neighbor video
  opens in a new mpv window (2026-11-18, before it played in the terminal player). The window
  returns to the view that opened it: the grid stays the grid, and the still of an animation or
  of a Live Photo stays its still (`return_from_video`). `om` in the player view keeps that view
  for every view that opened the player, also the grid (`request_video_window_from_player`,
  `window_keeps_player`, 2026-11-19: before, only a player from the fullscreen view stayed, and
  the maintainer landed in the grid after Cmd+Q): the last frame stays while the window plays,
  the decoder stops, and after the exit the player plays the file again. The request takes the
  last frame before it drops the player (`App::window_frame`, 2026-12-07: before, the frame was
  always lost, and a redraw during the window left the view empty). `App::step_from_video` keeps
  `video_return`, so a run of videos from the gallery ends in the gallery. A step goes from the
  file that mpv played, not from the gallery cursor. A window that `om` in the grid opened keeps
  the grid at each step (`VideoWindow::from_grid`, 2026-12-07): the cursor follows, and a
  neighbor that plays opens in a new window. `q` in the player view hands its window to the grid
  (`App::hand_window_to_grid`).
- **mpv window:** phewr follows each mpv window until it exits (`App::poll_video_window`). The
  run loop polls every 100 ms (`WINDOW_POLL`) while a window plays. A step in phewr away from
  the file of the window forgets the window. The window gets `--fs --native-fs=no` and
  `--hwdec=auto-safe`. `--fs` overrides `fs=no` of a user `mpv.conf`.
- **HDR in the terminal:** `motion::probe` reads the transfer curve. For HLG and PQ,
  `tuilibr::pictures::motion::tone_map::cube_file` writes a 3D cube into the thumbnail cache directory, or into
  `$TMPDIR/phewr` if the cache path holds filter graph syntax. `Cube::for_video` picks the cube, and
  the decoder calls it through `cube_for(info, target, dirs)`. The names are
  `tonemap-hlg-<primaries>-<target>-v5.cube`, `tonemap-pq<nits>-<primaries>-<target>-v5.cube`
  and, for SDR, `color-<primaries>-<target>-v5.cube`. `CUBE_VERSION` lives in tuilibr and is the one version for all cube names: change
  it when the cube output changes. The tone mapping writes the target primaries. ffmpeg parses a
  cube at each start: 33 points take about 42 ms, 17 points about 16 ms. A 17-point HDR cube
  saves about 20 ms per start but moves colors by up to 39 levels (mean error 0.84 to 1.09 levels
  against 0.51 to 0.56), so HDR keeps 33 points. `SDR_WHITE_NITS = 500` matches the macOS SDR
  export on three iPhone clips. A PQ video or still maps with the peak of its HDR10 metadata:
  `MaxCLL` from 100 to 10000 nits, else the mastering display maximum, else 1000 nits
  (`tuilibr::pictures::decode::hdr::hdr10_peak`). The peak goes to the smallest bucket at or above it: 500, 1000,
  2000, 4000 or 10000 nits (`Peak::bucket`). The 500 bucket is SDR white and has no roll-off.
  HLG keeps 1000 nits. The probe reads `max_content` and `max_luminance` of the stream side
  data. A stream can carry HDR10 only in the SEI, without `mdcv` and `clli` in its sample entry.
  Then a second ffprobe reads the first frame,
  once per file (1.2 times the stream probe at 1080p, up to 1.7 times at 4K). A HEIF still reads
  `clli` and `mdcv` of its primary item (`HeifItems::primary_peak`) into `Decoded::peak`. The
  Apple HDR10 example clip (MaxCLL 1375) is the real test file. A PQ PNG reads
  `cLLI`, else `mDCV`, also with a PQ `iCCP` profile. A PQ JPEG XL reads `intensity_target`. Its
  values 255 (the header default) and 10000 (cjxl writes it for each PQ file) count as unset, so
  a JPEG XL that is mastered at 10000 nits maps with 1000 nits. An 8-bit PQ HEIF reads `clli` and
  `mdcv` too, and the 8-bit path maps through `color::convert`. A PQ or HLG still
  (AVIF, HEIC, JPEG XL, 16-bit PNG with `cICP`) maps with the math of the player cubes in
  `tuilibr::pictures::decode::hdr`, per pixel and without a cube, after the resize. The still and
  the cube share that math, and only the f32 roll-off is a second copy. The primaries are
  BT.2020, Display P3, DCI-P3 (with the Bradford adaptation) or BT.709, and libheif decodes such a
  file in 16 bit. A test compares the still map with each point of the player cubes, so a change of one
  copy fails it.
- **Live Photos:** one folder scan hides the motion `.mov` of each Live Photo still
  (`scanner::spawn_with`, `[gallery] live_photos`, on by default). The pass runs on the sorted
  names before the first entry and reads no file. `SharedImageList::set_live_photos` comes
  before the folders, and `App::live` takes the table with the first entry. The status facts of a
  Live still start with `Live 2.8 s` (the motion length, one decimal). The meta thread reads the length from the probe cache, else a second thread runs one
  ffprobe that does not count as pending work. Without a length, the row shows `Live`, and a
  failed probe gets no retry in the session. In the grid, it
  loops its motion like a video cell (`App::loop_source`) and carries the play stamp like a video
  cell, also with `[gallery] animate = false`, which gives no loop (maintainer, 2026-11-18). Until
  2026-11-18, the still carried `◎ Live` in the gap above its cell, and `animate = false` gave no
  stamp. The maintainer wants no text in the grid: the triangle is enough. Enter in the grid and
  each fullscreen step open the terminal player with the motion in a loop (2026-11-19, before:
  Enter or a middle click on the still played the motion one time and came back to the still,
  `enter_motion_at` and `finish_motion` are gone). `App::enter_video` sets the motion,
  `App::video_path` plays it, and `current` stays on the still, so a step from the motion steps
  from the still. `q`, `Esc` and a right click go to the grid. `om` opens the motion in the mpv
  window and comes back to the player. At the
  start of the motion, phewr reads both content identifiers on the UI thread (a `moov` above
  1 MB counts as no Live Photo). If they differ, the motion plays with a note. A running slideshow
  shows the still, plays the motion one time and moves on without the interval
  (`App::slideshow_starts_motion`, `Slideshow::motion_for` blocks a second start, 2026-11-19: the
  maintainer replaced the "still only" decision of 2026-11-03, "treat like a video"). A paused
  slideshow shows the still only. A failed still decode starts the motion without the still and
  never spins the run loop (`slideshow_check_again_soon`). Without ffmpeg and mpv, the still shows
  for the interval and the slideshow goes on. A manual step onto a Live still in a running
  slideshow plays the motion too (`jump_to` resets `motion_for`). A HEIC wins the motion over a
  JPEG twin, and the JPEG stays a plain cell.
  Several path arguments pair nothing. One file argument that names a hidden `.mov` puts the
  cursor on its still. The folder prefetch pairs with the same config. The design and the
  measurements are in `docs/live-photos.md`.
- **Entry kinds:** the first `App::folder_count` entries of `images` are folders, `..` first.
  A folder scan lists no motion of a Live Photo still.
  The scanner pushes them before the first file batch, and the sort at the end of the scan sorts
  the files only. Every step of the fullscreen view, the player, the slideshow and the mpv window
  walks `App::step_files`: the matches of a search in grid order, else every file from
  `App::first_file()` (2026-12-07). The position `[n/m]` of the status row counts a file among
  these files and a folder among the folder cells (`App::kind_position`). The prefetch decodes only
  the matches of a search, and the thumbnail jobs, the marks, the cell shape and
  the info panel skip folders. A folder cell has no thumbnail and no Kitty image. An empty
  folder (no file, and no folder besides `..`) shows a note in the status row (`is_empty_folder`
  in `ui/status/mod.rs`). There is no directory picker. A start with several paths lists no
  folders. A symlink to a folder stays out, and so do hidden folders and hidden files (`.x.jpg`,
  the AppleDouble `._x.jpg`). One folder argument is one `read_dir`
  (`scanner::read_folder`): the files come out sorted by `name_key`, so the first batch is in the
  final order and the end of the scan keeps the list. The first batch waits for the read and the
  sort of the whole folder (6.3 ms for 10 000 files). The grid lists a folder that phewr cannot
  read, and `Enter` shows the read error, so a listing of the home folder opens no subfolder and
  triggers no macOS privacy prompt. phewr always starts in the grid, also with one
  image: it never opens the fullscreen view or a slideshow by itself (only `--slideshow` does).
- **Video programs:** phewr links no FFmpeg library. `main` looks up `ffmpeg` and `ffprobe` one
  time, and the tests never do, so `session_first_frame` gives `NotFound` in a test. The probe
  (`tuilibr::pictures::motion::probe`) is one `ffprobe -of json` process of about 32 ms with a 2 s timeout
  (`output_within`). A probe cache keys each `VideoInfo` by path, mtime and length, so
  `Player::open` after a cold thumbnail starts no ffprobe. A second caller for the same path
  waits for the running ffprobe and starts none. An animation reads 17 packets, an
  `.avif` file 34. The first frame runs the player GPU chain with `-frames:v 1`, with the
  rotation and, for HLG and PQ, the tone mapping cube, and waits at most 5 s. An SDR first frame
  converts after the decode with `color::convert` (`convert_first_frame` in `video/mod.rs`), so it
  pays no cube parse. The player maps the probed stream with
  `-map 0:N` for every video. A file whose GPU run gave no frame, and whose software run gave
  one, starts in software for the rest of the session (`probe::remember_software` clears
  `hardware` in its probe cache entry). A changed mtime or length drops the entry. A cancel, a
  timeout and a software failure set no flag, and the flag is not on disk. An open player keeps
  its pipeline. A VP8 WebM is the real case: the first start takes about 110 ms, the second
  32 ms. Without the programs, a video cell keeps its large play icon, and
  `Enter` opens the mpv window with a note. When the gallery cursor rests on a video or an
  animated image for 200 ms (`PRESTART_DELAY`) and `App::has_pending_work` is false,
  `video_handoff/prestart/` opens its terminal player ahead of Enter. Enter takes it
  (`Player::begin_at`), and the clip plays in real time from Enter. In the fullscreen view of a Live
  Photo still, the same rest opens the player of its motion as a run that plays once, and Enter
  or the click on the middle takes it. The UI thread runs no ffprobe for a prestart: without an
  entry in the probe cache, a thread probes the file and writes its cube
  (`Decoder::prepare_on_thread`), and the start waits for it. Only the grid rest prestarts
  (2026-11-19), always as a loop, and a Live cell prestarts its motion; the fullscreen rest on a
  Live still is gone with the still. A cursor move, a step to another file, a
  new frame box, an overlay, a slideshow, the mpv window and a wait of 10 s
  (`PRESTART_LIFETIME`) drop the player. The timings and the reasons are in `docs/video.md`
  ("Start ahead of Enter").
- **One file argument:** `cli::start_paths` turns one file argument into its canonical folder
  and a cursor target (`App::place_cursor_after_scan`, the `return_to` of `Backspace`). Several
  arguments stay a plain file list. yazi starts phewr with the hovered path (`phewr %h`).
- **yazi reveal:** `reveal_in_yazi` in `yazi.rs` runs after `Session::restore` (tuilibr), only when
  `YAZI_ID` is set and `ya` is on PATH. It waits at most 1 s for `ya` (`YA_TIMEOUT`), so a yazi
  that does not answer cannot hold phewr. Tests pass a closure and never start `ya`.
- **Marks to yazi (2026-11-09):** after the reveal, `select_in_yazi` writes the marks
  (`App::marked_paths`) into `phewr-marks-<pid>.txt` in the temp folder, one absolute path per
  line, and runs `ya emit plugin phewr-select <list>`. The yazi plugin (README, "Marks to yazi")
  selects each path with `toggle` and a `File` object, deletes the list and moves no cursor.
  yazi 26.9 `toggle` takes no path from the command line, only a `File` from Lua, so a plugin is
  necessary. A marked Live still brings its hidden `.mov`. A folder change clears the marks, so
  the pairs of the folder at quit cover every mark. A name with a line break stays out of the
  list. Without the plugin in yazi, nothing happens, and the list stays in the temp folder.
- **Shell directory on exit:** `--cwd-file <PATH>` writes `App::gallery_dir` into the file after
  `Session::restore`, without a newline, like `yazi --cwd-file`. A shell function reads
  it and does the `cd` (README, "Change the shell directory on exit"). A failed run writes
  nothing, and a failed write is the exit error of phewr.
- **Status notes:** `ui::draw` takes a `status` note from `LoopState` in `run_loop/mod.rs`. `App` holds
  no status note. The note shows in the status row at the bottom. The next key press or mouse
  button press clears it (`clears_status`), a key release or repeat does not. The exit of an mpv
  window replaces the window note ("plays in an mpv window") with the exit note, and a clean exit
  clears it (2026-11-18, before the note stayed until a key press). A read error of the
  scan lives in `App::scan_error`, not in `App::error`. The status row shows it after `error`. It
  survives the first decode, and a key press or a folder
  switch clears it.
- **Config file (2026-11-20, `bd5c837`):** `config::load_at` parses the file into a `toml::Table`
  and reads each section and each key on its own. Before, one value of a wrong type dropped every
  setting to the default without a note (found by the dotfiles session on 2026-11-19). A wrong
  type, an interval that is not finite or not above 0, and an unknown `loops`, `layout`, `player`
  or `colorspace` value keep the default of that key. `loops = "auto"` gives no note. A syntax
  error, or a read error other than `NotFound`, keeps every default. One start note
  (`Config::start_note`, before `layout_note`) joins all problems in one line, and the run loop
  shows it in the omnibox. The state file keeps its own rule.
- **Status row:** since phase 4a of the tuilibr plan (2026-11-19), the row is the bar of
  `tuilibr::frame::draw_bar`. `ui/status/mod.rs` fills one `BarView` per view (`gallery_bar`,
  `fullscreen_bar`, `video_bar`, the shared `BarParts`): the mode as `ModeView`, the folder path
  as the `left` span, the name and the position, the zoom, the player time, the search line, the
  selection count and the note or the error as `middle` texts (the first text gets the room
  first), the facts and the entry counts as the `right` groups, an empty time, no icons. The bar
  has the ground of the frame, the middle sits in the center of the free room, and the facts are
  white. An error shows alone, without the counts. Two frame limits went to tuilibr: an empty
  time costs 3 columns at the right edge, and the help rows need `'static`, so the two Kitty rows
  of the help leak one time per pair (`kitty_rows`, at most 9). The mode block (2026-11-19, asked
  by the maintainer after the schnattr status bar): NORMAL in the grid (red), FULLSCREEN in the fullscreen view and the
  terminal player (light green), SEARCH on the search line (blue), HELP while the help overlay is
  open (light cyan). The block has the shape of the schnattr `mode_block` (foreground color,
  reversed, bold), drawn by the frame since phase 4a. The colors are roles of `STYLES` (`mode_*`).
  Below `NARROW_BELOW` (60 columns) the block shows one letter. Then the folder path follows, dim, with the home
  folder as `~` (`display_path`, the home folder is `App::home_dir`, set in `main`, so a test
  never reads `HOME`). A narrow row shortens the path from its start with `…/` and keeps the last
  folder whole (`shorten_path`); if `…/last` does not fit, the path hides. A file list (several
  file arguments) shows no path (`App::file_list`, reset by `switch_to_dir`). A slideshow has no
  status row: the box SLIDESHOW (S when narrow) sits at the bottom left of the picture in the
  badge style (black on gray, bold), like the badge at the bottom right. The row shows no key
  hints. At the right, it shows the facts of the selected file (`file_meta.rs`): the size, the file size, the format, the date and, for a video, the
  length, the frame rate and the HDR curve. A thread reads them (`app/meta.rs`, one read at a
  time, 256 entries), so a cursor move never waits. The size runs no `sips` (`status_size`): a
  PSD reads its file header, a camera RAW takes the size of its embedded JPEG (it can be the
  preview size, the info pane shows the real size), and every other file takes
  `decode::dimensions`, so a HEIC shows its cropped size. A status note, a question, an error, the
  search line and a row too narrow for both hide the facts. A video takes its facts from the
  probe cache of the thumbnail job.

- **The run loop polls every 10 ms while a background job runs** (`App::has_pending_work`:
  a decode, a prefetch, a thumbnail, a grid loop, a filter, the scan or thumbnails that wait for
  their emit),
  because no event wakes it, and every 1 ms during the first 20 ms of the header read for the
  cell shape (`SHAPE_POLL`, `SHAPE_POLL_WINDOW`), every 2 ms while a cache read runs or waits
  (`CACHE_READ_POLL`), and every 2 ms while the grid decodes and shows no picture yet
  (`FIRST_PICTURE_POLL`, `App::waits_for_the_first_picture`), and until the next frame of a
  playing grid loop (`App::grid_loop_timeout`). There is no wait while the grid has emits left
  from the last pass, or while new loop frames wait for their write (`App::loops_to_send`).
  A grid loop job gives the 10 ms poll too. From 2026-10-30 to 2026-11-09 it did not, and its
  frames waited for the 250 ms wait: the first loop of a cold Live grid then came about 150 ms
  later (`bench::live::grid_animation`, 1168 ms against 1016 ms). A 50 ms poll gave only half of
  the gain. Otherwise it waits 250 ms (`next_timeout` in `run_loop/mod.rs`).
- **Decodes share the cores.** `LibheifSlot` shares the tile threads, at most 4 thumbnail and 2
  prefetch decodes run at once, and a cache read never waits behind a cold decode. The queues,
  the slots, the cache key and the header read are in `docs/app-state.md` ("Thumbnail jobs").
- **Kitty emits:** a pass writes the new thumbnails in grid order, in one synchronized update, up
  to `EMIT_PASS_BYTES`. The rest goes out in the next pass. The numbers are in
  `docs/grid-and-kitty.md` ("Emit passes").
- **Kitty temp file medium:** the temp file medium wins only when the probe answer is `OK` and
  the terminal deleted the probe file. Otherwise a terminal with another `TMPDIR` keeps the
  files. The file name contains `tty-graphics-protocol`, as the protocol requires. The frame
  layouts per medium are in `docs/grid-and-kitty.md` ("Temp file medium").
- **Kitty images are not ratatui widgets.** ratatui draws the frame and the borders. phewr then
  writes the pictures with Kitty escape sequences at the cell positions of the last draw. Kitty
  draws a picture above the text. `App::open_help` opens the help box (2026-12-07). If the
  terminal answered OSC 11 (`tuilibr::frame::ground`), the box paints that ground, and the grid
  frame, the fullscreen picture and the player frame go under the cells (`Placements::cover`,
  `below_backgrounds`). The grid moves its pictures with `a=p` and sends no pixels again. The
  selected cell paints no ground, so no thumbnail goes behind the accent. Without the answer,
  `open_help` deletes the pictures (`graphics_delete_all`), and `App::help_hides_pictures` holds
  every picture write until the box closes.
  A key handler deletes the pictures only before a pane change or before a help box without a
  ground. A zoom or a resize calls
  `mark_dirty`, and the grid write deletes the old pictures itself. A delete without a later
  draw leaves black cells.
  Every Kitty write runs in an `Update` of the `Screen` (2026-11-19). The fullscreen picture
  and the player frame put the delete, the clear of the placements and the picture into one
  update, so the swap shows no blank view.
- **Grid gaps and borders:** the cells have 1-cell gaps, every picture is padded to whole cells
  and placed centered with `c=` and `r=`, and the borders live in the gaps. The geometry, the
  padding and the borders are in `docs/grid-and-kitty.md` ("Grid gaps and borders") and in the
  module doc of `gallery/mod.rs`.
- **Terminal storage:** `TerminalImages` in `tuilibr::pictures::kitty::terminal_images` tracks the images that the
  terminal stores. The grid deletes evicted and replaced ids and trims the oldest unshown images
  above `TERMINAL_IMAGE_BUDGET` (128 MB). The trim skips the shown ids and goes on with the next
  older image. The in-memory cache never evicts a visible cell. The
  hints, the limits and the parked pictures are in `docs/grid-and-kitty.md` ("Terminal storage").
- **Cell size:** `query_cell_pixel_size` asks with `CSI 16 t`, because TIOCGWINSZ includes the
  window padding of Ghostty (2258 px / 52 rows = 43.42 px). If the terminal answered at
  start, the run loop asks again after the resize events of one pass, one time (`apply_resize`,
  2026-12-07: a window drag sends many events). The read takes every byte of the tty, so
  a key typed in that millisecond is lost. After a resize, that read can also take an `ENOENT`
  of the last grid pass. This costs nothing: the resize sets `graphics_storage_dirty`, and the
  next grid write sends `d=A` and every picture again. At the start, the query goes out
  together with the Kitty probes and the DA1 query, in one round trip. A terminal that answers
  neither the probes nor DA1 costs `PROBE_TIMEOUT` (300 ms) one time. `PHEWR_KITTY_LOOPS` or
  `[gallery] loops` skips the animation probe. SSH and `PHEWR_KITTY_TRANSFER` skip only the
  transfer probe.
- **Mouse:** phewr enables only the mouse modes 1000, 1002 and 1006 (the `Modes` of `Session`),
  never 1003, so a pointer move without a button does not wake the run loop. Do not use
  crossterm's `EnableMouseCapture`, because it turns on 1003. `[gallery] mouse = false` turns
  the capture off. The run loop releases the mouse while an mpv window plays
  (`switch_mouse`, through `Session::set_mouse_to`; since 2026-11-20 `run` takes the
  `&mut Session` of `main`, before, `sync_mouse_capture` wrote the modes itself). The tests run
  the mpv window cycle with a `Session::detached` and a `Vec`, and compare the exact bytes: the
  release one time, the return in the order 1000, 1002, 1006, and nothing with `mouse = false`.
  And
  `Session::restore` of tuilibr releases it on exit and on a panic. The session, the mouse modes
  and their tests live in `tuilibr::terminal` since 2026-11-19.
  `ui::draw` records `app.layout`, and a mouse handler reads the regions through
  `ui::split_info`, `ui::content_area` and `ui::status_area`. A test that needs them calls
  `test_support::draw_frame` first. The double-click (400 ms) uses `handle_event_at` with a
  clock, so tests add a `Duration` to an `Instant` and never sleep. A horizontal
  wheel does nothing in the grid (2026-11-17). Before, `ScrollLeft` and `ScrollRight` changed the
  grid size, because macOS can send Shift+wheel as a horizontal wheel without the SHIFT flag. A
  two-finger scroll on a touchpad has a small sideways part, so the grid zoomed by accident.
  Shift+wheel now zooms only when the terminal sends the SHIFT flag. `+` and `-` always zoom.
  If the info panel is open, a right click in the gallery closes it and does not move the cursor
  (2026-11-17). The panel makes the grid narrower, so the cursor cell moves on the screen. Before,
  a second right click at the same place hit another cell and kept the panel open.
- **Late probe answer:** the start write holds the cell size query, the OSC 10 foreground query
  (`ESC ] 10 ; ? BEL`), the `a=q` transfer probe,
  the animation probe and the DA1 query `ESC [ c`. The animation probe is a silent 1x1 image
  (`a=t,q=2,i=32`), one frame `a=f,i=32` that the terminal answers, and `a=d,d=I,i=32`. The read
  ends when every owed answer came, or at the DA1 answer. Before DA1, the read also waits for the
  OSC 10 answer (2026-11-17). Before, a terminal that sent the Kitty answer, then DA1, then OSC 10
  ended the read without the OSC 10 answer, and nothing owed it. Nobody saw this order in a real
  terminal. A terminal without OSC 10 ends the read at DA1 and its grace, and its OSC 10 answer
  stays owed for the session. Since 2026-11-16, an answer that is
  missing at DA1 gets a second read of at most `LATE_ANSWER_GRACE` (100 ms): Ghostty 1.4 sends
  DA1 before the OSC 10 answer and the Kitty answers. Without the grace, the temp-file probe saw
  no `OK` and picked `t=d`, and the late answers reached the keys as text. An OSC 10 answer that
  is still missing after the grace stays owed (2026-11-17), so `LateAnswerFilter` drops it.
  `LateAnswerFilter` (`tuilibr::terminal::answers` since 2026-11-19, before `keys/mod.rs`) is
  armed after a timeout of the whole round trip, and
  after DA1 when the OSC 10 answer is still missing. It drops the key events of each owed late
  answer: a Kitty answer from Alt+`_` to Alt+`\`, and the OSC 10 answer from Alt+`]` to
  Ctrl+`g` (BEL) or Alt+`\`. A missing OSC 10 answer counts as owed after a timeout or after
  DA1. A late DA1 answer is no key press: crossterm keeps it as an internal event. Since the
  self check (2026-11-11), `AnswerKeys` reads every Kitty answer before the filter, also a late
  probe answer. The filter counts the owed Kitty answers and the owed OSC 10 answer apart
  (`LateAnswers`, 2026-11-17). Each whole Kitty answer lowers only the Kitty count
  (`LateAnswerFilter::kitty_answers_came`), so the filter never swallows an answer of the self
  check. Before, one count held both kinds, and a self check `ENOENT` before a late OSC 10 answer
  let the OSC 10 answer through as keys. The filter swallows Alt+`_` only while a Kitty answer is
  owed, and Alt+`]` only while the OSC 10 answer is owed. Since 2026-11-20, the filter forgets
  the owed answers after `tuilibr::terminal::answers::OWED_FOR` (5 s), unless an answer is in
  progress. So a terminal that answers DA1 but never OSC 10 loses no Alt+`]` for the whole run.
- **Self check (2026-11-11):** when the self check is on, the engine places with `q=1`
  (`Screen::with_self_check`, the argument `errors` of `place_as_to`). The terminal then answers
  an error for a placement of a picture that it does not hold, `ENOENT: image not found`. A
  transfer keeps `q=2`, else each transfer gets an `OK`. phewr turns the self check on by
  default, and `PHEWR_KITTY_SELF_CHECK=0` turns it off (`SELF_CHECK_OVERRIDE` in `main.rs`).
  crossterm reads an answer as key events (Alt+`_`, `G`, `i`, `=`, ... and Alt+`\`).
  `AnswerKeys` (`tuilibr::pictures::kitty::answers`) rebuilds the bytes from the events and holds the
  events of a possible answer for at most 50 ms (`ANSWER_WAIT`). The run loop wakes at the end
  of the hold (`release_held`). phewr drops the events of a started answer that never ends,
  because their letters run the actions of their keys. `handle_input` reads each event through
  `LateAnswerFilter`, which holds `AnswerKeys` inside and returns the answers before the events.
  An `ENOENT` goes to `Screen::answer`, and the screen forgets the
  picture and its placements. While `Screen::has_lost` is true, `sync_grid_icons` writes a grid
  pass, and that pass sends the lost picture again. The measurement of 2026-11-11: after ten
  scrolls in a herdr pane, phewr lost 2 to 5 cells before the self check, schnattr 0 and plain
  Ghostty 0. A placement that herdr drops without an `ENOENT` stays gone until its next move.
  The loss limit (2026-11-17): after `MAX_LOSSES` (3) losses of one picture within `LOSS_WINDOW`
  (10 s), `Screen::answer_at` ignores its next `ENOENT` and records the picture in `held`. Each
  pass of the run loop calls `Screen::release_held_losses`, and after the window the next grid
  pass sends the picture again. Without the limit, a Ghostty `image-storage-limit` below
  `TERMINAL_IMAGE_BUDGET` gives a transfer loop at the speed of the round trip: each new transfer
  evicts another visible picture. The limit counts per picture, so N pictures that evict each
  other still get up to 3 x N transfers in 10 s. A global limit also stops the re-send of a
  single picture that the terminal dropped one time. Only the grid pass reacts to `has_lost`, as
  before. Nobody tested the limit in a real terminal.
- **Grid zoom:** the grid shows 2 to 12 rows (`MIN_VISIBLE_ROWS`, `MAX_VISIBLE_ROWS`). A 2x2
  grid is the largest thumbnail size. A step goes to the next zoom level, not to the next row
  count (`docs/grid-and-kitty.md`, 2026-11-17). A stored 12 can show fewer rows, and in a narrow
  pane a stored 2 can show more rows. A step away from a stored count without a level writes the
  level to the state file. The fullscreen view is the larger view. The config key
  and the state file clamp to that range on load. A terminal too small for 2 rows keeps the
  rows that fit. A change of the rows or the columns (a zoom, the info panel, a resize, the
  cell shape) keeps the place of the cursor row on the screen: the top row stays at the top, the
  bottom row at the bottom, and a row between maps its middle. The scroll then stays inside the
  list, so at its start or its end the screen stays full. Until 2026-11-09 the grid kept the
  scroll row: after a zoom out at the end of a list, only the last row showed. The place of the
  first change holds while the cursor and the scroll stay (`KeptPlace`), so a zoom out and back
  in returns to the same screen.
  A state file that does not parse stays as it is: `+`, `-` and `0` do not save over it, and each
  save goes through a temp file and a rename.
  The state file holds a global `visible_rows` fallback, a `zoom_counter` and a `[zoom]` table
  keyed by the canonical folder path. Each `[zoom."/path"]` entry holds `rows` and `order`. The
  plain form `"/path" = 3` also loads. `+` / `-` save the level for the folder and as the
  global fallback. `0` resets the folder and removes its entry. The table keeps the 200 most
  recent folders.
  `+`, `-` and `0` do no file I/O on the UI thread. They queue a `StateChange` to the writer
  thread of `App` (`state_writer`). The thread waits 100 ms for more changes, applies them in
  order to one read of the file, and writes once. `StateWriter` keeps the changes that are not
  written yet, and `folder_zoom_rows` applies them over the file, so a fast folder switch sees
  the new level. `0` writes only if the file holds an entry for the folder. The drop of `App`
  flushes the queue. A panic ends the process with `exit(101)` and loses the changes of the
  last 100 ms. A zoom test uses `StateWriter::with_delay` and `flush`, not a poll loop.
- **Grid loops:** every visible video, animated and Live Photo cell loops after its still, as a Kitty
  animation or through ticks (`Loops`), and `[gallery] animate = false` turns them off. The
  frames are in `docs/video.md` ("Grid loop frames"). The two paths, the ids, the jobs and the
  loop cache are in `docs/app-state.md` ("Grid loops"). In herdr (`HERDR_ENV` or
  `TERM_PROGRAM=herdr`), the loops take the ticks without the animation probe
  (`tuilibr::pictures::kitty::protocol::probe::chosen_loops`). herdr 0.9.5 keeps its own Kitty image store with
  animation frames and answers the probe itself, but it plays no Kitty animation. The ticks
  play there (maintainer, 2026-11-03). `PHEWR_KITTY_LOOPS` and `[gallery] loops` win over herdr.
- **Cell icons:** a grid cell without a thumbnail shows a large dim Phosphor icon without a name
  (`icons.rs`, `draw_cell_icon` in `ui/grid/mod.rs`). The icon is `image` for a picture, `play` for
  a video, `folder-simple` for a folder and `arrow-elbow-left-up` for `..`. The icon box is about
  30 % of the cell height and square in pixels (`App::cell_px`). A cell that cannot hold 2 rows gets
  the one-cell symbol (`Icon::symbol`). An icon that the grid edge cuts gets the same symbol. The
  help popup hides the icons only when it hides the pictures (no OSC 11 answer). A HEIC preview counts as a thumbnail. The
  design is in `docs/grid-and-kitty.md` ("Grid icons").
- **Cell shape:** `App::request_cell_shape` reads the headers of the first `SHAPE_SAMPLE` (64) files
  on a thread, once per scan (`tuilibr::pictures::shape`). The shape stays until the next directory switch,
  so the columns never move while the user browses. The buckets and the per-format rules are in
  `docs/grid-and-kitty.md` ("Cell shape").
- **Resize filter:** every resize uses Catmull-Rom (`resize_options` in `tuilibr::pictures::resize`). It is
  one third faster than Lanczos3, and the difference is not visible.
- **Pixel layouts:** every resize picks the fastest layout of `fast_image_resize`
  (`resize::Layout`, `rgb_resize_is_fastest`). An opaque RGBA image (`Decoded::opaque`,
  `ScreenImage::Opaque`) resizes without the alpha multiply, the fastest at every scale, with the
  same pixels. Only a downscale to 1/2 or less resizes as RGB, and libjpeg-turbo and libheif
  decode in the layout of the resize that follows. An image with a transparent pixel keeps the
  alpha multiply. The fullscreen image and the zoom crop reach the Kitty write as RGB when they
  are opaque (`ScreenImage::Rgb`), so the write does no scan and no copy, and a zoom crop is a
  view of the source. `App::loaded`, the prefetch and the zoom carry a `ScreenImage`. The grid
  thumbnails keep their RGBA with the padding, with the same pixels as before (a test compares 46
  fixtures), so the cache version did not change.
- **Process start:** about 30 ms pass before `main`, most of it the dylib load of libheif and its
  codec libraries (a C program that links libheif needs 24.9 ms, with no library 4.6 ms).
  The removal of the `trash` crate took Foundation out of the binary, with no measurable change of
  the start time (50 runs of `phewr --version`: median 15.2 ms before, 15.4 ms after). The former `dist`
  profile (full LTO, stripped symbols) and `target-cpu` gave no measurable gain, so `just install`
  builds `--release`.
- **Disk cache format:** the cache files are QOI (`.qoi`): a hit reads and decodes in about
  0.75 ms instead of 1.7 ms for PNG, at the same size. Raw RGBA reads faster but takes 2.3 times
  the space. The prune removes the `.png` files of older versions at once.
- **Thumbnail cache key:** the key hashes `THUMBNAIL_CACHE_VERSION`, the path, the size, the
  mtime, the target size and the color target. The version is
  `format!("{}-thumbnail-v24", app_name())`, so phewr hashes `phewr-thumbnail-v24` (v24 since
  tuilibr `ef1c63a` builds the key from explicit bytes). When the thumbnail output changes,
  increase the `v24` part in tuilibr. If several workers change the thumbnail output at the same time, each takes its
  own version, higher than main and than every branch in flight. `thumbnail_entry` in
  `tuilibr::pictures::jobs::disk_cache` computes the key, and `CacheEntry` holds the file and the
  stamp (the length and the mtime). A job computes it at most one time, and the folder prefetch
  one time per file (`warm_disk_cache` and `sharp_thumbnail` call `decode_into_cache` with the same key). A test
  rebuilds the hash from its inputs, so a change of the input or of its order fails the test. The
  prune removes the temp files of the cache that are older than 1 hour. The tone map writes its
  cube through the same temp file form (`.<name>.<pid>.<n>.tmp`), so the prune removes a partial
  cube too.
- **Thumbnail cache folder (2026-11-20):** the thumbnails of phewr sit at the top of the XDG
  cache folder (`$XDG_CACHE_HOME/phewr`, else `~/.cache/phewr`, through `tuilibr::dirs::AppDirs`).
  The maintainer decided that the folders of every app follow XDG. Until then they sat in
  `~/Library/Caches/phewr`. From 2026-11-20 to 2026-11-29, `adopt_old_cache` moved the old folder
  one time. The maintainer removed that code on 2026-11-29, because no install still had the old
  folder. phewr never deletes an old folder and gives no note. Without a
  usable `HOME`, the cache goes to `<temp>/phewr-cache`, never below the viewed folder.
  `prune_disk_cache` refuses a folder that holds a subfolder, so phewr must keep no subfolder
  there. The shared module has no default folder. Another app passes
  `thumbnail_dir_below(<its cache root>)`.
- **Folder prefetch:** after the cursor rests on a folder cell for `FOLDER_PREFETCH_DELAY`
  (300 ms) and `App::has_pending_work` is false, one thread decodes the first screen of that
  folder into the disk cache (`app/folder_prefetch/`). It computes what Enter computes, with
  the same functions (`scanner::folder_listing`, the shape sample, `folder_zoom_rows`,
  `GalleryState::for_folder`), and takes the union of both cursor orders. It pauses before each
  file while the grid has work, so one running decode can overlap the grid. A cursor move, a
  folder change, a zoom, a resize, a mode change or the quit cancels it, and the next start
  waits for the old thread. `..` takes part only after a real cursor move. A folder that this
  session prefetched, or one with fewer than 2 files, does not start. Only the folder switch
  bench ticks the prefetch. The prefetch decodes on the global rayon pool with the normal libheif
  share. A pool of its own and one libheif tile thread gave no gain beyond the spread
  (2026-11-03, `docs/app-state.md`).
- **Image colors:** phewr converts every image into Display P3 (`[terminal] colorspace`), because
  Ghostty copies the pixels of a Kitty image without a conversion. The sources, the transform
  cache and the cubes of the player are in `docs/images-and-colors.md` ("Color conversion").
  moxcms 0.9.1 truncated the output table of a known curve, and 0.9.2 rounds again. The
  workaround `rounding_output_curve` went with the update (2026-11-09, thumbnail cache v22).
- **JPEG XL colors:** jxl-oxide 0.12 converts ICC v2 samples wrong. A lossless file with an ICC
  profile renders in its own space, and `moxcms` converts it (16 bit for deeper files, in tasks
  of 64 rows). A transform error, XYB and the SDR enum encodings stay with jxl-oxide. A PQ or HLG
  file (an enum encoding, or an ICC profile with a PQ or HLG `cicp` tag) keeps its 16-bit signal
  for the tone map of `tuilibr::pictures::decode::hdr`. jxl-oxide 0.12 clips XYB samples outside the sRGB gamut
  before the BT.2020 conversion, so a lossy HDR JPEG XL loses saturation there, and a test marks
  the limit. The codestream orientation applies, the EXIF orientation does not. A gray file with
  a PQ or HLG enum encoding renders its 16-bit signal and takes the tone map of `tuilibr::pictures::decode::hdr`
  like an RGB file (`Cicp` BT.2100). A gray file with a PQ or HLG ICC profile stays with
  jxl-oxide. 34 of 40 public JPEG XL files match their reference within 4 levels
  (`docs/images-and-colors.md`, "JPEG XL").
- **JPEG XL sample copy:** every route copies the rendered grids of jxl-oxide in tasks of rows
  on all cores (`render_samples`), with the codestream orientation, the clamp and the rounding
  of jxl-oxide. Patches (a reference frame before the keyframe), layers, a frame offset, a crop
  and spot colors take the one-thread `ImageStream`. The copy reads `ImageBuffer` of
  `jxl-render` and depends on its private layout: each grid starts at the image origin. For this
  reason, `jxl-oxide = "=0.12.6"` and `jxl-render = "=0.12.4"` are exact pins. An update is a
  deliberate step: set `jxl-render` to the version of the new jxl-oxide, then run
  `parallel_copy_matches_stream` and a byte comparison of the decode on real files.
- **`image` decoders:** the `image` crate has only the decoders that the scanner lists
  (`default-features = false`). If you add a format to the scanner, add the `image` feature
  too. The `image` feature `avif` is the encoder, not a decoder.
- **Embedded HEIC thumbnails:** a cold HEIC cell decodes in two phases. Phase 1 decodes the
  embedded thumbnail (iPhone: 320x240) and shows it as a preview (`start_preview_decode`, at most
  `MAX_PREVIEW_JOBS`). The thumbnail must have the same `irot` and `imir` as the primary image.
  `tuilibr::pictures::decode::heif_boxes` reads them. The preview goes out at its own resolution, padded to the
  whole cells of its own aspect, and the terminal scales it to those cells with `c=` / `r=`. A
  preview of another aspect than the primary image shows other margins than the sharp picture,
  never a stretch (`kitty_output::grid::tests::square_preview_of_wide_photo_keeps_its_shape`).
  Phase 2 is the sharp decode through `MAX_THUMB_JOBS`. The sharp jobs of libheif files wait
  until every preview is out (`sharp_job_waits`). Other formats start at once. A preview never
  goes into the disk cache, and a disk cache hit skips the preview. The sharp image gets a new
  Kitty id. `emit_new_thumbnails_to` deletes the preview image (`a=d,d=I`) before the transmit
  (`app.stale_image_ids`). The sharp decode still uses the embedded thumbnail when it is at least
  the fitted size of the primary image. Fullscreen, zoom and prefetch pass
  `EmbeddedThumbnail::Deny`. A PQ preview maps with the HDR10 peak of the primary image, like the
  sharp picture, so the colors do not jump at the swap. It takes the peak from the boxes of the
  `irot` and `imir` check and reads no box twice.
- **libheif reads through a stream.** `open_heif_context` opens a file with
  `libheif_rs::StreamReader`. `HeifContext::read_from_file` copies the whole file first, which
  costs 30 ms to 40 ms per 24 MP photo.
- **The `sips` route:** sips writes an uncompressed TIFF with the Orientation tag into a temp
  file. The grid and the fullscreen view ask for a copy at the size of their box (`-Z`), and the
  zoom gets the full image. A relative path gets `./` in front, because sips reads `-x` as a
  function name. JPEG, PNG and HEIC never take this route. RAW and PSD try the embedded JPEG
  first (`tuilibr::pictures::decode::embedded_jpeg`): the largest JPEG of the TIFF IFDs, the CR3 boxes, the RAF
  header, the ORF maker note or PSD resource 1036. It is the grid preview. A JPEG covers a box
  when its fit into the box needs no upscale: one side reaches the box (`EmbeddedJpeg::covers`).
  A JPEG that covers the box is the sharp thumbnail and goes into the disk cache, so sips does
  not run for the cell. The fullscreen view and the prefetch also take a JPEG that covers their
  box, so a 3200x2400 preview serves the 2736x2052 fit of a 3392x2052 box. The zoom keeps sips.
  An ORF holds its preview in the Olympus maker note (`tuilibr::pictures::decode::embedded_jpeg::orf`). An OM-1
  ORF gives a 3200x2400 preview in about 1 ms, and its grid cell decodes in about 20 ms instead
  of 1.3 s to 1.6 s of sips. `sips -Z` reads no preview: it develops the RAW and then scales (0.5 s to
  1.1 s per file). The real-file numbers are in `docs/images-and-colors.md` ("sips").
  `sips::decode_with_preview` reads the embedded JPEG once and corrects each RAW develop with it.
  sips ignores the orientation of RAF and ARW, also of real portrait shots. If the known
  orientation turns by 90 or 270 degrees and the develop keeps the unturned aspect, phewr turns
  it. For RAF and ARW, an orientation of 2, 3 or 4 (and 5 to 8 with a square size) comes from
  a pixel compare: `sips::flip_gap` scales the develop and a small reference to 32x32 gray
  pictures. The develop turns when the oriented candidate is closer by more than `FLIP_MARGIN`
  (2.0 gray levels). The reference is the smallest JPEG of an ARW (IFD1) or the EXIF thumbnail of
  the RAF preview (`embedded_jpeg::decode_reference`), because the large preview takes 31 ms to
  63 ms to decode. A tie, or a file without a reference, keeps the develop. If a RAW develop has only zero color samples, the embedded JPEG takes its place (sips
  develops `P1000475.RW2` black). A PSD never takes this fallback. The info panel shows the
  oriented size (`sips::shown_dimensions`).
- **Embedded JPEG orientation:** the container orientation (IFD0 of a TIFF RAW or an ORF, `CMT1`
  of a CR3) wins over the EXIF of the embedded JPEG. Without a container orientation, the EXIF of
  the JPEG applies (RAF). The turbo path, the `image` fallback and the cell shape use this one
  rule. The DCT scaling of a rotated JPEG compares against the turned box. libjpeg-turbo decodes
  at the smallest of 1/8, 1/4, 1/2 and 1 that covers the fit of the image into the box, never
  smaller than the fit (`pick_scaling_factor`, `52c9222`). The other eighths run in plain C
  without NEON and take 1.1 to 1.6 times the full decode, so phewr never uses them.
