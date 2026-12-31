//! Which drawing of a part that has several is in use, until the user picks (#1324): `PHANTOM_JOSE_SWITCH`, `_CHECKBOX`, `_SEGMENTS`,
//! `_BUTTON`, `_TABS` and `_CHIPS`, each a number.

use std::cell::Cell;

fn asked(name: &str, most: u8, unasked: u8) -> u8 {
    std::env::var(name).ok().and_then(|n| n.parse().ok()).filter(|n| (1..=most).contains(n)).unwrap_or(unasked)
}

/// The switch: 1 a waxing moon, 2 a comet, 3 the shop's sign.
pub fn switch() -> u8 {
    asked("PHANTOM_JOSE_SWITCH", 3, 1)
}

/// The checkbox: 1 a star stuck on the box, 2 a moon in a ring.
pub fn checkbox() -> u8 {
    asked("PHANTOM_JOSE_CHECKBOX", 2, 1)
}

/// What a board on something dark is made of: 1 a window on the night, 2 paper with a cream lip, 3 printed tape.
pub fn button() -> u8 {
    BUTTON.get().unwrap_or_else(|| asked("PHANTOM_JOSE_BUTTON", 3, 2))
}

/// The mark of the tab that's shown: 1 a crescent it lies in, 2 a panel of an awning, 3 a sheet of paper.
pub fn tabs() -> u8 {
    asked("PHANTOM_JOSE_TABS", 3, 2)
}

/// The mark of a chip in use: 1 a crescent and a star, 2 a flower's outline.
pub fn chips() -> u8 {
    CHIPS.get().unwrap_or_else(|| asked("PHANTOM_JOSE_CHIPS", 2, 2))
}

thread_local! {
    pub static BUTTON: Cell<Option<u8>> = const { Cell::new(None) };
    pub static CHIPS: Cell<Option<u8>> = const { Cell::new(None) };
    static SEGMENTS: Cell<Option<u8>> = const { Cell::new(None) };
}

/// A choice of a few values: 1 a flag in a glass track, 2 price tags.
pub fn segments() -> u8 {
    SEGMENTS.get().unwrap_or_else(|| asked("PHANTOM_JOSE_SEGMENTS", 2, 1))
}

/// What `build` builds has drawing `n` of a choice.
pub fn with_segments<T>(n: u8, build: impl FnOnce() -> T) -> T {
    SEGMENTS.set(Some(n));
    let built = build();
    SEGMENTS.set(None);
    built
}
