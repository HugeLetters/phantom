//! Full Moon's and Dark Hour's shortcuts in rings, in the app.

use rune::Runtime;

use super::progress::in_style;
use super::{FRAME, app, settle, torrent};
use crate::model::Phantom;
use crate::service::MemoryService;
use crate::style::reload::{BOTH, Reload};

fn window(style: &'static Reload) -> Runtime<Phantom> {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(1, "A")]));
    in_style(&mut rt, style);
    settle(&mut rt);
    rt.state.screen.locals.hold_turning(true);
    rt.key(crate::shortcuts::keys(crate::commands::InApp::Palette)[0].event());
    for _ in 0..60 {
        rt.frame(FRAME);
    }
    rt
}

/// The palette's tooltip is the look's, with its keys in rings in the box Rune sized for them as words: no line wraps, and
/// no ring is taller than its line or reaches past the box.
#[test]
fn a_tooltips_rings_fit_the_box_rune_gives_it() {
    for style in BOTH {
        let mut rt = window(style);
        let [x, y, w, h] = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("search-icon")).expect("the glass").rect;
        rt.pointer_move(x + w / 2.0, y + h / 2.0);
        for _ in 0..90 {
            rt.frame(FRAME);
            crate::drawn(&rt);
        }
        let elements = rt.elements();
        let slip = elements.iter().find(|e| e.key.as_deref() == Some("hover-tip-content")).unwrap_or_else(|| panic!("{style}: no slip"));
        let inside: Vec<_> = elements.iter().filter(|e| e.path.starts_with(&format!("{}/", slip.path))).collect();
        let rows: Vec<_> = inside.iter().filter(|e| e.key.as_deref() == Some("keys")).collect();
        assert_eq!(rows.len(), 4, "{style}");
        let words = inside.iter().filter(|e| e.text.as_deref().is_some_and(|t| t.len() > 6 && t != "Return"));
        let line = words.map(|e| (e.rect[3], e.text.clone())).collect::<Vec<_>>();
        let [sx, _, sw, _] = slip.rect;
        for row in rows {
            let [x, _, w, h] = row.rect;
            assert!(x > sx && x + w <= sx + sw + 0.01, "{style}: {:?} in {:?}", row.rect, slip.rect);
            assert!(h <= line[0].0 + 0.01, "{style}: a ring {h} tall in a line of {}", line[0].0);
        }
        assert!(line.iter().all(|l| l.0 == line[0].0), "{style}: a line wraps: {line:?}");
        println!("{style}: {:?} {line:?}", slip.rect);
    }
}
