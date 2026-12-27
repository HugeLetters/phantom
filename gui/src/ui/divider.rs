//! The divider: the gap between two parts of a page that a drag moves (the list and the details pane), and
//! what a style shows there ([design/ui-kit.md](../../../design/ui-kit.md) §2, part 10). The kit makes the
//! gap: its height, its cursor, its drag and the hover. The look's slot draws in it.

use std::rc::Rc;

use rune::{Drag, El, Phase, Tx, el, row};

use super::Ui;

/// What a style draws a divider from.
pub struct DividerData<'a> {
    /// The gap's key, and that of its local state ([`Ui::local`]).
    pub key: &'a str,
    /// The pointer is over the gap, exactly where a press starts the drag. A press held on it keeps it so,
    /// wherever the pointer goes.
    pub hovered: bool,
    /// It's being dragged, until it's let go or the drag is cancelled, wherever the pointer is.
    pub dragging: bool,
    /// It can go further up, and down.
    pub up: bool,
    pub down: bool,
}

/// Draws in a divider's gap, whose content is centred in it. The gap has its size, its cursor and its drag
/// already, so what the slot adds takes no pointer.
pub type Divider = Rc<dyn Fn(&Ui, &DividerData, El) -> El>;

/// What the pointer does with a divider, kept between frames.
#[derive(Default)]
struct Pointer {
    over: bool,
    dragging: bool,
}

impl Ui {
    /// The divider keyed `key`, a gap `height` tall that can go further `[up, down]`; `on_drag` moves it.
    pub fn divider<S: 'static>(
        &self,
        key: &str,
        height: f32,
        [up, down]: [bool; 2],
        on_drag: impl Fn(&mut S, &mut Drag, &mut Tx) + 'static,
    ) -> El {
        let pointer = self.local::<Pointer>(&format!("{key}\u{0}divider"));
        let (over, held, locals) = (pointer.clone(), pointer.clone(), self.locals.clone());
        let gap = row()
            .key(key.to_owned())
            .w_full()
            .h(height)
            .center()
            .cursor(rune::Cursor::ResizeRow)
            .on_hover_change_any(move |inside, tx| {
                over.borrow_mut().over = inside;
                locals.hovers(tx);
            })
            .on_drag(move |s: &mut S, d: &mut Drag, tx: &mut Tx| {
                held.borrow_mut().dragging = d.phase != Phase::Up;
                on_drag(s, d, tx);
            });
        let p = pointer.borrow();
        let data = DividerData { key, hovered: p.over, dragging: p.dragging, up, down };
        #[cfg(test)]
        DIVIDERS.with(|b| b.borrow_mut().push([data.hovered, data.dragging, up, down]));
        (self.blocks.divider)(self, &data, gap)
    }
}

#[cfg(test)]
thread_local! {
    /// Each divider built: hovered, dragging, up, down.
    pub static DIVIDERS: std::cell::RefCell<Vec<[bool; 4]>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Phantom's: a grip in its middle, the same whatever the pointer does.
pub(super) fn phantom(ui: &Ui, _: &DividerData, gap: El) -> El {
    gap.child(el().w(36.0).h(4.0).radius(2.0).fill(ui.k.c.border_weak))
}
