//! A window's page of settings, and what goes on one: tabs, a card of rows, a row with its label, a
//! switch, and an icon to pick.
//! `ui.window_page("settings", "Settings", tabs, Some(body), close)`.

use super::menu::{At, Entry};
use rune::{El, Live, ScrollSpec, Spring, col, el, icon, row, text};
use rune_kit::{ControlSize, SegmentedControl, Select, Switch};

/// What hears the pointer rest on a segment of a choice (its index) or leave it.
pub type OnRest<S> = std::rc::Rc<dyn Fn(&mut S, usize, bool)>;

/// How tall the tabs are.
const TABS: f32 = 28.0;

/// The room above and below the tabs in the title bar's band, so they never touch the window's edge.
pub const TABS_PAD: f32 = 10.0;

/// How tall the title bar's band is: the tabs, centred, with [`TABS_PAD`] above and below. The
/// body is under it.
pub const HEADER: f32 = TABS + 2.0 * TABS_PAD;

/// The room from a window's left edge to its traffic lights.
const LIGHTS_INSET: f32 = 7.0;

/// A window's title bar, with its traffic lights centred in its band: the one rule for both
/// windows. `band` is the band's height in view points, `zoom` the factor the window shows; the
/// band scales with the zoom and the lights (14 pt) don't, so the top is (band × zoom − 14) / 2,
/// in window points. The view sets it each run (`Cx::set_titlebar`).
pub fn titlebar(band: f32, zoom: f32) -> rune::Titlebar {
    let height = band * zoom;
    rune::Titlebar::new(height).traffic_lights(LIGHTS_INSET, (height - rune::Chrome::TRAFFIC_LIGHT) / 2.0)
}

/// How much of the window a sheet over it leaves free below; above, it leaves the title band
/// ([`HEADER`]) free: it fits its content up to the window less these, then scrolls.
const SHEET_MARGIN: f32 = 20.0;

use super::{Icon, Tone, Ui, keyed};

/// How big a chip is, square.
const CHIP: f32 = 22.0;

/// How big a chip's glyph is.
const GLYPH: f32 = 14.0;

/// How wide ◐'s ring is.
const DISC: f32 = 12.0;

/// How thick ◐'s outline is: the line weight of ☀ and ☾ (2 of their 24 units, at `GLYPH`).
const STROKE: f32 = GLYPH / 12.0;

/// How wide an in-use chip's outline is, and how far out from the chip.
const IN_USE: f32 = 2.0;
const IN_USE_GAP: f32 = 1.0;
/// How far an in-use outline reaches beyond its chip.
pub const CHIP_REACH: f32 = IN_USE + IN_USE_GAP;
/// The gap between neighbouring chips: their outlines (a chip's, with all three in use) leave 4 pt
/// between them, never touching.
const CHIPS_APART: f32 = 2.0 * CHIP_REACH + 4.0;

/// What a sheet runs on a press, on its state `S`.
type OnSheet<S> = Box<dyn Fn(&mut S)>;

/// What a chip of a theme's half, or of both, shows ([`Ui::half_chip`]): the look itself,
/// no style name.
pub struct HalfChip {
    /// ☀, ☾ or ◐.
    pub glyph: Icon,
    /// The page of each half it stands for: one, or the Light's then the Dark's, split diagonally.
    pub pages: Vec<rune::Color>,
    /// The text of each half it stands for, in the same order: its glyph's color on that page.
    pub texts: Vec<rune::Color>,
    /// The accent that outlines it while it's in use.
    pub accent: rune::Color,
    /// It's the current theme's half (◐: both), value for value.
    pub in_use: bool,
    /// What it's named, for a screen reader and the hover: what a press does, or, in use, why it
    /// does nothing.
    pub help: String,
}

impl Ui {
    /// A window's whole page (Settings, #257): `top` (its tabs) in the band, level with
    /// the traffic lights, over `body`, which scrolls when the window is short; nothing while
    /// `body` is `None` (the window is closed). `title` names the page for a screen reader; it
    /// isn't drawn. The page is modal, keyed `<key>-sheet`: once its body is new or nothing in it
    /// has the focus, the first control in its Tab order takes it, and Escape calls `on_close`.
    pub fn window_page<S: 'static>(&self, key: &str, title: &str, top: El, body: Option<El>, on_close: impl Fn(&mut S) + 'static) -> El {
        let k = &self.k;
        let page = col().w_full().h_full().fill(k.c.layer_01);
        let Some(body) = body else { return page };
        // The tabs centred in the band, level with the traffic lights ([`titlebar`]).
        let header = col().key("header").w_full().h(HEADER).center().window_drag().child(top);
        let body = col()
            .key("sheet-body")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .px(self.spacing.s7)
            .pb(self.spacing.s7)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(body);
        page.key(format!("{key}-sheet")).role("dialog").label(title.to_owned()).child(header).child(body).modal(false, on_close)
    }

    /// Tabs across the top of a page of settings: `labels`, `selected` showing; picking one calls `on_pick`
    /// with its index. Each tab is keyed `<key>-<index>`.
    pub fn tabs<S: 'static>(
        &self,
        key: &'static str,
        labels: &[&str],
        selected: usize,
        on_pick: impl Fn(&mut S, usize) + Clone + 'static,
    ) -> El {
        let control = SegmentedControl::new(labels, Some(selected)).label("Settings").fit().on_pick(move |s: &mut S, i, _| on_pick(s, i));
        row().center().child(keyed(key, control.build(&self.k)))
    }

    /// One of a few values, side by side, `selected` showing; picking one calls `on_pick` with its
    /// index. Each segment is keyed `<key>/#0/segment<index>`. Tab reaches the selected segment, the
    /// left and right arrows pick the previous and the next (wrapping), taking effect as a click
    /// does, and it shows the look's focus ring. `first_focus`: the selected segment is first in
    /// the Tab order, so the page focuses it as it opens. It's a radio group named `label`, its
    /// segments radios. Tab reaches it with Full Keyboard Access off too. The kit's
    /// `SegmentedControl` is drawn the same, but takes no Tab order.
    pub fn choice<S: 'static>(
        &self,
        key: String,
        label: &str,
        labels: &[&str],
        selected: usize,
        first_focus: bool,
        on_pick: impl Fn(&mut S, usize) + Clone + 'static,
    ) -> El {
        self.choice_of(key, label, labels, &[], None, Some(selected), first_focus, on_pick)
    }

    /// [`Ui::choice`] with `selected` none when nothing is picked (a top row over rows that differ,
    /// "mixed": no indicator is drawn), and with `helps`, what each segment does, in order: as its
    /// accessible description, and, with `on_rest`, which hears the pointer rest on a segment or
    /// leave it (its index, then `true` or `false`), for the caller's tooltip ([`Ui::explained`]).
    #[allow(clippy::too_many_arguments)]
    pub fn choice_of<S: 'static>(
        &self,
        key: String,
        label: &str,
        labels: &[&str],
        helps: &[&str],
        on_rest: Option<OnRest<S>>,
        selected: Option<usize>,
        first_focus: bool,
        on_pick: impl Fn(&mut S, usize) + Clone + 'static,
    ) -> El {
        let k = &self.k;
        let c = &k.c;
        let n = labels.len().max(1);
        let font = rune::TextStyle { line_height: 13.0, ..k.ty.ui };
        let indicator = el()
            .key("indicator")
            .h(self.spacing.row)
            .radius(k.radius.md)
            .fill(c.bg_base)
            .box_shadow(rune::Shadow { spread: 0.5, color: c.border_strong, ..Default::default() })
            .token_motion(k.motion.control)
            .a11y_hidden()
            .grid_cell(selected.unwrap_or(0));
        let mut group = row()
            .role("radiogroup")
            .focus_group()
            .label(label.to_owned())
            .h(self.spacing.row)
            .center_y()
            .radius(k.radius.md)
            .fill(c.layer_01)
            .box_shadow(rune::Shadow { spread: 0.5, color: c.border_base, ..Default::default() })
            .equal_columns(n);
        if selected.is_some() {
            group = group.child(indicator);
        }
        for (i, name) in labels.iter().enumerate() {
            let on = Some(i) == selected;
            let ink = if on { c.text_base } else { c.text_muted };
            let mut label = text((*name).to_owned()).key("label").font(font).color(ink).a11y_hidden();
            if !on {
                label = label.group_color(c.text_base);
            }
            let on_pick = on_pick.clone();
            let segment = row()
                .key(format!("segment{i}"))
                .role("radio")
                .focusable(true)
                .focus_selected(on)
                .focus_ring(2.0, 1.0, c.border_focus)
                .label((*name).to_owned())
                .position_in_set(i + 1, n)
                .grow(1.0)
                .shrink()
                .h(self.spacing.row)
                .px(self.spacing.s4)
                .center()
                .radius(k.radius.md)
                .grid_cell(i)
                .child(label)
                .on_press(move |s: &mut S| on_pick(s, i));
            let mut segment = super::tab_stop(segment);
            if let (Some(help), Some(on_rest)) = (helps.get(i), on_rest.clone()) {
                segment = self.explained(segment, help, move |s: &mut S, resting| on_rest(s, i, resting));
            }
            if !on {
                segment = segment.hover(c.hover).press(self.colors.pressed_over_hover);
            }
            group = group.child(if on && first_focus { segment.tab_index(1) } else { segment });
        }
        // As narrow as the cell it's in (an editor's half): the row shows it only where its labels
        // fit whole ([`Ui::choice_width`]), else a dropdown.
        el().key(key).min_w(0.0).shrink().child(group.min_w(0.0).shrink())
    }

    /// How wide [`Ui::choice`]'s segments of `labels` are with every label whole: equal columns,
    /// each the widest label and its padding.
    pub fn choice_width(&self, labels: &[&str]) -> f32 {
        let font = rune::TextStyle { line_height: 13.0, ..self.k.ty.ui };
        labels.len() as f32 * (widest(labels, font) + 2.0 * self.spacing.s4)
    }

    /// How wide [`Ui::dropdown`]'s (or [`Ui::popup_button`]'s) button is showing the longest of
    /// `options` whole: 8 before the value, then 4, the 16 pt chevron and 4.
    pub fn dropdown_width(&self, options: &[&str]) -> f32 {
        widest(options, rune::TextStyle { line_height: 16.0, ..self.k.ty.ui_medium }) + 32.0
    }

    /// How wide [`Ui::sheet_switch`] is.
    pub fn switch_width(&self) -> f32 {
        44.0
    }

    /// How wide [`Ui::color_swatch`] is.
    pub fn swatch_width(&self) -> f32 {
        super::color_picker::SWATCH
    }

    /// How a theme's editor row ([`Ui::halves_row`]), in halves `half` wide, lays out its
    /// `label` and controls: [`Fit::Aligned`] (every row's controls in one column, after a label
    /// column) where they fit beside it; else [`Fit::Compact`], the left control right after
    /// the label's own text, where they fit there; else [`Fit::Stacked`]. `needs[0]` is the left
    /// control's width, `needs[1]` the right one's, which sits beside the Join or Split. The left
    /// one, last on its line, may reach into its half's padding, short of the seam by `s1`, as
    /// Motion's does at 640 pt. A control that `shrinks` (a dropdown, which cuts its value with
    /// "…", see [`Ui::halves_room`]) never stacks: it's compact where the column leaves it less
    /// room than the label's text does. Unknown (`None`, before the first layout), the row is aligned.
    pub fn halves_fit(&self, half: Option<f32>, label: &str, needs: [f32; 2], shrinks: bool) -> Fit {
        let Some(half) = half else { return Fit::Aligned };
        let (s, inner) = (&self.spacing, half - 2.0 * self.spacing.s4);
        let left = inner + s.s4 - s.s1;
        let beside = |label: f32| label + s.s6 + needs[0] <= left && needs[1] + s.s6 + HALF_TOGGLE <= inner;
        if beside(HALF_LABEL) {
            Fit::Aligned
        } else if beside(self.row_label_width(label)) || shrinks {
            Fit::Compact
        } else {
            Fit::Stacked
        }
    }

    /// How wide a dropdown has in a [`Ui::halves_row`] `half` wide laid out as `fit`: on the left
    /// (the joined one's too) after the label, on the `right` beside the Join or Split. `None`
    /// before the first layout.
    pub fn halves_room(&self, half: Option<f32>, label: &str, fit: Fit, right: bool) -> Option<f32> {
        let (s, inner) = (&self.spacing, half? - 2.0 * self.spacing.s4);
        let label = match fit {
            Fit::Aligned => HALF_LABEL,
            _ => self.row_label_width(label),
        };
        Some(if right { inner - s.s6 - HALF_TOGGLE } else { inner + s.s4 - s.s1 - label - s.s6 })
    }

    /// How wide a dropdown has in a [`Ui::setting_row`] `row` wide ([`Fit::Compact`]): beside its
    /// `label`.
    pub fn setting_room(&self, row: Option<f32>, label: &str) -> Option<f32> {
        Some(row? - 2.0 * self.spacing.s4 - self.spacing.s6 - self.row_label_width(label))
    }

    /// How wide `label` is in the editor's rows, on one line.
    pub fn row_label_width(&self, label: &str) -> f32 {
        widest(&[label], self.k.ty.ui)
    }

    /// How wide a control has room for on a stacked line of its own: a half `half` wide, or a
    /// [`Ui::setting_row`] `half` wide. `None` before the first layout.
    pub fn stacked_room(&self, half: Option<f32>) -> Option<f32> {
        half.map(|half| half - 2.0 * self.spacing.s4)
    }

    /// How a [`Ui::setting_row`] `row` wide lays out its `label` and a control `control_width` wide:
    /// beside it ([`Fit::Aligned`]) where both fit whole, else [`Fit::Stacked`]. A control that
    /// `shrinks` (a dropdown, which cuts its value with "…") is [`Fit::Compact`]: beside the label,
    /// which keeps its text. Unknown (`None`, before the first layout), it's beside.
    pub fn setting_fit(&self, row: Option<f32>, label: &str, control_width: f32, shrinks: bool) -> Fit {
        let Some(row) = row else { return Fit::Aligned };
        match (shrinks, self.row_label_width(label) + self.spacing.s6 + control_width <= row - 2.0 * self.spacing.s4) {
            (true, _) => Fit::Compact,
            (false, true) => Fit::Aligned,
            (false, false) => Fit::Stacked,
        }
    }

    /// A pop-up button (`Phantom ⌄`) named `label`, showing `current` of `options`; `open`, its
    /// list under it, drawn into `layer` (the overlays over everything else), whose option a press
    /// chooses (`on_choose` with its index). A press on the button calls `on_toggle`, a press
    /// outside or Escape `on_close`. Keyed `key`: its button `<key>-trigger`, its options
    /// `<key>-content/…/option<index>`. `max_w`: the room it has, its value cut with "…" past it
    /// (the tooltip and the list read it whole). `first_focus`: first in the Tab order. Tab reaches it with
    /// Full Keyboard Access off.
    #[allow(clippy::too_many_arguments)]
    pub fn popup_button<S: 'static>(
        &self,
        key: String,
        label: &str,
        options: &[&str],
        current: usize,
        open: bool,
        first_focus: bool,
        on_toggle: impl Fn(&mut S) + 'static,
        on_close: impl Fn(&mut S) + 'static,
        on_choose: impl Fn(&mut S, usize) + Clone + 'static,
        max_w: Option<f32>,
        layer: &mut Vec<El>,
    ) -> El {
        let names: Vec<String> = options.iter().map(|o| (*o).to_owned()).collect();
        let select = Select::new(key.clone(), options)
            .label(label)
            .current(options.get(current).copied())
            .open(open)
            .on_toggle(on_toggle)
            .on_close(on_close)
            .on_choose(move |s: &mut S, chosen: &str, _| {
                if let Some(i) = names.iter().position(|n| n == chosen) {
                    on_choose(s, i)
                }
            })
            .build(&self.k, layer);
        let select = super::tab_stop(select).max_w(max_w.unwrap_or(f32::MAX)).help(options.get(current).copied().unwrap_or_default());
        let select = if first_focus { select.tab_index(1) } else { select };
        el().key(key).child(select)
    }

    /// [`Ui::popup_button`] for options too long for the kit's pop-up list, which is never wider
    /// than 160 pt and cuts them: the same button, its list a [`Ui::menu`] as wide as its longest
    /// option, a check at the chosen one. Keyed as `popup_button` is, but its options
    /// `<key>-menu-content/…`.
    #[allow(clippy::too_many_arguments)]
    pub fn dropdown<S: 'static>(
        &self,
        key: String,
        label: &str,
        options: &[&str],
        current: usize,
        open: bool,
        first_focus: bool,
        on_toggle: impl Fn(&mut S) + Clone + 'static,
        on_close: impl Fn(&mut S) + 'static,
        on_choose: impl Fn(&mut S, usize) + Clone + 'static,
        max_w: Option<f32>,
        layer: &mut Vec<El>,
    ) -> El {
        let button = Select::new(key.clone(), options)
            .label(label)
            .current(options.get(current).copied())
            .open(open)
            .on_toggle(on_toggle.clone())
            .trigger(&self.k)
            // Space opens it as a press does; Return does too, as it does a button.
            .on_key(move |s: &mut S, ev: &rune::KeyEvent, _: &mut rune::Tx| {
                let enter = ev.key == rune::Key::Enter && ev.mods == rune::Mods::default();
                if enter {
                    on_toggle(s);
                }
                enter
            });
        let button = button.max_w(max_w.unwrap_or(f32::MAX)).help(options.get(current).copied().unwrap_or_default());
        let button = if first_focus { button.tab_index(1) } else { button };
        let entries = options
            .iter()
            .enumerate()
            .map(|(i, name)| Entry::Choice {
                id: i.to_string().into(),
                label: (*name).to_owned(),
                hint: None,
                icon: (i == current).then_some(Icon::Check),
                checked: Some(i == current),
            })
            .collect();
        let pick = move |s: &mut S, id: &str, _: &mut rune::Tx| {
            if let Ok(i) = id.parse() {
                on_choose(s, i)
            }
        };
        let menu = self.menu(format!("{key}-menu"), button, open.then_some(At::Below), entries, pick, on_close, layer);
        el().key(key).child(menu)
    }

    /// A chip of a theme's half (or both): its glyph over its look, 22 pt square, keyed `key`.
    /// `on_apply`, if there's one, makes it a button, a press calling it; in use it's outlined in
    /// the half's accent and a press does nothing. Without `on_apply` it only shows. Either way its
    /// hover reads `help`. `first_focus`: first in the Tab order.
    pub fn half_chip<S: 'static>(&self, key: String, chip: HalfChip, first_focus: bool, on_apply: Option<OnSheet<S>>) -> El {
        let k = &self.k;
        let c = &k.c;
        let glyph =
            |ink: rune::Color, x: f32| icon(self.icon(chip.glyph), GLYPH).color(ink).absolute(x, (CHIP - GLYPH) / 2.0).a11y_hidden();
        let centre = (CHIP - GLYPH) / 2.0;
        // ◐ is two looks split along the diagonal from bottom-left to top-right: the Light's top-left,
        // the Dark's bottom-right. Each half is a square turned 45° (so its clip is a half-plane)
        // holding its half of a ring centred on the chip, in its own text color.
        let half = |page: rune::Color, ink: rune::Color, light: bool| {
            let (size, turn) = (2.0 * CHIP, std::f32::consts::FRAC_PI_4);
            // The square's centre is `size / 2` from the chip's centre, perpendicular to the seam.
            // The Light's reaches past the seam, under the Dark's: no hairline of the page behind shows on it.
            const UNDER: f32 = 1.0;
            let away = if light { UNDER - size / 2.0 } else { size / 2.0 } / std::f32::consts::SQRT_2;
            let (x, y) = (CHIP / 2.0 + away - size / 2.0, CHIP / 2.0 + away - size / 2.0);
            // The chip's centre in the square's own frame: the middle of the edge facing the seam.
            let on_seam = if light { size - UNDER - GLYPH / 2.0 } else { -GLYPH / 2.0 };
            let at = (size / 2.0 - DISC / 2.0, on_seam + GLYPH / 2.0 - DISC / 2.0);
            let ring = el().absolute(at.0, at.1).size(DISC, DISC).radius(DISC / 2.0).a11y_hidden();
            let mark = ring.key("ring").border(STROKE, ink);
            el().key(if light { "face-light" } else { "face-dark" })
                .absolute(x, y)
                .size(size, size)
                .fill(page)
                .clip_rounded(0.0)
                .rotate(-turn)
                .child(mark)
        };
        let face = match (chip.pages.as_slice(), chip.texts.as_slice()) {
            ([light, dark], [light_text, dark_text]) => el()
                .key("face")
                .absolute(0.0, 0.0)
                .size(CHIP, CHIP)
                .child(half(*light, *light_text, true))
                .child(half(*dark, *dark_text, false)),
            ([page], [text]) => el().key("face").absolute(0.0, 0.0).size(CHIP, CHIP).fill(*page).child(glyph(*text, centre)),
            _ => el().key("face"),
        };
        let face = face.radius(k.radius.sm).clip_rounded(k.radius.sm);
        // A hairline over the look, so a chip the color of the window doesn't vanish; in use, an
        // outline 2 pt wide in the half's accent, 1 pt out from the chip.
        let edge = el().key("edge").absolute(0.0, 0.0).size(CHIP, CHIP).radius(k.radius.sm).border(1.0, c.border_base).a11y_hidden();
        let ring = chip.in_use.then(|| {
            el().key("in-use")
                .absolute(0.0, 0.0)
                .size(CHIP, CHIP)
                .radius(k.radius.sm)
                .outline(IN_USE, IN_USE_GAP, chip.accent)
                .a11y_hidden()
        });
        let mut chip_el =
            el().size(CHIP, CHIP).radius(k.radius.sm).child(face).child(edge).children(ring).label(chip.help.clone()).help(chip.help);
        if let Some(on_apply) = on_apply {
            chip_el = chip_el.role("button").focusable(true).focus_ring(2.0, 1.0, c.border_focus);
            if !chip.in_use {
                chip_el = chip_el.hover(c.hover).press(self.colors.pressed_over_hover).on_press(move |s: &mut S| on_apply(s));
            }
            chip_el = if first_focus { chip_el.tab_index(1) } else { chip_el };
        } else {
            chip_el = chip_el.role("img");
        }
        el().key(key).child(chip_el)
    }

    /// The column of a theme row's Edit…, as wide as the "Cancel" under it in Save as…'s line, so the
    /// two stand at one x; `edit` fills it.
    pub fn theme_edit_column(&self, edit: El) -> El {
        self.button_column("edit-column", "edit-sizer", edit, "Cancel")
    }

    /// The last column of a theme row, as wide as a "Save as…" button, the widest it holds; Save as…'s
    /// line puts its Save or Replace in the same column. `last` fills it.
    pub fn theme_last_column(&self, last: El) -> El {
        self.button_column("last", "last-sizer", last, "Save as…")
    }

    /// `button`, filling a column as wide as a button labelled `widest` (an unseen one in the same cell).
    fn button_column(&self, key: &str, sizer: &str, button: El, widest: &str) -> El {
        let sizer = self.button(sizer, widest).disabled(true).build().opacity(0.0).a11y_hidden().inert().grid_cell(0);
        el().key(key.to_owned()).equal_columns(1).child(button.w_full().grid_cell(0)).child(sizer)
    }

    /// A row of the themes: `name`, then columns: `both` (◐; empty for the current theme),
    /// `light`, `dark`, `edit` and `last`, which go under the name, right-aligned, when the window is
    /// too narrow for one line. The columns are the same width in every row, so they line up; the
    /// last is as wide as a "Save as…" button, the widest it holds.
    #[allow(clippy::too_many_arguments)]
    pub fn theme_row(&self, key: &str, name: &str, both: Option<El>, light: El, dark: El, edit: El, last: El) -> El {
        let k = &self.k;
        let name = text(name.to_owned()).font(k.ty.ui).color(k.c.text_base).grow(1.0).min_w(96.0).wrap();
        let both = both.unwrap_or_else(|| el().key("no-both").size(CHIP, CHIP).a11y_hidden());
        // An unseen "Save as…" in the same cell sets its width; the real button fills it.
        let last = self.theme_last_column(last);
        let edit = self.theme_edit_column(edit);
        let chips = row().gap(CHIPS_APART).center_y().child(both).child(light).child(dark);
        let controls = row().gap(self.spacing.s3).center_y().child(chips).child(edit).child(last);
        row()
            .key(key.to_owned())
            .w_full()
            .min_h(self.spacing.setting_row)
            .px(self.spacing.s4)
            .py(self.spacing.s2)
            .gap(self.spacing.s6)
            .center_y()
            .flex_wrap()
            .justify_end()
            .child(name)
            .child(controls)
    }

    /// A sheet over the window (a theme's editor, the App icon's tiles): `title` over
    /// `body`, and Done right under it, `on_cancel`'s Cancel (`<key>-cancel`) left of it if there's
    /// one; as tall as they are, up to the window less the title band above and 20 pt below, past
    /// which the body
    /// scrolls; up to `max_w` wide. Modal, keyed `<key>-sheet`, over a scrim. Escape calls
    /// `on_escape`, Done `on_done`, as does Return wherever the focus is (Done is the default
    /// button), unless the focused control takes Return itself. Tab reaches Cancel and Done with
    /// Full Keyboard Access off. The overlays to draw it with ([`Ui::root`]).
    #[allow(clippy::too_many_arguments)]
    pub fn over_sheet<S: 'static>(
        &self,
        key: &str,
        title: &str,
        max_w: f32,
        body: El,
        on_escape: impl Fn(&mut S) + 'static,
        leading: Option<El>,
        on_cancel: Option<OnSheet<S>>,
        on_done: impl Fn(&mut S) + 'static,
    ) -> Vec<El> {
        let k = &self.k;
        let header = row()
            .key("header")
            .w_full()
            .px(self.spacing.s7)
            .pt(self.spacing.s7)
            .pb(self.spacing.s4)
            .child(text(title.to_owned()).font(k.ty.ui_medium.lh(16.0)).color(k.c.text_base));
        // A hairline right under the body, the card's width, drawn only while the body can scroll.
        let scrolls = rune::runtime_slot(|| BodyScrolls(Live::new(0.0)), None).borrow().0.clone();
        let watch = scrolls.clone();
        let body = col()
            .key("body")
            .w_full()
            .shrink()
            .min_h(0.0)
            .px(self.spacing.s7)
            .scroll(ScrollSpec { stick_bottom: false })
            .on_scroll_offset(move |at| {
                watch.set(if at.max[1] > 0.5 { 1.0 } else { 0.0 });
            })
            .child(body);
        let rule = col().key("body-rule-pad").w_full().px(self.spacing.s7).a11y_hidden().child(
            el().key("body-rule")
                .w_full()
                .h(1.0)
                .fill(k.c.text_base.alpha(0.2))
                .a11y_hidden()
                .live_opacity(scrolls.smooth(Spring::new(0.15, 0.0))),
        );
        let done = self.button(format!("{key}-done"), "Done").primary().default_button().tab_stop().on_press(on_done).build();
        let mut buttons = super::DialogButtons::new(done).other_all(leading);
        if let Some(cancel) = on_cancel {
            buttons =
                buttons.cancel(self.button(format!("{key}-cancel"), "Cancel").tab_stop().on_press(move |s: &mut S| cancel(s)).build());
        }
        let done = col().w_full().px(self.spacing.s7).py(self.spacing.s5).child(self.dialog_buttons(buttons));
        let panel = col()
            .key(format!("{key}-sheet"))
            .role("dialog")
            .label(title.to_owned())
            .w_full()
            .shrink()
            .min_h(0.0)
            .max_w(max_w)
            .radius(k.radius.md)
            .fill(k.c.layer_01)
            .box_shadow(rune::Shadow { spread: 0.5, color: k.c.border_base, ..Default::default() })
            .child(header)
            .child(body)
            .child(rule)
            .child(done)
            .token_motion(k.motion.overlay)
            .modal(true, on_escape)
            .modal_click_outside(false);
        let scrim = el()
            .key(format!("{key}-scrim"))
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .fill(k.c.scrim)
            .token_motion(k.motion.overlay)
            .a11y_hidden();
        let layer = col()
            .key(format!("{key}-layer"))
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .px(self.spacing.s7)
            // Under the title band, so the traffic lights in it never sit on the sheet.
            .pt(HEADER)
            .pb(SHEET_MARGIN)
            .justify_center()
            .items_center()
            .child(panel);
        vec![scrim, layer]
    }

    /// A raised card of rows, with a hairline between each.
    pub fn card(&self, rows: impl IntoIterator<Item = El>) -> El {
        self.card_with_headers(rows.into_iter().map(|r| (r, false)))
    }

    /// [`Ui::card`] whose lines may be headers (`(line, true)`): a section's or a group's, with no
    /// hairline above or below it; rows keep theirs between them.
    pub fn card_with_headers(&self, lines: impl IntoIterator<Item = (El, bool)>) -> El {
        let k = &self.k;
        let lines: Vec<(El, bool)> = lines.into_iter().collect();
        let (first, last) = (lines.first().is_some_and(|l| l.1), lines.last().is_some_and(|l| l.1));
        // A header sits on a band of the window's color across the whole card, as in the one-style
        // layout ([`Ui::halves_card`]); rows keep the card's padding.
        let mut card =
            col().w_full().radius(k.radius.md).clip_rounded(k.radius.md).fill(k.c.bg_base).border(1.0, self.colors.border_on_page);
        if !first {
            card = card.child(el().w_full().h(self.spacing.s2).a11y_hidden());
        }
        let mut header_before = true;
        for (line, header) in lines {
            if header {
                card = card.child(col().w_full().px(self.spacing.s2).fill(k.c.page).child(line));
            } else {
                if !header_before {
                    card = card.child(
                        col().w_full().px(self.spacing.s2).child(el().h(1.0).mx(self.spacing.s4).fill(k.c.border_weak).a11y_hidden()),
                    );
                }
                card = card.child(col().w_full().px(self.spacing.s2).child(line));
            }
            header_before = header;
        }
        if !last {
            card = card.child(el().w_full().h(self.spacing.s2).a11y_hidden());
        }
        card
    }

    /// A row of a theme's editor, the sheet's body split down the middle: the left half is
    /// drawn entirely in the Light look and the right half entirely in the Dark one (`looks`, Light's
    /// then Dark's; backgrounds too). The left holds `label`, then the ☀ control, or, joined, the one
    /// control for both halves, left-aligned where a split row's ☀ control sits; the right holds the
    /// ☾ control (blank while joined), then `toggle` (its Join or Split, if any). Under the left
    /// half's line, `notes` in their tones. The columns are the same width in every row, so they
    /// line up. The row is keyed `key`, its halves `<key>-left` and `<key>-right`, its controls'
    /// cells `<key>-both-cell` while joined, else `<key>-light-cell` and `<key>-dark-cell`.
    ///
    /// `fit` ([`Ui::halves_fit`]) is how both halves lay out, so they stay aligned row by row: in a
    /// label column, right after the label's own text, or each half's controls on a line of their
    /// own, under the label on the left and the Join or Split on the right.
    #[allow(clippy::too_many_arguments)]
    pub fn halves_row(
        &self,
        key: &str,
        label: &str,
        cells: Halves,
        looks: [&Ui; 2],
        toggle: Option<El>,
        notes: Vec<(String, Tone)>,
        fit: Fit,
    ) -> El {
        let [light, dark] = looks;
        let cell = |content: Option<El>, key: String| {
            row().key(key).grow(1.0).min_w(0.0).min_h(self.spacing.halves_cell).center_y().children(content)
        };
        let (left_cell, right_cell) = match cells {
            Halves::Joined(control) => (cell(Some(control), format!("{key}-both-cell")), cell(None, format!("{key}-dark-cell"))),
            Halves::Split(a, b) => (cell(a, format!("{key}-light-cell")), cell(b, format!("{key}-dark-cell"))),
        };
        let name = text(label.to_owned()).font(light.tokens().ty.ui).color(light.tokens().c.text_base);
        let line = match fit {
            Fit::Stacked => col().w_full().child(row().w_full().min_h(STACK_HEAD).center_y().child(name.wrap())).child(left_cell),
            Fit::Compact => {
                let name = name.w(self.row_label_width(label));
                row().w_full().gap(self.spacing.s6).center_y().child(name).child(left_cell)
            }
            Fit::Aligned => row().w_full().gap(self.spacing.s6).center_y().child(name.w(HALF_LABEL).wrap()).child(left_cell),
        };
        let mut left = col().w_full().gap(self.spacing.s1).child(line);
        for (note, tone) in notes {
            let ink = if tone == Tone::Error { light.tokens().c.danger.fg } else { light.tone_color(tone) };
            left = left
                .child(text(note).key(format!("{key}-refused")).font(light.tokens().ty.text_small).color(ink).wrap().pb(self.spacing.s2));
        }
        let toggle = el().w(HALF_TOGGLE).center().children(toggle);
        let right = match fit == Fit::Stacked {
            true => col().w_full().child(row().w_full().min_h(STACK_HEAD).center_y().justify_end().child(toggle)).child(right_cell),
            false => row().w_full().gap(self.spacing.s6).center_y().child(right_cell).child(toggle),
        };
        self.halves_line(key, left, right, [light.tokens().c.bg_base, dark.tokens().c.bg_base])
    }

    /// A line of the editor in two halves, `left` on `pages[0]` and `right` on `pages[1]`, each
    /// grown to the line's height so the seam runs through unbroken; keyed `key`, its halves
    /// `<key>-left` and `<key>-right`.
    fn halves_line(&self, key: &str, left: El, right: El, pages: [rune::Color; 2]) -> El {
        let half = |content: El, page: rune::Color, which: &str, cell: usize| {
            col()
                .key(format!("{key}-{which}"))
                .grow(1.0)
                .min_w(0.0)
                .px(self.spacing.s4)
                .fill(page)
                .justify_start()
                .grid_cell(cell)
                .child(content)
        };
        row().key(key.to_owned()).w_full().equal_columns(2).child(half(left, pages[0], "left", 0)).child(half(right, pages[1], "right", 1))
    }

    /// The editor's rows in one card, split down the middle ([`Ui::halves_row`]): between each, one
    /// hairline across both halves (keyed `halves-rule-<n>`, its line `…-line`), the two looks'
    /// strong borders mixed half and half: a neutral mid tone, it reads on a light page and a dark
    /// one. The two halves' pages run under it, so the seam is unbroken. A line that's a section's
    /// header or a group's (`(line, true)`) has no hairline above or below it.
    pub fn halves_card(&self, lines: Vec<(El, bool)>, looks: [&Ui; 2]) -> El {
        let k = &self.k;
        let mut card = col().key("halves-card").w_full().radius(k.radius.md).clip_rounded(k.radius.md).border(1.0, k.c.border_weak);
        let [light, dark] = looks.map(|l| l.tokens().c);
        let ink = light.border_base.mix(dark.border_base, 0.5);
        let page = |c: rune::Color, cell: usize| el().grow(1.0).h(1.0).fill(c).grid_cell(cell).a11y_hidden();
        let mut after_header = true;
        for (i, (line, header)) in lines.into_iter().enumerate() {
            if i > 0 && !header && !after_header {
                let line_over = el().key(format!("halves-rule-{i}-line")).w_full().h(1.0).fill(ink).a11y_hidden();
                card = card.child(
                    row()
                        .key(format!("halves-rule-{i}"))
                        .w_full()
                        .h(1.0)
                        .equal_columns(2)
                        .child(page(light.bg_base, 0))
                        .child(page(dark.bg_base, 1))
                        .child(row().absolute(0.0, 0.0).w_full().h(1.0).px(self.spacing.s4).child(line_over)),
                );
            }
            after_header = header;
            card = card.child(line);
        }
        card
    }

    /// A section's header across both halves of the editor, each on its half's window color:
    /// [`Ui::section_title`] in the left half.
    pub fn section_header<S: 'static>(
        &self,
        key: &str,
        title: &str,
        open: Option<bool>,
        looks: [&Ui; 2],
        on_press: impl Fn(&mut S) + 'static,
    ) -> El {
        let [light, dark] = looks;
        let left = light.section_title(key, title, open, on_press);
        self.halves_line(&format!("{key}-header"), left, col().w_full(), [light.k.c.page, dark.k.c.page])
    }

    /// A section's title, keyed `<key>-title`; one that folds (`open` is `Some`) has a chevron and
    /// is pressed to open or close, keyed `<key>-section`, and Tab reaches it with Full Keyboard
    /// Access off.
    pub fn section_title<S: 'static>(&self, key: &str, title: &str, open: Option<bool>, on_press: impl Fn(&mut S) + 'static) -> El {
        let k = &self.k;
        let mut head = row().gap(self.spacing.s3).center_y();
        if let Some(open) = open {
            let glyph = if open { k.glyph.chevron_down } else { k.glyph.caret_right };
            head = head.child(icon(glyph, 12.0).color(k.c.text_muted).a11y_hidden());
        }
        head = head.child(text(title.to_owned()).font(k.ty.ui_medium).color(k.c.text_base).wrap());
        let left = col()
            .key(format!("{key}-{}", if open.is_some() { "section" } else { "title" }))
            .w_full()
            .pt(self.spacing.s6)
            .pb(self.spacing.s4)
            .child(head);
        match open {
            Some(open) => super::tab_stop(
                left.role("button")
                    .label(title.to_owned())
                    .expanded(open)
                    .focusable(true)
                    .focus_ring(2.0, 1.0, k.c.border_focus)
                    .on_press(on_press),
            ),
            None => left,
        }
    }

    /// A group's name inside a section ("Text", "Surfaces"), across both halves on their window
    /// colors, keyed `<key>`.
    pub fn group_header(&self, key: &str, name: &str, looks: [&Ui; 2]) -> El {
        let [light, dark] = looks;
        let k = &light.k;
        let left = text(name.to_owned()).font(k.ty.text_small_medium).color(k.c.text_muted).wrap().pt(self.spacing.s4).pb(self.spacing.s2);
        self.halves_line(key, left, col().w_full(), [light.k.c.page, dark.k.c.page])
    }

    /// The heading of a theme's editor's half, drawn in that half's look (`self`): ☀ Light
    /// or ☾ Dark on its card color, keyed `halves-header-light` or `-dark`.
    pub fn half_heading(&self, appearance_dark: bool) -> El {
        let k = &self.k;
        let (glyph, name, which) = if appearance_dark { (Icon::Dark, "Dark", "dark") } else { (Icon::Light, "Light", "light") };
        row()
            .key(format!("halves-header-{which}"))
            .w_full()
            .h(self.spacing.row)
            .px(self.spacing.s4)
            .gap(self.spacing.s2)
            .center_y()
            .fill(k.c.bg_base)
            .child(icon(self.icon(glyph), 12.0).color(k.c.text_muted).a11y_hidden())
            .child(text(name.to_owned()).font(k.ty.text_small).color(k.c.text_muted))
    }

    /// Over a theme's editor's shared rows, always: the two headings
    /// ([`Ui::half_heading`]) over their columns, the Light's in the left half, past the labels,
    /// the Dark's in the right.
    pub fn halves_header(&self, light: El, dark: El, looks: [&Ui; 2]) -> El {
        let left = row().w_full().gap(self.spacing.s6).child(el().w(HALF_LABEL)).child(light.grow(1.0).min_w(0.0));
        let right = row().w_full().gap(self.spacing.s6).child(dark.grow(1.0).min_w(0.0)).child(el().w(HALF_TOGGLE));
        self.halves_line("halves-header", left, right, looks.map(|l| l.tokens().c.bg_base))
    }

    /// A row's Join or Split: a small button that joins or splits it. Tab reaches it with Full
    /// Keyboard Access off.
    pub fn join_toggle<S: 'static>(&self, key: String, label: &str, accessible: &str, on_press: impl Fn(&mut S) + 'static) -> El {
        self.button(key, label).small().accessible(accessible).tab_stop().on_press(on_press).build()
    }

    /// A halves row's Join or Split, keyed `<prefix>-split` while it's `joined` and `<prefix>-join`
    /// while it's split, for a theme's editor and the App icon's Customize alike.
    pub fn join_control<S: 'static>(
        &self,
        prefix: &str,
        label: &str,
        joined: bool,
        split: impl Fn(&mut S) + 'static,
        join: impl Fn(&mut S) + 'static,
    ) -> El {
        let (what, shown, accessible) = match joined {
            true => ("split", "Split", format!("{label} for each Appearance")),
            false => ("join", "Join", format!("One {label} for both Appearances")),
        };
        self.join_toggle(format!("{prefix}-{what}"), shown, &accessible, move |s: &mut S| match joined {
            true => split(s),
            false => join(s),
        })
    }

    /// One setting: `label` on the left, `control` on the right, and under them `notes`, each in
    /// its tone: what the value means, why a value was refused.
    pub fn setting_row(&self, key: &str, label: &str, control: El, notes: Vec<(String, Tone)>) -> El {
        self.setting_row_in(key, label, control, notes, Fit::Aligned)
    }

    /// [`Ui::setting_row`] laid out as `fit` ([`Ui::setting_fit`]) says.
    pub fn setting_row_in(&self, key: &str, label: &str, control: El, notes: Vec<(String, Tone)>, fit: Fit) -> El {
        let notes: Vec<El> = notes.into_iter().map(|(note, tone)| self.setting_note(key, note, tone)).collect();
        self.setting_row_under(key, label, control, notes, fit)
    }

    /// [`Ui::setting_row_in`] with its lines under the label already built: a note
    /// ([`Ui::setting_note`]) or a path ([`Ui::path`]).
    pub fn setting_row_under(&self, key: &str, label: &str, control: El, notes: Vec<El>, fit: Fit) -> El {
        let k = &self.k;
        let name = text(label.to_owned()).font(k.ty.ui).color(k.c.text_base);
        // Beside its control, a row's notes sit tight under its label and the control is centred
        // against both; a row of one line is as tall as before.
        if matches!(fit, Fit::Aligned) && !notes.is_empty() {
            let left = col().grow(1.0).min_w(0.0).gap(self.spacing.s1).child(name.wrap()).children(notes);
            let line = row().w_full().min_h(self.spacing.setting_row).gap(self.spacing.s6).center_y().child(left).child(control);
            return col().key(key.to_owned()).w_full().px(self.spacing.s4).py(self.spacing.s3).child(line);
        }
        let line = match fit {
            Fit::Stacked => col()
                .w_full()
                .child(row().w_full().min_h(STACK_HEAD).center_y().child(name.wrap()))
                .child(row().w_full().min_h(self.spacing.setting_row).center_y().child(control)),
            Fit::Compact => {
                let name = name.grow(1.0).min_w(self.row_label_width(label));
                row().w_full().min_h(self.spacing.setting_row).gap(self.spacing.s6).center_y().child(name).child(control)
            }
            Fit::Aligned => row()
                .w_full()
                .min_h(self.spacing.setting_row)
                .gap(self.spacing.s6)
                .center_y()
                .child(name.grow(1.0).min_w(0.0))
                .child(control),
        };
        col().key(key.to_owned()).w_full().px(self.spacing.s4).py(self.spacing.s2).gap(self.spacing.s1).child(line).children(notes)
    }

    /// One note of the row keyed `key`, in its tone: a refusal has the error icon before its text
    /// ([`Ui::refusal_line`]), the rest are the text in the tone's color.
    pub fn setting_note(&self, key: &str, note: String, tone: Tone) -> El {
        let which = match tone {
            Tone::Error => "refused",
            // What's wrong now with what's set (a folder that can't be reached), apart from the note on the value.
            Tone::Warning => "problem",
            Tone::Normal | Tone::Muted | Tone::Good => "note",
        };
        let note_key = format!("{key}-{which}");
        match tone {
            Tone::Error => self.refusal_line(format!("{note_key}-icon"), Some(note_key), &note, None),
            Tone::Warning | Tone::Normal | Tone::Muted | Tone::Good => {
                text(note).key(note_key).font(self.k.ty.text_small).color(self.tone_color(tone)).wrap()
            }
        }
    }

    /// A setting's note that stays on one line, in its tone, with all of it `whole` on hover: its
    /// short wording is what shows. Only as a last resort, where even that doesn't fit (a narrow
    /// window, a large zoom), it wraps to a second line.
    pub fn setting_note_short(&self, key: &str, short: String, tone: Tone, whole: String) -> El {
        let which = if tone == Tone::Warning { "problem" } else { "note" };
        text(short).key(format!("{key}-{which}")).font(self.k.ty.text_small).color(self.tone_color(tone)).max_lines(2).help(whole)
    }

    /// On or off; a press calls `on_toggle`, which flips it in the app's state. `first_focus`: first
    /// in the Tab order, so the page focuses it as it opens. Off, its track is the look's strong
    /// border color, so it shows on a light card too.
    pub fn switch<S: 'static>(
        &self,
        key: impl Into<String>,
        label: &str,
        on: bool,
        first_focus: bool,
        on_toggle: impl Fn(&mut S) + 'static,
    ) -> El {
        keyed(key, self.switch_el(label, on, first_focus, on_toggle))
    }

    /// [`Ui::switch`] that Tab reaches with Full Keyboard Access off, for a sheet's controls, which
    /// all are Tab stops.
    pub fn sheet_switch<S: 'static>(
        &self,
        key: impl Into<String>,
        label: &str,
        on: bool,
        first_focus: bool,
        on_toggle: impl Fn(&mut S) + 'static,
    ) -> El {
        keyed(key, super::tab_stop(self.switch_el(label, on, first_focus, on_toggle)))
    }

    /// The switch itself, unkeyed.
    fn switch_el<S: 'static>(&self, label: &str, on: bool, first_focus: bool, on_toggle: impl Fn(&mut S) + 'static) -> El {
        let mut k = self.k.clone();
        k.c.layer_04 = k.c.border_strong;
        let switch = Switch::new(on).label(label).hide_label().control_size(ControlSize::Small).on_toggle(on_toggle).build(&k);
        if first_focus { switch.tab_index(1) } else { switch }
    }

    /// A chip under an App icon's tile: ◐ both halves (`half` `None`), ☀ Light, ☾ Dark (`Some(true)`),
    /// drawn as the themes' chips are, ☀ on `faces`' Light page and ☾ on its Dark one (each
    /// `(page, text)`), ◐ split between them; outlined while it's in use, when a press does
    /// nothing.
    pub fn icon_chip<S: 'static>(
        &self,
        key: String,
        half: Option<bool>,
        faces: [(rune::Color, rune::Color); 2],
        in_use: bool,
        help: String,
        on_press: impl Fn(&mut S) + 'static,
    ) -> El {
        let [(light_page, light_text), (dark_page, dark_text)] = faces;
        let (glyph, pages, texts) = match half {
            None => (Icon::Both, vec![light_page, dark_page], vec![light_text, dark_text]),
            Some(true) => (Icon::Dark, vec![dark_page], vec![dark_text]),
            Some(false) => (Icon::Light, vec![light_page], vec![light_text]),
        };
        let chip = HalfChip { glyph, pages, texts, accent: self.k.c.border_focus, in_use, help };
        self.half_chip(key, chip, false, Some(Box::new(on_press)))
    }

    /// A row of the App icon's list (a designed pair, or an icon): its `picture`, as tall as the
    /// row's content, its `label` on one line (cut in the middle when it doesn't fit, whole in the
    /// hover) and, for an icon, `chips` (◐ ☀ ☾, [`Ui::icon_chip`]) under it. An image a person added
    /// has `remove`, an × at the row's end that shows while the pointer is on the row.
    ///
    /// The row is a button: a press away from its chips and × calls `on_press`, and does nothing
    /// while `in_use` (both halves are this row's). `lit` fills it with the accent: it has anything
    /// in use, a pair or an icon, so what's in use reads down the list. Its accessible name is
    /// `action` ("Use Dark Hour in Light and Dark"), not the name drawn on it.
    #[allow(clippy::too_many_arguments)]
    pub fn list_row<S: 'static>(
        &self,
        key: String,
        picture: El,
        label: &str,
        action: &str,
        help: &str,
        in_use: bool,
        lit: bool,
        chips: Vec<El>,
        remove: Option<El>,
        on_press: impl Fn(&mut S) + 'static,
    ) -> El {
        let k = &self.k;
        let name =
            text(label.to_owned()).key("name").font(k.ty.text_small.lh(NAME_LH)).color(k.c.text_base).truncate_middle().a11y_hidden();
        let chips = (!chips.is_empty()).then(|| row().gap(CHIPS_APART).children(chips).mt(NAME_CHIPS));
        let words = col().grow(1.0).shrink().min_w(0.0).child(name).children(chips);
        let remove = remove.map(|remove| el().group_opacity(0.0, 1.0).child(remove));
        let mut body = row()
            .key(key)
            .role("button")
            .label(action.to_owned())
            .help(help.to_owned())
            .w_full()
            .h(ROW_H)
            .px(ROW_PAD)
            .gap(ROW_PAD * 2.0 + 2.0)
            .center_y()
            .radius(k.radius.md)
            .focusable(true)
            .focus_ring(2.0, 1.0, k.c.border_focus)
            .hover_group()
            // Every row is a quiet tile, so a chip the color of the sheet still stands off it.
            .fill(self.colors.tile_fill)
            // What's in use is the accent over the tile.
            .children(lit.then(|| {
                el().key("lit").absolute(0.0, 0.0).w_full().h_full().radius(k.radius.md).fill(k.c.border_focus.alpha(LIT)).a11y_hidden()
            }))
            .child(picture)
            .child(words)
            .children(remove);
        if !in_use {
            // Over a filled row the hover stays the accent, a little stronger, so what's in use
            // still reads under the pointer.
            let over = if lit { k.c.border_focus.alpha(LIT_OVER - LIT) } else { self.colors.tile_hover };
            body = body.hover(over).press(self.colors.pressed_over_hover).on_press(on_press);
        }
        body
    }

    /// Two icons split along the diagonal from bottom-left to top-right (the light one top-left, the
    /// dark one bottom-right, as ◐ is), as a row's picture.
    pub fn row_pair(&self, light: Option<&rune::Image>, dark: Option<&rune::Image>) -> El {
        let k = &self.k;
        let side = ROW_PIC;
        let picture = |image: Option<&rune::Image>, blank: rune::Color| {
            let tile = el().size(side, side);
            match image {
                Some(image) => tile.pixels(image.pixels()),
                None => tile.fill(blank),
            }
        };
        // The dark icon in a square turned 45°, whose clip is the half-plane past the diagonal: the
        // icon turned back, its centre on the middle of the square's edge along the seam.
        let size = 2.0 * side;
        let away = size / 2.0 / std::f32::consts::SQRT_2;
        let at = side / 2.0 + away - size / 2.0;
        let dark_half = el()
            .key("dark")
            .absolute(at, at)
            .size(size, size)
            .clip_rounded(0.0)
            .rotate(-std::f32::consts::FRAC_PI_4)
            .child(picture(dark, k.c.layer_03).absolute(size / 2.0 - side / 2.0, -side / 2.0).rotate(std::f32::consts::FRAC_PI_4));
        el().key("picture")
            .size(side, side)
            .radius(super::icon_radius(side))
            .clip_rounded(super::icon_radius(side))
            .child(picture(light, k.c.layer_04).key("light").absolute(0.0, 0.0))
            .child(dark_half)
            .a11y_hidden()
    }

    /// One icon (a blank while its image isn't drawn yet), rounded as an app icon, as a row's picture.
    pub fn row_icon(&self, image: Option<&rune::Image>) -> El {
        let picture = el().key("picture").size(ROW_PIC, ROW_PIC).radius(super::icon_radius(ROW_PIC));
        match image {
            Some(image) => picture.pixels(image.pixels()),
            None => picture.fill(self.k.c.layer_04),
        }
        .a11y_hidden()
    }

    /// The list's last row: "+ Add image…", which `on_press` follows with a file dialog.
    pub fn list_add<S: 'static>(&self, key: &str, on_press: impl Fn(&mut S, &mut rune::Tx) + 'static) -> El {
        let k = &self.k;
        row()
            .key(key.to_owned())
            .role("button")
            .label("Add image…".to_owned())
            .w_full()
            .h(ROW_H)
            .px(ROW_PAD)
            .gap(ROW_PAD * 2.0 + 2.0)
            .center_y()
            .radius(k.radius.md)
            .hover(k.c.hover)
            .focusable(true)
            .focus_ring(2.0, 1.0, k.c.border_focus)
            .on_press_tx(on_press)
            .child(
                el().key("picture")
                    .size(ROW_PIC, ROW_PIC)
                    .radius(super::icon_radius(ROW_PIC))
                    .border(1.0, k.c.border_strong)
                    .center()
                    .child(text("+".to_owned()).font(k.ty.ui_medium.lh(24.0)).color(k.c.text_muted).a11y_hidden()),
            )
            .child(text("Add image…".to_owned()).font(k.ty.text_small).color(k.c.text_muted).a11y_hidden())
    }

    /// The list's rows in two columns, the most that fit the sheet; one column where two don't.
    pub fn list_grid(&self, rows: Vec<El>) -> El {
        el().w_full().auto_fill_columns(ROW_MIN_W).gap(self.spacing.s3).children(rows)
    }

    /// A card's row holding only `text`, muted: what a list without entries says in their place.
    pub fn muted_row(&self, key: &str, text: &str) -> El {
        row()
            .key(key.to_owned())
            .w_full()
            .min_h(self.spacing.setting_row)
            .px(self.spacing.s4)
            .center_y()
            .child(self.caption(text.to_owned()))
    }

    /// The App icon as it is now, small: one icon (`None` its half), or the Light one's and the
    /// Dark one's (`Some(false)`, `Some(true)`), each with a small ☀ or ☾ under it (keyed `mark`,
    /// its glyph `glyph`), drawn as the chips are: ☀ on `faces`' Light page and ☾ on its Dark one
    /// (each `(page, text)`). Each keyed `app-icon-preview-both`, `-light`, `-dark`.
    pub fn icon_preview(&self, sides: &[(Option<&rune::Image>, Option<bool>)], faces: [(rune::Color, rune::Color); 2]) -> El {
        let k = &self.k;
        let drawings = sides.iter().map(|(image, half)| {
            let tile = el().key("icon").absolute(0.0, 0.0).size(PREVIEW, PREVIEW).radius(super::icon_radius(PREVIEW));
            let tile = match image {
                Some(image) => tile.pixels(image.pixels()),
                None => tile.fill(k.c.layer_04),
            };
            let which = match half {
                None => "both",
                Some(true) => "dark",
                Some(false) => "light",
            };
            // The mark overlaps the icon's bottom-right corner, so the preview is as tall as the icon.
            let mark = half.map(|dark| {
                let (page, ink) = faces[usize::from(dark)];
                let glyph = icon(self.icon(if dark { Icon::Dark } else { Icon::Light }), 9.0).key("glyph").color(ink);
                el().key("mark")
                    .absolute(PREVIEW - 8.0, PREVIEW - 8.0)
                    .size(14.0, 14.0)
                    .radius(k.radius.sm)
                    .fill(page)
                    .border(1.0, k.c.border_base)
                    .center()
                    .child(glyph)
            });
            let width = if half.is_some() { PREVIEW + 6.0 } else { PREVIEW };
            el().key(format!("app-icon-preview-{which}")).size(width, PREVIEW).child(tile).children(mark)
        });
        row().gap(self.spacing.s2).center_y().a11y_hidden().children(drawings.collect::<Vec<_>>())
    }
}

/// What a theme's editor row holds: one control for both halves, built in each half's
/// look, or one in each half's column (`None`: that half's style hasn't the setting).
pub enum Halves {
    Joined(El),
    Split(Option<El>, Option<El>),
}

/// How big an App icon row's preview is.
const PREVIEW: f32 = 24.0;

/// How wide a theme's editor row's label is, and its Join or Split's cell.
const HALF_LABEL: f32 = 96.0;
const HALF_TOGGLE: f32 = 46.0;
/// How an editor's row lays out its label and controls.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fit {
    /// The controls beside the label (in a label column, in a theme's halves).
    Aligned,
    /// The label at its own width, the control after it, which gives way ("…" in a dropdown) or,
    /// in a theme's halves, starts where the text ends instead of in the column.
    Compact,
    /// The controls on a line of their own under the label.
    Stacked,
}

/// How tall a stacked row's line of its label (and its Join or Split) is.
const STACK_HEAD: f32 = 28.0;

/// How wide the widest of `texts` is in `font`, on one line.
fn widest(texts: &[&str], font: rune::TextStyle) -> f32 {
    texts.iter().map(|t| rune::text::measure(t, &[], font, None).0).fold(0.0, f32::max).ceil()
}

/// How big a row of the App icon's list is. Its picture is as tall as the row's content, a name's
/// line, `NAME_CHIPS` and the chips; the row is that and its padding, so no row is taller than its
/// picture needs. Rows share the sheet's width in as many equal columns of at least `ROW_MIN_W` as
/// fit: two in the sheet's widest, one where the window is at its smallest.
pub(crate) const NAME_LH: f32 = 18.0;
const NAME_CHIPS: f32 = 6.0;
pub(crate) const ROW_PIC: f32 = NAME_LH + NAME_CHIPS + CHIP;
pub(crate) const ROW_PAD: f32 = 4.0;
const ROW_H: f32 = ROW_PIC + 2.0 * ROW_PAD;
const ROW_MIN_W: f32 = 220.0;
/// How opaque the accent is over a row with anything in use, and under the pointer.
const LIT: f32 = 0.16;
const LIT_OVER: f32 = 0.24;

/// The kinds of image file the App icon's sheet takes as an icon.
pub const IMAGES: [&str; 6] = ["png", "jpg", "jpeg", "icns", "tiff", "heic"];

/// Whether the open sheet's body can scroll (1) or not (0): what its hairline's opacity follows. One
/// per window, as one sheet is open at a time.
struct BodyScrolls(Live<f32>);
