//! What a tab shows, a kit part: [`Ui::tab_page`].

use rune::{Anim, Curve, Easing, El, Transition, col};

use super::Ui;

/// How long what's on the page of a tab just picked takes to fade in.
const FADES_IN: f32 = 0.12;

/// The form tried, `PHANTOM_TAB_FADE`: 0 at once, 1 the two pages through each other (*Files* and *Info* before), 2 the new
/// one alone. And `PHANTOM_TAB_MS`. To be dropped.
pub fn form() -> u8 {
    std::env::var("PHANTOM_TAB_FADE").ok().and_then(|f| f.parse().ok()).unwrap_or(2)
}

fn fades_in() -> f32 {
    std::env::var("PHANTOM_TAB_MS").ok().and_then(|f| f.parse::<f32>().ok()).map_or(FADES_IN, |ms| ms / 1000.0)
}

impl Ui {
    /// What the tab `key` shows, `page` built with the page's own `Ui`. As another tab is picked, the last one's page is gone
    /// at once, and this one's frame, its cards, is there as soon; what's on them fades in ([`Ui::on_page`]), so the two
    /// never show through each other and the ground never shows through a card.
    pub fn tab_page(&self, key: &str, page: impl FnOnce(&Ui) -> El) -> El {
        let ui = Ui { on_tab: true, ..self.clone() };
        let slot = col().key(format!("tab-page-{key}")).w_full().child(page(&ui));
        if form() == 1 { slot } else { slot.transition(Transition::none()) }
    }

    /// `content` of a tab's page, fading in with it where it stands; anywhere else, as it is. Motion reduced, it's there at
    /// once. In a holder of its own: a look may draw a row's plate in the element it's given.
    pub(crate) fn on_page(&self, content: El) -> El {
        self.comes(content, true)
    }

    fn comes(&self, content: El, lands: bool) -> El {
        if !self.on_tab || form() == 1 {
            return content;
        }
        let content = if form() == 0 || self.reduced_motion() {
            content.transition(Transition::none()).mount_whole()
        } else {
            content.transition(Transition::opacity()).transition_motion(Curve::tween(fades_in(), Easing::EASE_OUT), Anim::INSTANT)
        };
        // On Settings' page, whose changes land at once; all that's in it still does. Held, as a look may draw a row's plate in
        // the element it's given.
        if lands { col().w_full().child(content.animated_changes()) } else { content }
    }

    /// [`Ui::on_page`], for what a screen puts on a tab's page beside its cards.
    pub fn beside_cards(&self, content: El) -> El {
        self.on_page(content)
    }

    /// [`Ui::on_page`], for a page that is its tab's whole, with no cards, and whose own changes move.
    pub fn whole_page(&self, content: El) -> El {
        self.comes(content, false)
    }
}
