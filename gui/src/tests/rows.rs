//! Rune keeps what a row drew and, while the row is the same, copies it into the next frame, moved to where
//! the row is now. These draw a long list twice, once copying as a release build does and once afresh, and
//! compare the pixels: a row left out of date shows only in the copy.
use super::*;
use crate::style::theme::Appearance;
use crate::style::{ThemeHalf, begun};

const SIZE: (f32, f32) = (640.0, 360.0);
/// Over the list's rows.
const OVER: (f32, f32) = (300.0, 200.0);

/// The frame as the window shows it, from what it holds. `capture_subtree_pixels` won't do: it draws the tree
/// again, so nothing in its picture was copied.
fn drawn(rt: &mut Runtime<Phantom>) -> Vec<u8> {
    use rune::render::cpu_boot::{Scene, Target, fill_masks, paint};
    if rt.text.atlas.has_pending_fills() {
        fill_masks(&mut rt.text.atlas, 1);
    }
    let (w, h) = ((SIZE.0 * 2.0) as u32, (SIZE.1 * 2.0) as u32);
    let mut scene = Scene::new(&rt.instances, &rt.text.atlas, &rt.images, (w, h), rt.clear_color())
        .lcd(false)
        .srgb_blend(rt.srgb_blend())
        .fade_stops(rt.fade_stops())
        .backdrop_filters(rt.backdrop_filters())
        .effect_backdrops(rt.effect_backdrops())
        .font_smoothing(rt.font_smoothing())
        .degraded(true);
    if !rt.spatial_nodes().is_empty() {
        scene = scene.spatial_nodes(rt.spatial_nodes());
    }
    let mut pixels = vec![0; (w * h * 4) as usize];
    paint(&scene, &mut Target::new(&mut pixels, w, h), 1).expect("drawn without a graphics chip");
    pixels
}

fn window(thieves: bool) -> Runtime<Phantom> {
    let status = [Status::Downloading, Status::Seeding, Status::Paused, Status::Checking];
    let rows = (0..60).map(|i| TorrentInfo {
        status: status[i as usize % status.len()].clone(),
        download_bytes_per_sec: i * 123_457,
        ..torrent(i, &format!("{} {i:02}", ["Ågot", "Ёлка", "Quick", "Affiliate"][i as usize % 4]))
    });
    let service = MemoryService::new().with_torrents(rows.collect()).paused();
    let mut rt = Runtime::new(Phantom::new(Box::new(service)), views::view, SIZE, Env { system_dark: true, scale: 2.0 });
    rt.poll = Some(poll);
    rt.on_key = Some(on_key);
    if thieves {
        for half in Appearance::BOTH {
            rt.state.looks.borrow_mut().set(half, ThemeHalf::defaults(begun()[0]));
        }
    }
    rt
}

/// `frames` frames of `act` in both windows, their pixels compared at every fourth and the last. One step of 255
/// is let through: the letters of a row on its way may be drawn from their outlines, a copy's from its pictures.
fn step(rts: &mut [Runtime<Phantom>; 2], what: &str, frames: usize, act: impl Fn(&mut Runtime<Phantom>, usize)) {
    for k in 0..frames {
        for rt in rts.iter_mut() {
            act(rt, k);
            rt.frame(FRAME);
        }
        if k % 4 == 3 || k == frames - 1 {
            let [copied, fresh] = rts.each_mut().map(drawn);
            let differ = copied.iter().zip(&fresh).filter(|(a, b)| a.abs_diff(**b) > 1).count();
            assert_eq!(differ, 0, "{what}, frame {k}: color values off from the list drawn afresh");
        }
    }
}

fn a_long_list_used(thieves: bool) {
    let mut rts = [window(thieves), window(thieves)];
    rts[0].set_paint_keep_copies(true);
    let (x, y) = OVER;
    let rts = &mut rts;
    step(rts, "opened", 12, |_, _| {});
    step(rts, "scrolled", 8, |rt, _| rt.wheel(x, y, -23.0));
    step(rts, "flung", 16, |rt, k| {
        if k < 4 {
            rt.wheel(x, y, -300.0)
        }
    });
    step(rts, "back, the pointer on the rows", 16, |rt, k| {
        rt.pointer_move(x, y - 30.0 + (k * 4) as f32);
        rt.wheel(x, y, 31.0)
    });
    step(rts, "a row held", 6, |rt, k| {
        if k == 0 {
            rt.pointer_down(x, y)
        }
    });
    step(rts, "and chosen", 8, |rt, k| {
        if k == 0 {
            rt.pointer_up(x, y)
        }
    });
    step(rts, "its numbers change on the move", 12, |rt, k| {
        if k % 4 == 0 {
            rt.update(|s, _| s.torrents.iter_mut().step_by(3).for_each(|t| t.download_bytes_per_sec += 1_000_003))
        }
        rt.wheel(x, y, if k < 6 { -31.0 } else { 31.0 })
    });
    step(rts, "sorted", 8, |rt, k| {
        if k == 0 {
            rt.update(|s, _| crate::model::sort(&mut s.torrents, "name", SortDir::Descending))
        }
    });
    step(rts, "some removed", 8, |rt, k| {
        if k == 0 {
            rt.update(|s, _| s.torrents.retain(|t| t.id % 5 != 0))
        }
    });
    assert!(rts[0].frame_cache_counts().paint_hits > 0, "nothing was copied");
}

#[test]
fn a_long_list_copied_as_it_moves_looks_as_drawn_afresh() {
    a_long_list_used(false);
}

#[test]
fn a_long_list_copied_as_it_moves_looks_as_drawn_afresh_in_phantom_thieves() {
    a_long_list_used(true);
}
