//! Persona 5: Jose's shop (#1324), after the shop in the game: a navy night sky, lemon and cream.
//! [SPEC](../../../../design/persona5/SPEC.md#persona-5-joses-shop) says what each part looks like and why.
//!
//! It goes in part by part. What's here is the sky behind its windows ([`sky`]) with what lies on it ([`backdrop`]), its letters ([`text`]),
//! its lists' rows ([`flag`]), titles ([`column_title`]), bars ([`progress`]) and speeds ([`plate`]), its buttons ([`button`]) and dropdowns ([`dropdown`]), its dialogs and sheets ([`dialog`]), its fields
//! ([`field`]), a panel's tabs ([`tabs`]), its marks ([`mark`]), its icons ([`icons`]), its menus ([`menu`]), the command palette
//! ([`finder`]), its tooltips ([`tip`]), the notices' popover and color picker ([`popover`]), its switch ([`switch`]), its
//! checkbox ([`checkbox`]), its choices of a few ([`choice`]), chips ([`chip`]), swatches ([`picture`]) and color picker ([`picker`]), the
//! App icons' tiles ([`tile`]) and the titles that fold ([`heading`]); every other block, and every case these don't draw, is still its
//! parent's, in these colors. It draws dark in Light and in Dark, and has no settings yet.
//!
//! Listed in Settings while it's begun; tests meet it only through `style::begun`.

mod backdrop;
mod button;
mod checkbox;
mod chip;
mod choice;
mod column_title;
mod comet;
mod destructive;
mod dialog;
mod dropdown;
mod field;
mod finder;
mod flag;
mod floats;
mod focus;
mod fonts;
mod heading;
mod icons;
mod mark;
mod menu;
mod nebula;
mod notice;
mod palette;
mod picker;
mod picture;
mod plate;
mod popover;
mod progress;
mod shapes;
mod sky;
mod stars;
mod sway;
mod switch;
mod tabs;
mod text;
mod tile;
mod tip;
mod title;
mod toggle;

use std::rc::Rc;

use kit::style::setting::{Setting, Values};
use kit::style::{Built, Colors, Parent, Spacing, Style};
use kit::{Backdrop, Blocks, Ground, Grounds, Icon, Shape, Tokens};

pub struct Jose;

pub static JOSE: Jose = Jose;

impl Style for Jose {
    fn id(&self) -> &'static str {
        "joses-shop"
    }

    fn name(&self) -> &'static str {
        "Persona 5: Jose's shop"
    }

    fn fonts(&self) -> &'static [&'static [u8]] {
        &fonts::FILES
    }

    fn settings(&self) -> &'static [Setting] {
        &[]
    }

    fn build(&self, _: &Values, parent: Parent) -> Built {
        let parent = parent(true);
        let mut tokens = palette::tokens(parent.tokens);
        // A dialog's × and a dropdown's arrow are rune-kit's to draw, from these.
        tokens.glyph.close = icons::icon(Icon::Close);
        tokens.glyph.chevron_down = icons::icon(Icon::Unfolded);
        tokens.glyph.chevron_up = icons::icon(Icon::SortAscending);
        let colors = Colors::of(&tokens);
        let tape = palette::on_tape(tokens.clone());
        // What floats is set in the shop's face where it's the kit's to set: a menu's items.
        let raised = floats::raised(Tokens { colors: colors.clone(), kit: tokens.clone() });
        // What one types on in the command palette: its magnifier is navy.
        let mut slip = tokens.clone();
        slip.c.icon_base = rune::Color::srgb(finder::SEARCH_INK);
        // Each draws the cases its parent leaves it, and hands it the rest.
        let was = parent.blocks.clone();
        let floats = was.backdrop.draw.clone();
        let (buttons, highlights, fields, marks) = (was.button, was.highlight, was.field, was.mark);
        let (toggles, pictures) = (was.toggle, was.picture);
        Built {
            tokens,
            colors,
            blocks: Blocks {
                button: Rc::new(move |ui, b, wiring| button::button(ui, b, wiring, &buttons)),
                highlight: Rc::new(move |ui, d, content, wiring| match d.shape {
                    // A menu's rows, which the focus lights.
                    Shape::Item if d.lit_by_focus => menu::highlight(ui, d, content, wiring),
                    _ => flag::highlight(ui, d, content, wiring, &highlights),
                }),
                field: Rc::new(move |ui, d, editor, wiring| field::field(ui, d, editor, wiring, &fields)),
                mark: Rc::new(move |ui, d| mark::mark(ui, d, &marks)),
                toggle: Rc::new(move |ui, t, wiring| toggle::toggle(ui, t, wiring, &toggles)),
                picture: Rc::new(move |ui, d| picture::picture(ui, d, &pictures)),
                picker: Rc::new(picker::picker),
                progress_bar: Rc::new(progress::bar),
                surface: dialog::slot(),
                column_title: Rc::new(column_title::column_title),
                icons: Rc::new(icons::icon),
                segments: tabs::slot(&was.segments),
                text: text::block(&was.text),
                backdrop: Backdrop {
                    draw: Rc::new(move |ui, d, el| backdrop::backdrop(ui, d, el, &floats)),
                    // Each row draws its own.
                    table_lines: rune::Color::TRANSPARENT,
                    exit: Some(menu::CLOSES),
                    // A menu's viewport reaches past its pane for the flag: the stock bar would lie out there too.
                    scroll_thumb: Some(menu::THUMB),
                    draws_tips: true,
                    ..was.backdrop
                },
                ..parent.blocks
            },
            grounds: Grounds {
                // The lists' flag is lemon; what's chosen anywhere else is the parent's.
                chosen: Rc::new(|ui| {
                    let flagged = ui.ground() == Ground::Panel || ui.ground() == Ground::Raised && ui.within().sole;
                    flagged.then(|| rune::Color::srgb(palette::INK))
                }),
                foot: Some(Tokens { colors: Colors::of(&tape), kit: tape }),
                raised: Some(raised),
                slip: Some(Tokens { colors: Colors::of(&slip), kit: slip }),
                ..parent.grounds
            },
            spacing: Spacing {
                toolbar: 46.0,
                toolbar_gap: 14.0,
                under_toolbar: 3.0,
                margin: 10.0,
                // Where a chosen row's flag glows past its card.
                list_bleed: 6.0,
                row_step: flag::ROW_STEP,
                // The room under the pane's name for its paper, and past it (and for the rename field's tape).
                field_margin: title::MARGIN,
                menu_pad: menu::PAD,
                menu_rule: menu::RULE,
                menu_bleed: menu::BLEED,
                tail: popover::TAIL,
                pane_ends: 10.0,
                foot_ends: 20.0,
                // A refused link's words on one line.
                note: 360.0,
                ..finder::room(&parent.spacing)
            },
            ..parent
        }
    }
}
