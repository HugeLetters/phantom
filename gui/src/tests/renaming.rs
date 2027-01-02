//! Rename… (#331), driven as a person would against the fake: the row menu's item, offered for
//! one torrent only, turns the details pane's header name into a field, as wide as the name may be; Return or a click away
//! renames, Escape cancels; a name a file can't have keeps it open, said in a tooltip under it;
//! what the service refuses, in the status bar; ⌘Z renames it back.

use proto::{File, Priority, TorrentCommand, TorrentId};
use rune::{Key, KeyEvent, Mods};

use super::*;

const RENAME: &str = "Rename…";

/// The album (torrent 1, a folder of three files) and torrent 2, one file, `Movie.mkv`.
fn with_a_movie() -> MemoryService {
    let movie = File {
        original: None,
        index: 0,
        path: "Movie.mkv".into(),
        size_bytes: 700 * MIB,
        progress_bytes: Some(0),
        priority: Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    };
    MemoryService::new()
        .with_torrents(vec![torrent(0, "a"), torrent(1, "Album"), torrent(2, "Movie.mkv")])
        .with_files(1, with_an_album_files())
        .with_files(2, vec![movie])
}

fn with_an_album_files() -> Vec<File> {
    let file = |index, path: &str| File {
        original: None,
        index,
        path: path.into(),
        size_bytes: 100 * MIB,
        progress_bytes: Some(0),
        priority: Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    };
    vec![file(0, "01 Intro.flac"), file(1, "02 Song.flac"), file(2, "Cover/front.jpg")]
}

fn enter(rt: &mut Runtime<Phantom>) {
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(rt);
}

fn escape(rt: &mut Runtime<Phantom>) {
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(rt);
}

/// Opens torrent `id`'s field from its row menu, its details in first (as a person's selecting
/// the row brings them).
fn open_field(rt: &mut Runtime<Phantom>, id: TorrentId) {
    tap(rt, &format!("rows/{id}"));
    settle(rt);
    row_pick(rt, id, RENAME);
}

fn renames_sent(service: &crate::service::Probe) -> Vec<(Vec<TorrentId>, TorrentCommand)> {
    service.commands().into_iter().filter(|(_, c)| matches!(c, TorrentCommand::Rename { .. })).collect()
}

/// With one torrent selected the row menu has Rename…, with Move to…; with several it isn't
/// there at all, as Move to… isn't.
#[test]
fn rename_is_offered_for_one_torrent_only() {
    let mut rt = app(with_a_movie());
    tap(&mut rt, "rows/1");
    assert!(row_menu(&mut rt, 1).iter().any(|l| l == RENAME), "one torrent: offered");
    rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Default::default() } });
    settle(&mut rt);
    let menu = row_menu(&mut rt, 1);
    assert!(!menu.iter().any(|l| l == RENAME), "several: not offered: {menu:?}");
}

/// What torrent `id`'s row menu offers, opened on its `column` cell (Name's may not be there).
fn row_menu_at(rt: &mut Runtime<Phantom>, id: TorrentId, column: crate::model::layout::Column) -> Vec<String> {
    let (x, y) = rt.find(&format!("rows/{id}/{}", column.id())).expect("the cell");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt);
    let menu = drawn_menu(rt, "row-menu").expect("a row menu").into_iter().flatten().collect();
    escape(rt);
    menu
}

/// Whether the field is in the details pane's header.
fn in_header(rt: &Runtime<Phantom>) -> bool {
    let elements = rt.elements();
    let Some(header) = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some("details-header")) else { return false };
    let inside = format!("{}/", header.path);
    elements.iter().any(|e| !e.exiting && e.key.as_deref() == Some("rename-field") && e.path.starts_with(&inside))
}

/// Where every keyed element of the details pane is, but the name's own and the bar of a file's
/// progress (which grows by itself), and where the name's text starts.
fn pane_layout(rt: &Runtime<Phantom>, name: &str) -> (Vec<(String, [f32; 4])>, [f32; 2]) {
    let elements = rt.elements();
    let pane = elements.iter().find(|e| e.key.as_deref() == Some("details")).expect("the pane").path.clone();
    let name_at = ["details-name", "details-name-room"]
        .into_iter()
        .find_map(|key| elements.iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting))
        .expect("the name or its field")
        .path
        .clone();
    let rest = elements.iter().filter(|e| !e.exiting && e.path.starts_with(&pane) && !e.path.starts_with(&name_at));
    let rest =
        rest.filter(|e| e.key.as_deref().is_some_and(|k| k != "fill")).map(|e| (e.key.clone().unwrap_or_default(), e.rect)).collect();
    // Open, the text is the field's own: the title under it is undrawn.
    let text_at = elements.iter().find(|e| e.key.as_deref() == Some("rename-field") && !e.exiting).map_or(name_at, |e| e.path.clone());
    let text = elements
        .iter()
        .find(|e| !e.exiting && e.path.starts_with(&text_at) && [&e.text, &e.label].iter().any(|t| t.as_deref() == Some(name)))
        .expect("the name's text");
    (rest, [text.rect[0], text.rect[1]])
}

/// Opening the field moves nothing (#87): the name's text is at the same x and y as the title it
/// replaces, and every other element of the pane, the header's height included, is where it was; and
/// closing it puts the title back as it was. At the window's usual size and its smallest, in every
/// style, each starting its field's text where it says (ADR 0016).
#[test]
fn opening_the_field_moves_nothing() {
    for (style, at) in super::wired::every_style().flat_map(|style| [(960.0, 600.0), (640.0, 320.0)].map(|at| (style, at))) {
        let size = (style.id(), at);
        let mut rt = super::wired::in_style_with(style, with_a_movie());
        rt.set_viewport(at, 2.0);
        // The pane is there at once: what a style draws over it as it opens is no part of it.
        rt.set_system_reduced_motion(true);
        tap(&mut rt, "rows/1");
        for _ in 0..3 {
            settle(&mut rt);
        }
        rt.set_system_reduced_motion(false);
        let closed = pane_layout(&rt, "Album");
        assert!(!in_header(&rt));
        row_pick(&mut rt, 1, RENAME);
        for _ in 0..3 {
            settle(&mut rt);
        }
        assert!(in_header(&rt), "{size:?}: open");
        let (field, side) =
            (generated::rect_of(&rt, "rename-over").expect("the box"), generated::rect_of(&rt, "details-side").expect("the size"));
        // Its edge may touch the size's first letter, by the caret's room (2 pt) and a rounding.
        assert!(field[0] + field[2] <= side[0] + 2.5, "{size:?}: the box covers none of the size: {field:?}, {side:?}");
        // The style's frame around the box (its `field_margin`) is inside the header, isn't cut by
        // the pane's edge and covers neither the size nor the path's line (ADR 0016).
        let m = crate::style::ThemeHalf::defaults(style).build().spacing.field_margin;
        let frame = [field[0] - m.left, field[1] - m.top, field[0] + field[2] + m.right, field[1] + field[3] + m.bottom];
        let header = generated::rect_of(&rt, "details-header").expect("the header");
        let at = format!("{size:?}: frame {frame:?}, header {header:?}");
        assert!(frame[0] >= header[0] - 0.5 && frame[1] >= header[1] - 0.5, "{at}");
        assert!(frame[3] <= header[1] + header[3] + 0.5, "{at}");
        assert!(frame[2] <= side[0] + 2.5, "{at}, size {side:?}");
        // Phantom's box, which draws nothing past itself, has always reached into the path line's
        // empty room over its text. The path's text box is 19.5 points in its 18-point line. In the
        // one-line header the path is beside the name, not under it.
        if let Some(path) = generated::rect_of(&rt, "details-location").filter(|p| m.bottom > 0.0 && p[1] > field[1] + field[3] / 2.0) {
            assert!(frame[3] <= path[1] + 1.0, "{at}, path {path:?}");
        }
        let open = pane_layout(&rt, "Album");
        assert_eq!(open.1, closed.1, "{size:?}: the name's text");
        assert!(open.0 == closed.0, "{size:?}: the pane's other elements, open: {:?}", moved(&closed.0, &open.0));
        escape(&mut rt);
        for _ in 0..3 {
            settle(&mut rt);
        }
        let back = pane_layout(&rt, "Album");
        assert!(back == closed, "{size:?}: closed again");
    }
}

/// The elements of `b` that aren't where `a` has them.
fn moved(a: &[(String, [f32; 4])], b: &[(String, [f32; 4])]) -> Vec<(String, [f32; 4], Option<[f32; 4]>)> {
    b.iter().filter(|e| !a.contains(e)).map(|(k, r)| (k.clone(), *r, a.iter().find(|(key, _)| key == k).map(|(_, r)| *r))).collect()
}

/// Rename… opens the field in the details pane's header, so it's offered whenever the pane shows
/// one torrent, whether or not the list shows its Name column: hidden by the columns menu, or
/// dropped by a narrow window (ADR 0013).
#[test]
fn rename_opens_in_the_header_with_the_name_column_hidden_or_dropped() {
    use crate::model::layout::Column;
    let mut rt = app(with_a_movie());
    rt.update(|s, _| {
        s.prefs.kept.hidden.insert(Column::Name);
    });
    settle(&mut rt);
    tap(&mut rt, "rows/1");
    let menu = row_menu_at(&mut rt, 1, Column::Progress);
    assert!(menu.iter().any(|l| l == RENAME), "Name hidden: offered: {menu:?}");
    let (x, y) = rt.find("rows/1/progress").expect("the cell");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    pick_choice(&mut rt, "row-menu", RENAME);
    settle(&mut rt);
    assert_eq!(rt.state.rename.id, Some(1));
    assert!(in_header(&rt), "the field is the header's name");
    assert!(rt.elements().iter().any(|e| e.focused && e.path.contains("rename-field")), "focused");
    escape(&mut rt);

    rt.update(|s, _| {
        s.prefs.kept.hidden.remove(&Column::Name);
        let order = [Column::Progress, Column::Status, Column::Size, Column::Down, Column::Up, Column::Peers, Column::Eta, Column::Name];
        s.prefs.kept.order = crate::model::layout::ColumnOrder::try_from(order.to_vec()).unwrap();
    });
    rt.set_viewport((640.0, 540.0), 2.0);
    for _ in 0..3 {
        settle(&mut rt);
    }
    assert!(rt.find("rows/1/name").is_none(), "Name dropped by the narrow window");
    let menu = row_menu_at(&mut rt, 1, Column::Progress);
    assert!(menu.iter().any(|l| l == RENAME), "Name dropped: offered: {menu:?}");
}

/// Rename… turns the header's name into a field with the name, focused: of a torrent of one file the
/// part before its extension selected, as Finder selects a file's; of a folder, all of it.
#[test]
fn the_field_opens_with_the_name_and_the_part_before_the_extension_selected() {
    let mut rt = app(with_a_movie());
    for (id, name, selected) in [(2, "Movie.mkv", "Movie"), (1, "Album", "Album")] {
        open_field(&mut rt, id);
        let r = &rt.state.rename;
        assert_eq!((r.id, r.field.text.as_str()), (Some(id), name));
        assert_eq!(&r.field.text[r.field.anchor.min(r.field.focus)..r.field.anchor.max(r.field.focus)], selected, "{name}");
        assert!(r.field.focused && in_header(&rt), "{name}: drawn in the header, focused");
        escape(&mut rt);
    }
}

/// Typing over the selection and Return renames it: the row shows the new name (the extension
/// kept), so do search and sort, and its details its info's own as the original; the status bar
/// says it's renamed, with an Undo. ⌘Z renames it back, and the original name leaves the pane.
#[test]
fn return_renames_it_and_undo_renames_it_back() {
    let mut rt = app(with_a_movie());
    open_field(&mut rt, 2);
    rt.paste("Film");
    enter(&mut rt);
    assert!(rt.state.rename.id.is_none() && rt.find("rename-field").is_none(), "the field closes");
    assert_eq!(find_torrent(&rt, 2).display_name(), "Film.mkv");
    assert!(texts(&rt, "rows/2/name").contains(&"Film.mkv".to_owned()), "the row");
    assert!(texts(&rt, "details-name").contains(&"Film.mkv".to_owned()), "the header");
    tap(&mut rt, "rows/2");
    assert_eq!(name_hover(&rt).as_deref(), Some("Movie.mkv"), "the details pane's name, on hover: the original alone (#33)");
    assert_eq!(notice(&rt), Some("Renamed"));
    sort(&mut rt.state.torrents, "name", SortDir::Ascending);
    let names: Vec<&str> = rt.state.torrents.iter().map(|t| t.display_name()).collect();
    assert_eq!(names, ["a", "Album", "Film.mkv"], "sorted by its new name");

    shortcut(&mut rt, InApp::Undo);
    settle(&mut rt);
    assert_eq!(find_torrent(&rt, 2).display_name(), "Movie.mkv");
    assert_eq!(name_hover(&rt), None, "no original name once it's its own again");
}

/// What the details pane's name says on hover: its original name, when a Rename gave it another.
fn name_hover(rt: &Runtime<Phantom>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some("details-name")).and_then(|e| e.help)
}

/// Escape cancels: the name stays, nothing is sent.
#[test]
fn escape_cancels() {
    let probe;
    let mut rt = {
        let service = with_a_movie();
        probe = service.probe();
        app(service)
    };
    open_field(&mut rt, 1);
    rt.paste("Other");
    escape(&mut rt);
    assert!(rt.state.rename.id.is_none() && rt.find("rename-field").is_none(), "Escape");
    assert_eq!(find_torrent(&rt, 1).display_name(), "Album");
    assert!(renames_sent(&probe).is_empty(), "nothing sent");
}

/// A click away renames, as Return does (Finder's way): the field closes, the row and the header
/// show the new name.
#[test]
fn a_click_away_renames() {
    let probe;
    let mut rt = {
        let service = with_a_movie();
        probe = service.probe();
        app(service)
    };
    open_field(&mut rt, 1);
    rt.paste("Other");
    settle(&mut rt);
    tap(&mut rt, "magnet-field");
    settle(&mut rt);
    assert!(rt.state.rename.id.is_none() && rt.find("rename-field").is_none(), "the field closes");
    assert_eq!(renames_sent(&probe).len(), 1, "renamed");
    assert_eq!(find_torrent(&rt, 1).display_name(), "Other");
    assert!(texts(&rt, "rows/1/name").contains(&"Other".to_owned()), "the row");
    assert!(texts(&rt, "details-name").contains(&"Other".to_owned()), "the header");
}

/// A click on another row, with the field open, renames the torrent whose field it is, not the
/// row clicked: the click takes the focus from the field (that renames), then the pane shows the
/// other torrent.
#[test]
fn a_click_on_another_row_renames_the_torrent_of_the_field_only() {
    let probe;
    let mut rt = {
        let service = with_a_movie();
        probe = service.probe();
        app(service)
    };
    open_field(&mut rt, 1);
    rt.paste("Other");
    settle(&mut rt);
    tap(&mut rt, "rows/2");
    settle(&mut rt);
    let sent: Vec<Vec<TorrentId>> = renames_sent(&probe).into_iter().map(|(ids, _)| ids).collect();
    assert_eq!(sent, [vec![1]], "only the album");
    assert_eq!(find_torrent(&rt, 1).display_name(), "Other");
    assert_eq!(find_torrent(&rt, 2).display_name(), "Movie.mkv", "the row clicked keeps its name");
}

/// The pane showing another torrent while the field keeps its focus (the selection changed under
/// it) cancels the rename, as Escape does: nothing is sent.
#[test]
fn the_pane_showing_another_torrent_cancels_the_open_field() {
    let probe;
    let mut rt = {
        let service = with_a_movie();
        probe = service.probe();
        app(service)
    };
    open_field(&mut rt, 1);
    rt.paste("Other");
    settle(&mut rt);
    rt.update(|s, _| crate::model::select_for_menu(&mut *s.service, &mut s.table, &s.torrents, &mut s.pane, 2));
    settle(&mut rt);
    assert!(rt.state.rename.id.is_none() && rt.find("rename-field").is_none(), "the field closes");
    assert!(renames_sent(&probe).is_empty(), "nothing is sent");
    assert_eq!(find_torrent(&rt, 1).display_name(), "Album");
}

/// An add of a link already listed selects its torrent: the pane leaves the open field (the
/// rename is cancelled, as ever), and the focus goes to the list, not nowhere (#364).
#[test]
fn an_add_that_switches_the_pane_from_the_open_field_leaves_the_focus_on_the_list() {
    let mut rt = app(with_a_movie());
    open_field(&mut rt, 1);
    assert!(rt.elements().iter().any(|e| e.focused && e.path.contains("rename-field")), "the field has the focus");
    let link = crate::service::AddRequest::link(&format!("magnet:?xt=urn:btih:{:040x}", 2)).expect("a link");
    rt.update(|s, _| crate::model::add(s, vec![link], Vec::new()));
    settle(&mut rt);
    assert!(rt.state.rename.id.is_none() && rt.find("rename-field").is_none(), "the field closes");
    let focused: Vec<String> = rt.elements().into_iter().filter(|e| e.focused && !e.exiting).map(|e| e.path).collect();
    assert!(focused.iter().all(|p| p.split('/').any(|part| part == "table")) && focused.len() == 1, "the list has the focus: {focused:?}");
}

/// A name a file can't have, with a click away: the field stays open, focused, with what was
/// typed, and the tooltip under it says why until the next keystroke. Nothing is sent.
#[test]
fn a_refused_name_keeps_the_field_open_after_a_click_away() {
    let probe;
    let mut rt = {
        let service = with_a_movie();
        probe = service.probe();
        app(service)
    };
    open_field(&mut rt, 1);
    rt.paste("AC/DC");
    settle(&mut rt);
    tap(&mut rt, "magnet-field");
    settle(&mut rt);
    let r = &rt.state.rename;
    assert_eq!((r.id, r.field.text.as_str(), r.field.focused), (Some(1), "AC/DC", true), "open, focused, as typed");
    assert_eq!(texts(&rt, "rename-note-content"), ["A name can't contain “/”"]);
    assert!(rt.find("rename-note-icon").is_some(), "the error icon before the text");
    rt.paste("x");
    settle(&mut rt);
    assert!(texts(&rt, "rename-note-content").is_empty(), "gone on the next keystroke");
    assert!(renames_sent(&probe).is_empty());
}

/// The field is as wide as the header's name may be (all the header's text room but the size and the
/// gap before it), for a long name (which scrolls inside it) as for a short one; its text
/// starts where the name's did. Escape shows the name again.
#[test]
fn the_field_is_the_header_names_width() {
    let long = "ubuntu-24.04.3-desktop-amd64 (with a long description of the build).iso";
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "a"), torrent(1, long)]));
    for id in [1, 0] {
        tap(&mut rt, &format!("rows/{id}"));
        settle(&mut rt);
        let name = super::generated::rect_of(&rt, "details-name").expect("the name");
        let header = super::generated::rect_of(&rt, "details-header").expect("the header");
        let side = super::generated::rect_of(&rt, "details-side").expect("the size");
        open_field(&mut rt, id);
        let field = super::generated::rect_of(&rt, "rename-over").expect("the field");
        let sp = crate::style::phantom::spacing();
        let cap = header[2] - 2.0 * sp.s5 - side[2] - sp.s7;
        let inset = sp.field_text;
        let text_x = field[0] + inset;
        assert!((text_x - name[0]).abs() <= 1.0, "torrent {id}: its text where the name was: {text_x} by {}", name[0]);
        assert!((field[2] - inset - cap).abs() <= 1.0, "torrent {id}: the name's width: {field:?}, {cap}");
        assert!(field[0] + field[2] <= side[0], "torrent {id}: before the size: {field:?}, {side:?}");
        assert!(in_header(&rt));
        escape(&mut rt);
        assert!(rt.find("rename-field").is_none() && rt.find("details-name").is_some(), "torrent {id}: the name again");
    }
}

/// A name a file can't have: Return keeps the field open with what was typed, and a note under it
/// says why, in Phantom's words, until the text changes. Nothing is sent.
#[test]
fn a_name_a_file_cant_have_is_said_under_the_field() {
    let probe;
    let mut rt = {
        let service = with_a_movie();
        probe = service.probe();
        app(service)
    };
    open_field(&mut rt, 1);
    for (typed, why) in [
        ("AC/DC", "A name can't contain “/”"),
        ("Live: 1999", "A name can't contain “:”"),
        ("..", "A name can't be “.” or “..”"),
        ("  ", "A name can't be empty"),
    ] {
        rt.update(|s, _| {
            s.rename.field = rune::TextEdit::new(typed);
            s.rename.field.focused = true;
        });
        settle(&mut rt);
        enter(&mut rt);
        assert_eq!(rt.state.rename.field.text, typed, "kept as typed");
        assert_eq!(texts(&rt, "rename-note-content"), [why], "{typed:?}");
    }
    rt.paste("x");
    settle(&mut rt);
    assert!(texts(&rt, "rename-note-content").is_empty(), "the note goes once the text changes");
    assert!(rt.state.rename.id.is_some() && renames_sent(&probe).is_empty());
}

/// Each Rename sent: the name, and the clash dialog's answer sent with it.
fn answers_sent(service: &crate::service::Probe) -> Vec<(String, Option<proto::Clash>)> {
    let renames = renames_sent(service).into_iter().filter_map(|(_, c)| match c {
        TorrentCommand::Rename { name, clash } => Some((name.to_string(), clash.map(|a| a.rest))),
        _ => None,
    });
    renames.collect()
}

/// The clash dialog's title, while it's drawn.
fn dialog_title(rt: &Runtime<Phantom>) -> Option<String> {
    crate::model::moving::shown(&rt.state)?;
    texts(rt, "clash-title").into_iter().next()
}

/// Something of the person's at the new name (Q2 of ADR 0015's step 5): the Rename brings Move's
/// clash dialog, asking about the new name, with its choices; nothing is told in the status bar.
/// Use existing and Replace each send the Rename again with that answer, and it's renamed; Cancel
/// sends nothing more, and it keeps its name.
#[test]
fn a_name_taken_asks_the_clash_dialog_and_each_answer_does_as_it_says() {
    let taken = std::path::Path::new(crate::service::DOWNLOADS).join("Live");
    for (key, choice) in [("use-existing", Some(proto::Clash::UseExisting)), ("replace", Some(proto::Clash::Replace)), ("cancel", None)] {
        let service = with_a_movie().taken_on_disk(&taken);
        let probe = service.probe();
        let mut rt = app(service);
        open_field(&mut rt, 1);
        rt.paste("Live");
        enter(&mut rt);
        wait(&mut rt, 0.5);
        assert_eq!(dialog_title(&rt).as_deref(), Some("Live is already in Downloads"), "{key}");
        let buttons = super::moving::buttons(&rt);
        assert_eq!(buttons, ["clash-cancel", "clash-rename", "clash-replace", "clash-use-existing"], "Move's choices");
        assert!(rt.state.bar.entries().is_empty(), "{key}: no notice: the dialog asks");
        match choice {
            Some(choice) => super::moving::answer(&mut rt, choice),
            None => tap(&mut rt, "clash-cancel"),
        }
        wait(&mut rt, 0.5);
        assert!(rt.state.moving.dialog().is_none(), "{key}: answered");
        let first = ("Live".to_owned(), None);
        match choice {
            Some(choice) => {
                assert_eq!(answers_sent(&probe), [first, ("Live".to_owned(), Some(choice))], "{key}");
                assert_eq!(find_torrent(&rt, 1).display_name(), "Live", "{key}");
            }
            None => {
                assert_eq!(answers_sent(&probe), [first], "Cancel sends nothing more");
                assert_eq!(find_torrent(&rt, 1).display_name(), "Album", "it keeps its name");
                assert!(rt.state.bar.entries().is_empty(), "nothing to tell");
            }
        }
    }
}

/// A Rename's clash dialog asks about the file at the new name, its Rename… holding a free name for it:
/// that name is sent with the answer, and it's renamed so; the field's button is Rename.
#[test]
fn a_renames_clash_dialog_renames_to_another_name() {
    let taken = std::path::Path::new(crate::service::DOWNLOADS).join("Film.mkv");
    let service = with_a_movie().taken_on_disk(&taken);
    let probe = service.probe();
    let mut rt = app(service);
    open_field(&mut rt, 2);
    rt.paste("Film");
    enter(&mut rt);
    wait(&mut rt, 0.5);
    tap(&mut rt, "clash-rename");
    settle(&mut rt);
    let field = rt.state.moving.dialog().and_then(|c| c.renaming.as_ref()).map(|n| n.field.text.clone());
    assert_eq!(field.as_deref(), Some("Film (2).mkv"), "a free name");
    assert_eq!(texts(&rt, "clash-move"), ["Rename"]);
    enter(&mut rt);
    wait(&mut rt, 0.5);
    assert!(rt.state.moving.dialog().is_none());
    assert_eq!(
        answers_sent(&probe),
        [("Film.mkv".to_owned(), None), ("Film.mkv".to_owned(), Some(proto::Clash::Rename))],
        "the check, then the answer"
    );
    assert_eq!(find_torrent(&rt, 2).display_name(), "Film (2).mkv");
}

/// ⌘Z with something at the old name by then: refused, and the torrent keeps its new name; the
/// Rename's notice stays, its Undo off, saying why (as any refused undo's).
#[test]
fn an_undo_with_something_at_the_old_name_is_refused() {
    let old = proto::platform::native(crate::service::DOWNLOADS).join("Album");
    let mut rt = app(with_a_movie().taken_on_disk(&old));
    open_field(&mut rt, 1);
    rt.paste("Live");
    enter(&mut rt);
    assert_eq!(find_torrent(&rt, 1).display_name(), "Live");
    shortcut(&mut rt, InApp::Undo);
    settle(&mut rt);
    assert_eq!(find_torrent(&rt, 1).display_name(), "Live", "not renamed back");
    let renamed = rt.state.bar.entries().iter().find(|e| e.notice.short == "Renamed").expect("its notice stays").id;
    super::generated::show_notice(&mut rt, renamed);
    tap(&mut rt, "notice-action");
    let why = rt.state.why_off_note.as_ref().map(ToString::to_string).expect("its Undo is off and says why");
    assert_eq!(why, format!("Couldn't be undone: something else is at {} now", old.display()));
}
