//! The kit and Phantom Thieves in one window, to see them and to start an app from:
//! `cargo run -p thieves --example showcase`. For a headless picture add `-- --snap page.png`; with a menu or a
//! dialog open, `-- --scene dialog --at 1.5 --snap page.png` (a float needs a few frames to open).
//!
//! An app keeps a [`Ui`] (the look) and a [`Locals`] (what the blocks remember between frames), hands the style's
//! fonts to Rune, and builds its view from `Ui`'s blocks. Floats (menus, dialogs) go in a layer beside the page.

use kit::style::setting::Values;
use kit::style::{Built, Style};
use kit::{Asks, At, Bar, DialogButtons, Doing, Entry, Locals, ProgressData, Role, ToggleKind, Ui};
use rune::{App, AppSpec, Cx, El, TextEdit, Tx, col, row};
use thieves::THIEVES;

const SIZE: (f32, f32) = (640.0, 440.0);
const TABS: [&str; 3] = ["Palace", "Mementos", "Velvet Room"];

struct Showcase {
    ui: Ui,
    locals: Locals,
    fonts_added: bool,
    name: TextEdit,
    tab: usize,
    sneaking: bool,
    menu: bool,
    dialog: bool,
}

/// A style may build on the app's own look. Phantom Thieves is whole by itself and never asks for it.
fn no_parent(_dark: bool) -> Built {
    unreachable!("Phantom Thieves asked for a parent look")
}

impl Showcase {
    fn new() -> Self {
        Self {
            ui: Ui::of(THIEVES.build(&Values::defaults(THIEVES.settings()), no_parent)),
            locals: Locals::default(),
            fonts_added: false,
            name: TextEdit::new("Joker"),
            tab: 0,
            sneaking: true,
            menu: false,
            dialog: false,
        }
    }
}

/// Before each frame: the style's fonts, once, and the blocks' motion. Not `AppSpec::fonts`, which would put them in
/// place of Inter, Rune's own face, still wanted wherever a style names none.
fn poll(s: &mut Showcase, now: f64, tx: &mut Tx) -> bool {
    if !std::mem::replace(&mut s.fonts_added, true) {
        for font in THIEVES.fonts() {
            tx.add_static_font(font);
        }
    }
    s.locals.poll(now, tx)
}

fn view(s: &Showcase, cx: &mut Cx<Showcase>) -> El {
    s.locals.begin();
    let ui = &s.ui.in_window(&s.locals);
    cx.help_look(ui.help_look());
    ui.motion(cx);
    ui.in_room(cx.window_size());
    let sp = ui.spacing();
    let mut layer = Vec::new();

    let steal = ui.button("steal", "Steal it…").primary().on_press(|s: &mut Showcase| s.dialog = true).build();
    let more = ui.button("more", "More").opens(s.menu).on_press(|s: &mut Showcase| s.menu = !s.menu).build();
    let entries = ["Send calling card", "Call it off"].map(|label| Entry::Choice {
        id: label.into(),
        label: label.into(),
        value: None,
        hint: None,
        icon: None,
        checked: None,
    });
    let more = ui.menu_at_least(
        0.0,
        "menu",
        more,
        s.menu.then_some(At::Below),
        entries.into(),
        |s: &mut Showcase, _, _| s.menu = false,
        |s: &mut Showcase| s.menu = false,
        &mut layer,
    );
    let buttons = row().w_full().h(sp.toolbar).center_y().gap(sp.s5).child(steal).child(more);

    let tabs = ui.segments("tabs", "Place", &TABS, s.tab).tabs().on_pick(|s: &mut Showcase, i| s.tab = i);
    // A card's rows are built with the card's own `Ui`, which draws for what they sit on.
    let card = ui.card("card", |ui| {
        let name = ui.text_field("name", &s.name, "Code name").width(200.0).on_edit(|s: &mut Showcase| &mut s.name).build();
        let sneaking = ui.toggle("sneaking", "Sneaking", s.sneaking, ToggleKind::Switch);
        let sneaking = sneaking.on_toggle(|s: &mut Showcase| s.sneaking = !s.sneaking).build();
        let progress = ProgressData { key: "progress", doing: Doing::Running, words: "Infiltrating", bar: Bar::Fraction(0.6) };
        let progress = row().w(200.0).child(ui.progress_bar(&progress).grow(1.0));
        [
            ui.setting_row("name-row", "Code name", name, Vec::new()),
            ui.setting_row("sneaking-row", "Sneaking", sneaking, Vec::new()),
            ui.setting_row("progress-row", "Infiltration", progress, Vec::new()),
        ]
    });

    if s.dialog {
        let asks = Asks { key: "ask", title: "Steal the treasure?", name: None, kind: None, window: ui.window_size() };
        let close = |s: &mut Showcase| s.dialog = false;
        ui.dialog(
            asks,
            |ui| {
                let steal = ui.button("ask-steal", "Steal it").primary().default_button().on_press(close).build();
                let cancel = ui.button("ask-cancel", "Not yet").first_focus(true).on_press(close).build();
                let body = col().w_full().child(ui.text(Role::Text, "The owner will know by tomorrow.").build());
                (body, DialogButtons::new(steal).cancel(cancel))
            },
            close,
            |_: &mut Showcase, _, _| false,
            &mut layer,
        );
    }

    let title = ui.text(Role::Heading, "Phantom Thieves").build();
    let content = col().w_full().px(sp.margin).py(sp.page_top).gap(sp.s5).child(row().child(title));
    // `page` draws the style's background (here the poster), and `root` puts the floats over it.
    ui.root(ui.page("page", [content.child(buttons).child(tabs).child(card)]), layer)
}

fn main() {
    App::new(AppSpec {
        setup: Some(|s: &mut Showcase, waker| s.locals.wake_with(waker)),
        poll: Some(poll),
        scenes: &[("menu", |s| s.menu = true), ("dialog", |s| s.dialog = true)],
        ..AppSpec::new("Phantom Thieves", SIZE, Showcase::new, view)
    })
    .run();
}

#[cfg(test)]
mod tests {
    use rune::{Env, Runtime};

    use super::*;

    #[test]
    fn the_page_draws_with_its_menu_and_its_dialog() {
        let mut state = Showcase::new();
        (state.menu, state.dialog) = (true, true);
        let mut rt = Runtime::new(state, view, SIZE, Env { system_dark: true, scale: 1.0 });
        rt.poll = Some(poll);
        rt.set_system_reduced_motion(true);
        for _ in 0..3 {
            rt.frame(1.0 / 60.0);
            rt.settle_all();
        }
        let elements = rt.elements();
        for key in ["steal", "menu-menu", "tabs", "name", "sneaking", "progress-row", "card", "ask-steal"] {
            let shown = elements.iter().any(|e| e.key.as_deref() == Some(key) && e.rect[2] > 0.0 && e.rect[3] > 0.0);
            assert!(shown, "no {key}");
        }
        let pixels = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
        let rgba = pixels.rgba();
        let mut colors = rgba.as_chunks::<4>().0.iter();
        let first = colors.next().expect("a pixel");
        assert!(colors.any(|color| color != first), "one flat color");
    }
}
