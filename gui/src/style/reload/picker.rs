//! The color picker's square and bar: the colors as they are, a thin line round each and the parent's mark on them. With the
//! keyboard one has the thin outline every control has.

use std::rc::Rc;

use rune::{El, Shape, el};

use super::capsule::{edged, outline};
use super::float::ROUND;
use super::motion::{Doing, Motion, PAD, drawn};
use super::palette::Palette;
use kit::{Picker, PickerData, Ui};

/// The picker's slot, in `pal`; the `parents` puts the mark at the picked color.
pub fn picker(ui: &Ui, d: &PickerData, field: El, pal: &Rc<Palette>, parents: &Picker) -> El {
    let (w, h) = d.size;
    let motion = Motion::of(ui, d.key, Doing { focused: d.focused, ..Default::default() });
    let (c, dark) = (pal.controls, pal.skin.deep);
    let ring = drawn(ui, &motion, move |m, [w, h]| match m.at.focus {
        much if much > 0.0 => outline(Shape::new(), [PAD, PAD, w, h], ROUND, much, c.outline, Some(dark)),
        _ => Shape::new(),
    });
    let line = drawn(ui, &motion, move |_, [w, h]| edged(Shape::new(), [PAD, PAD, w, h], ROUND, 1.0, c.edge));
    el().size(w, h).child(ring).child(parents(ui, d, field).no_focus_ring()).child(line)
}
