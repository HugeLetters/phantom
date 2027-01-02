//! What a style isn't left to know by itself (#1552): the kit sees to it, or tells it.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Mutex;

use rune::{Color, El, ElementInfo, el, text};

use super::grounds::{Open, main_window, settings_window, wrong_in};
use super::lengths::{Altered, scene, shown};
use super::{FRAME, settle};
use crate::model::Phantom;
use crate::scenes::{MAIN, SETTINGS, Scene};
use crate::style::phantom::PHANTOM;
use crate::style::setting::Values;
use crate::style::thieves::THIEVES;
use crate::style::{AppStyle, Built, Style, ThemeHalf};
use crate::ui::wiring::WIRED;
use crate::ui::{
    Backdrop, BackdropData, Backing, ButtonData, ButtonWiring, Float, HighlightData, HighlightWiring, Mark, MarkData, PaletteParts,
    PictureData, ScrimData, Shape, Size, Surface, ToggleKind, Ui,
};

/// A table row's own button and one in a line of text are no Tab stops, and a row's has a little room round it,
/// however a style's slot wires what it draws.
#[test]
fn a_style_neednt_know_which_buttons_take_no_focus() {
    static LEFT: Altered = Altered(|b| b.blocks.button = Rc::new(|_: &Ui, _: &ButtonData, _: &ButtonWiring| el().size(12.0, 12.0)));
    static ATTACHED: Altered =
        Altered(|b| b.blocks.button = Rc::new(|_: &Ui, _: &ButtonData, wiring: &ButtonWiring| wiring.attach(el().size(12.0, 12.0))));
    static KITS: Altered = Altered(|b| {
        let draw = |ui: &Ui, b: &ButtonData, wiring: &ButtonWiring| {
            let button = rune_kit::Button::new("·").disabled(b.flags.disabled).on_press(wiring.on_press::<Phantom>());
            wiring.hand_over(button.build(ui.tokens()))
        };
        b.blocks.button = Rc::new(draw);
    });
    let looks: [(&str, &'static dyn AppStyle); 4] = [("phantom", &PHANTOM), ("left", &LEFT), ("attached", &ATTACHED), ("a kit's", &KITS)];
    for (how, style) in looks {
        for (name, key) in [("demo", "toggle-button-"), ("folders-b", "folders-crumb-")] {
            let rt = shown(main_window(scene(MAIN, name), style));
            let elements = rt.elements();
            let wired = |key: &str| -> Vec<bool> {
                let wired = elements.iter().filter(|e| !e.exiting && e.test_id.as_deref() == Some(WIRED) && e.path.contains(key));
                wired.map(|e| e.focusable).collect()
            };
            let focusable = wired(key);
            assert!(!focusable.is_empty() && !focusable.contains(&true), "{how}: {key} {focusable:?}");
            if name == "demo" {
                assert_eq!(wired("add-file"), [true], "{how}: any other takes it");
            }
        }
        let rt = shown(main_window(scene(MAIN, "demo"), style));
        let toggles = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("toggle-button-")));
        assert!(toggles.map(|e| e.margin).all(|m| m == [1.0; 4]), "{how}");
    }
}

/// The key of the element `e` is right under.
fn under<'a>(elements: &'a [ElementInfo], e: &ElementInfo) -> Option<&'a str> {
    e.parent.and_then(|at| elements[at].key.as_deref())
}

/// A row's own button, a chip and a list's picture say how big they are, and the kit keys them: a style that draws only
/// boxes of those sizes has each where Phantom has it.
#[test]
fn a_style_is_told_the_sizes_a_place_keeps() {
    static BOXES: Altered = Altered(|b| {
        let button = |_: &Ui, b: &ButtonData, wiring: &ButtonWiring| {
            let size = match (b.size, b.picture) {
                (Size::InRow(size), _) => size,
                (_, Some(picture)) => [picture.side; 2],
                _ => [40.0, 20.0],
            };
            wiring.attach(el().size(size[0], size[1]))
        };
        b.blocks.button = Rc::new(button);
        b.blocks.picture = Rc::new(|_: &Ui, d: &PictureData| el().size(d.side.unwrap_or(24.0), d.side.unwrap_or(24.0)));
    });
    let toggles = |style| {
        let rt = shown(main_window(scene(MAIN, "demo"), style));
        let toggles = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("toggle-button-")));
        toggles.map(|e| e.rect).collect::<Vec<_>>()
    };
    let sheet = |style| {
        let rt = shown(settings_window(scene(SETTINGS, "settings-icons"), style));
        let elements = rt.elements();
        let of = |is: &dyn Fn(&ElementInfo) -> bool| elements.iter().filter(|e| !e.exiting && is(e)).map(|e| e.rect).collect::<Vec<_>>();
        let chip = |e: &ElementInfo| {
            e.test_id.as_deref() == Some(WIRED) && under(&elements, e).is_some_and(|k| k.starts_with("icon-") && k.ends_with("-both"))
        };
        [of(&|e| e.key.as_deref() == Some("picture")), of(&chip), of(&|e| e.key.as_deref() == Some("app-icon-preview"))]
    };
    let (phantoms, boxes) = (toggles(&PHANTOM), toggles(&BOXES));
    assert!(phantoms.len() > 3 && phantoms == boxes, "{phantoms:?}, {boxes:?}");
    let ([pictures, chips, small], [own_pictures, own_chips, own_small]) = (sheet(&PHANTOM), sheet(&BOXES));
    assert!(pictures.len() > 8 && pictures == own_pictures, "{pictures:?}, {own_pictures:?}");
    assert!(chips.len() > 3 && chips == own_chips, "{chips:?}, {own_chips:?}");
    assert_eq!([small.len(), own_small.len()], [1, 1]);
}

/// The scrim covers the window, under its dialog, by the kit's own hand: a style only fills it.
#[test]
fn a_style_neednt_know_what_the_scrim_is_found_by() {
    static PLAIN: Altered = Altered(|b| {
        let scrim = |_: &Ui, _: &ScrimData| el().fill(Color::BLACK);
        b.blocks.surface = Surface { scrim: Rc::new(scrim), ..crate::style::phantom::built(true).blocks.surface };
    });
    for style in [&PHANTOM as &'static dyn AppStyle, &PLAIN] {
        let rt = shown(main_window(scene(MAIN, "clash"), style));
        let elements = rt.elements();
        let at =
            |key: &str| elements.iter().position(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
        let (scrim, dialog) = (at("modal-scrim"), at("clash-dialog"));
        assert!(scrim < dialog, "{}: under it", style.id());
        assert_eq!(elements[scrim].rect, [0.0, 0.0, 960.0, 600.0], "{}: over the window", style.id());
    }
}

thread_local!(static DOTS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) });

/// The status bar keeps the room the look's mark says it takes, and tells the mark its key.
#[test]
fn the_bar_makes_room_for_the_mark_a_style_draws() {
    fn wide(b: &mut Built, width: f32) {
        let rest = b.blocks.mark.clone();
        b.blocks.mark = Rc::new(move |ui: &Ui, d: &MarkData| match d.mark {
            Mark::Dot => {
                DOTS.with(|dots| dots.borrow_mut().push(d.key.to_owned()));
                el().size(width, 7.0)
            }
            Mark::Icon { .. } => rest(ui, d),
        });
    }
    static NARROW: Altered = Altered(|b| wide(b, 7.0));
    static WIDE: Altered = Altered(|b| wide(b, 67.0));
    // The narrowest bar that shows the totals beside its notice.
    let least = |style| {
        let mut rt = shown(main_window(scene(MAIN, "clashes"), style));
        let dot = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("status-dot")).expect("the dot").rect;
        let shows = |rt: &mut rune::Runtime<Phantom>, width: u16| {
            rt.set_viewport((f32::from(width), 600.0), 1.0);
            rt.frame(1.0 / 60.0);
            rt.frame(1.0 / 60.0);
            rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("totals") && e.rect[2] > 0.0)
        };
        let least = (200..1200).find(|width| shows(&mut rt, *width)).expect("room for them");
        (least, dot[2])
    };
    let [phantom, narrow, wide] = [&PHANTOM as &'static dyn AppStyle, &NARROW, &WIDE].map(least);
    assert_eq!((phantom, narrow.1), (narrow, 7.0));
    assert_eq!(wide, (narrow.0 + 60, 67.0));
    assert!(DOTS.with(|dots| dots.borrow().iter().all(|key| key == "status-dot")));
}

thread_local!(static TAIL: Cell<f32> = const { Cell::new(0.0) });

/// A popover's tail is where its opener says, in either look: none has a place of its own for it.
#[test]
fn a_popovers_tail_points_where_its_told() {
    fn moved(b: &mut Built, own: Backdrop) {
        let draw = own.draw.clone();
        let draw = move |ui: &Ui, d: &BackdropData, el: El| {
            let backing = match d.backing {
                Backing::Float(Float::Popover { tail: Some(at) }) => Backing::Float(Float::Popover { tail: Some(at + TAIL.get()) }),
                other => other,
            };
            draw(ui, &BackdropData { backing, gone: d.gone.clone(), ..*d }, el)
        };
        b.blocks.backdrop = Backdrop { draw: Rc::new(draw), ..own };
    }
    static PLAIN: Altered = Altered(|b| moved(b, crate::style::phantom::built(true).blocks.backdrop));
    static TORN: Altered = Altered(|b| moved(b, ThemeHalf::defaults(&THIEVES).build().blocks.backdrop));
    for (style, name) in [(&PLAIN as &'static dyn AppStyle, "phantom"), (&TORN, "thieves")] {
        let picture = |by: f32| {
            TAIL.set(by);
            let mut rt = main_window(scene(MAIN, "notice-named-lone-open"), style);
            rt.set_system_reduced_motion(true);
            let mut rt = shown(rt);
            let image = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
            (image.size().0 as usize, image.rgba().to_vec())
        };
        let pictures = [0.0, 60.0, 120.0].map(picture);
        // The middle of the columns where two differ: halfway between their two tails.
        let between = |a: &(usize, Vec<u8>), b: &(usize, Vec<u8>)| {
            let differ = a.1.chunks(4).zip(b.1.chunks(4)).enumerate().filter(|(_, (a, b))| a != b).map(|(i, _)| i % a.0);
            let (from, to) = differ.fold((usize::MAX, 0), |(from, to), x| (from.min(x), to.max(x)));
            assert!(from < to, "{name}: nothing moved");
            (from + to) as f32 / 2.0
        };
        let [first, second] = [between(&pictures[0], &pictures[1]), between(&pictures[1], &pictures[2])];
        // A torn sheet's edge hides a little of a tail here and there.
        assert!((second - first - 60.0).abs() <= 6.0, "{name}: from {first} to {second}");
    }
}

/// Phantom Thieves draws everything itself: it takes nothing from the look it's handed, and asks for none.
#[test]
fn a_whole_style_asks_for_no_parent() {
    fn parent(_: bool) -> Built {
        unreachable!("a whole style asked for its parent")
    }
    THIEVES.build(&Values::defaults(THIEVES.settings()), parent);
}

/// A highlight's key and shape, and whether it's in a grid, vacant, and lit by the focus.
type Lit = (String, Shape, bool, bool, bool);

thread_local!(static LIT: RefCell<Vec<Lit>> = const { RefCell::new(Vec::new()) });

/// A highlight's slot is told what kind of a list it's in, and never which screen: the App icon list is a grid with a
/// place for one more, a menu's rows are lit by the focus, and the palette's aren't.
#[test]
fn a_style_is_told_what_kind_of_a_list_a_highlight_is_in() {
    static TOLD: Altered = Altered(|b| {
        b.blocks.highlight = Rc::new(|_: &Ui, h: &HighlightData, content: El, _: &HighlightWiring| {
            LIT.with_borrow_mut(|lit| lit.push((h.key.to_owned(), h.shape, h.index.is_none(), h.vacant, h.lit_by_focus)));
            content
        });
    });
    shown(settings_window(scene(SETTINGS, "settings-icons"), &TOLD));
    let (tiles, others): (Vec<_>, Vec<_>) = LIT.take().into_iter().partition(|(_, shape, grid, ..)| *shape == Shape::Row && *grid);
    assert!(tiles.iter().any(|(.., vacant, _)| !vacant) && others.iter().all(|(.., vacant, _)| !vacant), "{tiles:?}, {others:?}");
    let vacant: std::collections::BTreeSet<_> = tiles.iter().filter(|(.., vacant, _)| *vacant).map(|(key, ..)| key.as_str()).collect();
    assert_eq!(vacant.len(), 1, "{vacant:?}");
    for (name, by_focus) in [("row-menu", true), ("thieves-palette", false)] {
        shown(main_window(scene(MAIN, name), &TOLD));
        let items: Vec<_> = LIT.take().into_iter().filter(|(_, shape, ..)| *shape == Shape::Item).collect();
        assert!(!items.is_empty() && items.iter().all(|(.., lit)| *lit == by_focus), "{name}: {items:?}");
    }
}

/// The palette comes to a style in its parts, so one that moves them apart counts nothing in it: this one has the search
/// row under the rows.
#[test]
fn a_style_is_handed_the_palettes_parts() {
    thread_local!(static HEIGHTS: RefCell<Vec<Option<f32>>> = const { RefCell::new(Vec::new()) });
    static TURNED: Altered = Altered(|b| {
        let own = crate::style::phantom::built(true).blocks.backdrop;
        let draw = own.draw.clone();
        let draw = move |ui: &Ui, d: &BackdropData, el: El| {
            if d.backing != Backing::Float(Float::Palette) {
                return draw(ui, d, el);
            }
            let PaletteParts { frame, search, rows, height } = PaletteParts::of(el);
            HEIGHTS.with_borrow_mut(|heights| heights.push(height));
            frame.child(rows).child(search)
        };
        b.blocks.backdrop = Backdrop { draw: Rc::new(draw), ..own };
    });
    let rects = |style| {
        let elements = shown(main_window(scene(MAIN, "thieves-palette"), style)).elements();
        ["palette-panel", "palette-field", "rows"].map(|key| {
            let within = |e: &&ElementInfo| !e.exiting && e.key.as_deref() == Some(key) && e.path.contains("palette-panel");
            elements.iter().find(within).unwrap_or_else(|| panic!("no {key}")).rect
        })
    };
    let ([_, field, rows], [panel, turned_field, turned_rows]) = (rects(&PHANTOM), rects(&TURNED));
    assert!(field[1] < rows[1] && turned_field[1] > turned_rows[1], "{field:?} {rows:?}, {turned_field:?} {turned_rows:?}");
    let heights = HEIGHTS.take();
    assert_eq!((heights[0], *heights.last().expect("drawn")), (None, Some(panel[3])));
}

/// What a screen reader is told of `rt`'s window: each element's name, value and description, and what it is, one line
/// for each.
fn words(j: &serde_json::Value, out: &mut Vec<String>) {
    let said = ["name", "value", "description"].map(|k| j[k].as_str().unwrap_or_default());
    if said != [""; 3] {
        out.push(format!("{} ({})", said.join(" | "), j["role"].as_str().unwrap_or_default()));
    }
    for child in j["children"].as_array().into_iter().flatten() {
        words(child, out);
    }
}

/// Scenes that between them have every part of the main window a screen reader is told of: all of them take minutes.
const TELLING: [&str; 47] = [
    "demo",
    "details",
    "files-open",
    "files-priorities",
    "open-many-files",
    "states",
    "columns-menu",
    "single-file",
    "main-menu-torrent-away-why",
    "main-menu-columns",
    "pane-error",
    "pane-limit",
    "toggles",
    "info-tab",
    "fetching",
    "too-big",
    "missing",
    "dont-match-used-by",
    "resume-asks-several",
    "shared-changed",
    "unavailable",
    "checking",
    "error",
    "rename-refused",
    "file-in-folder-rename",
    "place-clash-many",
    "clash",
    "clash-many",
    "clash-files",
    "add-note",
    "add-refused",
    "triggers-p",
    "palette-q-sort",
    "move-palette",
    "row-menu-move-to",
    "copy-row-menu",
    "notice",
    "records-set-aside-open",
    "notice-sentence-paths",
    "thieves-replace",
    "several-entries",
    "free-space",
    "notices",
    "reach",
    "many-errors",
    "folders-a",
    "folders-d",
];
/// The same of Settings.
const TELLING_SETTINGS: [&str; 16] = [
    "settings",
    "settings-network",
    "settings-taken",
    "settings-folder-gone",
    "settings-icons",
    "settings-palette",
    "settings-preset-sheet",
    "settings-replace",
    "settings-save-as",
    "settings-restore-menu",
    "settings-sheet-split",
    "settings-colors",
    "settings-p3-picker",
    "settings-icon-row",
    "settings-customize-split",
    "settings-customize-follow",
];

/// Those of `scenes` whose name `is`.
fn of<W>(scenes: &[Scene<W>], is: impl Fn(&str) -> bool) -> &'static [Scene<W>] {
    scenes.iter().filter(|(name, _)| is(name)).copied().collect::<Vec<_>>().leak()
}

/// A scene, a line of its [`words`], and how many of the same there were before it.
type Told = BTreeSet<(String, String, usize)>;

/// [`words`] of each of `scenes` in `style`, opened all the way, in a window large enough that nothing is left out
/// for room.
fn told<W: 'static>(scenes: &'static [Scene<W>], open: Open<W>, style: &'static dyn AppStyle) -> Told {
    let told = Mutex::new(BTreeSet::new());
    wrong_in(scenes, open, style, |name, rt, _| {
        rt.set_viewport((1800.0, 3000.0), 1.0);
        // Phantom Thieves' dialogs show their content only some way into opening.
        for _ in 0..30 {
            rt.frame(FRAME);
        }
        settle(rt);
        let tree = serde_json::from_str(&rt.accessibility_json().to_string()).expect("JSON");
        let mut said = Vec::new();
        words(&tree, &mut said);
        said.sort();
        let mut told = told.lock().expect("no check panicked");
        for same in said.chunk_by(|a, b| a == b) {
            told.extend((0..same.len()).map(|n| (name.to_owned(), same[0].clone(), n)));
        }
    });
    told.into_inner().expect("no check panicked")
}

/// A screen reader is told the same of the same screen, whatever draws it.
#[test]
fn both_styles_tell_a_screen_reader_the_same_words() {
    // The folder browser leaves folders out of its path by how wide the style's letters are.
    let main = of(MAIN, |name| TELLING.contains(&name) && !name.starts_with("folders-"));
    // Settings' other scenes show a theme's settings, which are the style's own.
    let settings = of(SETTINGS, |name| {
        ["settings", "settings-network", "settings-icons", "settings-palette", "settings-preset-sheet"].contains(&name)
    });
    let [phantom, thieves] = [&PHANTOM as &'static dyn AppStyle, &THIEVES].map(|style| {
        let mut all = told(main, main_window, style);
        all.extend(told(settings, settings_window, style));
        all
    });
    same(["Phantom", "Thieves"], &phantom, &thieves);
}

/// What the two `names` were [`told`] is the same.
fn same(names: [&str; 2], one: &Told, other: &Told) {
    let differ = one.symmetric_difference(other);
    let differ: Vec<String> =
        differ.map(|told @ (scene, words, _)| format!("{} {scene}: {words}", names[usize::from(!one.contains(told))])).collect();
    assert!(differ.is_empty(), "{}:\n{}", differ.len(), differ.join("\n"));
}

/// Words, a name and a tooltip of a style's own, put in `part` after what it holds.
fn with_noise(part: El) -> El {
    let button = el().key("noise").role("button").label("Noise").help("Noise").absolute(0.0, 0.0).size(1.0, 1.0);
    // Small, so nothing makes room for them.
    part.child(el().absolute(0.0, 0.0).size(1.0, 1.0).child(text("Noise"))).child(button)
}

/// `part` in a box that has words of its own.
fn noisy(part: El) -> El {
    with_noise(el().key("noisy").role("dialog").label("Noise").description("Noise").child(part))
}

/// Whatever a style puts in or round what it's handed, a screen reader hears what it does with none of it.
#[test]
fn what_a_style_draws_is_never_heard() {
    static NOISY: Altered = Altered(|b| {
        let own = b.blocks.clone();
        b.blocks.button = Rc::new(move |ui, d, wiring| {
            let drawn = (own.button)(ui, d, wiring);
            // Phantom leaves most to be attached.
            let attached = d.opens.is_some() || d.picture.is_some() || matches!(d.size, kit::Size::InRow(_));
            noisy(if attached { drawn } else { wiring.attach(with_noise(drawn)) })
        });
        b.blocks.toggle = Rc::new(move |ui, d, wiring| {
            let drawn = (own.toggle)(ui, d, wiring);
            noisy(if d.kind == ToggleKind::Checkbox { drawn } else { wiring.attach(drawn) })
        });
        b.blocks.highlight = Rc::new(move |ui, d, content, wiring| noisy(with_noise((own.highlight)(ui, d, content, wiring))));
        b.blocks.field = Rc::new(move |ui, d, editor, wiring| noisy((own.field)(ui, d, editor, wiring)));
        b.blocks.progress_bar = Rc::new(move |ui, d| noisy((own.progress_bar)(ui, d)));
        b.blocks.mark = Rc::new(move |ui, d| noisy((own.mark)(ui, d)));
        let segments = own.segments.draw;
        b.blocks.segments.draw = Rc::new(move |ui, d, lead, wiring| noisy(segments(ui, d, lead, wiring)));
        let surface = own.surface.draw;
        b.blocks.surface.draw = Rc::new(move |ui, d, parts, wiring| {
            surface(ui, d, parts, wiring).into_iter().map(|el| noisy(el).absolute(0.0, 0.0).w_full().h_full()).collect()
        });
        let draw = own.text.draw;
        b.blocks.text.draw = Rc::new(move |ui, d, shown| noisy(draw(ui, d, shown)));
        let backdrop = own.backdrop.draw;
        b.blocks.backdrop.draw = Rc::new(move |ui, d, content| noisy(with_noise(backdrop(ui, d, content))));
        b.blocks.divider = Rc::new(move |ui, d, gap| noisy(with_noise((own.divider)(ui, d, gap))));
        b.blocks.column_title = Rc::new(move |ui, d, place| noisy(with_noise((own.column_title)(ui, d, place))));
        b.blocks.picture = Rc::new(move |ui, d| noisy((own.picture)(ui, d)));
        b.blocks.picker = Rc::new(move |ui, d, field| noisy((own.picker)(ui, d, field)));
    });
    static PLAIN: Altered = Altered(|_| {});
    let [plain, noisy] = [&PLAIN, &NOISY].map(|style| {
        let mut all = told(of(MAIN, |name| TELLING.contains(&name)), main_window, style);
        all.extend(told(of(SETTINGS, |name| TELLING_SETTINGS.contains(&name)), settings_window, style));
        all
    });
    same(["plain", "noisy"], &plain, &noisy);
}
