//! How a color of [`super::shades`] comes from the two a person picks.
//!
//! A shade is three things: what it follows, its light (relative luminance, which contrast is made of), and how strong it is
//! for that light and hue. Picking a primary color changes the hue and, if it's a weak one, the strength. The light stays, so
//! every contrast does too, whatever is picked. Light shades lean to the lighter hue beside the primary's, as cyan is beside
//! blue and yellow beside green, and dark ones to the darker.
//!
//! Persona 3's App icons go by it too (`gui/src/style/icon/persona3.rs`).
//!
//! Colors are sRGB bytes here, as in the table: one picked past sRGB is clipped to it for its shades.

use std::array::from_fn;
use std::sync::OnceLock;

/// Lightness, chroma and hue in degrees, in OKLCH.
pub type Lch = [f64; 3];

/// A color as `0xrrggbb`.
pub type Hex = u32;

fn decode(x: f64) -> f64 {
    if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
}

fn encode(x: f64) -> f64 {
    if x <= 0.003_130_8 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 }
}

/// Its channels, each 0 to 1, as written.
fn channels(hex: Hex) -> [f64; 3] {
    [16, 8, 0].map(|by| f64::from(hex >> by & 0xff) / 255.0)
}

fn linear(hex: Hex) -> [f64; 3] {
    channels(hex).map(decode)
}

fn luminance([r, g, b]: [f64; 3]) -> f64 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Its light, 0 to 1.
pub fn light(hex: Hex) -> f64 {
    luminance(linear(hex))
}

/// Its light `alpha` opaque over white, mixed as Rune does.
pub fn light_over_white(hex: Hex, alpha: f64) -> f64 {
    luminance(channels(hex).map(|x| decode(x * alpha + 1.0 - alpha)))
}

pub fn contrast(a: Hex, b: Hex) -> f64 {
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn lab(hex: Hex) -> [f64; 3] {
    let [r, g, b] = linear(hex);
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    [
        0.210_454_255_3 * l + 0.793_617_785 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s,
    ]
}

pub fn lch(hex: Hex) -> Lch {
    let [l, a, b] = lab(hex);
    [l, a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.0)]
}

/// How far apart two colors look, in OKLab, times 100.
fn distance(a: Hex, b: Hex) -> f64 {
    let (a, b) = (lab(a), lab(b));
    100.0 * from_fn::<f64, 3, _>(|i| (a[i] - b[i]).powi(2)).iter().sum::<f64>().sqrt()
}

/// From hue `a` to `b` the short way, -180 to 180.
fn turn(a: f64, b: f64) -> f64 {
    (b - a + 180.0).rem_euclid(360.0) - 180.0
}

/// 0 up to `a`, 1 from `b`, eased between.
fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// One hue, and what of it sRGB holds.
#[derive(Clone, Copy)]
struct Hue {
    /// How much each cone's part changes with chroma along it.
    cones: [f64; 3],
}

impl Hue {
    fn new(hue: f64) -> Hue {
        let (b, a) = hue.to_radians().sin_cos();
        let cones = [
            0.396_337_777_4 * a + 0.215_803_757_3 * b,
            -0.105_561_345_8 * a - 0.063_854_172_8 * b,
            -0.089_484_177_5 * a - 1.291_485_548 * b,
        ];
        Hue { cones }
    }

    fn linear(&self, l: f64, c: f64) -> [f64; 3] {
        let [l, m, s] = self.cones.map(|k| {
            let v = l + c * k;
            v * v * v
        });
        [
            4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
            -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
            -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701 * s,
        ]
    }

    fn hex(&self, l: f64, c: f64) -> Hex {
        self.linear(l, c).into_iter().fold(0, |hex, x| hex << 8 | (encode(x.clamp(0.0, 1.0)) * 255.0).round() as u32)
    }

    /// The most chroma sRGB holds of it at lightness `l`.
    fn most(&self, l: f64) -> f64 {
        halved([0.0, 0.4], 18, |c| self.linear(l, c).iter().all(|x| (-1e-4..=1.0001).contains(x)))[0]
    }

    /// It as light as `lum`, its chroma at a lightness as `strong` has it there.
    fn as_light_as(&self, lum: f64, strong: impl Fn(f64) -> f64) -> Hex {
        let [under, over] = halved([0.0, 1.0], 20, |l| luminance(self.linear(l, strong(l))) < lum);
        let l = (under + over) / 2.0;
        self.hex(l, strong(l))
    }
}

/// `[from, to]`, halved so many `times`: `is` says of its middle whether what's looked for is further on.
fn halved([mut from, mut to]: [f64; 2], times: usize, is: impl Fn(f64) -> bool) -> [f64; 2] {
    for _ in 0..times {
        let middle = (from + to) / 2.0;
        if is(middle) { from = middle } else { to = middle }
    }
    [from, to]
}

/// The lightness and the chroma of the most vivid sRGB color of a hue, to a quarter of a degree, each worked out once.
fn most_vivid(hue: f64) -> [f64; 2] {
    static ALL: [OnceLock<[f64; 2]>; 1440] = [const { OnceLock::new() }; 1440];
    let quarter = (hue.rem_euclid(360.0) * 4.0).round() as usize % ALL.len();
    *ALL[quarter].get_or_init(|| {
        let hue = Hue::new(quarter as f64 / 4.0);
        let at = |i: u32| 0.4 + 0.005 * f64::from(i);
        // It grows up to that lightness, and only falls past it.
        let (mut from, mut to) = (0, 117);
        while from < to {
            let middle = (from + to) / 2;
            if hue.most(at(middle + 1)) > hue.most(at(middle)) { from = middle + 1 } else { to = middle }
        }
        [at(from), hue.most(at(from))]
    })
}

/// A smooth curve round the hues, through a value at each of some, which adds `lap` with each lap. It never swings past one.
struct Round<const N: usize> {
    knots: [[f64; 2]; N],
    lap: f64,
}

impl<const N: usize> Round<N> {
    fn knot(&self, i: isize) -> [f64; 2] {
        let (laps, [x, y]) = (i.div_euclid(N as isize) as f64, self.knots[i.rem_euclid(N as isize) as usize]);
        [x + 360.0 * laps, y + self.lap * laps]
    }

    /// How steep it is at a knot: Fritsch and Carlson's.
    fn tangent(&self, i: isize) -> f64 {
        let [[x0, y0], [x1, y1], [x2, y2]] = [i - 1, i, i + 1].map(|i| self.knot(i));
        let (a, b) = ((y1 - y0) / (x1 - x0), (y2 - y1) / (x2 - x1));
        if a * b <= 0.0 { 0.0 } else { 2.0 * a * b / (a + b) }
    }

    fn at(&self, hue: f64) -> f64 {
        let hue = hue.rem_euclid(360.0);
        let hue = if hue < self.knots[0][0] { hue + 360.0 } else { hue };
        let i = (0..N as isize).rev().find(|i| self.knot(*i)[0] <= hue).unwrap_or(0);
        let ([x0, y0], [x1, y1]) = (self.knot(i), self.knot(i + 1));
        let (w, t) = (x1 - x0, (hue - x0) / (x1 - x0));
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * y0
            + (t3 - 2.0 * t2 + t) * w * self.tangent(i)
            + (3.0 * t2 - 2.0 * t3) * y1
            + (t3 - t2) * w * self.tangent(i + 1)
    }
}

/// How far a light shade's hue is from the primary's: toward the lighter one beside it. Yellow and cyan are the lightest
/// themselves, and stay.
static TO_LIGHT: Round<12> = Round {
    knots: [
        [25.0, 32.0],
        [60.0, 26.0],
        [98.0, 4.0],
        [120.0, -8.0],
        [153.0, -36.0],
        [195.0, -4.0],
        [230.0, -26.0],
        [269.0, -65.0],
        [289.0, 0.0],
        [305.0, 26.0],
        [330.0, 14.0],
        [350.0, 24.0],
    ],
    lap: 0.0,
};

/// And a dark one's: toward the darker one beside it. Dark yellow is brown and not olive, dark cyan is blue.
static TO_DARK: Round<11> = Round {
    knots: [
        [25.0, -4.0],
        [60.0, -14.0],
        [94.0, -31.0],
        [106.0, -26.0],
        [124.0, 14.0],
        [153.0, 12.0],
        [195.0, 26.0],
        [230.0, 18.0],
        [269.0, 2.0],
        [300.0, -8.0],
        [340.0, -8.0],
    ],
    lap: 0.0,
};

/// The secondary color's hue for each primary one: both looks' own are on it, and it never comes near the primary's.
static SECOND: Round<13> = Round {
    knots: [
        [5.0, 118.0],
        [20.0, 195.0],
        [60.0, 250.0],
        [90.0, 367.0],
        [120.0, 400.0],
        [138.0, 425.0],
        [153.0, 461.0],
        [195.0, 420.0],
        [230.0, 398.0],
        [269.0, 377.0],
        [300.0, 425.0],
        [330.0, 460.0],
        [350.0, 467.0],
    ],
    lap: 360.0,
};

/// Less chroma than this, and a color of the table is a gray: it stays as it is.
const GRAY: f64 = 0.004;
/// Less than this, and a picked one has no hue.
const HUELESS: f64 = 0.02;
/// How light the secondary color is that follows, at least and at most, in OKLCH: neither pale nor dark.
const FOLLOWS: [f64; 2] = [0.638, 0.917];
/// The least light a secondary color has by night: what holds 3:1 on a panel.
pub const LEAST: f64 = 0.19;
/// How light a round button is, at least and at most: never as dark as the ground or as white as a bar.
const BUTTON: [f64; 2] = [0.08, 0.75];
/// What of a round button's light is left as it's pressed.
const PRESSED: f64 = 0.55;

/// How strong a picked color is, 0 (a gray) to 1 (half of the most its hue can have, or more).
fn strength([_, c, h]: Lch) -> f64 {
    smooth(0.02, 0.5, c / most_vivid(h)[1])
}

/// The two colors picked, or what they come to, beside what they are while neither is.
#[derive(Clone, Copy, Debug)]
pub struct Picks {
    pub main: Hex,
    pub second: Hex,
    /// Both while nothing is picked.
    pub todays: [Hex; 2],
    /// Whether they're for the light version.
    by_day: bool,
    main_at: Lch,
    second_at: Lch,
    todays_at: [Lch; 2],
}

impl Picks {
    /// With `main` picked, or not, and `second` set by hand, or following that.
    pub fn new(todays: [Hex; 2], by_day: bool, main: Option<Hex>, second: Option<Hex>) -> Picks {
        let main = main.unwrap_or(todays[0]);
        let second = second.unwrap_or_else(|| follow(todays, main));
        Picks { main, second, todays, by_day, main_at: lch(main), second_at: lch(second), todays_at: todays.map(lch) }
    }

    /// The same with another secondary color.
    pub fn with_second(self, second: Hex) -> Picks {
        Picks { second, second_at: lch(second), ..self }
    }

    /// What `was`, a shade of the primary color, becomes.
    pub fn main(&self, was: Hex) -> Hex {
        self.main_as(was, None)
    }

    /// The same of one that lets the scenery through, `alpha` opaque: it keeps the light it has over white.
    pub fn through(&self, was: Hex, alpha: f64) -> Hex {
        self.main_as(was, Some(alpha))
    }

    fn main_as(&self, was: Hex, through: Option<f64>) -> Hex {
        let [l, c, h] = lch(was);
        if self.main == self.todays[0] || c < GRAY {
            return was;
        }
        let ([_, _, m0], [_, _, m]) = (self.todays_at[0], self.main_at);
        let off = turn(m0, h);
        let moved = turn(m0, m).abs();
        // Where the primary color is red or orange, its pale shades go most of the way to white by night: pale red is what an
        // error is in. By day nothing is written in them, and an error is in dark red ([`Picks::calmed`]).
        let red = if self.by_day { 0.0 } else { 1.0 - smooth(28.0, 50.0, turn(32.0, m).abs()) };
        let calm = 1.0 - 0.65 * red * smooth(0.74, 0.82, l) * (1.0 - smooth(0.09, 0.12, c));
        let lit = (off / TO_LIGHT.at(m0)).clamp(0.0, 1.0);
        let dim = smooth(0.76, 0.34, l) * (1.0 - lit);
        let bends = |at: f64| lit * TO_LIGHT.at(at) + dim * TO_DARK.at(at);
        // What the table's hues are off the two curves goes as the pick goes away from the look's own color.
        let rest = (off - bends(m0)) * (1.0 - smooth(0.0, 40.0, moved));
        let hue = Hue::new(m + bends(m) + rest);
        // As strong as in the table beside the most sRGB holds, halfway: a hue that holds more takes half of it, and one that
        // holds less (dark yellow) goes nearer its edge, as at less it's mud.
        let part = (c / Hue::new(h).most(l)).min(1.0);
        let much = strength(self.main_at) * calm;
        let strong = |at: f64| {
            let most = hue.most(at);
            (c * c.max(part * most)).sqrt().min(part.sqrt() * most) * much
        };
        let Some(alpha) = through else { return hue.as_light_as(light(was), strong) };
        let light = light_over_white(was, alpha);
        let [l, _] = halved([0.0, 1.0], 16, |l| light_over_white(hue.hex(l, strong(l)), alpha) < light);
        hue.hex(l, strong(l))
    }

    /// `hex`, which nothing is read by, nearly as light as its hue is at its most vivid, if that's lighter: yellow water is
    /// yellow, not mustard.
    pub fn vivid(&self, hex: Hex) -> Hex {
        let [_, c, h] = lch(hex);
        if self.main == self.todays[0] {
            return hex;
        }
        let ([l, most], much, hue) = (most_vivid(h), strength(self.main_at), Hue::new(h));
        let (now, best) = (light(hex), light(hue.hex(l, most)));
        if best <= now {
            return hex;
        }
        hue.as_light_as(now + 0.75 * (best - now), |l| {
            let holds = hue.most(l);
            (most * much).min(0.95 * holds).min(c.max(0.8 * holds * much))
        })
    }

    /// `hex`, which is read, nearly gray where the primary color is red: dark red is what an error is in.
    pub fn calmed(&self, hex: Hex) -> Hex {
        let red = 1.0 - smooth(28.0, 50.0, turn(32.0, self.main_at[2]).abs());
        if self.main == self.todays[0] || red <= 0.0 {
            return hex;
        }
        let [_, c, h] = lch(hex);
        let hue = Hue::new(h);
        hue.as_light_as(light(hex), |l| (c * (1.0 - 0.7 * red)).min(hue.most(l)))
    }

    /// What `was`, a shade of the secondary color, becomes.
    pub fn second(&self, was: Hex) -> Hex {
        let ([_, s0], [_, c, h]) = (self.todays, lch(was));
        if self.second == s0 {
            return was;
        }
        if was == s0 {
            return self.second;
        }
        let ([_, _, s0], [_, _, s]) = (self.todays_at[1], self.second_at);
        let hue = Hue::new(s + turn(s0, h) * (1.0 - 0.5 * smooth(0.0, 60.0, turn(s0, s).abs())));
        let much = strength(self.second_at);
        hue.as_light_as(light(was), |l| c.min(0.95 * hue.most(l)) * much)
    }

    /// What `was`, between the two, becomes: as far from the primary hue to the secondary one as in the table.
    pub fn between(&self, was: Hex) -> Hex {
        if [self.main, self.second] == self.todays {
            return was;
        }
        let ([_, c, h], [m0, s0], [m, s]) = (lch(was), self.todays_at.map(|c| c[2]), [self.main_at, self.second_at].map(|c| c[2]));
        let hue = Hue::new(m + turn(m, s) * (turn(m0, h) / turn(m0, s0)));
        let much = strength(self.main_at).max(0.5 * strength(self.second_at));
        hue.as_light_as(light(was), |l| c.min(0.95 * hue.most(l)) * much)
    }

    /// A round button: the primary color as it's picked, but for one too dark or too light to show.
    pub fn button(&self) -> Hex {
        let y = light(self.main);
        let shown = y.clamp(BUTTON[0], BUTTON[1]);
        if self.main == self.todays[0] || y == shown { self.main } else { as_light_as(self.main, shown) }
    }

    /// The same pressed: `was` with nothing picked.
    pub fn button_pressed(&self, was: Hex) -> Hex {
        if self.main == self.todays[0] {
            return was;
        }
        let [_, c, h] = self.main_at;
        let hue = Hue::new(h);
        hue.as_light_as(light(self.button()) * PRESSED, |l| c.min(hue.most(l)))
    }
}

/// `hex` as light as `lum`, as strong as it can be then.
fn as_light_as(hex: Hex, lum: f64) -> Hex {
    let [_, c, h] = lch(hex);
    let hue = Hue::new(h);
    hue.as_light_as(lum, |l| c.min(hue.most(l)))
}

/// The secondary color that follows `main`: the most vivid of its hue that is neither pale nor dark.
fn follow([m0, s0]: [Hex; 2], main: Hex) -> Hex {
    let [_, c, h] = lch(main);
    // A gray has no hue: the look keeps its own.
    if main == m0 || c < HUELESS {
        return s0;
    }
    let second = SECOND.at(h).rem_euclid(360.0);
    let l = most_vivid(second)[0].clamp(FOLLOWS[0], FOLLOWS[1]);
    let hue = Hue::new(second);
    hue.hex(l, hue.most(l))
}

/// A secondary color set by hand as it's drawn by night: itself, or lighter if it would sink into the ground.
pub fn seen(second: Hex) -> Hex {
    if light(second) >= LEAST { second } else { as_light_as(second, LEAST) }
}

/// `was`, something that warns, with as much contrast to what's as light as `now` as it had to what was as light as `then`.
pub fn warns(was: Hex, then: f64, now: f64) -> Hex {
    if then == now {
        return was;
    }
    let lum = (light(was) + 0.05) * (now + 0.05) / (then + 0.05) - 0.05;
    as_light_as(was, lum.clamp(0.0, 1.0))
}

/// How near the secondary color may come to a white bar before the two are one: Dark Hour's own are 17 apart.
const ONE: f64 = 13.0;

/// Whether `second` is nearly the white `bar`.
pub fn is_one(second: Hex, bar: Hex) -> bool {
    distance(second, bar) < ONE
}

/// What comes out from under a button that puts something in the Trash is the secondary color only where it's this light,
/// which holds 3:1 on a card before the moon, and this far from the button's own `brick`.
pub fn clears(second: Hex, brick: Hex) -> bool {
    light(second) >= 0.36 && distance(second, brick) > 22.0
}

/// The first of `inks` with `needs` on `ground`, or the one with the most.
pub fn onto(ground: Hex, inks: [Hex; 2], needs: f64) -> Hex {
    let [first, other] = inks.map(|ink| contrast(ink, ground));
    if first >= needs || (first >= other && other < needs) { inks[0] } else { inks[1] }
}
