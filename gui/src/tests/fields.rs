//! Styles draw their own text fields around Phantom's editor (ADR 0016): for every style and every
//! style begun, typing reaches the value, a focused field draws its focus, a refused value
//! shows its note with nothing moving, and a field that's off takes nothing and draws its own off
//! look.

use rune::{Key, KeyEvent, Mods, Runtime, TextEdit};

use super::wired::{every_style, in_style_with};
use super::{FRAME, settle, tap, wait};
use crate::model::Phantom;
use crate::service::MemoryService;
use crate::ui::{FIELDS_BUILT, FieldFlags};

const FIELD: &str = "magnet-field";

/// The main window in `style` with the link field holding `text`.
fn window(style: &'static dyn crate::style::AppStyle, text: &str) -> Runtime<Phantom> {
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
        assert_eq!(
            flags(),
            FieldFlags { focused: true, refused: false, empty: false, disabled: false },
            "{}: the slot sees it",
            style.id()
        );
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

/// The link field's handlers, as the kit sample style's field was last handed them.
fn kit_field() -> super::wired::KitField {
    super::wired::KIT_FIELDS.with(|f| f.borrow().iter().rev().find(|(k, _)| k == FIELD).expect("the kit field was built").1.clone())
}

#[test]
fn a_kit_field_changes_and_submits_through_its_wiring() {
    let mut rt = window(super::wired::kit_style(), "");
    let (change, _) = kit_field();
    rt.update(move |s, tx| change(s, "not a link".to_owned(), tx));
    settle(&mut rt);
    assert_eq!(rt.state.magnet.text, "not a link", "the new text is Phantom's");
    assert!(!flags().empty, "and the slot sees it");
    let (_, submit) = kit_field();
    rt.update(move |s, tx| submit(s, tx));
    rt.frame(FRAME);
    wait(&mut rt, 0.5);
    assert!(flags().refused, "submitting it is Phantom's Return: refused: {:?}", flags());
}

/// What an empty field says it takes is heard too, not only seen.
#[test]
fn in_every_style_an_empty_field_s_placeholder_is_heard() {
    for style in every_style() {
        let rt = window(style, "");
        assert!(rt.accessibility_json().to_string().contains("Paste a magnet link"), "{}", style.id());
    }
}

/// With no service to add to, the link field is off (#1012): its slot is told so and draws it
/// otherwise, and a tap neither focuses it nor lets typing in, whatever the style drew.
#[test]
fn in_every_style_the_link_field_with_no_service_is_off() {
    use crate::service::Connection;
    use client::connection::Lost;
    for style in every_style() {
        let mut rt = window(style, "magnet:?xt=urn:btih:00000000000000000000000000000000000000aa");
        let field = rect(&rt, FIELD);
        rt.update(|_, tx| tx.blur());
        wait(&mut rt, 0.5);
        let on = frame_pixels(&mut rt, field, 8.0, 3.0);
        rt.update(|s, _| s.connection = Connection::Lost { why: Lost::DidNotStart, retry_at: std::time::Instant::now() });
        wait(&mut rt, 0.8);
        assert!(flags().disabled, "{}: the slot is told it's off: {:?}", style.id(), flags());
        assert!(rt.accessibility_json().to_string().contains("Magnet link"), "{}: off, a screen reader still finds it", style.id());
        assert!(on != frame_pixels(&mut rt, field, 8.0, 3.0), "{}: off draws otherwise", style.id());
        tap(&mut rt, FIELD);
        rt.key(key(Key::Text("x".into())));
        settle(&mut rt);
        assert!(!flags().focused, "{}: a tap doesn't focus it", style.id());
        assert!(!rt.state.magnet.text.ends_with('x'), "{}: nothing typed reaches it", style.id());
    }
}

/// Phantom Thieves' field shakes sideways as it's refused, a few points either way and only
/// briefly, and not at all while the window reduces motion (#1012).
#[test]
fn a_refused_thieves_field_shakes_unless_motion_is_reduced() {
    use crate::style::thieves::field::SHAKEN;
    let style: &'static dyn crate::style::AppStyle = &crate::style::thieves::THIEVES;
    for reduced in [false, true] {
        let mut rt = window(style, "not a link");
        rt.set_system_reduced_motion(reduced);
        tap(&mut rt, FIELD);
        wait(&mut rt, 0.5);
        SHAKEN.with(|s| s.borrow_mut().clear());
        rt.key(key(Key::Enter));
        rt.frame(FRAME);
        wait(&mut rt, 0.6);
        assert!(flags().refused, "reduced {reduced}: refused");
        let shaken = SHAKEN.with(|s| s.borrow().clone());
        let most = shaken.iter().fold(0.0_f32, |m, d| m.max(d.abs()));
        if reduced {
            assert_eq!(most, 0.0, "no shake with motion reduced: {shaken:?}");
        } else {
            assert!((1.0..=8.0).contains(&most), "a shake of a few points: {shaken:?}");
            assert!(shaken.iter().any(|d| *d > 0.5) && shaken.iter().any(|d| *d < -0.5), "either way: {shaken:?}");
        }
        assert_eq!(shaken.last().copied(), Some(0.0), "reduced {reduced}: it's over within 0.6 s: {shaken:?}");
    }
}
