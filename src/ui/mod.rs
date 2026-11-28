//! The ratatui drawing of each view. Kitty draws the pictures above the frame afterwards.

mod grid;
mod help;
mod omnibox;
mod status;

use crate::app::{App, ViewMode};
use crate::info::ImageInfo;
use crate::styles::STYLES;
use grid::draw_thumbnail_cells;
use help::draw_help_popup;
use omnibox::{OMNIBOX_ROWS, draw_omnibox};
use ratatui::{
    prelude::*,
    widgets::{Paragraph, Wrap},
};
#[cfg(feature = "video")]
use status::video_bar;
use status::{
    draw_slideshow_badge, draw_slideshow_mode, draw_status_row, fullscreen_bar, gallery_bar,
};
use tuilibr::frame;

const STATUS_ROWS: u16 = 1;

/// The title of the info pane in the maximal layout.
const INFO_TITLE: &str = "Info";

/// The areas of one draw. In the maximal layout, the panes are the areas inside the boxes, so the
/// text, the pictures and the click areas stay inside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Panes {
    /// The info pane, the list pane of the frame. `None` while hidden and in a slideshow.
    pub(crate) info: Option<Rect>,
    /// The grid, the picture or the video frame.
    pub(crate) main: Rect,
    /// The status row under both panes. A slideshow has none.
    pub(crate) status: Rect,
    /// The omnibox under the status row. A slideshow has none.
    pub(crate) omnibox: Rect,
}

/// Draw the whole frame. `status` is the note of the run loop for the omnibox. Returns the cell
/// of the terminal cursor while the search line takes keys.
pub(crate) fn draw(frame: &mut Frame<'_>, app: &mut App, status: Option<&str>) -> Option<Position> {
    let area = frame.area();
    app.layout.screen = area;
    // Only the grid asks for icons.
    app.grid_icons.wanted.clear();
    let panes = panes(area, app);
    // The gallery pre-decode fits to the main pane.
    app.fullscreen_box = panes.main;
    draw_pane_lines(frame.buffer_mut(), app, area);
    match app.mode {
        ViewMode::Gallery => draw_gallery(frame, app, panes),
        ViewMode::Fullscreen => draw_fullscreen(frame, app, panes, status),
        #[cfg(feature = "video")]
        ViewMode::Video => draw_video(frame, app, panes, status),
    }
    let cursor = draw_omnibox(frame, app, panes.omnibox, status);
    if let Some(info) = panes.info {
        draw_info_panel(frame, app, info);
    }
    // The main pane has the focus. The info pane holds no picture, so the cells dim all of it.
    frame::dim_pane(frame.buffer_mut(), panes.info);
    if app.help_visible {
        let loops = app.grid_loops.enabled.then(|| app.graphics.loops());
        // The margin of the box keeps the bar free, so the box gets every row above the omnibox.
        let above_omnibox = Rect {
            height: area.height - panes.omnibox.height,
            ..area
        };
        draw_help_popup(frame, above_omnibox, app.graphics.transfer(), loops);
    }
    cursor
}

/// The info pane and the main pane above the status row and the omnibox, in the minimal or the
/// maximal layout of the frame. Only an open info pane gets the boxes of the maximal layout, so
/// the grid alone fills the area without a border. Below `NARROW_BELOW` columns, the info pane
/// sits above the main pane. A slideshow gives the whole screen to the picture.
pub(crate) fn panes(area: Rect, app: &App) -> Panes {
    let Rows {
        middle,
        status,
        omnibox,
    } = rows(area, app);
    if app.slideshow_fills_screen() {
        return Panes {
            info: None,
            main: middle,
            status,
            omnibox,
        };
    }
    let shown = app.info_visible;
    let (info, main) = if boxed(app) {
        let (info, main) = frame::split_boxed(middle, shown);
        (frame::pane_inner(info), frame::pane_inner(main))
    } else {
        let (info, _, main) = frame::split(middle, shown);
        (info, main)
    };
    Panes {
        info: shown.then_some(info),
        main,
        status,
        omnibox,
    }
}

/// The boxes of the maximal layout need an open info pane: without it, no border frames the
/// grid or the picture (maintainer, 2026-11-19).
pub(crate) fn boxed(app: &App) -> bool {
    app.info_visible && app.pane_layout == frame::Layout::Maximal
}

/// The divider of the minimal layout, or the two boxes of the maximal layout, only with the info
/// pane open. The main pane has the focus, so its box takes the accent.
fn draw_pane_lines(buffer: &mut Buffer, app: &App, area: Rect) {
    if app.slideshow_fills_screen() || !app.info_visible {
        return;
    }
    let middle = rows(area, app).middle;
    if !boxed(app) {
        let (_, split, _) = frame::split(middle, true);
        frame::divider(buffer, split);
        return;
    }
    let (info, main) = frame::split_boxed(middle, true);
    frame::pane_box(buffer, main, &main_title(app, main.width), true);
    frame::pane_box(buffer, info, INFO_TITLE, false);
}

/// The title of the main box: the folder path with the home folder as `~`, cut from its start to
/// the box width. The status row leaves the path out while the box shows it. A file list has no
/// folder.
fn main_title(app: &App, width: u16) -> String {
    let Some(dir) = app.current_dir.as_deref().filter(|_| !app.file_list) else {
        return "Files".to_owned();
    };
    let path = status::display_path(dir, app.home_dir.as_deref());
    // The box takes two corners, `─ ` before the title and one space after it.
    status::shorten_path(&path, usize::from(width).saturating_sub(5)).unwrap_or(path)
}

/// The rows of one draw from the top: both panes, the status row and the omnibox.
struct Rows {
    middle: Rect,
    status: Rect,
    omnibox: Rect,
}

/// The rows of both panes, the status row under them and the omnibox at the bottom, as in
/// every app of the frame. A screen too low for all of them keeps the omnibox first.
fn rows(area: Rect, app: &App) -> Rows {
    // A slideshow gives the whole screen to the picture.
    let (status_rows, omnibox_rows) = if app.slideshow_fills_screen() {
        (0, 0)
    } else {
        (STATUS_ROWS, OMNIBOX_ROWS)
    };
    let omnibox_height = area.height.min(omnibox_rows);
    let status_height = (area.height - omnibox_height).min(status_rows);
    let middle = Rect {
        height: area.height - omnibox_height - status_height,
        ..area
    };
    let status = Rect {
        y: area.y + middle.height,
        height: status_height,
        ..area
    };
    let omnibox = Rect {
        y: status.y + status_height,
        height: omnibox_height,
        ..area
    };
    Rows {
        middle,
        status,
        omnibox,
    }
}

fn draw_info_panel(frame: &mut Frame<'_>, app: &mut App, inner: Rect) {
    let Some(path) = app.view_file() else {
        frame.render_widget(
            Paragraph::new(Span::styled("no image selected", STYLES.dim)),
            inner,
        );
        return;
    };
    // Until the meta thread answers, the pane shows the name row.
    let info = app.info_for(&path).unwrap_or_else(|| ImageInfo {
        rows: vec![(
            "Name".to_owned(),
            path.file_name()
                .map_or_default(|name| name.to_string_lossy().into_owned()),
        )],
    });

    let label_width = info
        .rows
        .iter()
        .filter(|(label, _)| !label.is_empty())
        .map(|(label, _)| label.chars().count())
        .max()
        .unwrap_or(0);
    let mut lines: Vec<Line<'_>> = Vec::new();
    for (label, value) in &info.rows {
        if label.is_empty() {
            if !lines.is_empty() {
                lines.push(Line::default());
            }
            lines.push(Line::from(Span::styled(value.clone(), STYLES.title)));
        } else {
            lines.push(Line::from(vec![
                Span::styled(format!("{label:<label_width$}  "), STYLES.dim),
                Span::styled(value.clone(), STYLES.text),
            ]));
        }
    }
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

fn draw_fullscreen(frame: &mut Frame<'_>, app: &mut App, panes: Panes, status: Option<&str>) {
    draw_status_row(frame, app, panes.status, fullscreen_bar(app));
    if app.slideshow_fills_screen() {
        draw_slideshow_mode(frame, app, panes.main);
        draw_slideshow_badge(frame, app, panes.main, status);
    }
    app.image_rect = panes.main;
}

#[cfg(feature = "video")]
fn draw_video(frame: &mut Frame<'_>, app: &mut App, panes: Panes, status: Option<&str>) {
    draw_status_row(frame, app, panes.status, video_bar(app));
    if app.slideshow_fills_screen() {
        draw_slideshow_mode(frame, app, panes.main);
        draw_slideshow_badge(frame, app, panes.main, status);
    }
    app.image_rect = panes.main;
}

fn draw_gallery(frame: &mut Frame<'_>, app: &mut App, panes: Panes) {
    app.gallery.update_grid(panes.main);
    let filtered_count = app.gallery.filtered_indices.len();
    let parts = gallery_bar(app, filtered_count);
    draw_status_row(frame, app, panes.status, parts);
    let mut wanted = std::mem::take(&mut app.grid_icons.wanted);
    draw_thumbnail_cells(frame, app, panes.main, &mut wanted);
    app.grid_icons.wanted = wanted;
}

#[cfg(test)]
mod tests {
    use super::draw;
    use crate::app::App;
    use crate::image_list::SharedImageList;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::{Buffer, Cell};
    use ratatui::layout::Rect;
    use ratatui::style::{Color, Modifier};
    use std::path::PathBuf;
    use tuilibr::frame::Layout;
    use tuilibr::frame::buffer;

    /// An app with `names` below `/photos`, as after a finished scan.
    pub(super) fn app_with(names: &[&str]) -> App {
        let mut app = App::new((8, 16), SharedImageList::new());
        app.images = names
            .iter()
            .map(|name| PathBuf::from("/photos").join(name))
            .collect();
        app.filenames = names.iter().map(|name| (*name).to_owned()).collect();
        app.gallery.filtered_indices = (0..names.len()).collect();
        app.scan_complete = true;
        app
    }

    /// A slideshow gives the whole screen to the picture, without the panes, and its end brings
    /// the main box and the status row back.
    #[test]
    fn slideshow_hides_status_row() {
        let mut app = crate::test_support::fullscreen_app(3, 0);
        app.pane_layout = Layout::Maximal;
        app.info_visible = true;
        render_buffer(&mut app, None, 80, 12);
        assert_eq!(app.image_rect, Rect::new(37, 1, 42, 8));

        app.start_slideshow();
        let screen = render(&mut app, Some("a note"), 80, 12);
        assert_eq!(app.image_rect, Rect::new(0, 0, 80, 12));
        assert_hides(&screen, "Info");
        assert_hides(&screen, "\u{256d}");

        app.stop_slideshow();
        app.info_visible = false;
        render_buffer(&mut app, None, 80, 12);
        assert_eq!(
            app.image_rect,
            Rect::new(0, 0, 80, 10),
            "no box without the info pane"
        );
    }

    /// The panes end above the bar, the bar sits above the omnibox, and the picture and the grid
    /// follow the panes.
    #[test]
    fn panes_end_above_bar_and_omnibox() {
        let mut app = crate::test_support::fullscreen_app(3, 0);
        let screen = Rect::new(0, 0, 100, 30);
        for (layout, info) in [
            (Layout::Maximal, false),
            (Layout::Maximal, true),
            (Layout::Minimal, false),
            (Layout::Minimal, true),
        ] {
            app.pane_layout = layout;
            app.info_visible = info;
            let panes = super::panes(screen, &app);
            assert_eq!(panes.status, Rect::new(0, 28, 100, 1));
            assert_eq!(panes.omnibox, Rect::new(0, 29, 100, 1));
            assert!(panes.main.bottom() <= 28, "{layout:?}: {panes:?}");
            assert!(
                panes.info.is_none_or(|pane| pane.bottom() <= 28),
                "{panes:?}"
            );
            render_buffer(&mut app, None, 100, 30);
            assert_eq!(app.image_rect, panes.main);
        }
        app.mode = crate::app::ViewMode::Gallery;
        render_buffer(&mut app, None, 100, 30);
        assert!(
            app.gallery.grid_rect.bottom() <= 28,
            "{:?}",
            app.gallery.grid_rect
        );
    }

    /// A screen too low for the panes keeps the omnibox first, then the bar.
    #[test]
    fn low_screen_keeps_the_omnibox() {
        let app = crate::test_support::gallery_app(3);
        let panes = super::panes(Rect::new(0, 0, 80, 1), &app);
        assert_eq!(panes.omnibox, Rect::new(0, 0, 80, 1));
        assert_eq!((panes.status.height, panes.main.height), (0, 0));
        let panes = super::panes(Rect::new(0, 0, 80, 2), &app);
        assert_eq!(panes.status, Rect::new(0, 0, 80, 1));
        assert_eq!(panes.omnibox, Rect::new(0, 1, 80, 1));
    }

    /// The badge sits at the bottom right of a slideshow: the state, a note or an error.
    #[test]
    fn slideshow_badge_shows_state() {
        let mut app = crate::test_support::fullscreen_app(3, 0);
        app.slideshow_interval = std::time::Duration::from_secs(5);
        app.start_slideshow();
        let buffer = render_buffer(&mut app, None, 40, 12);
        let rows = buffer::rows(&buffer);
        assert!(rows[11].ends_with(" \u{25b6} 5.0s "), "{rows:?}");
        assert_eq!(buffer[(39, 11)].style().bg, Some(Color::Gray));
        assert_ne!(
            buffer[(10, 11)].style().bg,
            Some(Color::Gray),
            "the picture shows left of the badge"
        );

        app.slideshow_toggle_pause();
        let rows = buffer::rows(&render_buffer(&mut app, Some("a note"), 40, 12));
        assert!(rows[11].ends_with(" a note  \u{23f8} 5.0s "), "{rows:?}");

        app.error = Some("broken".to_owned());
        let rows = buffer::rows(&render_buffer(&mut app, None, 40, 12));
        assert!(rows[11].ends_with(" Error: broken "), "{rows:?}");

        app.error = None;
        app.stop_slideshow();
        let rows = buffer::rows(&render_buffer(&mut app, None, 40, 12));
        assert!(
            !rows[11].contains("5.0s"),
            "no badge after the slideshow: {rows:?}"
        );
    }

    pub(super) fn render_buffer(
        app: &mut App,
        status: Option<&str>,
        width: u16,
        height: u16,
    ) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| {
                draw(frame, app, status);
            })
            .unwrap();
        terminal.backend().buffer().clone()
    }

    pub(super) fn render(app: &mut App, status: Option<&str>, width: u16, height: u16) -> String {
        buffer::rows(&render_buffer(app, status, width, height)).join("\n")
    }

    /// The cell of the first character of `needle`. The test screens hold one character per cell.
    pub(super) fn cell_of<'a>(buffer: &'a Buffer, needle: &str) -> &'a Cell {
        let (x, y) = buffer::rows(buffer)
            .iter()
            .enumerate()
            .find_map(|(y, row)| {
                row.find(needle)
                    .and_then(|byte| row.get(..byte))
                    .map(|head| (head.chars().count(), y))
            })
            .unwrap_or_else(|| panic!("missing {needle:?}"));
        &buffer[(u16::try_from(x).unwrap(), u16::try_from(y).unwrap())]
    }

    /// Fail when a cell sets a background. The status row above the omnibox has the black of the
    /// palette as the ground of the bar.
    pub(super) fn assert_terminal_background(buffer: &Buffer) {
        let area = buffer.area;
        for y in area.y..area.bottom() {
            for x in area.x..area.right() {
                let bg = buffer[(x, y)].bg;
                let bar = y + 2 == area.bottom() && bg == Color::Black;
                assert!(
                    bg == Color::Reset || bar,
                    "cell ({x}, {y}) sets the background {bg:?}"
                );
            }
        }
    }

    pub(super) fn assert_symbol(
        buffer: &Buffer,
        (x, y): (u16, u16),
        symbol: &str,
        fg: Color,
        modifier: Modifier,
    ) {
        let cell = &buffer[(x, y)];
        assert_eq!(
            (cell.symbol(), cell.fg, cell.modifier),
            (symbol, fg, modifier),
            "cell ({x}, {y})"
        );
    }

    /// The status bar: the row above the omnibox.
    pub(super) fn status_row(screen: &str) -> &str {
        screen.lines().rev().nth(1).unwrap_or_default()
    }

    /// The omnibox: the last row.
    pub(super) fn omnibox_row(screen: &str) -> &str {
        screen.lines().last().unwrap_or_default()
    }

    /// The groups of the status row: the texts between runs of two or more spaces. The bar sets
    /// its parts apart with two spaces and centers the middle.
    pub(super) fn status_parts(screen: &str) -> Vec<&str> {
        status_row(screen)
            .split("  ")
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .collect()
    }

    pub(super) fn assert_default_fg(cell: &Cell, modifier: Modifier) {
        assert_eq!((cell.fg, cell.modifier), (Color::Reset, modifier));
    }

    pub(super) fn assert_ansi(cell: &Cell, fg: Color) {
        assert_eq!((cell.fg, cell.modifier), (fg, Modifier::empty()));
    }

    pub(super) fn assert_shows(screen: &str, needle: &str) {
        assert!(screen.contains(needle), "missing {needle:?} in:\n{screen}");
    }

    pub(super) fn assert_hides(screen: &str, needle: &str) {
        assert!(
            !screen.contains(needle),
            "unexpected {needle:?} in:\n{screen}"
        );
    }

    /// Wait for the meta thread to read the info rows, as the run loop does.
    fn load_info(app: &mut App) {
        app.request_meta();
        crate::test_support::wait_until(|| {
            app.poll_meta();
            app.request_meta();
            !app.meta_pending()
        });
    }

    /// The info pane is the dim left pane in its box, the grid has the focus.
    #[test]
    fn info_panel_lists_file_rows() {
        let mut app = app_with(&["a.jpg"]);
        app.pane_layout = Layout::Maximal;
        app.info_visible = true;
        load_info(&mut app);
        let screen = render(&mut app, None, 120, 30);
        assert_shows(&screen, "\u{256d}\u{2500} Info ");
        assert_hides(&screen, "i: close");
        assert_shows(&screen, "File");
        assert_shows(&screen, "Name    a.jpg");
        assert_shows(&screen, "Format  JPG");
        let rows = buffer::rows(&render_buffer(&mut app, None, 120, 30));
        assert!(rows[0].starts_with("\u{256d}\u{2500} Info "), "{rows:?}");
        assert!(rows[1].starts_with("\u{2502}File"), "{rows:?}");

        let buffer = render_buffer(&mut app, None, 120, 30);
        assert_terminal_background(&buffer);
        assert_ansi(cell_of(&buffer, "Info "), Color::DarkGray);
        let dim = Modifier::DIM;
        assert_default_fg(cell_of(&buffer, "File "), Modifier::BOLD | dim);
        let name = cell_of(&buffer, "Name ");
        assert_eq!((name.fg, name.modifier), (Color::DarkGray, dim));
        assert_default_fg(cell_of(&buffer, "a.jpg"), dim);
    }

    #[test]
    fn info_panel_without_image_says_so() {
        let mut app = app_with(&[]);
        app.info_visible = true;
        let screen = render(&mut app, None, 120, 30);
        assert_shows(&screen, "no image selected");
    }

    /// Below 60 columns, the info pane sits above the grid, a third of the height.
    #[test]
    fn info_panel_above_when_narrow() {
        let mut app = app_with(&["a.jpg"]);
        app.pane_layout = Layout::Maximal;
        app.info_visible = true;
        let rows = buffer::rows(&render_buffer(&mut app, None, 50, 30));
        assert!(rows[0].starts_with("\u{256d}\u{2500} Info "), "{rows:?}");
        assert!(rows[9].starts_with("\u{256d}\u{2500} Files "), "{rows:?}");
        assert_eq!(app.gallery.grid_rect, Rect::new(1, 10, 48, 17));
    }

    /// Without the info pane, no box and no divider frame the grid, also in the maximal layout,
    /// and the status row shows the path. With it, the maximal layout boxes both panes: the main
    /// box takes the accent and the folder path as its title, and the status row leaves the path
    /// out. The minimal layout has one divider, no titles, and the path in the status row.
    #[test]
    fn both_layouts_with_and_without_info() {
        let mut app = app_with(&["a.jpg"]);
        app.home_dir = Some(PathBuf::from("/home/me"));
        app.current_dir = Some(PathBuf::from("/home/me/photos/summer"));
        app.pane_layout = Layout::Maximal;
        let screen = render(&mut app, None, 100, 20);
        assert_hides(&screen, "\u{256d}");
        assert_hides(&screen, "Info");
        assert_shows(status_row(&screen), "~/photos/summer");
        assert_eq!(app.gallery.grid_rect, Rect::new(0, 0, 100, 18));

        app.info_visible = true;
        load_info(&mut app);
        let screen = render(&mut app, None, 100, 20);
        assert!(screen.starts_with("\u{256d}\u{2500} Info "), "{screen}");
        assert_shows(&screen, "\u{256d}\u{2500} ~/photos/summer ");
        assert_hides(status_row(&screen), "summer");
        assert_eq!(app.gallery.grid_rect, Rect::new(37, 1, 62, 16));
        let buffer = render_buffer(&mut app, None, 100, 20);
        assert_eq!(cell_of(&buffer, "~/photos").fg, tuilibr::frame::accent());

        app.pane_layout = Layout::Minimal;
        let buffer = render_buffer(&mut app, None, 100, 20);
        let rows = buffer::rows(&buffer);
        assert_eq!(rows[0].chars().nth(36), Some('\u{2502}'), "{rows:?}");
        assert_eq!(rows[17].chars().nth(36), Some('\u{2502}'), "{rows:?}");
        assert!(rows[0].starts_with("File "), "no title: {rows:?}");
        assert_hides(&rows.join("\n"), "\u{256d}");
        assert_shows(&rows[18], "~/photos/summer");
        assert_eq!(app.gallery.grid_rect, Rect::new(37, 0, 63, 18));

        app.info_visible = false;
        let screen = render(&mut app, None, 100, 20);
        assert_hides(&screen, "\u{2502}");
        assert_eq!(app.gallery.grid_rect, Rect::new(0, 0, 100, 18));
    }

    /// The default layout is maximal, but its boxes need the info pane: the grid, the fullscreen
    /// view and the slideshow get no box and fill the area above the bar (maintainer, 2026-11-20).
    #[test]
    fn maximal_draws_no_box_without_the_info_pane() {
        let mut app = crate::test_support::fullscreen_app(3, 0);
        assert_eq!(app.pane_layout, Layout::Maximal, "the default");
        assert!(!app.info_visible);
        let screen = render(&mut app, None, 80, 12);
        assert_hides(&screen, "\u{256d}");
        assert_eq!(app.image_rect, Rect::new(0, 0, 80, 10), "fullscreen");

        app.start_slideshow();
        let screen = render(&mut app, None, 80, 12);
        assert_hides(&screen, "\u{256d}");
        assert_eq!(app.image_rect, Rect::new(0, 0, 80, 12), "slideshow");
        app.stop_slideshow();

        let mut app = app_with(&["a.jpg", "b.jpg"]);
        assert_eq!(app.pane_layout, Layout::Maximal);
        let screen = render(&mut app, None, 80, 12);
        assert_hides(&screen, "\u{256d}");
        assert_eq!(app.gallery.grid_rect, Rect::new(0, 0, 80, 10), "grid");
    }

    /// The fullscreen box carries the folder path too, cut from its start to the box width, and
    /// the picture goes inside it.
    #[test]
    fn fullscreen_box_names_the_folder() {
        let mut app = crate::test_support::fullscreen_app(3, 1);
        app.pane_layout = Layout::Maximal;
        app.info_visible = true;
        app.home_dir = Some(PathBuf::from("/home/me"));
        app.current_dir = Some(PathBuf::from(
            "/home/me/pictures/a/long/way/down/to/the/summer/of/2026",
        ));
        let screen = render(&mut app, None, 80, 20);
        let title = screen.lines().next().unwrap_or_default();
        assert!(title.contains("\u{256d}\u{2500} \u{2026}/"), "{title}");
        assert!(title.contains("/summer/of/2026 "), "{title}");
        assert_eq!(app.image_rect, Rect::new(37, 1, 42, 16));
    }

    #[test]
    fn info_panel_separates_sections() {
        let mut app = app_with(&["orientation-6.png"]);
        app.images = vec![crate::test_support::module_fixture("png/orientation-6.png")];
        app.info_visible = true;
        load_info(&mut app);
        let screen = render(&mut app, None, 120, 30);
        assert_shows(&screen, "File");
        assert_shows(&screen, "EXIF");
    }
}
