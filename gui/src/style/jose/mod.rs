//! Persona 5: Jose's shop (#1324), after the shop in the game: a navy night sky, lemon and cream.
//! [SPEC](../../../../design/persona5/SPEC.md#persona-5-joses-shop) says what each part looks like and why.
//!
//! It goes in part by part. What's here is the sky behind its windows ([`sky`]) with the smoky cards that lie on it
//! ([`backdrop`]), and its colors; every other block is still its parent's, in these colors. It draws dark in Light and in
//! Dark, and has no settings yet.
//!
//! Only debug builds have it, until the user takes it: a build people install doesn't list it. Tests meet it only through
//! `style::begun`.

mod backdrop;
mod nebula;
mod palette;
mod shapes;
mod sky;

use kit::style::setting::{Setting, Values};
use kit::style::{Built, Colors, Parent, Style};
use kit::{Backdrop, Blocks};

pub struct Jose;

pub static JOSE: Jose = Jose;

impl Style for Jose {
    fn id(&self) -> &'static str {
        "joses-shop"
    }

    fn name(&self) -> &'static str {
        "Persona 5: Jose's shop"
    }

    fn settings(&self) -> &'static [Setting] {
        &[]
    }

    fn build(&self, _: &Values, parent: Parent) -> Built {
        let parent = parent(true);
        let tokens = palette::tokens(parent.tokens);
        let colors = Colors::of(&tokens);
        let floats = parent.blocks.backdrop.draw.clone();
        Built {
            tokens,
            colors,
            blocks: Blocks {
                backdrop: Backdrop {
                    draw: std::rc::Rc::new(move |ui, d, el| backdrop::backdrop(ui, d, el, &floats)),
                    ..parent.blocks.backdrop
                },
                ..parent.blocks
            },
            ..parent
        }
    }
}
