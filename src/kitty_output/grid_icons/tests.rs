//! The tests of the grid icons: one image per icon, one placement per cell, and the deletes.
use super::{
    GridIcons, ICON_ID_BASE, IconCell, MAX_RENDERED, first_id, image_ids, sync_grid_icons,
};
use crate::app::App;
use crate::app::grid_loops::LOOP_ID_BASE;
use crate::icons::Icon;
use crate::kitty_output::grid::emit_new_thumbnails_to;
use crate::kitty_output::tests::{grid_app, sharp_thumbnail};
use crate::test_support::kitty::FakeTerminal;
use crate::test_support::{draw_frame, folder_app, text};

const WHITE: [u8; 3] = [255, 255, 255];

/// Draw the grid of `app` and write the icon placements into `terminal`. Returns the bytes.
fn draw_and_sync(app: &mut App, terminal: &mut FakeTerminal) -> String {
    draw_and_sync_at(app, terminal, 30)
}

fn draw_and_sync_at(app: &mut App, terminal: &mut FakeTerminal, height: u16) -> String {
    draw_frame(app, 106, height);
    let mut out = Vec::new();
    emit_new_thumbnails_to(app, &mut out).unwrap();
    terminal.feed(&out);
    text(&out)
}

fn icon_app(count: usize) -> App {
    let mut app = grid_app(count);
    app.grid_icons.set_color(Some(WHITE));
    app
}

fn placements_of(terminal: &FakeTerminal, icon: Icon) -> Vec<u32> {
    let mut ids: Vec<u32> = terminal
        .placements
        .iter()
        .filter(|placement| image_ids(icon).contains(&placement.id))
        .filter_map(|placement| placement.number)
        .collect();
    ids.sort_unstable();
    ids
}

#[test]
fn one_image_serves_every_cell() {
    let mut app = icon_app(3);
    let mut terminal = FakeTerminal::new();

    let out = draw_and_sync(&mut app, &mut terminal);

    assert_eq!(out.matches("a=T,").count(), 1, "one transmit: {out:?}");
    assert_eq!(terminal.stored_ids(), vec![first_id(Icon::Loading)]);
    assert_eq!(placements_of(&terminal, Icon::Loading), vec![1, 2, 3]);
    assert_eq!(terminal.synchronized_depth, 0);
    assert!(terminal.black_cells.is_empty());
    let first = &terminal.placements[0];
    // 6 rows of 16 px give an icon of 2 rows. 32 px are 4 columns of 8 px.
    assert_eq!(first.cell_box, Some((4, 2)));
}

#[test]
fn unchanged_draw_writes_nothing() {
    let mut app = icon_app(3);
    let mut terminal = FakeTerminal::new();
    draw_and_sync(&mut app, &mut terminal);

    draw_frame(&mut app, 106, 30);
    sync_grid_icons(&mut app, &mut Vec::new()).unwrap();

    assert_eq!(
        text(&app.graphics_out.take_bytes()),
        "",
        "the sync skips a draw without a change"
    );
}

#[test]
fn thumbnail_removes_only_its_icon() {
    let mut app = icon_app(3);
    let mut terminal = FakeTerminal::new();
    draw_and_sync(&mut app, &mut terminal);

    app.thumb_cache.insert(1, sharp_thumbnail(160, 96));
    let out = draw_and_sync(&mut app, &mut terminal);

    assert!(out.contains("a=d,d=i,i="), "{out:?}");
    assert_eq!(
        out.matches("a=T,").count(),
        1,
        "the thumbnail goes out, and the icon image stays: {out:?}"
    );
    assert_eq!(placements_of(&terminal, Icon::Loading), vec![1, 3]);
}

#[test]
fn rows_of_two_heights_keep_all_icons() {
    let mut app = folder_app(&["..", "a", "b", "c", "d", "e", "f", "g", "h", "i"], &[]);
    app.grid_icons.set_color(Some(WHITE));
    app.gallery.zoom_rows = 3;
    // The first grid rows get the spare rows. Find a height with two icon sizes.
    let height = (20..80)
        .find(|&height| {
            draw_frame(&mut app, 106, height);
            let rows: std::collections::HashSet<u16> = app
                .grid_icons
                .wanted
                .iter()
                .map(|cell| cell.area.height)
                .collect();
            rows.len() > 1
        })
        .expect("a height with two icon sizes");
    let mut terminal = FakeTerminal::new();

    draw_and_sync_at(&mut app, &mut terminal, height);
    draw_frame(&mut app, 106, height);

    assert_eq!(terminal.placements.len(), app.grid_icons.wanted.len());
    assert!(terminal.black_cells.is_empty());
    assert!(app.grid_icons.in_sync(), "the next draw writes nothing");
    let sizes: std::collections::HashSet<_> = app
        .grid_icons
        .wanted
        .iter()
        .map(|cell| (cell.icon, cell.area.height))
        .collect();
    assert_eq!(
        terminal.stored_ids().len(),
        sizes.len(),
        "one image per size"
    );
}

#[test]
fn delete_all_sends_the_image_again() {
    let mut app = icon_app(2);
    let mut terminal = FakeTerminal::new();
    draw_and_sync(&mut app, &mut terminal);

    let mut out = Vec::new();
    app.graphics_delete_all_to(&mut out).unwrap();
    terminal.feed(&out);
    let out = draw_and_sync(&mut app, &mut terminal);

    assert_eq!(out.matches("a=T,").count(), 1, "{out:?}");
    assert_eq!(placements_of(&terminal, Icon::Loading), vec![1, 2]);
    assert!(terminal.black_cells.is_empty());
}

#[test]
fn new_size_replaces_the_image() {
    let mut app = icon_app(2);
    let mut terminal = FakeTerminal::new();
    draw_and_sync(&mut app, &mut terminal);

    // 2 rows give cells of 13 rows and icons of 4 rows.
    app.gallery.zoom_rows = 2;
    let out = draw_and_sync(&mut app, &mut terminal);

    assert_eq!(out.matches("a=T,").count(), 1, "{out:?}");
    assert_eq!(placements_of(&terminal, Icon::Loading), vec![1, 2]);
    assert!(
        terminal
            .placements
            .iter()
            .all(|placement| placement.cell_box.is_some_and(|(_, rows)| rows > 2)),
        "{:?}",
        terminal.placements
    );
}

#[test]
fn help_and_other_views_take_the_icons_away() {
    // The help deletes the pictures only without a terminal ground.
    let _ground = tuilibr::frame::test_ground(None);
    let mut app = icon_app(2);
    let mut terminal = FakeTerminal::new();
    draw_and_sync(&mut app, &mut terminal);

    app.help_visible = true;
    draw_and_sync(&mut app, &mut terminal);
    assert!(terminal.placements.is_empty());

    app.help_visible = false;
    draw_and_sync(&mut app, &mut terminal);
    assert_eq!(placements_of(&terminal, Icon::Loading), vec![1, 2]);

    app.mode = crate::app::ViewMode::Fullscreen;
    draw_and_sync(&mut app, &mut terminal);
    assert!(terminal.placements.is_empty());
}

#[test]
fn folders_get_their_icons() {
    let mut app = folder_app(&["..", "a", "b"], &["x.jpg"]);
    app.grid_icons.set_color(Some(WHITE));
    let mut terminal = FakeTerminal::new();

    draw_and_sync(&mut app, &mut terminal);

    assert_eq!(placements_of(&terminal, Icon::Parent).len(), 1);
    assert_eq!(placements_of(&terminal, Icon::Folder).len(), 2);
    assert_eq!(placements_of(&terminal, Icon::Loading).len(), 1);
}

#[test]
fn without_color_icons_stay_text() {
    let mut app = grid_app(2);
    let mut terminal = FakeTerminal::new();

    let out = draw_and_sync(&mut app, &mut terminal);

    assert!(app.grid_icons.wanted.is_empty());
    assert!(!out.contains("\x1b_G"), "{out:?}");
}

/// A new `Icon` variant must go into this match and into `Icon::ALL`, as the last variant.
#[test]
fn icon_all_names_every_variant_in_order() {
    let order = |icon| match icon {
        Icon::Loading => 0,
        Icon::Video => 1,
        Icon::Folder => 2,
        Icon::Parent => 3,
    };
    let orders: Vec<usize> = Icon::ALL.into_iter().map(order).collect();
    assert_eq!(orders, [0, 1, 2, 3]);
}

#[test]
fn icon_ids_sit_below_the_loops() {
    let ids: Vec<u32> = Icon::ALL.into_iter().flat_map(image_ids).collect();
    assert_eq!(ids.len(), 16);
    assert!(
        ids.iter()
            .all(|id| (ICON_ID_BASE..LOOP_ID_BASE).contains(id))
    );
    let mut unique = ids.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), ids.len(), "no id twice");
}

#[test]
fn a_waiting_icon_comes_back_as_its_cell() {
    let mut app = icon_app(3);
    // Two thumbnails of 2 MB fill the pass, and the icon of cell 2 waits.
    for index in 0..2 {
        let picture = tuilibr::pictures::jobs::thumbnail_cache::GridPicture {
            image: image::RgbaImage::new(1024, 512),
            cells: (20, 6),
        };
        app.thumb_cache.insert(index, picture);
    }
    draw_frame(&mut app, 106, 30);
    let mut out = Vec::new();
    let waiting = emit_new_thumbnails_to(&mut app, &mut out).unwrap();
    assert_eq!(waiting, vec![2], "{}", text(&out));
    assert!(!text(&out).contains(&format!(",i={},", first_id(Icon::Loading))));
    assert!(
        app.grid_icons.in_sync(),
        "the next pass writes the icon, not a second pass now"
    );

    let mut pending = waiting;
    draw_frame(&mut app, 106, 30);
    sync_grid_icons(&mut app, &mut pending).unwrap();
    assert!(
        app.graphics_out.take_bytes().is_empty(),
        "a waiting picture brings the next pass, so the icons write nothing now"
    );
    let mut out = Vec::new();
    assert!(
        emit_new_thumbnails_to(&mut app, &mut out)
            .unwrap()
            .is_empty()
    );
    assert!(text(&out).contains(&format!(",i={},p=1,", first_id(Icon::Loading))));
}

/// More sizes of one icon than its image ids: the last size takes the first id and names it in
/// `replaced`. Above `MAX_RENDERED` sizes, the cache of renders starts again.
#[test]
fn more_sizes_than_ids_reuse_an_id() {
    let mut icons = GridIcons::default();
    icons.set_color(Some(WHITE));
    let cells = |count: u16| {
        (0..count)
            .map(|index| IconCell {
                cell: usize::from(index),
                icon: Icon::Loading,
                area: ratatui::layout::Rect::new(0, 0, index + 1, 2),
            })
            .collect::<Vec<_>>()
    };
    icons.wanted = cells(5);
    let mut replaced = Vec::new();
    let places = icons.resolve((8, 16), &mut replaced);
    assert_eq!(places.len(), 5);
    assert_eq!(replaced, vec![first_id(Icon::Loading)]);

    icons.wanted = cells(70);
    icons.resolve((8, 16), &mut Vec::new());
    assert!(
        icons.rendered.len() <= MAX_RENDERED,
        "{}",
        icons.rendered.len()
    );
}
