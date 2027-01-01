//! How a row comes to the torrent list and leaves it, as its style says ([`RowMotion`]): one added comes in from the
//! right while the rows below make room; one removed goes out to the right, then its gap closes.
//!
//! The list itself is what it is at once: its rows, its selection and its keys are the new ones from the first frame.
//! Only where they're drawn catches up. Each row's offset is a `Live`, moved by the window's poll ([`Moves`]), so no
//! view is built on the way. A row that left is a picture over the list ([`super::table`]), which takes no pointer and
//! no key.
//!
//! What came and went is what one snapshot has and the one before it hadn't ([`Listed`]). The first after the service
//! was reached, or started again, is where the list begins: nothing moves for it, nor for a sort, a scroll or another
//! theme, which change no snapshot.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use proto::{TorrentId, TorrentInfo};
use rune::{El, Live};

use super::pane_motion::settles;
use crate::style::RowMotion;
use crate::ui::{Moves, Moving, Ui};

/// How much of the way of `of` seconds is over after `t`.
fn part(t: f64, of: f64) -> f32 {
    if t < of { (t / of) as f32 } else { 1.0 }
}

/// How far in a row is `s` of the way through its way in, which goes `past` its place: 0 far, 1 there.
fn back(s: f32, past: f32) -> f32 {
    let x = s.clamp(0.0, 1.0) - 1.0;
    1.0 + (past + 1.0) * x.powi(3) + past * x * x
}

/// The `past` of a row's [`back`], and how much of the whole way that goes past its place at most.
const PAST: f32 = 1.9;
const FURTHEST: f32 = 4.0 * PAST * PAST * PAST / (27.0 * (PAST + 1.0) * (PAST + 1.0));

fn ease(s: f32) -> f32 {
    1.0 - (1.0 - s.clamp(0.0, 1.0)).powi(3)
}

/// What the list was before a torrent came to it or left it, until a view has drawn that.
#[derive(Default)]
pub struct Listed {
    /// A snapshot came since the service was last reached.
    heard: bool,
    was: Option<Vec<TorrentInfo>>,
    drawn: Cell<bool>,
}

impl Listed {
    /// The service was reached, lost or started again: the next snapshot is where the list begins.
    pub fn begin(&mut self) {
        (self.heard, self.was) = (false, None);
    }

    /// A snapshot made `now` of what was listed `before`.
    pub fn hear(&mut self, before: Vec<TorrentInfo>, now: &[TorrentInfo]) {
        if std::mem::replace(&mut self.heard, true) && self.was.is_none() && !same(&before, now) {
            (self.was, self.drawn) = (Some(before), Cell::new(false));
        }
    }

    /// A frame begins: what the last one drew is old.
    pub fn frame(&mut self) {
        if self.drawn.get() {
            self.was = None;
        }
    }

    /// Whether the next view has rows that came or went.
    pub fn changed(&self) -> bool {
        self.was.is_some()
    }
}

/// Whether both list the same torrents, in whatever order.
fn same(a: &[TorrentInfo], b: &[TorrentInfo]) -> bool {
    let ids = |list: &[TorrentInfo]| list.iter().map(|t| t.id).collect::<HashSet<_>>();
    a.len() == b.len() && (a.iter().zip(b).all(|(a, b)| a.id == b.id) || ids(a) == ids(b))
}

/// A torrent that left the list, as it was.
pub struct Left {
    pub torrent: TorrentInfo,
    /// Which row it was.
    pub row: usize,
}

/// One row on its way.
#[derive(Clone)]
struct Item {
    id: TorrentId,
    /// The row it is; of one that left, the row now where it was.
    at: usize,
    left: Option<Rc<Left>>,
    /// When it set off, from how far right, and with how much of its height.
    began: Option<f64>,
    from: (f32, f32),
    x: f32,
    room: f32,
}

impl Item {
    fn new(id: TorrentId, at: usize, left: Option<Left>, from: (f32, f32)) -> Item {
        Item { id, at, left: left.map(Rc::new), began: None, from, x: from.0, room: from.1 }
    }

    /// Goes on to `now`; whether it has further to go.
    fn step(&mut self, now: f64, far: f32, by: &RowMotion) -> bool {
        let t = now - *self.began.get_or_insert(now);
        let (x, room) = self.from;
        if self.left.is_some() {
            self.x = x + (far - x) * part(t, by.leave).clamp(0.0, 1.0).powi(3);
            self.room = room * closing(t, by);
            t < by.leave + by.room
        } else {
            self.x = x * (1.0 - back(part(t, by.enter), if by.past > 0.0 { PAST } else { 0.0 }));
            if self.x < 0.0 {
                self.x *= (by.past / (x * FURTHEST)).min(1.0);
            }
            self.room = room + (1.0 - room) * ease(part(t, by.room));
            t < by.enter.max(by.room)
        }
    }
}

/// How much of a gap is left `t` seconds after its row set off.
fn closing(t: f64, by: &RowMotion) -> f32 {
    1.0 - ease(part(t - by.leave, by.room))
}

/// Where a row is drawn from where it's laid out, and how much of its height shows.
#[derive(Clone)]
struct Place {
    offset: Live<[f32; 2]>,
    height: Live<f32>,
}

#[derive(Clone, Default)]
pub struct Way {
    /// How the style has them move.
    by: RowMotion,
    /// By the row each is at, those that left before the row now in their place.
    items: Vec<Item>,
    /// The rows above what left a scrolled list come down into its gap, as those below stay or the list ends: how far,
    /// and since when.
    raised: Vec<(f32, Option<f64>)>,
    /// The rows as last drawn, while any is on its way.
    ids: Vec<TorrentId>,
    row: f32,
    far: f32,
    /// When it last moved on.
    now: f64,
    /// Some were on their way before this frame, or set off in it: every change of layout lands. Else Rune fades out what
    /// left itself, and closes its gap.
    instant: bool,
    going: bool,
    /// How far the list is scrolled.
    scrolled: Rc<Cell<f32>>,
    /// The details pane is on its way too ([`super::pane_motion`]): it moves every row.
    pushed: Option<Live<[f32; 2]>>,
    /// The rows drawn on the way, by their index, and those that left.
    places: Rc<RefCell<HashMap<usize, Place>>>,
    leaving: Rc<RefCell<Vec<Live<[f32; 2]>>>>,
}

/// The list as its view knows it.
#[derive(Clone, Copy)]
pub struct List {
    /// A row's height, the list's width, and the height its rows are seen in.
    pub row: f32,
    pub width: f32,
    pub seen: f32,
    /// How far it was scrolled before this view.
    pub scrolled: f32,
}

impl Way {
    /// The list is now `now`, and was `was` if that changed.
    fn change(&mut self, was: Option<&[TorrentInfo]>, now: &[TorrentInfo], list: impl FnOnce() -> List) {
        if was.is_none() && self.items.is_empty() {
            return;
        }
        let list = list();
        (self.row, self.far) = (list.row, if self.by.out_of_sight { list.width.max(self.by.far) } else { self.by.far });
        let is: HashMap<TorrentId, usize> = now.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
        let old: Vec<TorrentId> =
            if self.items.is_empty() { was.unwrap_or(now).iter().map(|t| t.id).collect() } else { std::mem::take(&mut self.ids) };
        // Where what was before row `i` is now: after the nearest row above it that stayed.
        let place = |i: usize| old[..i.min(old.len())].iter().rev().find_map(|id| is.get(id)).map_or(0, |i| i + 1);
        let mut kept = Vec::new();
        let items = std::mem::take(&mut self.items);
        let turned = |id: TorrentId| items.iter().find(|item| item.id == id).map(|item| (item.x, item.room));
        for mut item in items.iter().cloned() {
            match (&item.left, is.get(&item.id)) {
                (None, Some(i)) => item.at = *i,
                (Some(_), None) => item.at = place(item.at),
                // It turned round: it goes on from where it is, below.
                _ => continue,
            }
            kept.push(item);
        }
        if let Some(was) = was {
            let before: HashSet<TorrentId> = was.iter().map(|t| t.id).collect();
            // What's above the first row in sight changes nothing in sight.
            let first = (list.scrolled / list.row) as usize;
            let last = first + (list.seen / list.row).ceil() as usize;
            let top = old.get(first).and_then(|id| is.get(id)).copied().unwrap_or_else(|| place(first));
            // The list scrolls by what came or went above the first row in sight that's still there, so that one stays,
            // at the list's top too; but never past the list's end.
            let by = |i: usize| i as f32 * list.row;
            let stays = list.scrolled + by(top) - by(first);
            let kept_at = (first..=last).find_map(|i| Some((i, *is.get(old.get(i)?)?)));
            let anchored = kept_at.map_or(stays, |(was, now)| list.scrolled + by(now) - by(was));
            let end = (by(now.len()) - list.seen).max(0.0);
            let scrolled = anchored.min(end).max(0.0);
            self.scrolled.set(scrolled);
            let above = |i: usize| by(i + 1) <= scrolled + 0.5;
            let gone = |(i, t): (usize, &TorrentInfo)| {
                let seen = !is.contains_key(&t.id) && (first..=last).contains(&i);
                seen.then(|| Item::new(t.id, place(i), Some(Left { torrent: t.clone(), row: i }), turned(t.id).unwrap_or((0.0, 1.0))))
            };
            kept.extend(was.iter().enumerate().filter_map(gone));
            let came = |i: usize, t: &TorrentInfo| !before.contains(&t.id) && !above(i);
            // Those that come in sight above the rows that stay make the room for themselves.
            let room = by(now[..top.min(now.len())].iter().enumerate().filter(|(i, t)| came(*i, t)).count());
            let new = now.iter().enumerate().filter(|(i, t)| came(*i, t));
            kept.extend(new.map(|(i, t)| Item::new(t.id, i, None, turned(t.id).unwrap_or((self.far, 0.0)))));
            let raised = stays - scrolled - room;
            if raised.abs() > 0.5 {
                self.raised.push((raised, None));
            }
        }
        // Those that left go before the row that's there now.
        kept.sort_by_key(|item| (item.at, item.left.is_none()));
        self.items = kept;
        self.ids = now.iter().map(|t| t.id).collect();
    }

    /// How far the items before the `n`th move what's after them, less how far those above come down.
    fn moved(&self, n: usize) -> f32 {
        let by = |item: &Item| if item.left.is_some() { item.room } else { item.room - 1.0 };
        let raised: f32 = self.raised.iter().map(|(by, began)| by * began.map_or(1.0, |began| closing(self.now - began, &self.by))).sum();
        self.items[..n].iter().map(by).sum::<f32>() * self.row - raised
    }

    /// Row `i`'s offset, and how much of its height shows.
    fn place(&self, i: usize) -> ([f32; 2], f32) {
        // Those before it: what came above it, and what left from there or from its own place.
        let n = self.items.partition_point(|item| item.at < i || (item.at == i && item.left.is_some()));
        let own = self.items.get(n).filter(|item| item.at == i);
        let [px, py] = self.pushed.as_ref().map_or([0.0; 2], Live::get);
        ([own.map_or(0.0, |item| item.x) + px, self.moved(n) + py], own.map_or(1.0, |item| item.room))
    }

    fn put(&self) {
        for (i, place) in self.places.borrow().iter() {
            let (offset, height) = self.place(*i);
            place.offset.set(offset);
            place.height.set(height);
        }
        let py = self.pushed.as_ref().map_or(0.0, |pushed| pushed.get()[1]);
        let left = self.items.iter().enumerate().filter(|(_, item)| item.left.is_some());
        for (k, ((n, item), offset)) in left.zip(self.leaving.borrow().iter()).enumerate() {
            // Its picture is laid out as the `k`th, in a list that isn't scrolled.
            let y = (item.at as f32 - k as f32) * self.row + self.moved(n) - self.scrolled.get() + py;
            offset.set([item.x, y]);
        }
    }
}

impl Moves for Way {
    const LANDS: bool = true;

    fn step(&mut self, now: f64) -> bool {
        self.now = now;
        let (far, by) = (self.far, self.by);
        let further = self.items.iter_mut().fold(false, |further, item| item.step(now, far, &by) | further);
        for (_, began) in &mut self.raised {
            began.get_or_insert(now);
        }
        self.instant |= self.going || further;
        self.going = further;
        if further {
            self.put();
        } else {
            self.items.clear();
            self.raised.clear();
            self.ids.clear();
        }
        further
    }
}

/// The rows on their way in this view.
#[derive(Clone)]
pub struct Motion(Rc<RefCell<Moving<Way>>>);

/// The rows' way in this view, if any is on its way, and whether every change of layout lands at once for it; `list` is
/// asked only as something changes.
pub fn follow(
    ui: &Ui,
    listed: &Listed,
    now: &[TorrentInfo],
    pushed: Option<&Live<[f32; 2]>>,
    list: impl FnOnce() -> List,
) -> (Option<Motion>, bool) {
    listed.drawn.set(true);
    let Some(by) = ui.row_motion() else { return (None, false) };
    let way = ui.moves::<Way>("row-way", |w| {
        w.instant = false;
        if ui.reduced_motion() || settles() {
            *w = Way::default();
            return;
        }
        w.by = by;
        w.change(listed.was.as_deref(), now, list);
        w.pushed = pushed.cloned();
        w.places.borrow_mut().clear();
        let left = w.items.iter().filter(|item| item.left.is_some());
        *w.leaving.borrow_mut() = left.map(|_| Live::new([0.0; 2])).collect();
    });
    let (on_its_way, instant) = (way.borrow().on_its_way(), way.borrow().instant);
    (on_its_way.then(|| Motion(way)), instant)
}

impl Motion {
    /// Row `i`, drawn where it is on the way.
    pub fn row(&self, i: usize, row: El) -> El {
        let way = self.0.borrow();
        let (offset, height) = way.place(i);
        let place = Place { offset: Live::new(offset), height: Live::new(height) };
        let row = row.live_offset(&place.offset);
        // One that comes shows as much of itself as the rows below have made room for.
        let row = if height < 1.0 { row.live_h_frac(&place.height).origin(0.5, 0.0).clip_rounded(0.0) } else { row };
        way.places.borrow_mut().insert(i, place);
        row
    }

    /// Those that left, in the order of the list, each with the offset of its picture.
    pub fn leaving(&self) -> Vec<(Rc<Left>, Live<[f32; 2]>)> {
        let way = self.0.borrow();
        way.put();
        way.items.iter().filter_map(|item| item.left.clone()).zip(way.leaving.borrow().iter().cloned()).collect()
    }

    /// Where the poll puts how far the list is scrolled, for what left to go with it.
    pub fn scrolled(&self) -> Rc<Cell<f32>> {
        self.0.borrow().scrolled.clone()
    }
}
