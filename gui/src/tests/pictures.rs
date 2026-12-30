//! The App icon's pictures in Phantom Thieves' look (design/ui-kit.md §2, part 16; #1012), in the real sheet: a pair parts
//! and closes with its row, with no view built for it, and comes to rest; its icons are cut out once; and a card costs
//! no layer.

use std::rc::Rc;
use std::sync::Arc;

use rune::render::KIND_LAYER;
use rune::{Env, ImageCache, Key, KeyEvent, Mods, Runtime};

use super::{FRAME, wait};
use crate::model::settings::{AppIcon, SettingsWindow};
use crate::platform::app_icon::{Manifest, manifest_dir};
use crate::style::setting::{Value, Values};
use crate::style::theme::{Appearance, Looks};
use crate::style::thieves::{PICTURES_CUT, THIEVES, palette};
use crate::style::{PowerSaving, Style, ThemeHalf};
use crate::{scenes, views};

/// Settings as `scene` has it, in Phantom Thieves' look, with the icons the app ships, read.
fn sheet(scene: &str) -> Runtime<SettingsWindow> {
    let mut s = SettingsWindow::detached();
    s.app_icon = AppIcon::new(Manifest::load(&manifest_dir()), None, Looks::default().app_icons(), |_| {});
    scenes::SETTINGS.iter().find(|(name, _)| *name == scene).expect("a scene").1(&mut s);
    for half in Appearance::BOTH {
        s.looks.borrow_mut().set(half, ThemeHalf::defaults(&THIEVES));
    }
    s.app_icon.load_images(Rc::new(ImageCache::new(Arc::new(|| {}))));
    s.app_icon.redraw(&s.looks.borrow());
    for image in s.app_icon.images.iter().map(|(_, image)| image).chain(s.app_icon.drawn_images()) {
        image.wait().expect("an icon");
    }
    let mut rt = Runtime::new(s, views::settings::view, crate::SETTINGS_SIZE, Env { system_dark: true, scale: 2.0 });
    rt.poll = Some(crate::settings_poll);
    rt.window_focus(true);
    wait(&mut rt, 1.0);
    rt
}

/// The sheet with the pointer on nothing, and at rest.
fn at_rest() -> Runtime<SettingsWindow> {
    let mut rt = sheet("thieves-settings-icons");
    rt.pointer_move(1.0, 1.0);
    wait(&mut rt, 1.0);
    rt
}

/// [`at_rest`] while nothing else moves: the chosen row's sliver and the stars never stop else.
fn at_rest_alone() -> Runtime<SettingsWindow> {
    let mut rt = at_rest();
    for half in Appearance::BOTH {
        let mut settings = Values::defaults(THIEVES.settings());
        assert!(settings.set(PowerSaving::KEY, Value::Choice("always")));
        rt.state.looks.borrow_mut().set(half, ThemeHalf { style: &THIEVES, settings });
    }
    rt.update(|_, _| ());
    wait(&mut rt, 0.5);
    rt
}

/// Which halves of the picture in the row `key` are drawn on their own.
fn halves(rt: &Runtime<SettingsWindow>, key: &str) -> [bool; 2] {
    ["light", "dark"].map(|half| {
        let elements = rt.elements();
        elements.iter().any(|e| !e.exiting && e.path.contains(&format!("{key}/")) && e.key.as_deref() == Some(half))
    })
}

fn hover(rt: &mut Runtime<SettingsWindow>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key:?}"));
    rt.pointer_move(x, y);
}

/// Where everything in the row `key`'s picture is drawn.
fn drawn(rt: &Runtime<SettingsWindow>, key: &str) -> Vec<(String, [f32; 4])> {
    rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains(&format!("{key}/picture"))).map(|e| (e.path, e.rect)).collect()
}

/// Its halves go on their way frame by frame, the light one up and to the right, the dark one down and to the left: no
/// half stands still and then jumps.
#[test]
fn a_pairs_halves_slide_a_little_each_frame() {
    let mut rt = at_rest_alone();
    hover(&mut rt, "icon-pair-0");
    rt.frame(FRAME);
    rt.frame(FRAME);
    let places = |rt: &Runtime<SettingsWindow>| {
        ["light", "dark"].map(|half| {
            let is = |path: &str| path.contains("icon-pair-0/") && path.ends_with(&format!("/{half}"));
            rt.elements().into_iter().find(|e| !e.exiting && is(&e.path)).map(|e| [e.rect[0], e.rect[1]]).expect("a half")
        })
    };
    let from = places(&rt);
    let (mut was, mut moved, views) = (from, 0, rt.state.locals.views());
    for _ in 0..8 {
        rt.frame(FRAME);
        let now = places(&rt);
        let by = [0, 1].map(|i| (now[i][0] - was[i][0]).hypot(now[i][1] - was[i][1]));
        assert!(by[0].max(by[1]) < 1.0, "a jump, from {was:?} to {now:?}");
        moved += u32::from(by[0].min(by[1]) > 0.02);
        was = now;
    }
    assert!(moved >= 6, "only {moved} of 8 frames moved both");
    assert_eq!(rt.state.locals.views(), views, "with no view built for it");
    let [light, dark] = [0, 1].map(|i| [was[i][0] - from[i][0], was[i][1] - from[i][1]]);
    assert!(light[0] > 1.0 && light[1] < -1.0 && dark[0] < -1.0 && dark[1] > 1.0, "the light one by {light:?}, the dark one by {dark:?}");
}
#[test]
fn a_pair_parts_under_the_pointer_and_closes_after_it() {
    let mut rt = at_rest_alone();
    let whole = drawn(&rt, "icon-pair-0");
    assert_eq!(halves(&rt, "icon-pair-0"), [false; 2], "whole at rest");
    hover(&mut rt, "icon-pair-0");
    rt.frame(FRAME);
    rt.frame(FRAME);
    let parting = drawn(&rt, "icon-pair-0");
    for _ in 0..4 {
        rt.frame(FRAME);
    }
    let elements = rt.elements();
    let joined = elements.iter().find(|e| e.path.ends_with("joined") && e.path.contains("icon-pair-0/")).expect("the whole card");
    assert_eq!(joined.opacity, 0.0, "the whole card is gone soon, so the halves are seen sliding");
    wait(&mut rt, 1.0);
    let apart = drawn(&rt, "icon-pair-0");
    assert_eq!(halves(&rt, "icon-pair-0"), [true; 2], "apart");
    assert_ne!(parting, apart, "it takes a while");
    rt.pointer_move(1.0, 1.0);
    wait(&mut rt, 1.0);
    rt.update(|_, _| ());
    rt.frame(FRAME);
    assert_eq!(drawn(&rt, "icon-pair-0"), whole, "whole again");
    let views = rt.state.locals.views();
    wait(&mut rt, 0.5);
    assert_eq!(rt.state.locals.views(), views, "at rest nothing is built");
}

#[test]
fn under_reduce_motion_a_pair_is_apart_at_once() {
    let mut rt = at_rest();
    rt.set_system_reduced_motion(true);
    wait(&mut rt, 0.2);
    hover(&mut rt, "icon-pair-0");
    rt.frame(FRAME);
    rt.frame(FRAME);
    let first = drawn(&rt, "icon-pair-0");
    assert_eq!(halves(&rt, "icon-pair-0"), [true; 2]);
    wait(&mut rt, 1.0);
    assert_eq!(drawn(&rt, "icon-pair-0"), first, "nothing slides");
}

#[test]
fn a_pair_parts_with_the_keyboard_on_it_and_while_its_chosen() {
    let mut rt = at_rest();
    assert_eq!(halves(&rt, "icon-pair-1"), [true; 2], "the one in use");
    // As the sheet opens from the keyboard: on the one in use. The arrows go on from it.
    rt.update(crate::model::settings::focus_icon_in_use);
    wait(&mut rt, 0.2);
    rt.key(KeyEvent { key: Key::Left, mods: Mods::default() });
    wait(&mut rt, 1.0);
    assert_eq!(halves(&rt, "icon-pair-0"), [true; 2]);
}

/// Whatever its row is doing a picture stays put, in both columns, with room at its left for the row's shard; and "+ Add
/// image…" keeps in line with the rows over it.
#[test]
fn a_picture_stays_put_with_room_at_its_left() {
    let mut rt = sheet("thieves-settings-icons");
    let room = |rt: &Runtime<SettingsWindow>, key: &str| {
        let elements = rt.elements();
        let of = |is: &dyn Fn(&str) -> bool| elements.iter().find(|e| !e.exiting && is(&e.path)).map(|e| e.rect[0]);
        let row = of(&|path| path.ends_with(key)).unwrap_or_else(|| panic!("no {key:?}"));
        of(&|path| path.ends_with(&format!("{key}/picture"))).expect("a picture") - row
    };
    for key in ["icon-pair-0", "icon-phantom"] {
        rt.pointer_move(1.0, 1.0);
        rt.frame(FRAME);
        let rest = room(&rt, key);
        assert!(rest > 20.0, "{key}: {rest} of room");
        hover(&mut rt, key);
        for _ in 0..12 {
            rt.frame(FRAME);
            assert_eq!(room(&rt, key), rest, "{key} under the pointer");
        }
    }
    assert_eq!(room(&rt, "icon-add"), room(&rt, "icon-pair-0"), "+ Add image… in line");
}

/// [`at_rest_alone`] scrolled to the list's end, where the place for one more is.
fn at_the_lists_end() -> Runtime<SettingsWindow> {
    let mut rt = at_rest_alone();
    let (x, y) = rt.find("icon-pair-2").expect("a pair");
    rt.wheel(x, y, -2000.0);
    rt.pointer_move(1.0, 1.0);
    wait(&mut rt, 1.0);
    rt
}

/// The pixels of the place for one more, and nothing of what marks its row.
fn add_picture(rt: &mut Runtime<SettingsWindow>) -> Vec<u8> {
    let is = |path: &str| path.ends_with("icon-add/picture");
    let path = rt.elements().into_iter().find(|e| !e.exiting && is(&e.path)).expect("its picture").path;
    rt.capture_subtree_pixels(&path).expect("the window draws on the CPU").rgba().to_vec()
}

/// "+ Add image…" is an empty card, whose plus turns under the pointer and with the keyboard, frame by frame with no
/// view built for it, and goes back after.
#[test]
fn the_place_for_one_more_turns_its_plus_while_its_row_is_active() {
    let mut rt = at_the_lists_end();
    let rest = add_picture(&mut rt);
    hover(&mut rt, "icon-add");
    rt.frame(FRAME);
    rt.frame(FRAME);
    let views = rt.state.locals.views();
    let mut seen = vec![add_picture(&mut rt)];
    for _ in 0..3 {
        rt.frame(FRAME);
        seen.push(add_picture(&mut rt));
    }
    assert!(seen.windows(2).all(|p| p[0] != p[1]), "it moves each frame");
    assert_eq!(rt.state.locals.views(), views, "with no view built for it");
    wait(&mut rt, 1.0);
    let open = add_picture(&mut rt);
    assert!(open != rest && open != seen[3], "turned and grown");
    rt.pointer_move(1.0, 1.0);
    wait(&mut rt, 1.0);
    assert!(add_picture(&mut rt) == rest, "as it was");

    rt.update(crate::model::settings::focus_icon_in_use);
    wait(&mut rt, 0.2);
    for key in std::iter::repeat_n(Key::Down, 12).chain([Key::Right]) {
        rt.key(KeyEvent { key, mods: Mods::default() });
    }
    wait(&mut rt, 1.0);
    assert!(add_picture(&mut rt) == open, "with the keyboard as under the pointer");
}

#[test]
fn under_reduce_motion_the_place_for_one_more_is_open_at_once() {
    let mut rt = at_the_lists_end();
    rt.set_system_reduced_motion(true);
    wait(&mut rt, 0.2);
    let rest = add_picture(&mut rt);
    hover(&mut rt, "icon-add");
    rt.frame(FRAME);
    rt.frame(FRAME);
    let first = add_picture(&mut rt);
    assert!(first != rest, "opened");
    wait(&mut rt, 1.0);
    assert!(add_picture(&mut rt) == first, "nothing turns");
}

#[test]
fn a_picture_is_cut_out_once() {
    let mut rt = at_rest();
    let cuts = || PICTURES_CUT.with(|cuts| cuts.get());
    let whole = cuts();
    assert!(whole > 0, "cut as the sheet opened");
    rt.update(|_, _| ());
    wait(&mut rt, 0.2);
    let (x, y) = rt.find("icon-pair-2").expect("a pair");
    rt.wheel(x, y, -80.0);
    wait(&mut rt, 0.5);
    rt.wheel(x, y, 80.0);
    wait(&mut rt, 0.5);
    assert_eq!(cuts(), whole, "neither a view built again nor a scroll cuts one");
    rt.pointer_move(1.0, 1.0);
    wait(&mut rt, 0.5);
    let before = cuts();
    for _ in 0..3 {
        hover(&mut rt, "icon-pair-0");
        wait(&mut rt, 0.6);
        rt.pointer_move(1.0, 1.0);
        wait(&mut rt, 0.6);
    }
    assert!(cuts() - before <= 6, "two halves a parting, none a frame: {}", cuts() - before);
}

/// Every card is a shape and an image: it needs no layer, as an element turned with what it holds would, at rest or
/// scrolled, so long as the list doesn't cut it.
#[test]
fn a_card_costs_no_layer() {
    let mut rt = at_rest();
    // Around a card's middle, no larger than a card: a layer for one.
    let layers = |rt: &Runtime<SettingsWindow>| {
        let cards: Vec<[f32; 4]> =
            rt.elements().iter().filter(|e| !e.exiting && e.key.as_deref() == Some("picture")).map(|e| e.rect).collect();
        assert!(cards.len() > 12, "the sheet's cards");
        let layers = rt.instances.iter().filter(|i| i.params[1] == KIND_LAYER).filter_map(|i| i.quad_bounds());
        let around = |[x0, y0, x1, y1]: [f32; 4]| {
            let small = x1 - x0 < 2.0 * 80.0 && y1 - y0 < 2.0 * 80.0;
            small && cards.iter().map(|[x, y, w, h]| [2.0 * x + w, 2.0 * y + h]).any(|[x, y]| x0 < x && x < x1 && y0 < y && y < y1)
        };
        layers.filter(|b| around(*b)).count()
    };
    assert_eq!(layers(&rt), 0, "at rest");
    let (x, y) = rt.find("icon-pair-2").expect("a pair");
    rt.wheel(x, y, -80.0);
    for _ in 0..5 {
        rt.frame(FRAME);
        // The two at the foot, which fade with the list there.
        assert!(layers(&rt) <= 2, "scrolling: {}", layers(&rt));
    }
}

/// Edit App icon shows its two icons on the cards the rest of Settings has them on, each leaning its own way, in the
/// place Phantom keeps for them.
#[test]
fn edit_app_icon_has_its_icons_on_cards() {
    let elements = sheet("settings-customize-split").elements();
    // A card is turned, so it's drawn from as far left of its place as its lowest corner there reaches in.
    let leans = Appearance::BOTH.map(|half| {
        let key = format!("customize-icon-{}-picture", half.key());
        let place = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(&*key)).expect("a picture");
        assert!(place.rect[2..].iter().all(|side| (side - 64.0).abs() < 0.01), "{half:?}: {:?}", place.rect);
        let card = elements.iter().find(|e| !e.exiting && e.path.contains(&format!("{key}/")));
        card.unwrap_or_else(|| panic!("{half:?}: no card")).rect[0] - place.rect[0]
    });
    assert!(leans[0] < -1.0 && leans[1] < -1.0 && (leans[0] - leans[1]).abs() > 0.5, "each leans its own way: {leans:?}");
}

/// The pixels of the picture whose path ends in `place`, a line at a time.
fn shot(rt: &mut Runtime<SettingsWindow>, place: &str) -> Vec<Vec<[u8; 3]>> {
    let path = rt.elements().into_iter().find(|e| !e.exiting && e.path.ends_with(place)).unwrap_or_else(|| panic!("no {place}")).path;
    let shot = rt.capture_subtree_pixels(&path).expect("the window draws on the CPU");
    let line = |line: &[u8]| line.as_chunks::<4>().0.iter().map(|[r, g, b, _]| [*r, *g, *b]).collect();
    shot.rgba().chunks_exact(shot.size().0 as usize * 4).map(line).collect()
}

/// From the paper to the picture, in from each side of a card, there's the paper, one edge and the picture (#1684): no
/// black line round the picture, and none of it on the paper, at every place, zoom and density. The tiles are the ghost's,
/// red and blue: neither has a round corner's black in the frame.
#[test]
fn a_picture_meets_its_frame_in_one_clean_edge() {
    let paper = {
        let [_, rest @ ..] = u32::from_str_radix(&palette::Palette::default().paper.hex()[1..7], 16).expect("a color").to_be_bytes();
        rest
    };
    let places = [
        ("settings-customize-split", ["customize-icon-light-picture", "customize-icon-dark-picture"]),
        ("settings-icon-row-tinted", ["app-icon-preview/light", "app-icon-preview/dark"]),
    ];
    for (scene, places) in places {
        let mut rt = sheet(scene);
        // 100%, then 125% and 200%, two steps on and three more.
        for (scale, steps, zoom) in [(1.0, 0, 100), (2.0, 0, 100), (2.0, 2, 125), (2.0, 3, 200)] {
            for _ in 0..steps {
                rt.state.zoom.borrow_mut().step(crate::model::zoom::Step::In);
            }
            rt.set_viewport((1280.0, 1000.0), scale);
            rt.update(|_, tx| tx.blur());
            wait(&mut rt, 1.0);
            for place in places {
                let shot = shot(&mut rt, place);
                let (wide, high) = (shot[0].len(), shot.len());
                let rows = (high * 2 / 5..high / 2).flat_map(|y| {
                    let row = shot[y].clone();
                    [row.clone(), row.into_iter().rev().collect()]
                });
                let columns = (wide * 2 / 5..wide / 2).flat_map(|x| {
                    let column: Vec<_> = shot.iter().map(|row| row[x]).collect();
                    [column.clone(), column.into_iter().rev().collect()]
                });
                for line in rows.chain(columns) {
                    let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 4);
                    let after = line.iter().skip_while(|px| !near(**px, paper)).skip_while(|px| near(**px, paper));
                    let inside: Vec<_> = after.copied().take(4).collect();
                    // The ghost is no nearer than this, on the smallest card at 1x.
                    let tile = inside[3];
                    let edge = inside.iter().take_while(|px| !tile.iter().zip(**px).all(|(a, b)| a.abs_diff(b) <= 12)).count();
                    assert!(edge <= 2, "{scene} {place} at {scale}, {zoom}: {inside:?}");
                    let between = |px: &[u8; 3]| {
                        (0..3).all(|c| {
                            let (lo, hi) = (paper[c].min(tile[c]), paper[c].max(tile[c]));
                            (lo.saturating_sub(12)..=hi.saturating_add(12)).contains(&px[c])
                        })
                    };
                    assert!(inside[..edge].iter().all(between), "{scene} {place} at {scale}, {zoom}: {inside:?}");
                }
            }
        }
    }
}

/// Phantom shows the icons as the system does and renders none of their drawings; Phantom Thieves renders each once.
#[test]
fn only_a_style_that_shows_the_drawings_has_them_rendered() {
    let rendered = || crate::model::settings::DRAWINGS_RENDERED.with(|n| n.take());
    let mut rt = sheet("thieves-settings-icons");
    assert!(rendered() > 14, "each card's");
    rt.update(|_, _| ());
    wait(&mut rt, 0.2);
    assert_eq!(rendered(), 0, "and once");
    for half in Appearance::BOTH {
        rt.state.looks.borrow_mut().set(half, ThemeHalf::phantom(half == Appearance::Dark));
    }
    rt.update(|_, _| ());
    wait(&mut rt, 1.0);
    let (x, y) = rt.find("icon-pair-0").expect("a pair");
    rt.pointer_move(x, y);
    wait(&mut rt, 0.5);
    assert_eq!(rendered(), 0, "none in Phantom");
}
