//! What a screen reader hears of a block is the screen's words, which the kit puts on it ([ADR 0016]). A style only
//! draws: whatever else its slot returns is hidden, and a box it puts round a part isn't met.
//!
//! The kit marks the parts that hold the screen's words before a slot gets them, and finds them in what it returns.
//!
//! [ADR 0016]: ../../docs/adr/0016-styles-build-input-blocks.md

use rune::{El, el};

use super::wiring::WIRED;

/// The test id of what a slot is handed to draw round, while it has it.
const CONTENT: &str = "\u{0}content";
/// The same of what's the screen's or a kit component's to its last element.
const WHOLE: &str = "\u{0}whole";
/// The same of an element that is a part itself, or holds some.
const PART: &str = "\u{0}part";

fn mark(el: &El) -> Option<&str> {
    el.cold.a11y.more.as_deref()?.test_id.as_deref()
}

/// Marks `el`, heard with all that's in it.
pub(super) fn whole(el: El) -> El {
    el.test_id(WHOLE)
}

/// Marks `el`, heard itself, and in it only what's marked.
pub(super) fn part(el: El) -> El {
    el.test_id(PART)
}

/// `drawn` by a slot, of which only what's marked is heard.
pub(super) fn only(mut drawn: El) -> El {
    if !keep(&mut drawn, None) {
        hide(&mut drawn);
    }
    drawn
}

/// What a slot's `draw` makes round `content`, of which only `content` is heard, as the slot got it.
pub(super) fn round(content: El, draw: impl FnOnce(El) -> El) -> El {
    let own = (content.children.len(), mark(&content).unwrap_or_default().to_owned());
    let mut drawn = draw(content.test_id(CONTENT));
    if !keep(&mut drawn, Some(&own)) {
        hide(&mut drawn);
    }
    drawn
}

/// `el` with no name, description, tooltip or role a style gave it.
pub(super) fn wordless(mut el: El) -> El {
    strip(&mut el);
    el
}

/// Words heard where they're drawn in parts of which none is.
pub(super) fn said(words: &str) -> El {
    el().size(1.0, 1.0).absolute(0.0, 0.0).role("label").label(words)
}

fn strip(el: &mut El) {
    el.set_role_name("none");
    if el.cold.help.is_some() {
        el.cold_mut().help = None;
    }
    if el.cold.label.is_some() {
        el.cold_mut().label = None;
    }
    if el.cold.a11y.more.as_deref().is_some_and(|more| more.description.is_some()) {
        el.cold_mut().a11y.more().description = None;
    }
}

/// Whether `el` took a control's wiring itself, and isn't round what did.
pub(super) fn is_wired(el: &El) -> bool {
    mark(el) == Some(WIRED)
}

fn hide(el: &mut El) {
    el.cold_mut().a11y.hidden = true;
}

/// Hides what in `el` isn't the screen's; whether anything is. `content`: how many children of its own the element
/// marked [`CONTENT`] came with, and the mark it had.
fn keep(node: &mut El, content: Option<&(usize, String)>) -> bool {
    let (own, is_part) = match (mark(node), content) {
        (Some(WHOLE), _) => return true,
        (Some(CONTENT), Some((own, was))) => {
            *node = std::mem::replace(node, el()).test_id(was.clone());
            (*own, true)
        }
        (Some(PART | WIRED), _) => (0, true),
        _ => (0, node.cold.input.is_some()),
    };
    let kept: Vec<bool> = node.children.iter_mut().skip(own).map(|child| keep(child, content)).collect();
    if !is_part && !kept.contains(&true) {
        return false;
    }
    for (child, _) in node.children.iter_mut().skip(own).zip(kept).filter(|(_, kept)| !kept) {
        hide(child);
    }
    // One that takes a press says why a button's off.
    if !is_part && node.handlers.on_press.is_none() {
        strip(node);
    }
    true
}
