//! Full Moon's and Dark Hour's shortcuts in rings, in the app.

use rune::{ElementInfo, Runtime};

use super::progress::in_style;
use super::{FRAME, app, settle, torrent};
use crate::model::Phantom;
use crate::service::MemoryService;
use crate::style::reload::{BOTH, Reload};

fn window(style: &'static Reload, palette: bool) -> Runtime<Phantom> {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(1, "A")]));
    in_style(&mut rt, style);
    settle(&mut rt);
    rt.state.screen.locals.hold_turning(true);
    if palette {
        rt.key(crate::shortcuts::keys(crate::commands::InApp::Palette)[0].event());
    }
    for _ in 0..60 {
        rt.frame(FRAME);
    }
    rt
}

/// Rests on the element keyed `key` until its tooltip is there, and gives the slip's box and all in it.
fn slip(rt: &mut Runtime<Phantom>, key: &str) -> ([f32; 4], Vec<ElementInfo>) {
    let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
    let [x, y, w, h] = found.rect;
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    for _ in 0..90 {
        rt.frame(FRAME);
        crate::drawn(rt);
    }
    let elements = rt.elements();
    let slip = elements.iter().find(|e| e.key.as_deref() == Some("hover-tip-content") && !e.exiting).expect("a slip");
    let inside = elements.iter().filter(|e| e.path.starts_with(&format!("{}/", slip.path))).cloned().collect();
    (slip.rect, inside)
}

/// A tooltip is the look's, with its keys in rings in the box Rune sized for them as words: no line's words wrap, and no
/// ring reaches past the box. The Add file tooltip's box is a sentence's, the tightest there is.
#[test]
fn a_tooltips_rings_fit_the_box_rune_gives_it() {
    for style in BOTH {
        for (key, lines) in [("search-icon", 3), ("add-file", 1)] {
            let mut rt = window(style, key == "search-icon");
            let ([sx, _, sw, sh], inside) = slip(&mut rt, key);
            let rows: Vec<_> = inside.iter().filter(|e| e.key.as_deref() == Some("keys")).collect();
            assert_eq!(rows.len(), lines, "{style}: {key}");
            for row in &rows {
                let [x, _, w, _] = row.rect;
                assert!(x > sx && x + w <= sx + sw + 0.01, "{style}: {key}: {:?} past {sx} + {sw}", row.rect);
            }
            // One line each: a wrapped one would make the slip taller.
            assert!(sh < 24.0 * lines as f32 + 12.0, "{style}: {key}: {sh} tall");
        }
    }
}
