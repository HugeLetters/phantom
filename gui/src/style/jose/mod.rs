//! Persona 5: Jose's shop (#1324), after the shop in the game: a navy night sky, lemon and cream.
//! [SPEC](../../../../design/persona5/SPEC.md#persona-5-joses-shop) says what each part looks like and why.
//!
//! It goes in part by part. What's here is its colors; every block is still its parent's, in them. It draws dark in Light
//! and in Dark, and has no settings yet.
//!
//! Only debug builds have it, until the user takes it: a build people install doesn't list it. Tests meet it only through
//! `style::begun`.

mod palette;

use kit::style::setting::{Setting, Values};
use kit::style::{Built, Colors, Parent, Style};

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
        Built { tokens, colors, ..parent }
    }
}
