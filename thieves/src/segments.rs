//! The Phantom Thieves' segments. A choice of two is its switch ([`super::two_words`]); any other is the
//! kit's neutral drawing, lit by its Highlight.
//!
//! Tabs (the user, 2027-01-02: the slap, one of three): the tab picked is slapped on as a red card of its own, a little
//! larger than the row and askew, at rest too, and the one left lies down again. The red runs in from the side one comes
//! from, and out to the side one goes to. A zigzag under a tab not picked on hover, thicker while it's held down, its
//! word drawn back a little; the keyboard's mark a cyan copy behind the card.
//!
//! What it lies on says the rest. On a panel (Files and Info) the tabs have nothing under them. On the
//! window (Settings' pages) each has a black plate: the plates step up and down, one touching the next with
//! no line between them, in one off-white edge round them all (the user, desk `18ee82a3`).

use std::rc::Rc;

use rune::{AnyPressHandler, BoolHandler, El, Live, PointerButton, Shape as Drawing, TxHandler, canvas_with, el, row};

use super::backdrop::{behind, under};
use super::palette::Palette;
use super::shapes::{Zigzag, clip_convex, flat, inflate, moved, noise, turned};
use super::two_words;

use kit::{FIELD_HEIGHT, Glide, Ground, Moves, Role, SegmentsData, SegmentsSlot, SegmentsWiring, Shape, Spring, Ui};

/// How tall a plate is.
const PLATE: f32 = 28.0;
/// The room either side of a plate's label.
const PLATE_PAD: f32 = 15.0;
/// The edge round the plates: how far its off-white, and the black round that, reach.
const RIM: [f32; 2] = [2.2, 4.6];

/// The slot of segments ([`kit::blocks::Blocks::segments`]).
pub fn slot(pal: Palette) -> SegmentsSlot {
    let width = |ui: &Ui, words: &[&str], small: bool| match *words {
        [first, second] => two_words::width([first, second]) + if small { ui.spacing().s2 } else { 0.0 },
        _ => kit::segments::choice_width(ui, words, small),
    };
    let draw = move |ui: &Ui, s: &SegmentsData, lead: Option<El>, wiring: &SegmentsWiring| segments(pal, ui, s, lead, wiring);
    SegmentsSlot { draw: Rc::new(draw), width: Rc::new(width) }
}

fn segments(pal: Palette, ui: &Ui, s: &SegmentsData, lead: Option<El>, wiring: &SegmentsWiring) -> El {
    if s.tabs {
        return tab_bar(pal, ui, s, lead, wiring);
    }
    match wiring.one(|one| two_words::choice(pal, ui, s, one)) {
        // Small, its big word breaks out of its end, toward the focus mark of the field beside it.
        Some(switch) if s.small => row().h(FIELD_HEIGHT).pl(ui.spacing().s2).center_y().child(switch),
        Some(switch) => row().h(ui.spacing().row).center_y().child(switch),
        None => kit::segments::choice(ui, s, wiring),
    }
}

/// How a tab answers the pointer and the keys and lies down; how its red runs; and how it's slapped on.
const STATE: Spring = Spring { omega: 30.0, zeta: 1.0 };
const RED: Spring = Spring { omega: 40.0, zeta: 1.0 };
const SLAP: Spring = Spring { omega: 25.0, zeta: 0.48 };
/// How much larger than its tab the card is, and how far turned.
const LARGER: f32 = 0.12;
const ASKEW: f32 = -0.045;
/// The widest tab whose card is that much larger and that far turned: a wider one's is less, so that it reaches no
/// further over the tabs beside it and no higher.
const WIDE: f32 = 100.0;
/// How far down the card lies on the window, clear of its top edge; and on a panel, clear of the titles under it.
const ON_WINDOW: f32 = 2.0;
const ON_PANEL: f32 = -3.0;
/// How fast it's turning the other way as it's slapped on, in `ASKEW`s a second.
const KICK: f32 = 58.0;
/// How far the red's edges lean over, each way.
const LEAN: f32 = 6.5;

/// A tab in its row, as it lies there.
struct Place {
    quad: Vec<[f32; 2]>,
    middle: [f32; 2],
    /// Its word's ends, and the line of the zigzag under it.
    word: [f32; 2],
    under: f32,
    wide: f32,
}

/// How much of each part shows, 0–1, `chosen` and `swing` past 1 as the card bounces.
#[derive(Clone, Copy, Default)]
struct Shown {
    hover: f32,
    press: f32,
    chosen: f32,
    swing: f32,
    /// Where the red begins and ends, in the tab's width.
    red: [f32; 2],
}

#[derive(Clone)]
struct Tab {
    hovered: bool,
    pressed: bool,
    wide: f32,
    hover: Glide,
    press: Glide,
    chosen: Glide,
    swing: Glide,
    red: [Glide; 2],
    /// The end its red goes out to.
    out: f32,
    at: Shown,
    /// How large it is, how far turned and how far down, its word too.
    size: Live<f32>,
    turn: Live<f32>,
    down: Live<[f32; 2]>,
}

impl Default for Tab {
    fn default() -> Tab {
        let g = Glide::default;
        let (size, turn, down) = (Live::new(1.0), Live::new(0.0), Live::new([0.0; 2]));
        let red = [g(), g()];
        Tab {
            hovered: false,
            pressed: false,
            wide: 0.0,
            hover: g(),
            press: g(),
            chosen: g(),
            swing: g(),
            red,
            out: 0.0,
            at: Shown::default(),
            size,
            turn,
            down,
        }
    }
}

/// A row of tabs, moved as it's painted ([`Ui::moves`]).
#[derive(Clone, Default)]
struct Bar {
    tabs: Vec<Tab>,
    picked: usize,
    /// The one picked at the last step.
    was: usize,
    focused: bool,
    /// The window reduces motion: all is there at once.
    still: bool,
    lower: f32,
    focus: Glide,
    /// How much of the keyboard's mark shows.
    mark: f32,
}

impl Moves for Bar {
    fn step(&mut self, now: f64) -> bool {
        let (picked, still) = (self.picked, self.still);
        let was = std::mem::replace(&mut self.was, picked);
        if was != picked
            && let Some(tab) = self.tabs.get_mut(picked)
        {
            tab.swing = Glide::going(tab.at.swing, if picked > was { -KICK } else { KICK }, now);
        }
        let mut rests = true;
        let mut go = |g: &mut Glide, to: f32, spring: Spring| {
            let at = if still { g.land(to, now) } else { g.toward(to, spring, now) };
            // What's left of the way is less than the eye sees.
            let at = if (at - to).abs() < 0.01 && g.speed().abs() < 0.2 { g.land(to, now) } else { at };
            rests &= g.rests();
            at
        };
        let amount = |on: bool| f32::from(u8::from(on));
        self.mark = go(&mut self.focus, amount(self.focused), STATE);
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            let on = i == picked;
            let slap = if on { SLAP } else { STATE };
            // The red goes out to the side one goes to, and lies there, none of it, to come in again from the side one comes
            // from.
            let (none, side) = (tab.at.red[1] - tab.at.red[0] < 0.01, amount(i < picked));
            if i == was || none {
                tab.out = side;
            }
            if none && !on {
                tab.red.iter_mut().for_each(|g| _ = g.land(side, now));
            }
            let red = if on { [0.0, 1.0] } else { [tab.out; 2] };
            tab.at = Shown {
                hover: go(&mut tab.hover, amount(tab.hovered && !on), STATE),
                press: go(&mut tab.press, amount(tab.pressed), STATE),
                chosen: go(&mut tab.chosen, amount(on), slap),
                swing: go(&mut tab.swing, amount(on), slap),
                red: [go(&mut tab.red[0], red[0], RED), go(&mut tab.red[1], red[1], RED)],
            };
            let most = (WIDE / tab.wide).min(1.0);
            tab.size.set(1.0 + LARGER * most * tab.at.chosen - 0.1 * tab.at.press);
            tab.turn.set(ASKEW * most * tab.at.swing);
            tab.down.set([0.0, self.lower * tab.at.chosen]);
        }
        !rests
    }
}

/// All there is behind the words, but for the plates: the tabs, the one picked over the others.
fn drawn(pal: Palette, bar: &Bar, places: &[Place]) -> Drawing {
    let tabs = || bar.tabs.iter().zip(places).enumerate();
    let (last, first): (Vec<_>, Vec<_>) = tabs().partition(|(i, _)| *i == bar.picked);
    first.into_iter().chain(last).fold(Drawing::new(), |d, (i, (tab, place))| {
        tab_drawn(pal, d, tab.at, if i == bar.picked { bar.mark } else { 0.0 }, place, |pts| posed(tab, place, pts))
    })
}

/// `pts` as large as `tab` is now, turned and moved down as it is.
fn posed(tab: &Tab, place: &Place, pts: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let ([x, y], k) = (place.middle, tab.size.get());
    let pts: Vec<_> = pts.iter().map(|p| [x + (p[0] - x) * k, y + (p[1] - y) * k]).collect();
    moved(&turned(&pts, tab.turn.get(), x, y), 0.0, tab.down.get()[1])
}

/// The cyan copy of `card` behind it, as far off as `mark` of it shows.
fn copy(card: &[[f32; 2]], mark: f32) -> Vec<[f32; 2]> {
    moved(card, 3.0 * mark, 4.0 * mark)
}

fn tab_drawn(pal: Palette, mut d: Drawing, at: Shown, mark: f32, place: &Place, pose: impl Fn(&[[f32; 2]]) -> Vec<[f32; 2]>) -> Drawing {
    // The card's edge grows round it as it's lifted off the row, and is gone before it lies flat.
    let up = ((at.chosen - 0.12) * 3.0).clamp(0.0, 1.0);
    if up > 0.0 {
        let card = pose(&place.quad);
        let [rim, edge] = RIM.map(|r| r * up);
        d = d.fill_gradient(moved(&inflate(&card, edge), 2.0 * up, 2.5 * up), flat(pal.black.alpha(up)));
        if mark > 0.0 {
            d = d.fill_gradient(copy(&inflate(&card, rim), mark), flat(pal.cyan.alpha(mark * up)));
        }
        // Thinner before the mark, which so keeps off the next tab's word.
        d = d
            .fill_gradient(inflate(&card, edge + (rim + up - edge) * mark), flat(pal.black))
            .fill_gradient(inflate(&card, rim), flat(pal.paper));
        d = d.fill_gradient(card, flat(pal.black));
        let red = red(&place.quad, at.red);
        if red.len() > 2 {
            d = d.fill_gradient(pose(&red), flat(pal.primary));
        }
    }
    if at.hover > 0.0 {
        let zigzag = Zigzag { x0: place.word[0], x1: place.word[1], y: place.under, pitch: 6.0, amp: 2.5 + 0.5 * at.press };
        d = zigzag.draw(d, 2.0 + 1.3 * at.press, pal.primary_on_black.alpha(at.hover));
    }
    d
}

/// What of `quad` is red, from `a` to `b` of its width.
fn red(quad: &[[f32; 2]], [a, b]: [f32; 2]) -> Vec<[f32; 2]> {
    if b - a < 0.01 {
        return Vec::new();
    }
    let ends = |axis: usize| quad.iter().map(|p| p[axis]).fold((f32::MAX, f32::MIN), |(l, r), x| (l.min(x), r.max(x)));
    let ((l, r), (top, foot)) = (ends(0), ends(1));
    // Past both ends, so that a leaning edge is clear of them there.
    let at = |k: f32| l - LEAN - 1.0 + (r - l + 2.0 * (LEAN + 1.0)) * k;
    clip_convex(&[[at(a) + LEAN, top], [at(b) + LEAN, top], [at(b) - LEAN, foot], [at(a) - LEAN, foot]], quad)
}

/// How far a tab reaches past its word on a panel, and how tall it is there.
const REACH: f32 = 10.0;
const TALL: f32 = 27.0;

/// Where tabs with words this wide lie, one beside the next, and how wide each is: on plates, or on a panel.
fn places(words: &[f32], plates: bool) -> Vec<Place> {
    let mut x = 0.0;
    let place = |(i, word): (usize, &f32)| {
        let (pad, high, up) = if plates { (PLATE_PAD, PLATE, lift(i)) } else { (REACH, TALL, 0.0) };
        let wide = (word + 2.0 * pad).ceil();
        let quad = if plates {
            plate(i, wide).to_vec()
        } else {
            let lean = 3.0 + 2.5 * noise(i as u32 + 5);
            // Clear of what's under the bar.
            vec![[5.0, 5.0], [wide + 4.0 - lean, 3.5], [wide - 5.0, high - 5.0], [-4.0 + lean * 0.2, high - 3.5]]
        };
        let quad = moved(&quad, x, up);
        let from = x + (wide - word) / 2.0;
        let place = Place { quad, middle: [x + wide / 2.0, up + high / 2.0], word: [from, from + word], under: up + high - 6.5, wide };
        x += wide;
        place
    };
    words.iter().enumerate().map(place).collect()
}

/// The tab the pointer is on, and the one it was last pressed on.
#[derive(Default)]
struct Pointer {
    over: Option<usize>,
    held: Option<usize>,
}

fn tab_bar(pal: Palette, ui: &Ui, t: &SegmentsData, lead: Option<El>, wiring: &SegmentsWiring) -> El {
    let plates = ui.ground() == Ground::Main;
    let words = t.segments.iter().enumerate().map(|(i, segment)| {
        let ui = ui.on(if i == t.selected { Ground::Chosen } else { Ground::Panel });
        let word = ui.text(Role::Text, &segment.label);
        (word.width(), word.build())
    });
    let (widths, words): (Vec<f32>, Vec<El>) = words.unzip();
    let places = Rc::new(places(&widths, plates));
    let pointer = ui.local::<Pointer>(&format!("{}\u{0}pointer", t.key));
    let bar = ui.moves::<Bar>(&format!("{}\u{0}tabs", t.key), |bar| {
        if bar.tabs.len() != places.len() {
            *bar = Bar { was: t.selected, ..Bar::default() };
            bar.tabs.resize_with(places.len(), Tab::default);
        }
        let Pointer { over, held } = *pointer.borrow();
        for (i, (tab, place)) in bar.tabs.iter_mut().zip(&*places).enumerate() {
            (tab.hovered, tab.pressed, tab.wide) = (over == Some(i), over == Some(i) && held == Some(i), place.wide);
        }
        (bar.picked, bar.focused, bar.still) = (t.selected, wiring.focused().is_some(), ui.reduced_motion());
        bar.lower = if plates { ON_WINDOW } else { ON_PANEL };
    });
    let going = bar.borrow().on_its_way();
    let now = bar.borrow();
    let tabs = words.into_iter().enumerate().map(|(i, word)| {
        let tab = &now.tabs[i];
        let word = row().center().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).instant_changes().inert().child(word);
        let word = if going {
            word.live_scale(&tab.size).live_rotation(&tab.turn).live_offset(&tab.down)
        } else {
            word.scale(tab.size.get()).rotate(tab.turn.get()).offset(0.0, tab.down.get()[1])
        };
        let (pick, picks) = (wiring.pick(i), pointer.clone());
        let pick = TxHandler::from_erased(move |state, tx| {
            picks.borrow_mut().held = None;
            pick.call(state, tx);
        });
        let (over, held) = (pointer.clone(), pointer.clone());
        let (wide, high) = (places[i].wide, if plates { PLATE } else { TALL });
        // The tab stays where it is, whatever its card does: that's what takes the pointer.
        let lit = ui
            .highlight(t.segments[i].key.clone(), Shape::Tab)
            .index(i)
            .selected(i == t.selected)
            .on_select(pick)
            .build(|_| el().size(wide, high).child(word))
            .no_focus_ring()
            .chain_on_hover_change_handler(BoolHandler::any(move |inside, tx| {
                let mut p = over.borrow_mut();
                if inside || p.over == Some(i) {
                    p.over = inside.then_some(i);
                }
                if !tx.pressing() {
                    p.held = None;
                }
            }))
            .on_any_press_handler(AnyPressHandler::any(move |button, p, _| {
                if (0.0..=p.w).contains(&p.x) && (0.0..=p.h).contains(&p.y) {
                    held.borrow_mut().held = (button == PointerButton::Primary).then_some(i);
                }
            }));
        let tab = wiring.segment(i, lit);
        if plates { tab.mt(lift(i)) } else { tab }
    });
    let tabs: Vec<El> = tabs.collect();
    drop(now);
    let cards = {
        let (bar, places) = (bar.clone(), places.clone());
        if going {
            ui.canvas_on_clock(|_| f64::INFINITY, move |_, _, _| drawn(pal, &bar.borrow(), &places))
        } else {
            canvas_with(move |_, _| drawn(pal, &bar.borrow(), &places))
        }
    };
    let cards = behind(cards.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)));
    let bar = row().items_start();
    let bar = if plates { bar.h(PLATE).child(under(group(pal, &places), places.iter().map(|p| p.wide).sum(), PLATE)) } else { bar.h(TALL) };
    let bar = wiring.group(bar.child(cards).children(tabs).key(t.key.to_owned()));
    if plates {
        row().center().children(lead).child(bar)
    } else {
        row().px(ui.spacing().s5).gap(ui.spacing().tabs_gap - REACH).center_y().children(lead).child(bar)
    }
}

/// How far tab `i` and its plate step up or down from the bar's line.
fn lift(i: usize) -> f32 {
    [1.5, -2.5, 0.5][i % 3]
}

/// How far right of its foot a plate's side is, `y` points down the bar: every side leans on this one
/// line, so two plates that step past each other still share theirs.
fn side(y: f32) -> f32 {
    5.0 - 5.5 * y / PLATE
}

/// Tab `i`'s plate in its own box, `w` wide.
fn plate(i: usize, w: f32) -> [[f32; 2]; 4] {
    let r = |n: u32| noise(i as u32 * 31 + n);
    let at = |x: f32, y: f32| [x + side(y + lift(i)), y];
    [at(0.0, r(2) - 1.0), at(w, r(3) - 1.5), at(w, PLATE), at(0.0, PLATE + r(4))]
}

/// The plates of tabs, beside each other, in one edge.
fn group(pal: Palette, places: &[Place]) -> Drawing {
    let [rim, edge] = RIM;
    let each = |shape: Drawing, out: f32, by: f32, color| {
        places.iter().fold(shape, |shape, p| shape.fill(moved(&inflate(&p.quad, out), by, by), color))
    };
    let shape = each(Drawing::new(), edge, 2.5, pal.black);
    let shape = each(each(each(shape, edge, 0.0, pal.black), rim, 0.0, pal.paper), 0.0, 0.0, pal.black);
    // Two plates meet at the same line, where the off-white under both would show through.
    places.windows(2).fold(shape, |shape, pair| {
        let ([_, tr, br, _], [tl, _, _, bl]) = (corners(&pair[0].quad), corners(&pair[1].quad));
        let (top, foot) = (if tr[1] > tl[1] { tr } else { tl }, if br[1] < bl[1] { br } else { bl });
        shape.fill(vec![[top[0] - 1.0, top[1]], [top[0] + 1.0, top[1]], [foot[0] + 1.0, foot[1]], [foot[0] - 1.0, foot[1]]], pal.black)
    })
}

fn corners(q: &[[f32; 2]]) -> [[f32; 2]; 4] {
    std::array::from_fn(|i| q[i])
}

#[cfg(test)]
mod tests {
    use super::super::shapes::inside;
    use super::*;

    const FRAME: f64 = 1.0 / 60.0;
    /// The room over Settings' tabs, as the kit has it.
    const TABS_PAD: f32 = 10.0;

    /// A row of `n` tabs with words `wide`, the first one picked, at rest.
    fn bar(n: usize, wide: f32, plates: bool) -> (Bar, Vec<Place>) {
        let places = places(&vec![wide; n], plates);
        let mut bar = Bar { lower: if plates { ON_WINDOW } else { ON_PANEL }, ..Bar::default() };
        bar.tabs.resize_with(n, Tab::default);
        places.iter().zip(&mut bar.tabs).for_each(|(place, tab)| tab.wide = place.wide);
        assert!(!bar.step(0.0), "it starts at rest");
        (bar, places)
    }

    /// Whatever tab is picked, however wide and wherever it comes from, its card keeps off the words of the others and below
    /// the top of the window on its whole way, and so do its edge and the keyboard's mark at rest.
    #[test]
    fn a_card_covers_no_word_beside_it_and_is_cut_nowhere() {
        for (n, wide, plates) in [2, 3, 5]
            .into_iter()
            .flat_map(|n| [20.0, 32.0, 83.0, 140.0, 260.0].into_iter().flat_map(move |w| [(n, w, false), (n, w, true)]))
        {
            for (from, picked) in (0..n).flat_map(|from| (0..n).map(move |to| (from, to))) {
                let (mut bar, places) = bar(n, wide, plates);
                (bar.picked, bar.was, bar.focused) = (picked, from, true);
                let clear = |shape: &[[f32; 2]], at: &str| {
                    let at = format!("{n} tabs, words {wide}, plates {plates}, from {from} to {picked}, {at}");
                    for (i, other) in places.iter().enumerate().filter(|(i, _)| *i != picked) {
                        // Its letters, from 5 over its middle to 5 under it, are a point inside it.
                        let [l, r] = [other.word[0] + 1.0, other.word[1] - 1.0];
                        let under =
                            [l, r].iter().flat_map(|x| [-5.0, 0.0, 5.0].map(|up| [*x, other.middle[1] + up])).find(|p| inside(shape, *p));
                        assert_eq!(under, None, "{at}: under the word of tab {i}: {shape:?}");
                    }
                    let top = shape.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
                    assert!(!plates || top >= -TABS_PAD, "{at}: past the window's top, at {top}");
                };
                let card = |bar: &Bar| posed(&bar.tabs[picked], &places[picked], &places[picked].quad);
                let mut now = FRAME;
                while bar.step(now) {
                    clear(&card(&bar), &format!("at {now:.3}"));
                    now += FRAME;
                }
                assert!(now < 0.7, "at rest only after {now}");
                let edge = inflate(&card(&bar), RIM[0]);
                clear(&edge, "its edge");
                clear(&copy(&edge, bar.mark), "the mark");
            }
        }
    }

    /// Going through several tabs quickly, each frame goes on from the one before, whatever is picked: nothing starts over,
    /// and it ends as if the last one had been picked alone.
    #[test]
    fn a_pick_midway_turns_what_is_there() {
        let (mut bar, _) = bar(4, 60.0, true);
        let seen = |bar: &Bar| bar.tabs.iter().map(|tab| [tab.at.chosen, tab.at.swing, tab.at.red[0], tab.at.red[1]]).collect::<Vec<_>>();
        let mut before = seen(&bar);
        for frame in 1..120 {
            if let Some(picked) = [(1, 1), (4, 2), (8, 3), (11, 2), (13, 3), (16, 0)].iter().find(|(at, _)| *at == frame) {
                bar.picked = picked.1;
            }
            bar.step(f64::from(frame) * FRAME);
            let now = seen(&bar);
            for (i, (a, b)) in before.iter().zip(&now).enumerate() {
                assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1.0), "tab {i} jumps in frame {frame}: {a:?} to {b:?}");
            }
            before = now;
        }
        assert_eq!(before[0], [1.0, 1.0, 0.0, 1.0], "the last one picked lies there whole");
        assert!(
            before[1..].iter().all(|[chosen, swing, from, to]| *chosen == 0.0 && *swing == 0.0 && from == to),
            "the others are flat: {before:?}"
        );
    }

    /// Under Reduce Motion another tab is there at once.
    #[test]
    fn with_motion_reduced_a_pick_is_there_at_once() {
        let (mut bar, _) = bar(3, 60.0, true);
        (bar.picked, bar.still) = (2, true);
        assert!(!bar.step(FRAME), "nothing is on its way");
        assert_eq!((bar.tabs[2].at.chosen, bar.tabs[2].at.swing, bar.tabs[0].at.chosen), (1.0, 1.0, 0.0));
    }
}
