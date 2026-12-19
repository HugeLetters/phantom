//! Styles draw their own text fields around Phantom's editor (ADR 0016): for every style and every
//! style begun, typing reaches the value, a focused field draws its focus, and a refused value
//! shows its note with nothing moving.

use rune::{Key, KeyEvent, Mods, Runtime, TextEdit};

use super::wired::{every_style, in_style_with};
use super::{FRAME, settle, tap, wait};
use crate::model::Phantom;
use crate::service::MemoryService;
use crate::ui::{FIELDS_BUILT, FieldFlags};

const FIELD: &str = "magnet-field";

/// The main window in `style` with the link field holding `text`.
fn window(style: &'static dyn crate::style::Style, text: &str) -> Runtime<Phantom> {
    let mut rt = in_style_with(style, MemoryService::new());
    let text = text.to_owned();
    rt.update(move |s, _| s.magnet = TextEdit::new(&text));
    settle(&mut rt);
    rt.set_viewport((960.0, 600.0), 2.0);
    settle(&mut rt);
    rt
}

/// The flags the link field's slot was handed last.
fn flags() -> FieldFlags {
    FIELDS_BUILT.with(|b| b.borrow().iter().rev().find(|(k, _)| k == FIELD).expect("the field was built").1)
}

fn key(key: Key) -> KeyEvent {
    KeyEvent { key, mods: Mods::default() }
}

fn rect(rt: &Runtime<Phantom>, key: &str) -> [f32; 4] {
    super::generated::rect_of(rt, key).unwrap_or_else(|| panic!("no {key}"))
}

#[test]
fn in_every_style_typing_in_the_link_field_reaches_its_value() {
    for style in every_style() {
        let mut rt = window(style, "");
        assert!(flags().empty && !flags().focused, "{}: empty and unfocused: {:?}", style.id(), flags());
        tap(&mut rt, FIELD);
        for c in "magnet:".chars() {
            rt.key(key(Key::Text(c.to_string())));
        }
        settle(&mut rt);
        assert_eq!(rt.state.magnet.text, "magnet:", "{}: what's typed is the value", style.id());
        assert_eq!(flags(), FieldFlags { focused: true, refused: false, empty: false }, "{}: the slot sees it", style.id());
    }
}

/// The window's pixels in a band `out` points around `rect` and `inn` points into it: the field's
/// frame, without the text and the caret inside it.
fn frame_pixels(rt: &mut Runtime<Phantom>, [x, y, w, h]: [f32; 4], out: f32, inn: f32) -> Vec<u8> {
    let pixels = rt.capture_subtree_pixels("toolbar").expect("the window draws on the CPU");
    let band = rect(rt, "toolbar");
    let (pw, ph) = pixels.size();
    let scale = 2.0;
    let px = |v: f32| (v * scale).round() as i64;
    let (x0, y0, x1, y1) = (px(x - out - band[0]), px(y - out - band[1]), px(x + w + out - band[0]), px(y + h + out - band[1]));
    let (ix0, iy0, ix1, iy1) = (px(x + inn - band[0]), px(y + inn - band[1]), px(x + w - inn - band[0]), px(y + h - inn - band[1]));
    let data = pixels.rgba();
    let mut kept = Vec::new();
    for py in y0.max(0)..y1.min(i64::from(ph)) {
        for qx in x0.max(0)..x1.min(i64::from(pw)) {
            if (ix0..ix1).contains(&qx) && (iy0..iy1).contains(&py) {
                continue;
            }
            let at = ((py * i64::from(pw) + qx) * 4) as usize;
            kept.extend_from_slice(&data[at..at + 4]);
        }
    }
    kept
}

#[test]
fn in_every_style_a_focused_field_draws_its_frame_otherwise() {
    for style in every_style() {
        let mut rt = window(style, "magnet:?xt=urn:btih:00000000000000000000000000000000000000aa");
        let field = rect(&rt, FIELD);
        rt.update(|_, tx| tx.blur());
        wait(&mut rt, 0.5);
        assert!(!flags().focused, "{}: unfocused", style.id());
        let unfocused = frame_pixels(&mut rt, field, 8.0, 3.0);
        tap(&mut rt, FIELD);
        wait(&mut rt, 0.5);
        assert!(flags().focused, "{}: focused", style.id());
        let focused = frame_pixels(&mut rt, field, 8.0, 3.0);
        assert!(unfocused != focused, "{}: the frame draws the same focused and not", style.id());
    }
}

#[test]
fn in_every_style_a_refused_link_shows_its_note_and_moves_nothing() {
    for style in every_style() {
        let mut rt = window(style, "not a link");
        tap(&mut rt, FIELD);
        wait(&mut rt, 0.5);
        let keyed = |rt: &Runtime<Phantom>| -> Vec<(String, [f32; 4])> {
            rt.elements().into_iter().filter(|e| !e.exiting).filter(|e| e.key.is_some()).map(|e| (e.path.clone(), e.rect)).collect()
        };
        let before = keyed(&rt);
        rt.key(key(Key::Enter));
        rt.frame(FRAME);
        wait(&mut rt, 0.5);
        assert!(flags().refused && flags().focused, "{}: refused, and still focused: {:?}", style.id(), flags());
        assert!(super::generated::rect_of(&rt, "add-note-content").is_some(), "{}: the note says why", style.id());
        assert_eq!(rt.state.magnet.text, "not a link", "{}: the text stays", style.id());
        let after = keyed(&rt);
        let moved: Vec<_> = before
            .iter()
            .filter_map(|(path, was)| after.iter().find(|(p, _)| p == path).filter(|(_, now)| now != was).map(|(_, now)| (path, was, now)))
            .collect();
        assert!(moved.is_empty(), "{}: nothing moves as the note comes: {moved:?}", style.id());
    }
}
