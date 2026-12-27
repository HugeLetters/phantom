//! A window's page of settings, and what goes on one: tabs, a card of rows, a row with its label, a
//! switch, and an icon to pick.
//! `ui.window_page("settings", "Settings", tabs, Some(body), room, close)`.

use super::menu::{At, Entry};
use rune::{El, Live, ScrollSpec, Spring, col, el, icon, row, text};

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

use std::rc::Rc;

use super::either::{EitherOf, EitherOption};
use super::ground::{Ground, marked};
use super::page_cut::{BODY, PageRoom};
use super::surface::{Acts, Level, SurfaceData, SurfaceParts, SurfacePlace};
use super::{Backing, Cut, Icon, Role, ToggleKind, Tone, Ui, WindowPlace};
use crate::style::Sides;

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

/// What a [`Ui::halves_row`] is laid out on.
#[derive(Clone, Copy)]
pub struct HalvesOn {
    /// Both halves' looks draw the same background, so no seam shows between them.
    one_page: bool,
    /// One control for both halves.
    joined: bool,
}

impl HalvesOn {
    pub fn new(looks: [&Ui; 2], joined: bool) -> HalvesOn {
        HalvesOn { one_page: HalvesOn::one_page(looks), joined }
    }

    fn one_page([light, dark]: [&Ui; 2]) -> bool {
        light.tokens().c.bg_base == dark.tokens().c.bg_base
    }
}

impl Ui {
    /// A window's whole page (Settings, #257): `top` (its tabs) in the band, level with
    /// the traffic lights, over `body`, which scrolls when the window is short; nothing while
    /// `body` is `None` (the window is closed). `title` names the page for a screen reader; it
    /// isn't drawn. The page is modal, keyed `<key>-sheet`: once its body is new or nothing in it
    /// has the focus, the first control in its Tab order takes it, and Escape calls `on_close`.
    ///
    /// In a look that ends the page in a shape of its own ([`super::PageCut`]), `body` scrolls up to the window's
    /// top, behind the tabs, and only what that shape covers drags the window. `room` is where they are.
    pub fn window_page<S: 'static>(
        &self,
        key: &str,
        title: &str,
        top: El,
        body: Option<El>,
        room: PageRoom,
        on_close: impl Fn(&mut S) + 'static,
    ) -> El {
        let key = format!("{key}-sheet");
        let window = |page: El| self.backdrop(&key, Backing::Window(WindowPlace::Settings), false, page);
        let page = col().w_full().h_full();
        let Some(body) = body else { return window(page) };
        // The tabs centred in the band, level with the traffic lights ([`titlebar`]).
        // Over the body, whose rows scroll up to it.
        let header = col().key("header").w_full().h(HEADER).center().child(top);
        let body = col()
            .key(BODY)
            .w_full()
            .px(self.spacing.s7.max(self.spacing.margin))
            .pb(self.spacing.s7)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(body);
        let page = page.key(key.clone()).role("dialog").label(title.to_owned());
        let page = match &self.blocks.page_cut {
            None => {
                let body = body.grow(1.0).min_h(0.0).pt(self.spacing.page_top);
                page.child(header.window_drag().paint_order(1)).child(body)
            }
            Some(cut) => {
                // The first row rests at the margin, so scrolled into view it's where it was.
                let top = HEADER + self.spacing.page_top;
                let body = body.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).pt(top).scroll_margin(top + self.spacing.s2);
                page.child(header.wheel_scrolls(BODY).paint_order(2)).child(self.cut_page(cut, &key, room, body))
            }
        };
        window(page.modal(false, on_close))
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
        if let &[first, second] = labels {
            let option = |word, value| EitherOption { key: format!("{key}-{value}"), word, value };
            let options = [option(first, 0), option(second, 1)];
            let either = EitherOf { key: key.clone(), label, options, chosen: selected, first_focus, disabled: false };
            if let Some(drawn) = self.either(either, on_pick.clone()) {
                return row().h(self.spacing.row).center_y().child(drawn);
            }
        }
        let k = &self.k;
        let c = &k.c;
        let n = labels.len().max(1);
        let font = rune::TextStyle { line_height: 13.0, ..k.ty.ui };
        // The selection: an indicator sliding between the segments, drawn as the selected
        // segment's highlight.
        let indicator = self
            .highlight(format!("{key}\u{0}indicator"), super::Shape::Segment, super::Place::Choice)
            .selected(true)
            .slides()
            .indicator()
            .build(|_| el().key("indicator").h(self.spacing.row).a11y_hidden().grid_cell(selected));
        let mut group = row()
            .role("radiogroup")
            .focus_group()
            .label(label.to_owned())
            .h(self.spacing.row)
            .center_y()
            .radius(k.radius.md)
            .fill(c.layer_01)
            .box_shadow(rune::Shadow { spread: 0.5, color: c.border_base, ..Default::default() })
            .equal_columns(n)
            .child(indicator);
        for (i, name) in labels.iter().enumerate() {
            let on = i == selected;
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
                .label((*name).to_owned())
                .position_in_set(i + 1, n)
                .grow(1.0)
                .shrink()
                .h(self.spacing.row)
                .px(self.spacing.s4)
                .center()
                .grid_cell(i)
                .child(label);
            let segment = self
                .highlight(format!("{key}\u{0}segment{i}"), super::Shape::Segment, super::Place::Choice)
                .index(i)
                .selected(on)
                .slides()
                .takes_focus()
                .on_select(rune::TxHandler::new(move |s: &mut S, _: &mut rune::Tx| on_pick(s, i)))
                .build(|_| super::tab_stop(segment));
            group = group.child(if on && first_focus { segment.tab_index(1) } else { segment });
        }
        // As narrow as the cell it's in (an editor's half): the row shows it only where its labels
        // fit whole ([`Ui::choice_width`]), else a dropdown.
        el().key(key).min_w(0.0).shrink().child(group.min_w(0.0).shrink())
    }

    /// How wide [`Ui::choice`]'s segments of `labels` are with every label whole: equal columns,
    /// each the widest label and its padding.
    pub fn choice_width(&self, labels: &[&str]) -> f32 {
        if let &[first, second] = labels
            && let Some(width) = self.either_width([first, second])
        {
            return width;
        }
        let font = rune::TextStyle { line_height: 13.0, ..self.k.ty.ui };
        labels.len() as f32 * (widest(labels, font) + 2.0 * self.spacing.s4)
    }

    /// How wide [`Ui::popup_button`]'s button is showing the longest of `options` whole: the
    /// button the look's style draws for each, measured.
    pub fn dropdown_width(&self, options: &[&str]) -> f32 {
        let width = |value: &&str| {
            let button = self.button("dropdown-width", value).opens(false).build();
            rune::el::layout::intrinsic_width_with(&button, &mut |t, spans, font| rune::text::measure(t, spans, font, None).0)
        };
        options.iter().map(width).fold(0.0, f32::max).ceil()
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
    /// control's width, `needs[1]` the right one's, which sits beside the Join or Split, whose cell is
    /// `join` wide (the right half's [`crate::style::Spacing::join_cell`]). The left
    /// one, last on its line, may reach into its half's padding, short of the seam by `s1`, as
    /// Motion's does at 640 pt. A control that `shrinks` (a dropdown, which cuts its value with
    /// "…", see [`Ui::halves_room`]) never stacks: it's compact where the column leaves it less
    /// room than the label's text does. On one page ([`HalvesOn`]) it's aligned even there: both
    /// halves' controls start at their column's left edge. Unknown (`None`, before the first
    /// layout), the row is aligned.
    pub fn halves_fit(&self, half: Option<f32>, label: &str, needs: [f32; 2], join: f32, shrinks: bool, on: HalvesOn) -> Fit {
        let Some(half) = half else { return Fit::Aligned };
        let (s, inner) = (&self.spacing, half - 2.0 * self.spacing.s4);
        let left = self.left_line(half, join, on);
        let right = if on.joined { 0.0 } else { needs[1] };
        let beside = |label: f32| label + s.s6 + needs[0] <= left && right + s.s6 + join <= inner;
        if beside(HALF_LABEL) || (shrinks && on.one_page) {
            Fit::Aligned
        } else if beside(self.row_label_width(label)) || shrinks {
            Fit::Compact
        } else {
            Fit::Stacked
        }
    }

    /// How wide a dropdown has in a [`Ui::halves_row`] `half` wide laid out as `fit`: on the left
    /// (the joined one's too) after the label, on the `right` beside
    /// the Join or Split. `None` before the first layout.
    pub fn halves_room(&self, half: Option<f32>, label: &str, fit: Fit, join: f32, right: bool, on: HalvesOn) -> Option<f32> {
        let (s, half) = (&self.spacing, half?);
        let label = match fit {
            Fit::Aligned => HALF_LABEL,
            _ => self.row_label_width(label),
        };
        Some(if right { half - 2.0 * s.s4 - s.s6 - join } else { self.left_line(half, join, on) - label - s.s6 })
    }

    /// How wide the label and the left control of a [`Ui::halves_row`] have together. On two pages, up
    /// to `s1` short of the seam; on one, a joined row's reach over both halves, up to the gap before
    /// the Join or Split, and a split one's stay in their column, clear of the other half's.
    fn left_line(&self, half: f32, join: f32, on: HalvesOn) -> f32 {
        let s = &self.spacing;
        match (on.one_page, on.joined) {
            (false, _) => half - s.s4 - s.s1,
            (true, false) => half - 2.0 * s.s4,
            (true, true) => 2.0 * (half - s.s4) - s.s6 - join,
        }
    }

    /// How wide a dropdown has in a [`Ui::setting_row`] `row` wide ([`Fit::Compact`]): beside its
    /// `label`.
    pub fn setting_room(&self, row: Option<f32>, label: &str) -> Option<f32> {
        Some(row? - 2.0 * self.spacing.s4 - self.spacing.s6 - self.row_label_width(label))
    }

    /// How wide `label` is in the editor's rows, on one line.
    pub fn row_label_width(&self, label: &str) -> f32 {
        self.text(Role::Text, label).large().width().ceil()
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
    /// list under it, drawn into `layer` (the overlays over everything else): a [`Ui::menu_at_least`] as
    /// wide as its longest option, a check at the chosen one, whose option a press chooses
    /// (`on_choose` with its index). A press on the button calls `on_toggle`, a press outside or
    /// Escape `on_close`. Keyed `key`: its button `<key>-trigger`, its list `<key>-menu-content/…`.
    /// `max_w`: the room the button has, its value cut with "…" past it (the tooltip and the list
    /// read it whole). `first_focus`: first in the Tab order. Tab reaches it with Full Keyboard
    /// Access off. Space opens it; Return does too where it `opens_on_return`, else it's the
    /// default button's.
    #[allow(clippy::too_many_arguments)]
    pub fn popup_button<S: 'static>(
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
        opens_on_return: bool,
        layer: &mut Vec<El>,
    ) -> El {
        let button = self
            .button(format!("{key}-trigger"), options.get(current).copied().unwrap_or_default())
            .accessible(label)
            .opens(open)
            .first_focus(first_focus)
            .on_press(on_toggle.clone())
            .build()
            .on_key(move |s: &mut S, ev: &rune::KeyEvent, _: &mut rune::Tx| {
                let enter = opens_on_return && ev.key == rune::Key::Enter && ev.mods == rune::Mods::default();
                if enter {
                    on_toggle(s);
                }
                enter
            });
        let button = button.max_w(max_w.unwrap_or(f32::MAX)).help(options.get(current).copied().unwrap_or_default());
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
        let menu = self.menu_at_least(0.0, format!("{key}-menu"), button, open.then_some(At::Below), entries, pick, on_close, layer);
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
        // On the look's own page, whatever the chip is on.
        let face = marked(face.radius(k.radius.sm).clip_rounded(k.radius.sm), Ground::Main);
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
        let name = self.text(Role::Text, name).large().cut(Cut::Wrap).build().grow(1.0).min_w(96.0);
        let both = both.unwrap_or_else(|| el().key("no-both").size(CHIP, CHIP).a11y_hidden());
        // An unseen "Save as…" in the same cell sets its width; the real button fills it.
        let last = self.theme_last_column(last);
        let edit = self.theme_edit_column(edit);
        let chips = row().gap(CHIPS_APART).center_y().child(both).child(light).child(dark);
        let controls = row().gap(self.spacing.s3).center_y().child(chips).child(edit).child(last);
        self.theme_line(key).gap(self.spacing.s6).flex_wrap().justify_end().child(name).child(controls)
    }

    /// The frame of a line of the themes' card, keyed `key`: a theme's row and Save as…'s line. One
    /// takes the other's place, so in every style a one-line one is as tall as the next.
    pub fn theme_line(&self, key: &str) -> El {
        row().key(key.to_owned()).w_full().min_h(self.spacing.setting_row).px(self.spacing.s4).py(self.spacing.s2).center_y()
    }

    /// A sheet over the window (a theme's editor, the App icon's tiles): `title` over the body
    /// `content` builds with the sheet's own `Ui`, and Done right under it, `on_cancel`'s Cancel
    /// (`<key>-cancel`) left of it if there's one, and at the left the button `content` gives, if any; as tall as they are, up to the window less the title band above and 20 pt below, past
    /// which the body
    /// scrolls; up to `max_w` wide. Modal, keyed `<key>-sheet`, over a scrim. Escape calls
    /// `on_escape`, Done `on_done`, as does Return wherever the focus is (Done is the default
    /// button), unless the focused control takes Return itself. Tab reaches Cancel and Done with
    /// Full Keyboard Access off. It goes on `layer`, the window's overlays ([`Ui::root`]); its popups and
    /// menus are pushed after it.
    #[allow(clippy::too_many_arguments)]
    pub fn over_sheet<S: 'static>(
        &self,
        key: &str,
        title: &str,
        max_w: f32,
        window: Option<(f32, f32)>,
        content: impl FnOnce(&Ui) -> (El, Option<El>),
        on_escape: impl Fn(&mut S) + 'static,
        on_cancel: Option<OnSheet<S>>,
        on_done: impl Fn(&mut S) + 'static,
        layer: &mut Vec<El>,
    ) {
        let data = SurfaceData {
            key,
            level: Level::Modal,
            place: SurfacePlace::Sheet,
            window,
            top: HEADER,
            width: max_w,
            title,
            name_in_title: None,
            gone: 0.0,
        };
        let parts = |ui: &Ui| {
            let (body, leading) = content(ui);
            let k = &ui.k;
            // A hairline right under the body, the card's width, drawn only while the body can scroll.
            let scrolls = rune::runtime_slot(|| BodyScrolls(Live::new(0.0)), None).borrow().0.clone();
            let watch = scrolls.clone();
            let body = col()
                .key("body")
                .w_full()
                .shrink()
                .min_h(0.0)
                .px(ui.spacing.s7)
                .scroll(ScrollSpec { stick_bottom: false })
                .on_scroll_offset(move |at| {
                    watch.set(if at.max[1] > 0.5 { 1.0 } else { 0.0 });
                })
                .child(body);
            let rule = col().key("body-rule-pad").w_full().px(ui.spacing.s7).a11y_hidden().child(
                el().key("body-rule")
                    .w_full()
                    .h(1.0)
                    .fill(k.c.text_base.alpha(0.2))
                    .a11y_hidden()
                    .live_opacity(scrolls.smooth(Spring::new(0.15, 0.0))),
            );
            let done = ui.button(format!("{key}-done"), "Done").primary().default_button().tab_stop().on_press(on_done).build();
            let mut buttons = super::DialogButtons::new(done).other_all(leading);
            if let Some(cancel) = on_cancel {
                buttons =
                    buttons.cancel(ui.button(format!("{key}-cancel"), "Cancel").tab_stop().on_press(move |s: &mut S| cancel(s)).build());
            }
            let body = col().key("body-and-rule").w_full().shrink().min_h(0.0).child(body).child(rule);
            SurfaceParts { body, buttons: ui.dialog_buttons(buttons) }
        };
        let acts = Acts { on_close: Rc::new(on_escape), on_key: Rc::new(|_: &mut S, _: &rune::KeyEvent, _: &mut rune::Tx| false) };
        self.surface(&data, parts, acts, layer);
    }

    /// A card of rows on the window, keyed `key`, with a hairline between each, or the look's
    /// [`crate::style::Spacing::card_gap`] where it has one: `rows` are built for
    /// [`Ground::Panel`].
    pub fn card<R: IntoIterator<Item = El>>(&self, key: &str, rows: impl FnOnce(&Ui) -> R) -> El {
        self.card_of(key, rows, false)
    }

    /// [`Ui::card`] whose first row is a head and the others hang under it, by the look's
    /// [`crate::style::Spacing::under_head`]. Rows that are equals go in a [`Ui::card`].
    pub fn headed_card<R: IntoIterator<Item = El>>(&self, key: &str, rows: impl FnOnce(&Ui) -> R) -> El {
        self.card_of(key, rows, true)
    }

    fn card_of<R: IntoIterator<Item = El>>(&self, key: &str, rows: impl FnOnce(&Ui) -> R, headed: bool) -> El {
        let ui = self.on(Ground::Panel);
        // On a page whose rows are cut off in the look's shape, the keyboard brings the whole row into view, not
        // only its control.
        let whole = self.cuts_page() && self.ground() == Ground::Main;
        let rows =
            rows(&ui).into_iter().enumerate().map(|(i, r)| (if whole { whole_in_view(format!("{key}-row-{i}"), r) } else { r }, false));
        ui.card_of_lines(key, rows, headed)
    }

    /// [`Ui::card`] whose lines may be headers (`(line, true)`): a section's or a group's, with no
    /// hairline above or below it; rows keep theirs between them.
    ///
    /// It's this look's own card wherever it stands: in a theme's editor, a half's stands on the sheet. Its
    /// lines are built for [`Ground::Panel`], a theme's editor's half being one.
    pub fn card_with_headers(&self, key: &str, lines: impl IntoIterator<Item = (El, bool)>) -> El {
        self.card_of_lines(key, lines, false)
    }

    /// `headed`: the lines after the first hang under it.
    fn card_of_lines(&self, key: &str, lines: impl IntoIterator<Item = (El, bool)>, headed: bool) -> El {
        let k = &self.k;
        let lines: Vec<(El, bool)> = lines.into_iter().collect();
        let (count, room) = (lines.len(), self.spacing.under_head);
        let as_one = headed && room != Sides::default();
        let (first, last) = (lines.first().is_some_and(|l| l.1), lines.last().is_some_and(|l| l.1));
        // A header sits on a band of the window's color across the whole card, as in the one-style
        // layout ([`Ui::halves_card`]); rows keep the card's padding.
        let mut card = col().key(key).w_full();
        if !first {
            card = card.child(el().w_full().h(self.spacing.s2).a11y_hidden());
        }
        let mut header_before = true;
        for (i, (line, header)) in lines.into_iter().enumerate() {
            if header {
                card = card.child(col().w_full().px(self.spacing.s2).fill(k.c.page).child(line));
            } else {
                if !header_before && !as_one {
                    card = card.child(match self.spacing.card_gap {
                        gap if gap > 0.0 => el().w_full().h(gap).a11y_hidden(),
                        _ => col().w_full().px(self.spacing.s2).child(el().h(1.0).mx(self.spacing.s4).fill(k.c.border_weak).a11y_hidden()),
                    });
                }
                let row = col().w_full().px(self.spacing.s2).child(line);
                let (row, backing) = if headed && i > 0 {
                    let (first, last) = (i == 1, i + 1 == count);
                    let row = row.pl(self.spacing.s2 + room.left).pr(self.spacing.s2 + room.right);
                    let row = row.pt(if first { room.top } else { 0.0 }).pb(if last { room.bottom } else { 0.0 });
                    (row, Backing::UnderHead { first, last })
                } else {
                    (row, Backing::Row)
                };
                let row = self.backdrop(&format!("{key}-{i}"), backing, false, row);
                card = card.child(if as_one && i == 0 { row.paint_order(1) } else { row });
            }
            header_before = header;
        }
        if !last {
            card = card.child(el().w_full().h(self.spacing.s2).a11y_hidden());
        }
        marked(self.backdrop(key, Backing::Card, false, card), Ground::Panel)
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
        let name = |cut: Cut| light.text(Role::Text, label).large().cut(cut).build();
        let line = match fit {
            Fit::Stacked => col().w_full().child(row().w_full().min_h(STACK_HEAD).center_y().child(name(Cut::Wrap))).child(left_cell),
            Fit::Compact => {
                let name = name(Cut::Never).w(light.row_label_width(label));
                row().w_full().gap(self.spacing.s6).center_y().child(name).child(left_cell)
            }
            Fit::Aligned => row().w_full().gap(self.spacing.s6).center_y().child(name(Cut::Wrap).w(HALF_LABEL)).child(left_cell),
        };
        let mut left = col().w_full().gap(self.spacing.s1).child(line);
        for (note, tone) in notes {
            left = left.child(light.setting_note(key, note, tone).pb(self.spacing.s2));
        }
        let toggle = el().w(dark.spacing.join_cell).center().children(toggle);
        let right = match fit == Fit::Stacked {
            true => col().w_full().child(row().w_full().min_h(STACK_HEAD).center_y().justify_end().child(toggle)).child(right_cell),
            false => row().w_full().gap(self.spacing.s6).center_y().child(right_cell).child(toggle),
        };
        // On one page the left half draws over the right one, whose page would cut off what of the
        // left control reaches past the seam: a joined one's end, a hovered one's swell.
        self.halves_line(key, left, right, [light.tokens().c.bg_base, dark.tokens().c.bg_base], HalvesOn::one_page(looks))
    }

    /// A line of the editor in two halves, `left` on `pages[0]` and `right` on `pages[1]`: each its look's
    /// own window or card, a [`Ground::Panel`] wherever the sheet is. Each is
    /// grown to the line's height so the seam runs through unbroken; keyed `key`, its halves
    /// `<key>-left` and `<key>-right`. `left_over`: the left half draws over the right one.
    fn halves_line(&self, key: &str, left: El, right: El, pages: [rune::Color; 2], left_over: bool) -> El {
        let half = |content: El, page: rune::Color, which: &str, cell: usize| {
            col()
                .key(format!("{key}-{which}"))
                .grow(1.0)
                .min_w(0.0)
                .px(self.spacing.s4)
                .fill(page)
                .justify_start()
                .grid_cell(cell)
                .child(marked(content, Ground::Panel))
        };
        let left = half(left, pages[0], "left", 0);
        let left = if left_over { left.paint_order(1) } else { left };
        row().key(key.to_owned()).w_full().equal_columns(2).child(left).child(half(right, pages[1], "right", 1))
    }

    /// The editor's rows in one card, split down the middle ([`Ui::halves_row`]): between each, one
    /// hairline across both halves (keyed `halves-rule-<n>`, its line `…-line`), the two looks'
    /// strong borders mixed half and half: a neutral mid tone, it reads on a light page and a dark
    /// one. The two halves' pages run under it, so the seam is unbroken. A line that's a section's
    /// header or a group's (`(line, true)`) has no hairline above or below it.
    pub fn halves_card(&self, lines: Vec<(El, bool)>, looks: [&Ui; 2]) -> El {
        let k = &self.k;
        let mut card = col().key("halves-card").w_full().radius(k.radius.md).clip_rounded(k.radius.md);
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
        self.halves_line(&format!("{key}-header"), left, col().w_full(), [light.k.c.page, dark.k.c.page], false)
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
        head = head.child(self.text(Role::Heading, title).cut(Cut::Wrap).build());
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
        self.halves_line(key, left, col().w_full(), [light.k.c.page, dark.k.c.page], false)
    }

    /// The heading of a theme's editor's half, drawn in that half's look (`self`): ☀ Light
    /// or ☾ Dark, on the background its card or its row has, keyed `halves-header-light` or `-dark`.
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
            .child(icon(self.icon(glyph), 12.0).color(k.c.text_muted).a11y_hidden())
            .child(self.text(Role::Detail, name).build())
    }

    /// Over a theme's editor's shared rows, always: the two headings
    /// ([`Ui::half_heading`]) over their columns, the Light's in the left half, past the labels,
    /// the Dark's in the right.
    pub fn halves_header(&self, light: El, dark: El, looks: [&Ui; 2]) -> El {
        let left = row().w_full().gap(self.spacing.s6).child(el().w(HALF_LABEL)).child(light.grow(1.0).min_w(0.0));
        let right = row().w_full().gap(self.spacing.s6).child(dark.grow(1.0).min_w(0.0)).child(el().w(looks[1].spacing.join_cell));
        self.halves_line("halves-header", left, right, looks.map(|l| l.tokens().c.bg_base), false)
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
        let name = |cut: Cut| self.text(Role::Text, label).large().cut(cut).build();
        // Beside its control, a row's notes sit tight under its label and the control is centred
        // against both; a row of one line is as tall as before.
        if matches!(fit, Fit::Aligned) && !notes.is_empty() {
            let left = col().grow(1.0).min_w(0.0).gap(self.spacing.s1).child(name(Cut::Wrap)).children(notes);
            let line = row().w_full().min_h(self.spacing.setting_row).gap(self.spacing.s6).center_y().child(left).child(control);
            return col().key(key.to_owned()).w_full().px(self.spacing.s4).py(self.spacing.s3).child(line);
        }
        let line = match fit {
            Fit::Stacked => col()
                .w_full()
                .child(row().w_full().min_h(STACK_HEAD).center_y().child(name(Cut::Wrap)))
                .child(row().w_full().min_h(self.spacing.setting_row).center_y().child(control)),
            Fit::Compact => {
                let name = name(Cut::Never).grow(1.0).min_w(self.row_label_width(label));
                row().w_full().min_h(self.spacing.setting_row).gap(self.spacing.s6).center_y().child(name).child(control)
            }
            Fit::Aligned => row()
                .w_full()
                .min_h(self.spacing.setting_row)
                .gap(self.spacing.s6)
                .center_y()
                .child(name(Cut::Never).grow(1.0).min_w(0.0))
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
                self.text(Role::Detail, &note).tone(tone).cut(Cut::Wrap).build().key(note_key)
            }
        }
    }

    /// A setting's note that stays on one line, in its tone, with all of it `whole` on hover: its
    /// short wording is what shows. Only as a last resort, where even that doesn't fit (a narrow
    /// window, a large zoom), it wraps to a second line.
    pub fn setting_note_short(&self, key: &str, short: String, tone: Tone, whole: String) -> El {
        let which = if tone == Tone::Warning { "problem" } else { "note" };
        self.text(Role::Detail, &short).tone(tone).build().key(format!("{key}-{which}")).max_lines(2).help(whole)
    }

    /// A switch ([`Ui::toggle`]): on or off; a press calls `on_toggle`, which flips it in the app's
    /// state. `first_focus`: first in the Tab order, so the page focuses it as it opens.
    pub fn switch<S: 'static>(
        &self,
        key: impl Into<String>,
        label: &str,
        on: bool,
        first_focus: bool,
        on_toggle: impl Fn(&mut S) + 'static,
    ) -> El {
        self.toggle(key, label, on, ToggleKind::Switch).first_focus(first_focus).on_toggle(on_toggle).build()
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
        self.toggle(key, label, on, ToggleKind::Switch).first_focus(first_focus).tab_stop().on_toggle(on_toggle).build()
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

    /// A row of the App icon's list (a designed pair, or an icon), from the `parts` built with the row's
    /// own `Ui`: its `picture`, as tall as the row's content, its `label` on one line (cut in the middle when it doesn't fit, whole in the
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
        label: &str,
        action: &str,
        help: &str,
        in_use: bool,
        lit: bool,
        parts: impl FnOnce(&Ui) -> ListRowParts,
        on_press: impl Fn(&mut S) + 'static,
    ) -> El {
        let body_key = key.clone();
        let body = |ui: &Ui| {
            let ListRowParts { picture, chips, remove } = parts(ui);
            let name = ui.text(Role::Name, label).cut(Cut::Middle).line(NAME_LH).build().key("name");
            let chips = (!chips.is_empty()).then(|| row().gap(CHIPS_APART).children(chips).mt(NAME_CHIPS));
            let words = col().grow(1.0).shrink().min_w(0.0).child(name.a11y_hidden()).children(chips);
            let remove = remove.map(|remove| el().group_opacity(0.0, 1.0).child(remove));
            row()
                .key(body_key)
                .role("button")
                .label(action.to_owned())
                .help(help.to_owned())
                .w_full()
                .h(ROW_H)
                .px(ROW_PAD)
                .gap(ROW_PAD * 2.0 + 2.0)
                .center_y()
                .focusable(true)
                .hover_group()
                .child(picture)
                .child(words)
                .children(remove)
        };
        // A row of a list on a sheet: chosen whole while it's in use (a press does nothing then),
        // in use while either appearance shows it.
        let row = self.highlight(key, super::Shape::Row, super::Place::Icons).selected(in_use).in_use(lit).takes_focus();
        let row = if in_use { row } else { row.on_select(rune::TxHandler::new(move |s: &mut S, _: &mut rune::Tx| on_press(s))) };
        row.build(body)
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
        let tile = row()
            .key(key.to_owned())
            .role("button")
            .label("Add image…".to_owned())
            .w_full()
            .h(ROW_H)
            .px(ROW_PAD)
            .gap(ROW_PAD * 2.0 + 2.0)
            .center_y()
            .focusable(true)
            .on_press(on_press)
            .child(
                el().key("picture")
                    .size(ROW_PIC, ROW_PIC)
                    .radius(super::icon_radius(ROW_PIC))
                    .border(1.0, k.c.border_strong)
                    .center()
                    .child(text("+".to_owned()).font(k.ty.ui_medium.lh(24.0)).color(k.c.text_muted).a11y_hidden()),
            )
            .child(self.text(Role::Detail, "Add image…").build().a11y_hidden());
        self.highlight(key.to_owned(), super::Shape::Row, super::Place::IconsAdd).takes_focus().build(|_| tile)
    }

    /// The list's rows in two columns, the most that fit the sheet; one column where two don't.
    pub fn list_grid(&self, rows: Vec<El>) -> El {
        el().w_full().auto_fill_columns(ROW_MIN_W).gap(self.spacing.s3).children(rows)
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
                    .child(marked(glyph, Ground::Main))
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

/// What an App icon list's row holds besides its label ([`Ui::list_row`]).
pub struct ListRowParts {
    pub picture: El,
    pub chips: Vec<El>,
    /// The × at the row's end.
    pub remove: Option<El>,
}

/// How big an App icon row's preview is.
const PREVIEW: f32 = 24.0;

/// How wide a theme's editor row's label is.
const HALF_LABEL: f32 = 96.0;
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

/// `row`, keyed `key`, scrolled wholly into view when the keyboard's focus comes into it.
fn whole_in_view(key: String, row: El) -> El {
    let to = key.clone();
    col().key(key).w_full().child(row).on_focus_within_change_any(move |inside, tx| {
        if inside && tx.focus_visible() {
            tx.scroll_into_view(to.clone());
        }
    })
}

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
pub(super) const LIT: f32 = 0.16;
pub(super) const LIT_OVER: f32 = 0.24;

/// The kinds of image file the App icon's sheet takes as an icon.
pub const IMAGES: [&str; 6] = ["png", "jpg", "jpeg", "icns", "tiff", "heic"];

/// Whether the open sheet's body can scroll (1) or not (0): what its hairline's opacity follows. One
/// per window, as one sheet is open at a time.
struct BodyScrolls(Live<f32>);
