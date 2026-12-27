//! PROOF ONLY: Phantom's menus against rune-kit's, driven in lockstep.
use rune::{Key, PointerButton};

use super::menus::*;
use crate::style::phantom::PHANTOM;
use crate::style::thieves::THIEVES;
use crate::ui::menu_rune_way::RUNE_WAY;
use crate::ui::{At, Entry, Icon};

fn a_rows(d: &Desk) -> Vec<String> {
    d.0.elements()
        .iter()
        .filter(|e| e.role.starts_with("menu") || e.key.as_deref().is_some_and(|k| k.ends_with("-zone")))
        .map(|e| format!("{:?}{:?}", e.key, e.rect))
        .collect()
}

struct Pair {
    ours: Desk,
    kits: Desk,
    log: Vec<String>,
    pixels: bool,
}

type Entries = fn(&dyn Fn(&str) -> bool) -> Vec<Entry>;

impl Pair {
    fn new(style: &'static dyn crate::style::Style, dark: bool, entries: Entries, steers: bool, size: (f32, f32)) -> Pair {
        let ours = Desk::sized(style, dark, entries, steers, size);
        RUNE_WAY.set(true);
        let kits = Desk::sized(style, dark, entries, steers, size);
        RUNE_WAY.set(false);
        Pair { ours, kits, log: vec![], pixels: true }
    }

    fn both(&mut self, what: String, f: impl Fn(&mut Desk)) {
        self.log.push(what);
        f(&mut self.ours);
        RUNE_WAY.set(true);
        f(&mut self.kits);
        RUNE_WAY.set(false);
        self.same();
    }

    fn same(&mut self) {
        let last = self.log[self.log.len().saturating_sub(5)..].join("; ");
        let tail = |d: &Desk| d.0.state.told[d.0.state.told.len().saturating_sub(5)..].join(", ");
        assert!(
            self.ours.0.state.told == self.kits.0.state.told,
            "TOLD after {last}\n   ours {}\n   kits {}",
            tail(&self.ours),
            tail(&self.kits)
        );
        assert_eq!(self.ours.0.state.open.is_some(), self.kits.0.state.open.is_some(), "{last}");
        let rows = |d: &Desk| -> Vec<String> {
            d.0.elements()
                .iter()
                .filter(|e| e.role.starts_with("menu") || e.role == "separator" || e.focused || e.key.as_deref().is_some_and(|k| k.ends_with("-note")))
                .map(|e| {
                    format!(
                        "{:?} {} {:?} {:?} {:?} focus {} {} {} inert {} off {} exit {} op {:.3} {:.3} {:?} {:?} {:?} exp {:?} hov {:.2} press {:.2} sel {:?}",
                        e.key, e.role, e.label, e.accessible_name, e.rect, e.focusable, e.focused, e.focus_visible, e.inert, e.disabled,
                        e.exiting, e.opacity, e.layer_opacity, e.fill, e.help.as_ref().filter(|_| !e.key.as_deref().is_some_and(|k| k.starts_with("m-off-"))), e.description.as_ref().filter(|_| !e.key.as_deref().is_some_and(|k| k.starts_with("m-off-"))), e.expanded, e.hover, e.press, e.selected
                    )
                })
                .collect()
        };
        let (a, b) = (rows(&self.ours), rows(&self.kits));
        if a != b {
            let (one, two) = a.iter().zip(&b).find(|(a, b)| a != b).map(|(a, b)| (a.clone(), b.clone())).unwrap_or_default();
            panic!("ROWS {} and {}, after {last}\n   ours {one}\n   kits {two}", a.len(), b.len());
        }
        let plain = |d: &Desk| {
            // Ids Rune numbers by node, and the greyed row's own press: known.
            let json = d.0.a11y_json().replace(",\"dp\":true", "");
            let mut out = String::new();
            let mut parts = json.split("--p");
            out.push_str(parts.next().unwrap_or(""));
            parts.for_each(|p| out.push_str(p.trim_start_matches(|c: char| c.is_ascii_digit())));
            out
        };
        let (a, b) = (plain(&self.ours), plain(&self.kits));
        if a != b {
            let at = a.bytes().zip(b.bytes()).position(|(a, b)| a != b).unwrap_or(0);
            let cut = |s: &str| String::from_utf8_lossy(&s.as_bytes()[at.saturating_sub(300)..(at + 300).min(s.len())]).into_owned();
            panic!("a11y, after {last}\nours {}\nkits {}", cut(&a), cut(&b));
        }
        assert!(
            self.ours.0.cursor() == self.kits.0.cursor(),
            "CURSOR {:?} {:?} at {:?} after {last}\n{:?}\n{:?}",
            self.ours.0.cursor(),
            self.kits.0.cursor(),
            self.ours.0.pointer(),
            a_rows(&self.ours),
            a_rows(&self.kits)
        );
        assert_eq!(
            self.ours.0.help_tooltip().map(|(t, r)| (t.to_owned(), r)),
            self.kits.0.help_tooltip().map(|(t, r)| (t.to_owned(), r)),
            "tip, after {last}"
        );
        if self.pixels {
            let shot = |d: &mut Desk| d.0.capture_subtree_pixels("kit-root").expect("drawn").rgba().to_vec();
            let (a, b) = (shot(&mut self.ours), shot(&mut self.kits));
            let off = a.iter().zip(&b).filter(|(a, b)| a != b).count();
            let w = self.ours.0.capture_subtree_pixels("kit-root").unwrap().size().0 as usize;
            let mut bx = [usize::MAX, usize::MAX, 0, 0];
            for (i, _) in a.iter().zip(&b).enumerate().filter(|(_, (a, b))| a != b) {
                let (x, y) = (i / 4 % w, i / 4 / w);
                bx = [bx[0].min(x), bx[1].min(y), bx[2].max(x), bx[3].max(y)];
            }
            let shown = |d: &Desk| -> Vec<String> {
                d.0.elements()
                    .iter()
                    .filter(|e| {
                        e.exiting
                            || e.role == "tooltip"
                            || e.hover > 0.0
                            || e.press > 0.0
                            || e.focused
                            || e.key.as_deref().is_some_and(|k| k.contains("note") || k.contains("off-") || k.contains("help"))
                    })
                    .map(|e| {
                        format!("{:?} {:?} {:?} ex {} hov {} pr {} op {}", e.key, e.label, e.rect, e.exiting, e.hover, e.press, e.opacity)
                    })
                    .collect()
            };
            assert!(
                off == 0,
                "PIXELS {off} in {bx:?} of {w} at {:?}, after {last}\n ours {:#?}\n kits {:#?}",
                self.ours.0.pointer(),
                shown(&self.ours),
                shown(&self.kits)
            );
        }
    }

    fn frames(&mut self, n: usize) {
        for i in 0..n {
            self.both(format!("frame {i}"), |d| d.frames(1));
        }
    }
    fn key(&mut self, key: Key) {
        self.both(format!("{key:?}"), |d| d.key(key.clone()));
    }
}

fn long(_: &dyn Fn(&str) -> bool) -> Vec<Entry> {
    const IDS: [&str; 30] = [
        "a0", "a1", "a2", "a3", "a4", "a5", "a6", "a7", "a8", "a9", "b0", "b1", "b2", "b3", "b4", "b5", "b6", "b7", "b8", "b9", "c0", "c1",
        "c2", "c3", "c4", "c5", "c6", "c7", "c8", "c9",
    ];
    IDS.iter()
        .enumerate()
        .map(|(i, id)| Entry::Choice {
            id: (*id).into(),
            label: format!(
                "{} item {i}{}",
                ["Alpha", "Beta", "Gamma"][i % 3],
                if i == 4 { " with a name so long that ".repeat(9) } else { String::new() }
            ),
            hint: None,
            icon: (i == 12).then_some(Icon::Check),
            checked: Some(i == 12),
        })
        .collect()
}

fn plain(_: &dyn Fn(&str) -> bool) -> Vec<Entry> {
    vec![choice("one", "One"), choice("two", "Two"), off("three", "Three", None), choice("four", "Alt \u{2325}\u{2191} of it")]
}

/// Each row lit in turn by the pointer and the keys, each submenu open, in both styles, Light and Dark.
#[test]
fn proof_every_row_lit_draws_the_same() {
    for style in styles() {
        for dark in [false, true] {
            for (entries, steers) in [(all as Entries, true), (plain as Entries, false), (long as Entries, false), (all as Entries, false)]
            {
                for at in [At::Below, At::Point(120.0, 60.0), At::Point(860.0, 400.0)] {
                    let mut p = Pair::new(style, dark, entries, steers, SIZE);
                    p.both("opens".into(), |d| d.opens(at));
                    let n = entries(&|_| false).len();
                    for _ in 0..n {
                        p.key(Key::Down);
                        p.frames(2);
                    }
                    for i in 0..n {
                        let key = format!("m-item{i}");
                        let found = p
                            .ours
                            .0
                            .elements()
                            .into_iter()
                            .find(|e| e.key.as_deref() == Some(&*key) || (key == "m-item3" && e.key.as_deref() == Some("m-off-why")));
                        let Some(e) = found else { continue };
                        let (x, y) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
                        p.both(format!("to {key}"), |d| {
                            d.0.pointer_move(x, y);
                            d.frames(1);
                        });
                        p.pixels = false;
                        p.frames(25);
                        p.pixels = true;
                        p.frames(1);
                    }
                }
            }
        }
    }
}

/// [`all`] with no greyed item that says why, which is where the old press zones lay.
fn no_zones(open: &dyn Fn(&str) -> bool) -> Vec<Entry> {
    fn without(e: Entry) -> Entry {
        match e {
            Entry::Disabled { id, label, hint, icon, checked, .. } => Entry::Disabled { id, label, hint, icon, checked, why: None },
            Entry::Sub { id, label, icon, entries, open } => {
                Entry::Sub { id, label, icon, entries: entries.into_iter().map(without).collect(), open }
            }
            e => e,
        }
    }
    all(open).into_iter().map(without).collect()
}

fn a_zone(p: &Pair, to: (f32, f32)) -> bool {
    let over = |e: &rune::ElementInfo| {
        e.key.as_deref().is_some_and(|k| k.starts_with("m-off-"))
            && (to.0 - e.rect[0]).abs() < 400.0
            && (to.1 - e.rect[1] - 14.0).abs() < 40.0
    };
    p.ours.0.elements().iter().any(over)
}

struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }
}

fn walk(seed: u64, steps: usize, zones: bool) {
    let mut d = Dice(seed * 7919 + 1);
    let style = if d.roll(4) == 0 { styles()[1] } else { styles()[0] };
    let every: Entries = if zones { all } else { no_zones };
    let (entries, steers) =
        [(every, true), (every, true), (every, false), (plain as Entries, false), (long as Entries, false)][d.roll(5) as usize];
    // Where the menu scrolls, the old zones kept the wheel and the bar's hover from it: known.
    let size = if zones { SIZE } else { [SIZE, (420.0, 300.0), (900.0, 200.0)][d.roll(3) as usize] };
    let mut p = Pair::new(style, d.roll(2) == 0, entries, steers, size);
    p.pixels = false;
    if d.roll(6) == 0 {
        p.both("reduced".into(), |d| d.0.set_system_reduced_motion(true));
    }
    let mut from = (0.0, 0.0);
    for step in 0..steps {
        p.log.push(format!("#{seed}.{step}"));
        if p.ours.0.state.open.is_none() && d.roll(3) != 0 {
            let at = if d.roll(2) == 0 { At::Below } else { At::Point(d.roll(size.0 as u64) as f32, d.roll(size.1 as u64) as f32) };
            p.both("opens".into(), |d| {
                d.0.update(|s, _| (s.open, s.off) = (Some(at), None));
                d.frames(1);
            });
        }
        let place = |p: &Pair, d: &mut Dice| -> (f32, f32) {
            let rows: Vec<_> = p.ours.0.elements().into_iter().filter(|e| e.role.starts_with("menuitem") && !e.exiting).collect();
            if rows.is_empty() || d.roll(8) == 0 {
                return (d.roll(size.0 as u64) as f32, d.roll(size.1 as u64) as f32);
            }
            let r = rows[d.roll(rows.len() as u64) as usize].rect;
            (r[0] + r[2] * d.roll(100) as f32 / 100.0, r[1] + r[3] * d.roll(100) as f32 / 100.0)
        };
        match d.roll(12) {
            0..=2 => {
                let to = place(&p, &mut d);
                p.both(format!("to {to:?}"), |d| {
                    d.0.pointer_move(to.0, to.1);
                    d.frames(1);
                });
                from = to;
            }
            3 => {
                let to = place(&p, &mut d);
                let n = 3 + d.roll(15);
                for i in 1..=n {
                    let k = i as f32 / n as f32;
                    let (x, y) = (from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k);
                    p.both(format!("slides ({x}, {y})"), |d| {
                        d.0.pointer_move(x, y);
                        d.frames(1);
                    });
                }
                from = to;
            }
            4 | 5 => {
                let to = place(&p, &mut d);
                let button = [
                    PointerButton::Primary,
                    PointerButton::Primary,
                    PointerButton::Primary,
                    PointerButton::Middle,
                    PointerButton::Secondary,
                ][d.roll(5) as usize];
                p.both(format!("press {button:?} {to:?}"), |d| d.press(to, button));
                from = to;
            }
            6 => {
                let (a, b) = (place(&p, &mut d), place(&p, &mut d));
                p.both(format!("drag {a:?} {b:?}"), |d| {
                    d.0.pointer_down(a.0, a.1);
                    d.frames(1);
                    d.0.pointer_move(b.0, b.1);
                    d.frames(3);
                    d.0.pointer_up(b.0, b.1);
                    d.frames(1);
                });
                from = b;
            }
            7..=9 => {
                let keys = [
                    Key::Down,
                    Key::Down,
                    Key::Up,
                    Key::Right,
                    Key::Right,
                    Key::Left,
                    Key::Left,
                    Key::Home,
                    Key::End,
                    Key::Enter,
                    Key::Text(" ".into()),
                    Key::Escape,
                    Key::Text("m".into()),
                    Key::Text("c".into()),
                    Key::Text("d".into()),
                    Key::Tab,
                    Key::PageDown,
                ];
                p.key(keys[d.roll(keys.len() as u64) as usize].clone());
            }
            10 => {
                let mut to = place(&p, &mut d);
                // The old press zones took the wheel: known.
                if a_zone(&p, to) {
                    to = (1.0, 1.0);
                }
                let by = d.roll(200) as f32 - 100.0;
                p.both(format!("wheel {to:?} {by}"), |d| {
                    d.0.wheel(to.0, to.1, by);
                    d.frames(1);
                });
            }
            _ => {
                let n = d.roll(40) as usize;
                p.frames(n);
            }
        }
        if d.roll(10) == 0 {
            p.pixels = true;
            p.frames(1);
            p.pixels = false;
        }
    }
}

#[test]
fn proof_a_random_hand_finds_no_difference() {
    walks(false);
}

#[test]
fn proof_a_random_hand_with_reasons() {
    walks(true);
}

fn walks(zones: bool) {
    let seeds: u64 = std::env::var("PROPTEST_WALKS").ok().and_then(|n| n.parse().ok()).unwrap_or(150);
    let from: u64 = std::env::var("PROPTEST_FROM").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    let mut bad = vec![];
    for seed in from..from + seeds {
        if let Err(e) = std::panic::catch_unwind(|| walk(seed, 60, zones)) {
            RUNE_WAY.set(false);
            let text = e.downcast_ref::<String>().cloned().unwrap_or_default();
            bad.push(format!("== {seed}: {}", text.chars().take(4000).collect::<String>()));
        }
    }
    assert!(bad.is_empty(), "{} of {seeds}\n{}", bad.len(), bad.iter().take(6).cloned().collect::<Vec<_>>().join("\n"));
}
#[allow(unused)]
fn _u() {
    let _ = (&PHANTOM, &THIEVES);
}
