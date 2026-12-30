//! The grounds: the scenery behind each window, the list straight on it, the details pane nearly opaque
//! over it ([`plunge`]), and Settings' cards a little less so. What floats is the parent's, from [`super::float`]'s tokens, but
//! for the open notice ([`super::notice`]). That and the command palette come and go by [`super::wipe`], the rest by
//! [`notice::fading`].

use std::rc::Rc;

use rune::El;

use super::full_moon::Water;
use super::palette::Palette;
use super::scenery::scenery;
use super::wipe::Form;
use super::{columns, float, notice, opening, plunge, wipe};
use kit::backdrop::DrawBackdrop;
use kit::{BackdropData, Backing, Float, PanelPlace, Ui, WindowPlace};

/// The Backdrop's slot, in `pal`, its water moving as `water` says; the `parents` draws what floats.
pub fn backdrop(ui: &Ui, d: &BackdropData, el: El, pal: &Rc<Palette>, water: Water, parents: &DrawBackdrop) -> El {
    let skin = &pal.skin;
    match d.backing {
        Backing::Window(place) => {
            let list = place == WindowPlace::Main;
            if list {
                plunge::window_drawn(ui);
            }
            opening::window_drawn(ui, el.fill(skin.deep).child(scenery(ui, d.key, pal, list, water)))
        }
        // The list is open: the scenery is its ground.
        Backing::Panel(PanelPlace::Above) => plunge::list_drawn(ui, el),
        Backing::Header => columns::header(ui, el, pal),
        Backing::Panel(PanelPlace::Foot) | Backing::Row | Backing::UnderHead { .. } | Backing::Cut { .. } => el,
        // Upright and square, with no track, over the light of the row beside it.
        Backing::ScrollThumb => el.fill(pal.controls.chosen).paint_order(1),
        Backing::Panel(PanelPlace::Below) => plunge::pane(ui, d.key, el, pal),
        Backing::Card => {
            // The box of what floats, on the scenery.
            let (round, edge) = (float::ROUND, pal.modal.edge);
            el.radius(round).fill(skin.card.alpha(pal.shares.card)).clip_rounded(round).border(1.0, edge)
        }
        Backing::Float(Float::Popover { tail: Some(at) }) => notice::notice(ui, d, notice::ground(ui, el, at, pal), at, pal),
        Backing::Float(Float::Palette) => {
            let el = parents(ui, d, el);
            wipe::wiped(ui, d, el, Form::square(), pal)
        }
        Backing::Float(kind) => {
            let el = parents(ui, d, el);
            let el = if matches!(kind, Float::Menu { .. }) { el.border(1.0, pal.modal.edge) } else { el };
            notice::fading(ui, d, el)
        }
        Backing::Rule | Backing::Search => parents(ui, d, el),
    }
}
