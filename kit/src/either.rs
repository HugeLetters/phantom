//! A choice of exactly two short values (the hex's `sRGB | P3`), for a style that draws it as one
//! control. Where no slot is filled it's drawn as [`Ui::segments`] draws any choice; a style that fills the `either`
//! slot ([`EitherSlot`]) draws it itself ([ADR 0016]), as Phantom Thieves does with its switch.
//!
//! It's a choice, not a toggle: a screen reader hears a group of two named options, Tab reaches the
//! one chosen and the arrows pick the other, as in every segmented choice. The pointer and Space take
//! it as one control, as they do a switch: a press anywhere on it, or of Space, picks the other option.
//!
//! [ADR 0016]: ../../docs/adr/0016-styles-build-input-blocks.md

use std::rc::Rc;

use rune::{El, Tx, TxHandler, el, row};

use super::Ui;
use super::wiring::{Attach, EitherWiring, Flags, Part, Parts, Tracked, Wiring};

/// Which of the two options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    First,
    Second,
}

/// One of the two: its word, the value it stands for, and the key of its radio.
pub struct EitherOption<'a, T> {
    pub key: String,
    pub word: &'a str,
    pub value: T,
}

/// A choice of two values of type `T` ([`Ui::either`]).
pub struct EitherOf<'a, T> {
    pub key: String,
    /// What's chosen, for a screen reader: "Hex is in".
    pub label: &'a str,
    pub options: [EitherOption<'a, T>; 2],
    pub chosen: T,
    /// First in the Tab order.
    pub first_focus: bool,
    pub disabled: bool,
}

/// What a style's slot draws from.
pub struct EitherData<'a> {
    /// The key of its local state ([`Ui::local`]).
    pub key: &'a str,
    pub words: [&'a str; 2],
    pub chosen: Which,
    pub flags: Flags,
}

/// Draws a choice of two from its data ([`EitherSlot`]).
pub type DrawEither = Rc<dyn Fn(&Ui, &EitherData, &EitherWiring) -> El>;
/// How wide a choice of these two words is.
pub type EitherWidth = Rc<dyn Fn([&str; 2]) -> f32>;

/// How a style draws a choice of two, and how wide it is with these words, for a row that lays out
/// round it.
#[derive(Clone)]
pub struct EitherSlot {
    pub draw: DrawEither,
    pub width: EitherWidth,
}

/// The part of a choice of two, for its wiring: its options' keys and words, and the one chosen.
pub struct Either {
    options: [(String, String); 2],
    chosen: Which,
}

impl Either {
    /// The two radios' keys and words, `selected` (0 or 1) chosen.
    pub(super) fn new(options: [(String, String); 2], selected: usize) -> Either {
        Either { options, chosen: if selected == 0 { Which::First } else { Which::Second } }
    }

    fn of(&self, which: Which) -> &(String, String) {
        &self.options[which as usize]
    }
}

impl Part for Either {
    fn role(&self) -> &'static str {
        "radiogroup"
    }

    /// The option chosen; as the press picks the other, the focus follows it.
    fn focuses(&self) -> Option<&str> {
        Some(&self.of(self.chosen).0)
    }

    /// The group holds two radios nothing draws, for the keys and a screen reader, under `part`,
    /// which takes the pointer for both. The flags are the group's: the focus going from one option to
    /// the other never left it, as it never leaves a switch that flips.
    fn attach(wiring: &Wiring<Either>, part: El, attach: Attach) -> Result<El, El> {
        let either = wiring.part();
        let press = wiring.press();
        let mut radios = row().w_full().h_full().absolute(0.0, 0.0);
        for (i, which) in [Which::First, Which::Second].into_iter().enumerate() {
            let (key, word) = either.of(which);
            let on = which == either.chosen;
            let radio = el().key(key.clone()).role("radio").label(word.clone()).focus_selected(on).position_in_set(i + 1, 2);
            let radio = radio.grow(1.0).h_full().no_focus_ring();
            // The press picks the option not chosen: an arrow or a screen reader presses that one, and
            // Space the one chosen, which has the focus. Picking that one again changes nothing.
            let radio = match press.clone() {
                Some(press) if on => radio.on_press(wiring.by_key(press)),
                Some(press) => radio.on_press(press),
                None => radio,
            };
            radios = radios.child(wiring.focusable(wiring.track_arrival(radio), on));
        }
        let mut part = wiring.track_pointer(part, attach);
        if let (true, Some(press)) = (attach.press, press) {
            part = part.on_press(press);
        }
        #[cfg(feature = "harness")]
        let part = part.test_id(super::wiring::WIRED);
        // Beside a leaning part the pointer is on nothing, rather than on the radios under it.
        let cover = el().a11y_hidden().preserve_focus_on_press(true).on_press(TxHandler::from_erased(|_, _| {})).child(part);
        // Apart from the part, whose own handler of a press tracks it: an element holds one.
        let cover = wiring.focused_by_press(cover);
        let group =
            el().role(wiring.part().role()).label(wiring.label().to_owned()).focus_group().focus_follows().child(radios).child(cover);
        let group = wiring.track_group(group, attach);
        Ok(if attach.key { group.key(wiring.key().to_owned()) } else { group })
    }
}

impl Ui {
    /// A choice of two as the look's style draws it, picking a value by calling `on_pick` with it.
    /// `None` in a look whose style leaves it to Phantom's segmented choice.
    pub fn either<S: 'static, T: Copy + PartialEq + 'static>(&self, of: EitherOf<T>, on_pick: impl Fn(&mut S, T) + 'static) -> Option<El> {
        let slot = self.blocks.either.clone()?;
        let [first, second] = of.options;
        let words = [first.word, second.word];
        let (chosen, other) = if of.chosen == first.value { (Which::First, second.value) } else { (Which::Second, first.value) };
        let part = Either { options: [(first.key, first.word.to_owned()), (second.key, second.word.to_owned())], chosen };
        let parts = Parts {
            key: of.key.clone(),
            label: of.label.to_owned(),
            disabled: of.disabled,
            press: Some(TxHandler::new(move |s: &mut S, _: &mut Tx| on_pick(s, other))),
            when_disabled: None,
            takes_focus: true,
            first_focus: of.first_focus,
            tab_stop: true,
            default: false,
            on_part: None,
        };
        let wiring = EitherWiring::new(part, parts, self.local::<Tracked>(&of.key), self.locals.clone());
        let data = EitherData { key: &of.key, words, chosen, flags: wiring.flags() };
        #[cfg(feature = "harness")]
        super::wiring::BUILT.with(|b| b.borrow_mut().push((of.key.clone(), data.flags)));
        let drawn = (slot.draw)(self, &data, &wiring);
        Some(if wiring.claimed() { drawn } else { wiring.attach(drawn) })
    }

    /// How wide [`Ui::either`] is with `words`, in a look that draws it.
    pub(super) fn either_width(&self, words: [&str; 2]) -> Option<f32> {
        self.blocks.either.as_ref().map(|slot| (slot.width)(words))
    }
}
