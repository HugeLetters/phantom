//! Segments, a kit part ([design/ui-kit.md](../../design/ui-kit.md) §2, part 7): several segments in
//! a row, one of them chosen, as tabs or as a choice of a value.
//!
//! It's headless: the screen gives the segments, the one chosen and what a pick does
//! ([`Ui::segments`]); the [`SegmentsWiring`] carries the behaviour (each segment's key, role, name
//! and press, Tab reaching the chosen one, the arrows picking the one beside it); the look's
//! `segments` slot draws it all ([ADR 0016]). [`choice`] is the kit's neutral drawing of a choice,
//! for a slot to call.
//!
//! [ADR 0016]: ../../docs/adr/0016-styles-build-input-blocks.md

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::{BoolHandler, El, Transition, Tx, TxHandler, el, row, text};
use rune_kit::SegmentedControl;

use super::sheet::widest;
use super::wiring::{Attach, Part, Parts, Tracked, Wiring};
use super::{FIELD_HEIGHT, Shape, Ui, keyed};

/// One segment: what it's found by and its words.
pub struct Segment {
    pub key: String,
    pub label: String,
}

/// Draws segments, tabs or a choice: several in a row, one of them chosen ([`SegmentsData`]), after
/// `lead`, what the screen puts in the row before them, drawn as is. Phantom's behaviour comes with it
/// in the [`SegmentsWiring`]: each segment's key, role and pick, and the row's keys.
pub type DrawSegments = Rc<dyn Fn(&Ui, &SegmentsData, Option<El>, &SegmentsWiring) -> El>;
/// How wide a choice of these words is, every one whole, small or not.
pub type ChoiceWidth = Rc<dyn Fn(&Ui, &[&str], bool) -> f32>;

/// How a style draws segments, and how wide it draws a choice, for a row that lays out round it (it
/// is a dropdown where it doesn't fit). Rune can't tell that of an element: its measure knows no
/// equal columns.
#[derive(Clone)]
pub struct SegmentsSlot {
    pub draw: DrawSegments,
    pub width: ChoiceWidth,
}

/// What a style's slot draws from.
pub struct SegmentsData<'a> {
    /// The control's key, and its local state's ([`Ui::local`]): unique in the window.
    pub key: &'a str,
    /// What it's named, for a screen reader.
    pub label: &'a str,
    pub segments: &'a [Segment],
    /// The segment chosen: the tab shown, or the value picked.
    pub selected: usize,
    /// Its segments are tabs; else the values of a choice.
    pub tabs: bool,
    /// Drawn small, as tall as a field beside it.
    pub small: bool,
}

/// What a pick runs, on the window's state `S`, kept apart from its type.
type Picks<S> = Rc<dyn Fn(&mut S, usize, &mut Tx)>;

/// Hands [`Picks`] (as `dyn Any`) to a segmented control, for the `S` they were made for.
type ToSegmented = Rc<dyn Fn(&dyn Any, SegmentedControl) -> SegmentedControl>;

/// Which tab has the keyboard focus, kept between frames: the control's local state.
#[derive(Default)]
struct Focus {
    segment: Option<usize>,
}

/// The behaviour, handed to the slot that draws it: put [`Self::segment`] on each segment and
/// [`Self::group`] on the row holding them, or hand the picks to rune-kit's segmented control
/// ([`Self::segmented`]) and put it in place ([`Self::hand_over`]). A choice of two can be drawn as
/// one control instead ([`Self::one`]).
pub struct SegmentsWiring {
    key: String,
    label: String,
    keys: Vec<String>,
    labels: Vec<String>,
    selected: usize,
    tabs: bool,
    first_focus: bool,
    /// One press per segment: picks it.
    picks: Vec<TxHandler>,
    /// The picks as rune-kit's segmented control takes them: `Picks<S>`.
    kit: Rc<dyn Any>,
    /// Hands `kit` to a segmented control, `S` known.
    segmented: ToSegmented,
    handed: Cell<bool>,
    focus: Rc<RefCell<Focus>>,
    one: Option<OneWiring>,
}

impl SegmentsWiring {
    /// The tab with the keyboard focus, shown (focus from a click shows nothing), as the wiring
    /// last saw it: a style draws the focus mark from it, as a highlight's from its flag. A
    /// choice's segments are Highlights, which say it themselves.
    pub fn focused(&self) -> Option<usize> {
        self.focus.borrow().segment
    }

    /// The press that picks segment `i`, for a style's own element (a Highlight's select).
    pub fn pick(&self, i: usize) -> TxHandler {
        self.picks[i].clone()
    }

    /// Puts segment `i`'s behaviour on `segment`: its key, role (a tab, or a radio), name and
    /// whether it's chosen, focus (Tab reaches the chosen one; the arrows move to the one beside
    /// it, which picks it, wrapping), and on a tab a pointer cursor. Its press is the pick's
    /// ([`Self::pick`]): give it to the element that takes the click, as a Highlight's select.
    pub fn segment(&self, i: usize, segment: El) -> El {
        let on = i == self.selected;
        let mut segment = segment
            .key(self.keys[i].clone())
            .role(if self.tabs { "tab" } else { "radio" })
            .label(self.labels[i].clone())
            .focusable(true)
            .focus_selected(on)
            .position_in_set(i + 1, self.labels.len());
        if self.tabs {
            let focus = self.focus.clone();
            segment = segment.cursor(rune::Cursor::Pointer).checked(on).chain_on_focus_change_handler(BoolHandler::any(move |on, tx| {
                let mut f = focus.borrow_mut();
                if on && tx.focus_visible() {
                    f.segment = Some(i);
                } else if f.segment == Some(i) {
                    f.segment = None;
                }
            }));
        }
        super::tab_stop(super::heard::part(segment))
    }

    /// `built`, segment `i` as it's placed in the row: the chosen one is first in the Tab order
    /// where the screen asks for that, so it's focused as the page opens.
    pub fn ordered(&self, i: usize, built: El) -> El {
        if self.first_focus && i == self.selected { built.tab_index(1) } else { built }
    }

    /// Puts the whole's behaviour on the row holding the segments: the tab list or radio group,
    /// named, its arrows moving between the segments.
    pub fn group(&self, row: El) -> El {
        super::heard::part(row.role(if self.tabs { "tablist" } else { "radiogroup" }).label(self.label.clone()).focus_group())
    }

    /// `control` with its name, what it is and the picks on it: rune-kit's segmented control, for a style that draws the
    /// segments as one. Then [`Self::hand_over`] what it builds.
    pub fn segmented(&self, control: SegmentedControl) -> SegmentedControl {
        assert!(!self.handed.replace(true), "segments {}: its picks are handed out once", self.key);
        let control = control.label(self.label.clone());
        (self.segmented)(&*self.kit, if self.tabs { control.as_tabs().scrolls(false) } else { control })
    }

    /// Puts an element that holds the whole in place, keyed as the control.
    pub fn hand_over(&self, built: El) -> El {
        super::heard::whole(keyed(&self.key, built))
    }

    /// A choice of two drawn as one control, a switch: `draw` gets its wiring, which takes the
    /// pointer and Space for both (a press anywhere picks the other), holds a radio for each, and
    /// has the flags of the whole. `None` for tabs, or another number of segments.
    pub fn one(&self, draw: impl FnOnce(&OneWiring) -> El) -> Option<El> {
        let wiring = self.one.as_ref()?;
        #[cfg(feature = "harness")]
        super::wiring::BUILT.with(|b| b.borrow_mut().push((self.key.clone(), wiring.flags())));
        let drawn = draw(wiring);
        Some(if wiring.claimed() { drawn } else { wiring.attach(drawn) })
    }
}

/// The part of a choice of two drawn as one control, for its wiring ([`OneWiring`]): its radios'
/// keys and words, and the one chosen, 0 or 1. The pointer and Space take it as one control, as they do a
/// switch: a press anywhere on it, or of Space, picks the other. It's still a choice: a screen reader
/// hears a group of two named options, Tab reaches the one chosen and the arrows pick the other.
pub struct Pair {
    options: [(String, String); 2],
    chosen: usize,
}

/// The wiring of a choice of two drawn as one control ([`SegmentsWiring::one`]).
pub type OneWiring = Wiring<Pair>;

impl Part for Pair {
    fn role(&self) -> &'static str {
        "radiogroup"
    }

    /// The option chosen; as the press picks the other, the focus follows it.
    fn focuses(&self) -> Option<&str> {
        Some(&self.options[self.chosen].0)
    }

    /// The group holds two radios nothing draws, for the keys and a screen reader, under `part`,
    /// which takes the pointer for both. The flags are the group's: the focus going from one option to
    /// the other never left it, as it never leaves a switch that flips.
    fn attach(wiring: &Wiring<Pair>, part: El, attach: Attach) -> Result<El, El> {
        let pair = wiring.part();
        let press = wiring.press();
        let mut radios = super::heard::whole(row().w_full().h_full().absolute(0.0, 0.0));
        for (i, (key, word)) in pair.options.iter().enumerate() {
            let on = i == pair.chosen;
            let radio = el().key(key.clone()).role("radio").label(word.clone()).focus_selected(on).position_in_set(i + 1, 2);
            let radio = radio.grow(1.0).h_full().no_focus_ring();
            // The press picks the option not chosen: an arrow or a screen reader presses that one, and
            // Space the one chosen, which has the focus. Picking that one again changes nothing.
            let radio = match press.clone() {
                Some(press) if on => radio.on_press(wiring.by_key(press)),
                Some(press) => radio.on_press(press),
                None => radio,
            };
            radios = radios.child(wiring.focusable(wiring.track_arrival(radio), on));
        }
        let mut part = wiring.track_pointer(part, attach);
        if let (true, Some(press)) = (attach.press, press) {
            part = part.on_press(press);
        }
        let part = part.test_id(super::wiring::WIRED);
        // Beside a leaning part the pointer is on nothing, rather than on the radios under it.
        let cover = el().a11y_hidden().preserve_focus_on_press(true).on_press(TxHandler::from_erased(|_, _| {})).child(part);
        // Apart from the part, whose own handler of a press tracks it: an element holds one.
        let cover = wiring.focused_by_press(cover);
        let group =
            el().role(wiring.part().role()).label(wiring.label().to_owned()).focus_group().focus_follows().child(radios).child(cover);
        let group = super::heard::part(wiring.track_group(group, attach));
        Ok(if attach.key { group.key(wiring.key().to_owned()) } else { group })
    }
}

/// Segments as a screen asks for them ([`Ui::segments`]).
#[must_use]
pub struct Segments<'a> {
    ui: &'a Ui,
    key: String,
    label: String,
    segments: Vec<Segment>,
    /// The key of each value's radio where two are drawn as one control.
    radios: Vec<String>,
    selected: usize,
    tabs: bool,
    small: bool,
    first_focus: bool,
    lead: Option<El>,
}

impl Ui {
    /// Segments keyed `key`, named `label` for a screen reader: `words`, the `selected` one
    /// chosen. A choice of a value unless [`Segments::tabs`]. Each segment is keyed
    /// `<key>/#0/segment<index>` unless [`Segments::keys`].
    pub fn segments(&self, key: &str, label: &str, words: &[&str], selected: usize) -> Segments<'_> {
        Segments {
            ui: self,
            key: key.to_owned(),
            label: label.to_owned(),
            segments: words.iter().enumerate().map(|(i, w)| Segment { key: format!("segment{i}"), label: (*w).to_owned() }).collect(),
            radios: (0..words.len()).map(|i| format!("{key}-{i}")).collect(),
            selected,
            tabs: false,
            small: false,
            first_focus: false,
            lead: None,
        }
    }
}

impl Segments<'_> {
    /// The segments are tabs.
    pub fn tabs(mut self) -> Self {
        self.tabs = true;
        self
    }

    /// Drawn small, as tall as a field beside it.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// What each segment is found by.
    pub fn keys(mut self, keys: impl IntoIterator<Item = String>) -> Self {
        self.radios = keys.into_iter().collect();
        for (segment, key) in self.segments.iter_mut().zip(&self.radios) {
            segment.key.clone_from(key);
        }
        self
    }

    /// The chosen segment is first in the Tab order.
    pub fn first_focus(mut self, first: bool) -> Self {
        self.first_focus = first;
        self
    }

    /// What the screen puts in the row before the segments, drawn as is.
    pub fn lead(mut self, lead: Option<El>) -> Self {
        self.lead = lead;
        self
    }

    /// The element: picking a segment calls `on_pick` with its index.
    pub fn on_pick<S: 'static>(self, on_pick: impl Fn(&mut S, usize) + Clone + 'static) -> El {
        let Segments { ui, key, label, segments, radios, selected, tabs, small, first_focus, lead } = self;
        let picks: Vec<TxHandler> = (0..segments.len())
            .map(|i| {
                let on_pick = on_pick.clone();
                TxHandler::new(move |s: &mut S, _: &mut Tx| on_pick(s, i))
            })
            .collect();
        let kit: Picks<S> = Rc::new(move |s: &mut S, i, _: &mut Tx| on_pick(s, i));
        let one = match segments.as_slice() {
            [first, second] if !tabs => {
                let options = [(radios[0].clone(), first.label.clone()), (radios[1].clone(), second.label.clone())];
                let parts = Parts {
                    key: key.clone(),
                    label: label.clone(),
                    disabled: false,
                    press: Some(picks[usize::from(selected == 0)].clone()),
                    when_disabled: None,
                    takes_focus: true,
                    first_focus,
                    tab_stop: true,
                    default: false,
                    on_part: None,
                };
                Some(OneWiring::new(Pair { options, chosen: selected }, parts, ui.local::<Tracked>(&key), ui.locals.clone()))
            }
            _ => None,
        };
        let wiring = SegmentsWiring {
            key: key.clone(),
            label: label.clone(),
            keys: segments.iter().map(|s| s.key.clone()).collect(),
            labels: segments.iter().map(|s| s.label.clone()).collect(),
            selected,
            tabs,
            first_focus,
            picks,
            kit: Rc::new(kit),
            segmented: Rc::new(|kit: &dyn Any, control: SegmentedControl| {
                let kit = kit.downcast_ref::<Picks<S>>().expect("the picks of the control's window").clone();
                control.on_pick(move |s: &mut S, i, tx| kit(s, i, tx))
            }),
            handed: Cell::new(false),
            focus: ui.local::<Focus>(&format!("{key}\u{0}segments focus")),
            one,
        };
        let data = SegmentsData { key: &key, label: &label, segments: &segments, selected, tabs, small };
        super::heard::only((ui.blocks.segments.draw)(ui, &data, lead.map(super::heard::whole), &wiring))
    }
}

/// The height of [`choice`], and the room either side of each word in it.
fn choice_box(ui: &Ui, small: bool) -> (f32, f32) {
    if small { (FIELD_HEIGHT, ui.spacing().s3) } else { (ui.spacing().control, ui.spacing().s4) }
}

/// How wide [`choice`] is with every word whole: equal columns, each the widest word and its padding.
pub fn choice_width(ui: &Ui, words: &[&str], small: bool) -> f32 {
    let font = rune::TextStyle { line_height: 13.0, ..ui.tokens().ty.ui };
    words.len() as f32 * (widest(words, font) + 2.0 * choice_box(ui, small).1)
}

/// The kit's neutral drawing of a choice: equal columns in one framed row, each a Highlight's
/// segment, the selection an indicator sliding between them. As narrow as the cell it's in (an
/// editor's half): a screen shows it only where its words fit whole ([`choice_width`]). Small, it's
/// keyed itself and keeps its width.
pub fn choice(ui: &Ui, s: &SegmentsData, wiring: &SegmentsWiring) -> El {
    let k = ui.tokens();
    let c = &k.c;
    let key = s.key;
    let (height, pad) = choice_box(ui, s.small);
    let font = rune::TextStyle { line_height: 13.0, ..k.ty.ui };
    // The selection: an indicator sliding between the segments, drawn as the selected
    // segment's highlight.
    let indicator = ui.highlight(format!("{key}\u{0}indicator"), Shape::Segment).selected(true).slides().indicator().build(|_| {
        let indicator = el().key("indicator").h(height).grid_cell(s.selected);
        // A small one stands in a popup, which lands every change at once (rune-kit's
        // `popover::anchored`): so the indicator moves on its own motion again; it comes with the
        // popup, no fade of its own.
        if s.small { indicator.animated_changes().transition(Transition::none()) } else { indicator }
    });
    let group = row()
        .h(height)
        .center_y()
        .radius(k.radius.md)
        .fill(c.layer_01)
        .box_shadow(rune::Shadow { spread: 0.5, color: c.border_base, ..Default::default() })
        .equal_columns(s.segments.len().max(1))
        .child(indicator);
    let mut group = wiring.group(group);
    for (i, segment) in s.segments.iter().enumerate() {
        let on = i == s.selected;
        let ink = if on { c.text_base } else { c.text_muted };
        let mut label = text(segment.label.clone()).key("label").font(font).color(ink);
        if !on {
            label = label.group_color(c.text_base);
        }
        let face = row().grow(1.0).shrink().h(height).px(pad).center().grid_cell(i).child(label);
        let lit = ui
            .highlight(format!("{key}\u{0}{}", segment.key), Shape::Segment)
            .index(i)
            .selected(on)
            .slides()
            .takes_focus()
            .on_select(wiring.pick(i))
            .build(|_| wiring.segment(i, face));
        group = group.child(wiring.ordered(i, lit));
    }
    if s.small {
        return group.key(key.to_owned());
    }
    wiring.hand_over(group.min_w(0.0).shrink()).min_w(0.0).shrink()
}
