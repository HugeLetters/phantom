//! The App icon's sheet from the keyboard (#1368), the Style dropdown's list (#1367), and no Rune
//! ring on a tile Phantom Thieves marks itself (#1369).

use super::*;

/// The key of the focused App icon tile: the last part of the focused element's path.
fn focused(d: &Desk) -> String {
    let path = super::super::focus_path(&d.settings).unwrap_or_default();
    path.rsplit('/').next().unwrap_or_default().to_owned()
}

fn hit(d: &mut Desk, key: Key) {
    d.settings.key(KeyEvent { key, mods: Mods::default() });
    d.settle();
}

/// Settings at Appearance, the designed pair `pair` in use, Choose… pressed with Space.
fn chooser_from_keyboard(pair: usize, width: f32, height: f32) -> Desk {
    let mut d = appearance_tab();
    d.settings.set_viewport((width, height), 2.0);
    d.settings.state.app_icon.choice = Some(manifest().pairs()[pair].icons());
    d.settle();
    blur_front(&mut d);
    tab_to(&mut d, "app-icon-choose");
    hit(&mut d, Key::Text(" ".into()));
    d
}

#[test]
fn the_chooser_opened_from_the_keyboard_starts_on_the_icon_in_use() {
    let d = chooser_from_keyboard(3, 600.0, 900.0);
    assert_eq!(focused(&d), "icon-pair-3");
}

#[test]
fn arrows_move_between_the_choosers_tiles_and_pick_nothing() {
    let mut d = chooser_from_keyboard(0, 600.0, 900.0);
    let pairs = manifest().pairs().len();
    assert_eq!(pairs % 2, 0, "the test expects full rows of pairs");
    let was = d.settings.state.app_icon.choice.clone();
    let walk = |d: &mut Desk, key: Key, to: &str| {
        hit(d, key.clone());
        assert_eq!(focused(d), to, "{key:?}");
    };
    walk(&mut d, Key::Left, "icon-pair-0");
    walk(&mut d, Key::Up, "icon-pair-0");
    walk(&mut d, Key::Right, "icon-pair-1");
    walk(&mut d, Key::Right, "icon-pair-1");
    walk(&mut d, Key::Down, "icon-pair-3");
    walk(&mut d, Key::Left, "icon-pair-2");
    for i in (4..pairs).step_by(2) {
        walk(&mut d, Key::Down, &format!("icon-pair-{i}"));
    }
    // Into the next section, in the same column, and back.
    walk(&mut d, Key::Down, "icon-follow");
    walk(&mut d, Key::Up, &format!("icon-pair-{}", pairs - 2));
    walk(&mut d, Key::Right, &format!("icon-pair-{}", pairs - 1));
    walk(&mut d, Key::Down, &format!("icon-{}", manifest().icons()[0].id));
    walk(&mut d, Key::Left, "icon-follow");
    assert_eq!(d.settings.state.app_icon.choice, was, "moving picks nothing");
}

#[test]
fn return_and_space_pick_the_focused_tile_and_escape_closes() {
    for pick in [Key::Enter, Key::Text(" ".into())] {
        let mut d = chooser_from_keyboard(0, 600.0, 900.0);
        let open = |d: &Desk| d.settings.state.sheet.as_ref().is_some_and(|s| s.icons().is_some());
        // Return on what's in use changes nothing and doesn't close the sheet.
        hit(&mut d, pick.clone());
        assert!(open(&d), "{pick:?} on the pair in use");
        hit(&mut d, Key::Right);
        hit(&mut d, pick.clone());
        assert_eq!(d.settings.state.app_icon.choice, Some(manifest().pairs()[1].icons()), "{pick:?}");
        assert!(open(&d), "{pick:?} picks, the sheet stays");
        hit(&mut d, Key::Escape);
        assert!(!open(&d), "Escape closes");
    }
}

#[test]
fn the_focused_tile_scrolls_into_view() {
    let mut d = chooser_from_keyboard(0, 480.0, 320.0);
    for _ in 0..40 {
        hit(&mut d, Key::Down);
        d.wait(0.5);
        let e = d.settings.elements().into_iter().find(|e| e.focused && !e.exiting).expect("a tile has the focus");
        assert!(e.visible[3] >= e.rect[3] - 0.5, "{} shows whole: {:?} of {:?}", e.path, e.visible, e.rect);
    }
    hit(&mut d, Key::Right);
    assert_eq!(focused(&d), "icon-add", "down to the last tile");
}

const LONG: &str = "Persona 5: Phantom Thieves";

struct Dropdown(crate::ui::Ui, crate::ui::Locals);

/// The Style dropdown, open, its list holding a long name.
fn dropdown(s: &Dropdown, cx: &mut rune::Cx<Dropdown>) -> rune::El {
    let ui = s.0.in_window(&s.1);
    ui.in_room(cx.window_size());
    let mut layer = Vec::new();
    let button = ui.dropdown(
        "style".into(),
        "Style",
        &["Phantom", LONG],
        1,
        true,
        false,
        |_: &mut Dropdown| {},
        |_: &mut Dropdown| {},
        |_: &mut Dropdown, _| {},
        None,
        false,
        &mut layer,
    );
    ui.root(rune::col().w_full().h_full().items_end().child(button), layer)
}

/// The long name's item in the open list: whether it's drawn cut, what it shows, and its tooltip.
fn long_item(width: f32) -> (bool, String, Option<String>) {
    let look = crate::style::Look::build(&crate::style::ThemeHalf::defaults(crate::style::find("phantom").expect("Phantom")));
    let env = rune::Env { system_dark: true, scale: 2.0 };
    let mut rt = Runtime::new(Dropdown(look.ui, Default::default()), dropdown, (width, 320.0), env);
    for _ in 0..60 {
        rt.frame(FRAME);
    }
    let elements = rt.elements();
    let item =
        elements.iter().find(|e| !e.exiting && (e.role == "menuitemcheckbox" || e.role == "option") && e.label.as_deref() == Some(LONG));
    let item =
        item.unwrap_or_else(|| panic!("{LONG:?} is listed: {:?}", elements.iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>()));
    let below = format!("{}/", item.path);
    let text =
        elements.iter().find(|e| e.path.starts_with(&below) && e.text.as_deref().is_some_and(|t| t.contains('P'))).expect("its text");
    (text.text_cut, text.text.clone().unwrap_or_default(), item.help.clone())
}

/// A dropdown's list is as wide as its longest name needs (#1367).
#[test]
fn a_dropdowns_list_cuts_no_name_while_the_window_has_room() {
    assert_eq!(long_item(640.0), (false, LONG.to_owned(), None));
}

/// Only where the window has no room is a name cut, in the middle, whole on hover (#1367).
#[test]
fn a_name_too_long_for_the_window_is_cut_in_the_middle_and_whole_on_hover() {
    let (cut, shown, help) = long_item(180.0);
    assert!(!cut, "{shown:?} fits as it's drawn");
    assert!(shown.starts_with("Pers") && shown.contains('…') && shown.ends_with("es"), "{shown:?}");
    assert_eq!(help.as_deref(), Some(LONG));
}

/// In Phantom Thieves the keyboard focus on a tile draws the style's mark alone: just above the
/// tile, where the shard never reaches and Rune's ring would, nothing changes (#1369).
#[test]
fn a_focused_tile_in_phantom_thieves_has_no_ring() {
    let mut d = chooser_from_keyboard(0, 600.0, 900.0);
    let thieves = crate::style::begun().iter().copied().find(|s| s.id() == "phantom-thieves").expect("Phantom Thieves is begun");
    let above = |d: &mut Desk, key: &str| {
        let rect = d.settings.elements().into_iter().find(|e| !e.exiting && e.path.ends_with(&format!("/{key}"))).expect("the tile").rect;
        let root = d.settings.elements()[0].path.clone();
        let pixels = d.settings.capture_subtree_pixels(&root).expect("the window draws on the CPU");
        let (width, data) = (pixels.size().0 as usize, pixels.rgba().to_vec());
        let y = ((rect[1] - 2.0) * 2.0) as usize;
        let row = ((rect[0] + rect[2] * 0.25) * 2.0) as usize..((rect[0] + rect[2] * 0.75) * 2.0) as usize;
        row.map(|x| data[(y * width + x) * 4..][..4].to_vec()).collect::<Vec<_>>()
    };
    let settings = crate::style::setting::Values::defaults(thieves.settings());
    for half in Appearance::BOTH {
        d.main.state.looks.borrow_mut().set(half, crate::style::ThemeHalf { style: thieves, settings: settings.clone() });
    }
    d.wait(1.0);
    hit(&mut d, Key::Right);
    d.wait(1.0);
    assert_eq!(focused(&d), "icon-pair-1");
    let marked = above(&mut d, "icon-pair-1");
    hit(&mut d, Key::Left);
    d.wait(1.0);
    assert_eq!(marked, above(&mut d, "icon-pair-1"), "no ring above the focused tile");
    // "+ Add image…", the last tile, too.
    for _ in 0..12 {
        hit(&mut d, Key::Down);
    }
    hit(&mut d, Key::Right);
    d.wait(1.0);
    assert_eq!(focused(&d), "icon-add");
    let marked = above(&mut d, "icon-add");
    hit(&mut d, Key::Up);
    d.wait(1.0);
    let rest = above(&mut d, "icon-add");
    assert_eq!(marked, rest, "no ring above the focused \"+ Add image…\"");
}
