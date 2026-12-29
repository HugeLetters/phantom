//! Color math the Colors setting needs: blending as Rune blends (in sRGB), OKLab and OKLCH,
//! Okhsl for the picker, WCAG 2 contrast, and the translucent ink that gives a picked color over a
//! surface.
//!
//! A `rune::Color` holds linear sRGB, extended: a color past sRGB (Display P3's) has channels past
//! 0–1, which a wide-color window shows. [`Rgb`] holds the color a person picks, sRGB bytes or a
//! Display P3 color past sRGB.

use std::sync::LazyLock;

use rune::Color;

use super::setting::Rgb;

/// Linear to sRGB-encoded.
pub fn encode(x: f32) -> f32 {
    if x <= 0.0031308 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 }
}

/// sRGB-encoded to linear.
pub fn decode(x: f32) -> f32 {
    if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
}

impl Rgb {
    /// The color nearest `color`, opaque: its sRGB bytes when it fits sRGB (to half a byte), else
    /// the Display P3 color nearest it, clipped to P3.
    pub fn of(color: Color) -> Rgb {
        if !fits_srgb(color) {
            let p3 = times(SRGB_TO_P3, [color.r, color.g, color.b].map(f64::from)).map(|c| encode_extended(c.clamp(0.0, 1.0)));
            if let Some(rgb) = Rgb::display_p3(p3) {
                return rgb;
            }
        }
        Rgb::Srgb([color.r, color.g, color.b].map(|c| (encode(c.clamp(0.0, 1.0)) * 255.0).round() as u8))
    }

    /// The color as linear Display P3, each channel 0 to 1.
    pub fn linear_p3(self) -> [f64; 3] {
        let c = self.color();
        times(SRGB_TO_P3, [c.r, c.g, c.b].map(f64::from)).map(|c| c.clamp(0.0, 1.0))
    }
}

/// Whether `color` (linear sRGB, extended) is in sRGB: each channel's byte within 0–255.
pub fn fits_srgb(color: Color) -> bool {
    [color.r, color.g, color.b].iter().all(|c| (-0.5..255.5).contains(&(encode_extended(f64::from(*c)) * 255.0)))
}

/// The sRGB transfer, keeping the sign, so a channel past 0 or 1 (a color outside sRGB) encodes
/// and decodes symmetrically. Display P3 uses the same curve.
pub fn encode_extended(x: f64) -> f64 {
    let e = |x: f64| if x <= 0.0031308 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
    x.signum() * e(x.abs())
}

/// The byte of a linear channel, 0 to 1, encoded: `(encode_extended(x) * 255.0).round()`, looked up rather than
/// worked out, for an image's every pixel.
pub fn encoded_byte(x: f64) -> u8 {
    /// The least channel of each byte but 0.
    static LEAST: LazyLock<[f64; 255]> = LazyLock::new(|| {
        std::array::from_fn(|below| {
            // Halved over the numbers themselves, whose bits are in their order.
            let (mut under, mut least) = (0, 1.0_f64.to_bits());
            while least - under > 1 {
                let mid = under + (least - under) / 2;
                if (encode_extended(f64::from_bits(mid)) * 255.0).round() > below as f64 { least = mid } else { under = mid }
            }
            f64::from_bits(least)
        })
    });
    /// The byte each 4096th starts with: narrow enough that at most one more starts in it.
    static STARTS: LazyLock<[u8; 4097]> =
        LazyLock::new(|| std::array::from_fn(|i| LEAST.partition_point(|least| *least <= i as f64 / 4096.0) as u8));
    let byte = STARTS[(x * 4096.0) as usize];
    byte + u8::from(LEAST.get(usize::from(byte)).is_some_and(|least| *least <= x))
}

/// The inverse of [`encode_extended`].
pub fn decode_extended(x: f64) -> f64 {
    let d = |x: f64| if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) };
    x.signum() * d(x.abs())
}

/// The rows of the matrix from linear Display P3 to linear sRGB (CSS Color 4's, through XYZ D65).
pub const P3_TO_SRGB: [[f64; 3]; 3] = [
    [1.2249401762805598, -0.224_940_176_280_56, 0.0],
    [-0.0420569547096882, 1.042_056_954_709_688, 0.0],
    [-0.0196375545903344, -0.0786360455506319, 1.0982736001409663],
];

/// The rows of the matrix from linear sRGB to linear Display P3.
pub const SRGB_TO_P3: [[f64; 3]; 3] = [
    [0.8224619687143623, 0.1775380312856377, 0.0],
    [0.0331941988509616, 0.9668058011490384, 0.0],
    [0.0170826307211200, 0.0723974406639635, 0.9105199286149165],
];

pub fn times(m: [[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    m.map(|w| w[0] * v[0] + w[1] * v[1] + w[2] * v[2])
}

/// Encoded Display P3 channels as encoded sRGB ones, past 0–1 where P3 is past sRGB.
pub fn p3_to_srgb(p3: [f64; 3]) -> [f64; 3] {
    times(P3_TO_SRGB, p3.map(decode_extended)).map(encode_extended)
}

/// Encoded sRGB channels as encoded Display P3 ones.
pub fn srgb_to_p3(srgb: [f64; 3]) -> [f64; 3] {
    times(SRGB_TO_P3, srgb.map(decode_extended)).map(encode_extended)
}

/// `color` as it looks over the opaque `under`, blended in sRGB as Rune blends.
pub fn over(color: Color, under: Color) -> Color {
    super::colors::opaque_over(color, under)
}

/// `t` of the way from `a` to `b` in OKLab, opaque, clipped to Display P3. Two colors in sRGB
/// mix as they always have, clipped to sRGB: every default is one, and stays bit for bit.
pub fn lerp_oklab(a: Color, b: Color, t: f32) -> Color {
    if fits_srgb(a) && fits_srgb(b) {
        let ([la, aa, ba, _], [lb, ab, bb, _]) = (a.to_oklab(), b.to_oklab());
        let m = |x: f32, y: f32| x + (y - x) * t;
        return Color::from_oklab([m(la, lb), m(aa, ab), m(ba, bb), 1.0]);
    }
    let lab = |c: Color| linear_to_lab(f64::from(c.r), f64::from(c.g), f64::from(c.b));
    let (x, y) = (lab(a), lab(b));
    let m = |i: usize| x[i] + (y[i] - x[i]) * f64::from(t);
    let p3 = times(SRGB_TO_P3, lab_to_linear(m(0), m(1), m(2))).map(|c| c.clamp(0.0, 1.0));
    let [r, g, b] = times(P3_TO_SRGB, p3).map(|c| c as f32);
    Color { r, g, b, a: 1.0 }
}

/// OKLCH of `color`: lightness 0..1, chroma, hue in degrees 0..360.
pub fn oklch(color: Color) -> (f32, f32, f32) {
    let [l, a, b, _] = color.to_oklab();
    (l, a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.0))
}

/// What's to `now` as `today` is to `was`: as far of the way to white, or to black, as much stronger or weaker in
/// proportion, and as far round in hue. So a main color a person changes takes its shades along (ADR 0011).
pub fn shade(today: Color, was: Color, now: Color) -> Color {
    if now == was {
        return today;
    }
    let [(l, c, h), (l0, c0, h0), (lt, ct, ht)] = [now, was, today].map(oklch);
    let (c, h) = (c * ct / c0.max(1e-4), (h + ht - h0).to_radians());
    let l = if lt > l0 { l + (1.0 - l) * (lt - l0) / (1.0 - l0) } else { l * lt / l0 };
    let lab = [l, c * h.cos(), c * h.sin(), 1.0];
    if fits_srgb(now) { Color::from_oklab_mapped(lab) } else { Color::from_oklab_unclamped(lab).map_gamut_p3() }
}

/// WCAG 2 contrast of `fg` drawn over `bg` (a translucent `fg` blended over it first).
pub fn contrast(fg: Color, bg: Color) -> f32 {
    let bg = Color { a: 1.0, ..bg };
    let (x, y) = (over(fg, bg).luminance(), bg.luminance());
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The translucent ink that, over `surface`, looks like `seen`: the color past `seen` from
/// `surface` as far as sRGB goes, at the least opacity that reaches it. How a translucent token
/// (a hairline, a hover) is picked: as it looks on the Surface, then drawn over whatever it's on.
pub fn ink_over(seen: Color, surface: Color) -> Color {
    if !fits_srgb(seen) || !fits_srgb(surface) {
        return p3_ink_over(seen, surface);
    }
    let (s, v) = ([surface.r, surface.g, surface.b].map(encode), [seen.r, seen.g, seen.b].map(encode));
    let need = |i: usize| {
        let d = v[i] - s[i];
        let room = if d > 0.0 { 1.0 - s[i] } else { s[i] };
        if room <= 0.0 { 0.0 } else { d.abs() / room }
    };
    let alpha = need(0).max(need(1)).max(need(2));
    if alpha <= 1e-6 {
        return Color { a: 0.0, ..surface };
    }
    let ink = |i: usize| decode((s[i] + (v[i] - s[i]) / alpha).clamp(0.0, 1.0));
    Color { r: ink(0), g: ink(1), b: ink(2), a: alpha.min(1.0) }
}

/// [`ink_over`] for a color past sRGB: the color past `seen` from `surface` as far as Display P3
/// goes. Rune blends in encoded sRGB (extended), so the ink is on the line from the surface through
/// `seen` there, as far out as P3 holds it: found by halving, as P3 isn't a box in those channels.
fn p3_ink_over(seen: Color, surface: Color) -> Color {
    let enc = |c: Color| [c.r, c.g, c.b].map(|x| encode_extended(f64::from(x)));
    let (s, v) = (enc(surface), enc(seen));
    let at = |k: f64| [0, 1, 2].map(|i| s[i] + (v[i] - s[i]) * k);
    let in_p3 = |e: [f64; 3]| times(SRGB_TO_P3, e.map(decode_extended)).iter().all(|c| (-1e-9..=1.0 + 1e-9).contains(c));
    if (0..3).all(|i| (v[i] - s[i]).abs() < 1e-7) {
        return Color { a: 0.0, ..surface };
    }
    // k = 1 / alpha: 1 is `seen` itself, opaque, which P3 holds.
    let (mut inside, mut outside) = (1.0f64, 2.0f64);
    while in_p3(at(outside)) && outside < 1e6 {
        (inside, outside) = (outside, outside * 2.0);
    }
    for _ in 0..48 {
        let mid = 0.5 * (inside + outside);
        if in_p3(at(mid)) { inside = mid } else { outside = mid }
    }
    let ink = at(inside).map(|e| decode_extended(e) as f32);
    Color { r: ink[0], g: ink[1], b: ink[2], a: (1.0 / inside) as f32 }
}

/// The OKLab distance of two opaque colors, ×100: under about 1 they're the same color, under 2
/// no one sees a difference.
#[cfg(feature = "harness")]
pub fn delta_e(a: Color, b: Color) -> f32 {
    let ([la, aa, ba, _], [lb, ab, bb, _]) = (a.to_oklab(), b.to_oklab());
    ((la - lb).powi(2) + (aa - ab).powi(2) + (ba - bb).powi(2)).sqrt() * 100.0
}

// Okhsl: hue, saturation and lightness on OKLab, with a lightness corrected to look even (the
// "toe") and a saturation relative to the most the sRGB gamut holds, so every (h, s, l) is
// displayable and a picker built on it has no crease where chroma would clip. Ported from Björn
// Ottosson's reference code (https://bottosson.github.io/posts/colorpicker/), MIT licensed:
// Copyright (c) 2021 Björn Ottosson. Permission is hereby granted, free of charge, to any person
// obtaining a copy of this software and associated documentation files, to deal in the Software
// without restriction, subject to the copyright notice and this permission notice being included
// in all copies or substantial portions of the Software. THE SOFTWARE IS PROVIDED "AS IS",
// WITHOUT WARRANTY OF ANY KIND.

const K1: f64 = 0.206;
const K2: f64 = 0.03;
const K3: f64 = (1.0 + K1) / (1.0 + K2);

fn toe(x: f64) -> f64 {
    0.5 * (K3 * x - K1 + ((K3 * x - K1) * (K3 * x - K1) + 4.0 * K2 * K3 * x).sqrt())
}

fn toe_inv(x: f64) -> f64 {
    (x * x + K1 * x) / (K3 * (x + K2))
}

/// The rows of the matrix from LMS (cubed) to linear sRGB: red, green, blue.
const LMS_TO_RGB: [[f64; 3]; 3] = [
    [4.0767416621, -3.3077115913, 0.2309699292],
    [-1.2684380046, 2.6097574011, -0.3413193965],
    [-0.0041960863, -0.7034186147, 1.7076147010],
];

/// The rows of the matrix from LMS (cubed) to linear Display P3.
const LMS_TO_P3: [[f64; 3]; 3] = product(SRGB_TO_P3, LMS_TO_RGB);

const fn product(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut m = [[0.0; 3]; 3];
    let mut i = 0;
    while i < 3 {
        let mut j = 0;
        while j < 3 {
            m[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
            j += 1;
        }
        i += 1;
    }
    m
}

/// The gamut Okhsl's saturation is measured against: 1 is its edge. sRGB's edge comes from
/// Ottosson's fits (with the ease at pure blue); Display P3's is found numerically, exact.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gamut {
    Srgb,
    #[default]
    P3,
}

impl Gamut {
    /// The rows of the matrix from LMS (cubed) to its linear RGB.
    fn rows(self) -> [[f64; 3]; 3] {
        match self {
            Gamut::Srgb => LMS_TO_RGB,
            Gamut::P3 => LMS_TO_P3,
        }
    }
}

/// How much each of L, M and S moves per unit of chroma along the hue (a, b).
fn lms_k(a: f64, b: f64) -> [f64; 3] {
    [0.3963377774 * a + 0.2158037573 * b, -0.1055613458 * a - 0.0638541728 * b, -0.0894841775 * a - 1.2914855480 * b]
}

fn lab_to_linear(l: f64, a: f64, b: f64) -> [f64; 3] {
    lab_to_linear_in(LMS_TO_RGB, l, a, b)
}

/// OKLab as linear RGB of the gamut whose rows from LMS are `rows`.
fn lab_to_linear_in(rows: [[f64; 3]; 3], l: f64, a: f64, b: f64) -> [f64; 3] {
    let [kl, km, ks] = lms_k(a, b);
    let lms = [(l + kl).powi(3), (l + km).powi(3), (l + ks).powi(3)];
    rows.map(|w| w[0] * lms[0] + w[1] * lms[1] + w[2] * lms[2])
}

fn linear_to_lab(r: f64, g: f64, b: f64) -> [f64; 3] {
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

const RED_ZERO: [f64; 5] = [1.19086277, 1.76576728, 0.59662641, 0.75515197, 0.56771245];
const GREEN_ZERO: [f64; 5] = [0.73956515, -0.45954404, 0.08285427, 0.12541070, 0.14503204];
const BLUE_ZERO: [f64; 5] = [1.35733652, -0.00915799, -1.15130210, -0.50559606, 0.00692167];

/// How far on the cyan side of pure blue (in [`red_branch`]'s units; about 10° of hue) the edge
/// eases from the blue corner down to where red runs out. Narrower leaves a visible ridge.
const BLUE_EASE: f64 = 0.3;

/// The most saturation (C / L) sRGB holds along the unit hue (a, b), but at pure blue.
///
/// sRGB's blue corner sticks out in OKLab: just on the cyan side of pure blue, red runs out at
/// about 20% less saturation than the corner has, so the true edge jumps there, and with it every
/// color of a picker measured against it (#454's seam). On that side the edge eases from the
/// corner's saturation down to where red runs out instead, over [`BLUE_EASE`]; the colors it
/// takes in past the true edge are shown clipped to sRGB.
fn max_saturation(a: f64, b: f64) -> f64 {
    let red = red_branch(a, b);
    if red > 0.0 {
        let s = max_saturation_on(RED_ZERO, LMS_TO_RGB[0], a, b);
        if in_blue_ease(a, b) {
            let t = 1.0 - red / BLUE_EASE;
            let corner = max_saturation_on(GREEN_ZERO, LMS_TO_RGB[1], a, b);
            return s + (corner - s).max(0.0) * t * t * (3.0 - 2.0 * t);
        }
        s
    } else if 1.81444104 * a - 1.19445276 * b > 1.0 {
        max_saturation_on(GREEN_ZERO, LMS_TO_RGB[1], a, b)
    } else {
        max_saturation_on(BLUE_ZERO, LMS_TO_RGB[2], a, b)
    }
}

/// Above 0, the hues where red runs out first (cyan to blue); how far past the line it is.
fn red_branch(a: f64, b: f64) -> f64 {
    -1.88170328 * a - 0.80936493 * b - 1.0
}

/// Whether the unit hue (a, b) is in the ease on the cyan side of pure blue.
fn in_blue_ease(a: f64, b: f64) -> bool {
    let red = red_branch(a, b);
    b < 0.0 && red > 0.0 && red < BLUE_EASE
}

/// The saturation along the unit hue (a, b) where the channel of row `w` runs out: the fit `k`,
/// then one Halley step.
fn max_saturation_on(k: [f64; 5], w: [f64; 3], a: f64, b: f64) -> f64 {
    let s = k[0] + k[1] * a + k[2] * b + k[3] * a * a + k[4] * a * b;
    let [kl, km, ks] = lms_k(a, b);
    let (l_, m_, s_) = (1.0 + s * kl, 1.0 + s * km, 1.0 + s * ks);
    let f = w[0] * l_.powi(3) + w[1] * m_.powi(3) + w[2] * s_.powi(3);
    let f1 = w[0] * 3.0 * kl * l_ * l_ + w[1] * 3.0 * km * m_ * m_ + w[2] * 3.0 * ks * s_ * s_;
    let f2 = w[0] * 6.0 * kl * kl * l_ + w[1] * 6.0 * km * km * m_ + w[2] * 6.0 * ks * ks * s_;
    s - f * f1 / (f1 * f1 - 0.5 * f * f2)
}

/// The lightness and chroma of the most chromatic sRGB color of the hue.
fn cusp(a: f64, b: f64) -> (f64, f64) {
    let s = max_saturation(a, b);
    let rgb = lab_to_linear(1.0, s * a, s * b);
    let l = (1.0 / rgb[0].max(rgb[1]).max(rgb[2])).cbrt();
    (l, l * s)
}

/// Where the line from (l0, 0) to (l1, c1) leaves the gamut, as a fraction of it.
fn gamut_intersection(a: f64, b: f64, l1: f64, c1: f64, l0: f64, cusp: (f64, f64)) -> f64 {
    if (l1 - l0) * cusp.1 - (cusp.0 - l0) * c1 <= 0.0 {
        return cusp.1 * l0 / (c1 * cusp.0 + cusp.1 * (l0 - l1));
    }
    let mut t = cusp.1 * (l0 - 1.0) / (c1 * (cusp.0 - 1.0) + cusp.1 * (l0 - l1));
    let [kl, km, ks] = lms_k(a, b);
    let dl = l1 - l0;
    let (ldt, mdt, sdt) = (dl + c1 * kl, dl + c1 * km, dl + c1 * ks);
    let (ll, cc) = (l0 * (1.0 - t) + t * l1, t * c1);
    let (l_, m_, s_) = (ll + cc * kl, ll + cc * km, ll + cc * ks);
    let (l, m, s) = (l_.powi(3), m_.powi(3), s_.powi(3));
    let (ld, md, sd) = (3.0 * ldt * l_ * l_, 3.0 * mdt * m_ * m_, 3.0 * sdt * s_ * s_);
    let (ld2, md2, sd2) = (6.0 * ldt * ldt * l_, 6.0 * mdt * mdt * m_, 6.0 * sdt * sdt * s_);
    let step = |w: [f64; 3]| {
        let r = w[0] * l + w[1] * m + w[2] * s - 1.0;
        let r1 = w[0] * ld + w[1] * md + w[2] * sd;
        let r2 = w[0] * ld2 + w[1] * md2 + w[2] * sd2;
        let u = r1 / (r1 * r1 - 0.5 * r * r2);
        if u >= 0.0 { -r * u } else { f64::MAX }
    };
    t += step(LMS_TO_RGB[0]).min(step(LMS_TO_RGB[1])).min(step(LMS_TO_RGB[2]));
    t
}

/// The most saturation (C / L) Display P3 holds along the unit hue (a, b): the least, over its
/// channels, of where the channel first runs out (reaches 0) at L = 1. Each channel is a cubic in the
/// saturation, 1 at 0: its real roots solved in closed form, then polished with Halley steps.
/// Exact, with no fits, so P3 needs no ease at pure blue: its edge has no jump there.
fn p3_max_saturation(a: f64, b: f64) -> f64 {
    let k = lms_k(a, b);
    let mut least = f64::MAX;
    for w in LMS_TO_P3 {
        // Σ w_j (1 + s k_j)³ = c0 + c1 s + c2 s² + c3 s³.
        let sum = |p: i32| w[0] * k[0].powi(p) + w[1] * k[1].powi(p) + w[2] * k[2].powi(p);
        let c = [sum(0), 3.0 * sum(1), 3.0 * sum(2), sum(3)];
        let f = |s: f64| {
            let v = c[0] + s * (c[1] + s * (c[2] + s * c[3]));
            let v1 = c[1] + s * (2.0 * c[2] + s * 3.0 * c[3]);
            let v2 = 2.0 * c[2] + s * 6.0 * c[3];
            (v, v1, v2)
        };
        for mut s in cubic_roots(c) {
            for _ in 0..4 {
                let (v, v1, v2) = f(s);
                let d = v1 * v1 - 0.5 * v * v2;
                if d == 0.0 {
                    break;
                }
                s -= v * v1 / d;
            }
            if s > 0.0 {
                least = least.min(s);
            }
        }
    }
    least
}

/// The real roots of c0 + c1 x + c2 x² + c3 x³ (a quadratic's, when c3 is next to nothing).
fn cubic_roots([c0, c1, c2, c3]: [f64; 4]) -> Vec<f64> {
    if c3.abs() <= 1e-12 * c0.abs().max(c1.abs()).max(c2.abs()) {
        if c2 == 0.0 {
            return if c1 == 0.0 { vec![] } else { vec![-c0 / c1] };
        }
        let disc = c1 * c1 - 4.0 * c2 * c0;
        if disc < 0.0 {
            return vec![];
        }
        let q = -0.5 * (c1 + c1.signum() * disc.sqrt());
        return [q / c2, if q == 0.0 { f64::NAN } else { c0 / q }].into_iter().filter(|x| x.is_finite()).collect();
    }
    let (a, b, c) = (c2 / c3, c1 / c3, c0 / c3);
    let q = (a * a - 3.0 * b) / 9.0;
    let r = (2.0 * a * a * a - 9.0 * a * b + 27.0 * c) / 54.0;
    if r * r < q * q * q {
        let theta = (r / (q * q * q).sqrt()).clamp(-1.0, 1.0).acos();
        let m = -2.0 * q.sqrt();
        [0.0, 1.0, -1.0].map(|n| m * ((theta + n * std::f64::consts::TAU) / 3.0).cos() - a / 3.0).to_vec()
    } else {
        let big_a = -r.signum() * (r.abs() + (r * r - q * q * q).sqrt()).cbrt();
        let big_b = if big_a == 0.0 { 0.0 } else { q / big_a };
        vec![big_a + big_b - a / 3.0]
    }
}

/// The lightness and chroma of the most chromatic Display P3 color of the hue.
fn p3_cusp(a: f64, b: f64) -> (f64, f64) {
    let s = p3_max_saturation(a, b);
    let rgb = lab_to_linear_in(LMS_TO_P3, 1.0, s * a, s * b);
    let l = (1.0 / rgb[0].max(rgb[1]).max(rgb[2])).cbrt();
    (l, l * s)
}

/// [`gamut_intersection`] for Display P3, exact: below the cusp the edge is the straight line to
/// black; above it, Halley steps toward the first channel to reach 1, until they stop moving.
fn p3_gamut_intersection(a: f64, b: f64, l1: f64, c1: f64, l0: f64, cusp: (f64, f64)) -> f64 {
    if (l1 - l0) * cusp.1 - (cusp.0 - l0) * c1 <= 0.0 {
        return cusp.1 * l0 / (c1 * cusp.0 + cusp.1 * (l0 - l1));
    }
    let mut t = cusp.1 * (l0 - 1.0) / (c1 * (cusp.0 - 1.0) + cusp.1 * (l0 - l1));
    let [kl, km, ks] = lms_k(a, b);
    let dl = l1 - l0;
    let (ldt, mdt, sdt) = (dl + c1 * kl, dl + c1 * km, dl + c1 * ks);
    for _ in 0..16 {
        let (ll, cc) = (l0 * (1.0 - t) + t * l1, t * c1);
        let (l_, m_, s_) = (ll + cc * kl, ll + cc * km, ll + cc * ks);
        let (l, m, s) = (l_.powi(3), m_.powi(3), s_.powi(3));
        let (ld, md, sd) = (3.0 * ldt * l_ * l_, 3.0 * mdt * m_ * m_, 3.0 * sdt * s_ * s_);
        let (ld2, md2, sd2) = (6.0 * ldt * ldt * l_, 6.0 * mdt * mdt * m_, 6.0 * sdt * sdt * s_);
        let step = |w: [f64; 3]| {
            let r = w[0] * l + w[1] * m + w[2] * s - 1.0;
            let r1 = w[0] * ld + w[1] * md + w[2] * sd;
            let r2 = w[0] * ld2 + w[1] * md2 + w[2] * sd2;
            let u = r1 / (r1 * r1 - 0.5 * r * r2);
            if u >= 0.0 { -r * u } else { f64::MAX }
        };
        let dt = step(LMS_TO_P3[0]).min(step(LMS_TO_P3[1])).min(step(LMS_TO_P3[2]));
        if dt == f64::MAX {
            break;
        }
        t += dt;
        if dt.abs() < 1e-13 {
            break;
        }
    }
    t
}

/// One hue measured against a gamut: what all its colors share, whatever their saturation and
/// lightness. A column of the picker's square is one, so it's worked out once a column, not once a pixel.
pub struct Hue {
    gamut: Gamut,
    /// The unit hue in OKLab.
    a: f64,
    b: f64,
    cusp: (f64, f64),
    s_mid: f64,
    t_mid: f64,
}

#[cfg(any(test, feature = "harness"))]
thread_local! {
    /// How many hues were worked out.
    pub static HUES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Hue {
    /// The hue `h`, 0 to 1.
    pub fn new(gamut: Gamut, h: f32) -> Hue {
        let h = std::f64::consts::TAU * f64::from(h);
        Hue::along(gamut, h.cos(), h.sin())
    }

    fn along(gamut: Gamut, a: f64, b: f64) -> Hue {
        #[cfg(any(test, feature = "harness"))]
        HUES.set(HUES.get() + 1);
        let cusp = match gamut {
            Gamut::Srgb => cusp(a, b),
            Gamut::P3 => p3_cusp(a, b),
        };
        let s_mid = 0.11516993
            + 1.0
                / (7.44778970
                    + 4.15901240 * b
                    + a * (-2.19557347
                        + 1.75198401 * b
                        + a * (-2.13704948 - 10.02301043 * b + a * (-4.24894561 + 5.38770819 * b + 4.69891013 * a))));
        let t_mid = 0.11239642
            + 1.0
                / (1.61320320 - 0.68124379 * b
                    + a * (0.40370612
                        + 0.90148123 * b
                        + a * (-0.27087943 + 0.61223990 * b + a * (0.00299215 - 0.45399568 * b - 0.14661872 * a))));
        Hue { gamut, a, b, cusp, s_mid, t_mid }
    }

    /// The chromas Okhsl's saturation is measured against at lightness `l`: [C_0, C_mid, C_max].
    /// `s_mid` and `t_mid` stay sRGB's fits in P3 too: they only shape the scale, and don't decide
    /// what's in the gamut.
    fn chromas(&self, l: f64) -> [f64; 3] {
        let Hue { a, b, cusp, .. } = *self;
        let c_max = match self.gamut {
            Gamut::Srgb => gamut_intersection(a, b, l, 1.0, l, cusp),
            Gamut::P3 => p3_gamut_intersection(a, b, l, 1.0, l, cusp),
        };
        let (s_max, t_max) = (cusp.1 / cusp.0, cusp.1 / (1.0 - cusp.0));
        let k = c_max / (l * s_max).min((1.0 - l) * t_max);
        let (ca, cb) = (l * self.s_mid, (1.0 - l) * self.t_mid);
        let c_mid = 0.9 * k * (1.0 / (1.0 / ca.powi(4) + 1.0 / cb.powi(4))).sqrt().sqrt();
        let (ca, cb) = (l * 0.4, (1.0 - l) * 0.8);
        let c_0 = (1.0 / (1.0 / (ca * ca) + 1.0 / (cb * cb))).sqrt();
        [c_0, c_mid, c_max]
    }

    /// Its color at saturation `s` and lightness `l`, as linear RGB of its gamut, each 0 to 1.
    pub fn linear(&self, s: f32, l: f32) -> [f64; 3] {
        let (s, l) = (f64::from(s).clamp(0.0, 1.0), f64::from(l).clamp(0.0, 1.0));
        if l >= 1.0 {
            return [1.0; 3];
        }
        if l <= 0.0 {
            return [0.0; 3];
        }
        let big_l = toe_inv(l);
        let [c0, c_mid, c_max] = self.chromas(big_l);
        let c = if s < 0.8 {
            let (t, k1) = (1.25 * s, 0.8 * c0);
            t * k1 / (1.0 - (1.0 - k1 / c_mid) * t)
        } else {
            let (t, k1) = (5.0 * (s - 0.8), 0.2 * c_mid * c_mid * 1.25 * 1.25 / c0);
            c_mid + t * k1 / (1.0 - (1.0 - k1 / (c_max - c_mid)) * t)
        };
        lab_to_linear_in(self.gamut.rows(), big_l, c * self.a, c * self.b).map(|x| x.clamp(0.0, 1.0))
    }
}

/// A color in Okhsl: hue, saturation and lightness, each 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Okhsl {
    pub h: f32,
    pub s: f32,
    pub l: f32,
}

impl Okhsl {
    /// The color, always displayable: measured against sRGB.
    pub fn color(self) -> Color {
        let [r, g, b] = self.linear(Gamut::Srgb).map(|x| x as f32);
        Color { r, g, b, a: 1.0 }
    }

    /// The color measured against `gamut`, as linear RGB of that gamut, each 0 to 1.
    pub fn linear(self, gamut: Gamut) -> [f64; 3] {
        Hue::new(gamut, self.h).linear(self.s, self.l)
    }

    /// The color a pick here stores, measured against `gamut`: sRGB bytes, or a P3 color past sRGB.
    pub fn rgb(self, gamut: Gamut) -> Rgb {
        match gamut {
            Gamut::Srgb => Rgb::of(self.color()),
            Gamut::P3 => Rgb::display_p3(self.linear(Gamut::P3).map(encode_extended)).expect("each channel is 0 to 1"),
        }
    }

    /// Where `rgb` sits in a picker measured against `gamut`: in sRGB's, a P3 color past it sits at
    /// its sRGB bytes ([`Rgb::srgb`]).
    pub fn of_rgb(gamut: Gamut, rgb: Rgb) -> Okhsl {
        match gamut {
            Gamut::Srgb => Okhsl::of(Rgb::Srgb(rgb.srgb()).color()),
            Gamut::P3 => Okhsl::of_linear(Gamut::P3, rgb.linear_p3()),
        }
    }

    /// `color`'s Okhsl, measured against sRGB. A gray has no hue: 0.
    pub fn of(color: Color) -> Okhsl {
        Okhsl::of_linear(Gamut::Srgb, [color.r as f64, color.g as f64, color.b as f64])
    }

    /// The Okhsl of `linear`, linear RGB of `gamut`, measured against it. A gray has no hue: 0.
    pub fn of_linear(gamut: Gamut, linear: [f64; 3]) -> Okhsl {
        let [r, g, b] = match gamut {
            Gamut::Srgb => linear,
            Gamut::P3 => times(P3_TO_SRGB, linear),
        };
        let [l, a, b] = linear_to_lab(r, g, b);
        let c = a.hypot(b);
        if c < 1e-6 {
            return Okhsl { h: 0.0, s: 0.0, l: toe(l) as f32 };
        }
        let h = 0.5 + 0.5 * (-b).atan2(-a) / std::f64::consts::PI;
        let [c0, c_mid, c_max] = Hue::along(gamut, a / c, b / c).chromas(l);
        let s = if c < c_mid {
            let k1 = 0.8 * c0;
            0.8 * (c / (k1 + (1.0 - k1 / c_mid) * c))
        } else {
            let k1 = 0.2 * c_mid * c_mid * 1.25 * 1.25 / c0;
            let t = (c - c_mid) / (k1 + (1.0 - k1 / (c_max - c_mid)) * (c - c_mid));
            0.8 + 0.2 * t
        };
        Okhsl { h: h as f32, s: s.clamp(0.0, 1.0) as f32, l: toe(l).clamp(0.0, 1.0) as f32 }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// `rgb`, to Okhsl and back, is the same bytes give or take one step of 255. The exception is a
    /// color on the edge of the gamut (saturation 1), a dozen light yellows: Okhsl draws the edge
    /// above the cusp as a line refined by one step, which misses the true edge there by up to three
    /// steps, so such a color reads back as the nearest one the line holds. That's a limit of the
    /// Okhsl model (Ottosson's reference has it too), not float error: the same in f64.
    fn assert_round_trips(rgb: [u8; 3]) {
        let okhsl = Okhsl::of(Rgb::Srgb(rgb).color());
        let back = Rgb::of(okhsl.color());
        let allowed = if okhsl.s >= 1.0 - 1e-5 { 3 } else { 1 };
        for (a, b) in rgb.iter().zip(back.srgb()) {
            assert!((*a as i32 - b as i32).abs() <= allowed, "{rgb:?} came back {:?}", back.srgb());
        }
    }

    /// Seen failing once as a property case (#454): a near-black blue, on the cyan side of pure
    /// blue, where the true gamut edge jumps.
    #[test]
    fn a_near_black_blue_round_trips_through_okhsl() {
        assert_round_trips([0, 0, 7]);
    }

    /// The picker's square has no seam: at every saturation and lightness, colors a hair apart in
    /// hue are close, pure blue (#454) included.
    #[test]
    fn okhsl_is_continuous_across_hue() {
        const STEPS: u32 = 4096;
        let mut worst = (0.0f32, 0.0, 0.0, 0.0);
        for s in [0.2f32, 0.5, 0.8, 0.9, 1.0] {
            for l in (1..50).map(|i| i as f32 / 50.0) {
                let mut prev = Okhsl { h: 0.0, s, l }.color();
                for i in 1..=STEPS {
                    let h = i as f32 / STEPS as f32;
                    let next = Okhsl { h: h % 1.0, s, l }.color();
                    let d = delta_e(prev, next);
                    if d > worst.0 {
                        worst = (d, h, s, l);
                    }
                    prev = next;
                }
            }
        }
        assert!(worst.0 < 1.0, "a jump of {} at (h, s, l) = {:?}", worst.0, (worst.1, worst.2, worst.3));
    }

    /// Okhsl against P3 has no seam either, with no ease at pure blue (#470): every color a hair
    /// apart in hue is close.
    #[test]
    fn okhsl_is_continuous_across_hue_in_p3() {
        const STEPS: u32 = 4096;
        let mut worst = (0.0f64, 0.0, 0.0, 0.0);
        for s in [0.2f32, 0.5, 0.8, 0.9, 1.0] {
            for l in (1..50).map(|i| i as f32 / 50.0) {
                let mut prev = Okhsl { h: 0.0, s, l }.linear(Gamut::P3);
                for i in 1..=STEPS {
                    let h = i as f32 / STEPS as f32;
                    let next = Okhsl { h: h % 1.0, s, l }.linear(Gamut::P3);
                    let d = p3_delta_e(prev, next);
                    if d > worst.0 {
                        worst = (d, h, s, l);
                    }
                    prev = next;
                }
            }
        }
        assert!(worst.0 < 1.0, "a jump of {} at (h, s, l) = {:?}", worst.0, (worst.1, worst.2, worst.3));
    }

    /// [`delta_e`] of two linear P3 colors.
    fn p3_delta_e(x: [f64; 3], y: [f64; 3]) -> f64 {
        let lab = |c: [f64; 3]| {
            let [r, g, b] = times(P3_TO_SRGB, c);
            linear_to_lab(r, g, b)
        };
        let (x, y) = (lab(x), lab(y));
        ((x[0] - y[0]).powi(2) + (x[1] - y[1]).powi(2) + (x[2] - y[2]).powi(2)).sqrt() * 100.0
    }

    /// P3's edge is exact: at full saturation a color has a channel at 0 or 1, the rest within;
    /// past sRGB's edge for most hues, and never inside it.
    #[test]
    fn p3_saturation_one_is_on_p3s_edge() {
        let mut past_srgb = 0;
        for i in 0..720 {
            for l in (1..20).map(|j| j as f32 / 20.0) {
                let p3 = Okhsl { h: i as f32 / 720.0, s: 1.0, l };
                let c = p3.linear(Gamut::P3);
                let [kl, km, ks] = [0, 1, 2].map(|k| {
                    let (a, b) = ((std::f64::consts::TAU * p3.h as f64).cos(), (std::f64::consts::TAU * p3.h as f64).sin());
                    let big_l = toe_inv(l as f64);
                    let c_max = Hue::along(Gamut::P3, a, b).chromas(big_l)[2];
                    lab_to_linear_in(LMS_TO_P3, big_l, c_max * a, c_max * b)[k]
                });
                let unclamped = [kl, km, ks];
                for x in unclamped {
                    assert!((-1e-9..=1.0 + 1e-9).contains(&x), "{p3:?}: {unclamped:?} past P3");
                }
                let edge = unclamped.iter().map(|x| x.abs().min((1.0 - x).abs())).fold(f64::MAX, f64::min);
                assert!(edge < 1e-9, "{p3:?}: {unclamped:?} inside P3's edge");
                let srgb = times(P3_TO_SRGB, c);
                past_srgb += usize::from(srgb.iter().any(|x| *x < -1e-4 || *x > 1.0 + 1e-4));
            }
        }
        assert!(past_srgb > 720 * 19 / 2, "only {past_srgb} of P3's edge colors are past sRGB");
    }

    /// P3's maximum saturation is at least sRGB's true edge everywhere: P3 holds all of sRGB.
    #[test]
    fn p3_holds_srgb() {
        for i in 0..3600 {
            let h = std::f64::consts::TAU * i as f64 / 3600.0;
            let (a, b) = (h.cos(), h.sin());
            let srgb_true = [0, 1, 2]
                .map(|k| {
                    let [kl, km, ks] = lms_k(a, b);
                    let w = LMS_TO_RGB[k];
                    let f = |s: f64| w[0] * (1.0 + s * kl).powi(3) + w[1] * (1.0 + s * km).powi(3) + w[2] * (1.0 + s * ks).powi(3);
                    (1..=8000).map(|j| j as f64 / 1000.0).find(|s| f(*s) <= 0.0).unwrap_or(f64::MAX)
                })
                .into_iter()
                .fold(f64::MAX, f64::min);
            assert!(p3_max_saturation(a, b) >= srgb_true - 2e-3, "hue {i}/3600: P3 {} < sRGB {srgb_true}", p3_max_saturation(a, b));
        }
    }

    /// Every sRGB color; a few seconds in release: `cargo test -p gui --release -- --ignored every_srgb`.
    #[test]
    #[ignore]
    fn every_srgb_color_round_trips_through_okhsl() {
        for r in 0..=255u8 {
            for g in 0..=255u8 {
                for b in 0..=255u8 {
                    assert_round_trips([r, g, b]);
                }
            }
        }
    }

    proptest! {
        /// A picked color, to Okhsl and back, is the same bytes, give or take one step of 255.
        #[test]
        fn okhsl_round_trips_within_one_step(rgb in any::<[u8; 3]>()) {
            assert_round_trips(rgb);
        }

        /// Every Okhsl triple is a color sRGB shows, and reads back as itself (but for hue where
        /// there's no saturation to see it by, and the ends of lightness). In the ease at pure
        /// blue, a color past sRGB's edge is clipped to it and reads back a little off.
        #[test]
        fn every_okhsl_is_displayable_and_reads_back(h in 0.0f32..1.0, s in 0.05f32..0.95, l in 0.05f32..0.95) {
            let c = Okhsl { h, s, l }.color();
            for x in [c.r, c.g, c.b] {
                prop_assert!((0.0..=1.0).contains(&x));
            }
            let back = Okhsl::of(c);
            let tau = std::f64::consts::TAU * h as f64;
            let clipped = if in_blue_ease(tau.cos(), tau.sin()) { 0.03 } else { 0.0 };
            prop_assert!((back.l - l).abs() < 1e-3 + clipped, "lightness {l} came back {}", back.l);
            prop_assert!((back.s - s).abs() < 2e-3 + clipped, "saturation {s} came back {}", back.s);
            let dh = (back.h - h).abs();
            prop_assert!(dh.min(1.0 - dh) < 2e-3 + clipped, "hue {h} came back {}", back.h);
        }

        /// Every Okhsl triple measured against P3 is a P3 color and reads back as itself: exactly,
        /// as P3's edge is (no ease, nothing clipped).
        #[test]
        fn every_p3_okhsl_reads_back(h in 0.0f32..1.0, s in 0.05f32..0.95, l in 0.05f32..0.95) {
            let back = Okhsl::of_linear(Gamut::P3, Okhsl { h, s, l }.linear(Gamut::P3));
            prop_assert!((back.l - l).abs() < 1e-3, "lightness {l} came back {}", back.l);
            prop_assert!((back.s - s).abs() < 2e-3, "saturation {s} came back {}", back.s);
            let dh = (back.h - h).abs();
            prop_assert!(dh.min(1.0 - dh) < 2e-3, "hue {h} came back {}", back.h);
        }

        /// Every sRGB color, as P3, to P3 Okhsl and back, is itself.
        #[test]
        fn an_srgb_color_round_trips_through_p3_okhsl(rgb in any::<[u8; 3]>()) {
            let p3 = times(SRGB_TO_P3, rgb.map(|c| decode_extended(f64::from(c) / 255.0)));
            let back = Okhsl::of_linear(Gamut::P3, p3).linear(Gamut::P3);
            let srgb = times(P3_TO_SRGB, back).map(|c| (encode_extended(c) * 255.0).round());
            for (a, b) in rgb.iter().zip(srgb) {
                prop_assert!((f64::from(*a) - b).abs() <= 1.0, "{rgb:?} came back {srgb:?}");
            }
        }

        /// The ink of a picked color over a surface looks like it there.
        #[test]
        fn an_ink_over_a_surface_looks_like_what_was_picked(seen in any::<[u8; 3]>(), surface in any::<[u8; 3]>()) {
            let ink = ink_over(Rgb::Srgb(seen).color(), Rgb::Srgb(surface).color());
            let back = Rgb::of(over(ink, Rgb::Srgb(surface).color()));
            for (a, b) in seen.iter().zip(back.srgb()) {
                prop_assert!((*a as i32 - b as i32).abs() <= 1, "{seen:?} over {surface:?} came back {:?}", back.srgb());
            }
        }
    }

    /// A P3 color's ink over a surface looks like it there, and is as faint as P3 lets it be: on
    /// P3's edge (a channel at 0 or 1), or opaque.
    #[test]
    fn a_p3_ink_over_a_surface_looks_like_what_was_picked() {
        let orange = Rgb::display_p3([1.0, 0.4, 0.05]).unwrap();
        for surface in [[255, 255, 255], [0, 0, 0], [0x2a, 0x2a, 0x2c], [0xf0, 0xe0, 0xd0]] {
            let surface = Rgb::Srgb(surface).color();
            let ink = ink_over(orange.color(), surface);
            assert_eq!(Rgb::of(over(ink, surface)), orange, "over {surface:?}: {ink:?}");
            let p3 = times(SRGB_TO_P3, [ink.r, ink.g, ink.b].map(f64::from));
            assert!(p3.iter().all(|c| (-1e-6..=1.0 + 1e-6).contains(c)), "in P3: {p3:?}");
            let on_edge = p3.iter().any(|c| c.abs() < 1e-6 || (c - 1.0).abs() < 1e-6);
            assert!(on_edge || ink.a >= 1.0 - 1e-6, "as faint as P3 lets it be: {p3:?} at {}", ink.a);
        }
    }

    /// Contrast and luminance hold past sRGB: a P3 color's is measured from its own light.
    #[test]
    fn contrast_is_measured_against_p3() {
        let green = Rgb::display_p3([0.0, 1.0, 0.0]).unwrap();
        // Display P3 green's luminance, Y of its primary (CSS Color 4's matrix to XYZ).
        let y = 0.691_738_5_f32;
        assert!((contrast(green.color(), Color::BLACK) - (y + 0.05) / 0.05).abs() < 1e-3);
    }

    /// Two sRGB colors mix as before P3; a P3 one mixes in OKLab, clipped to P3, from one end to
    /// the other.
    #[test]
    fn lerp_oklab_clips_to_p3() {
        let (a, b) = (Rgb::Srgb([0x20, 0x10, 0x40]).color(), Rgb::Srgb([0xff; 3]).color());
        let ([la, aa, ba, _], [lb, ab, bb, _]) = (a.to_oklab(), b.to_oklab());
        assert_eq!(lerp_oklab(a, b, 0.3), Color::from_oklab([la + (lb - la) * 0.3, aa + (ab - aa) * 0.3, ba + (bb - ba) * 0.3, 1.0]));
        let green = Rgb::display_p3([0.0, 1.0, 0.0]).unwrap();
        assert_eq!(Rgb::of(lerp_oklab(green.color(), b, 0.0)), green, "from the P3 end");
        assert_eq!(Rgb::of(lerp_oklab(green.color(), b, 1.0)), Rgb::Srgb([0xff; 3]), "to the sRGB one");
        for t in (0..=10).map(|i| i as f32 / 10.0) {
            let c = lerp_oklab(green.color(), Rgb::Srgb([0x20, 0x10, 0x40]).color(), t);
            let p3 = times(SRGB_TO_P3, [c.r, c.g, c.b].map(f64::from));
            assert!(p3.iter().all(|x| (-1e-6..=1.0 + 1e-6).contains(x)), "{t}: {p3:?} in P3");
        }
        assert!(!Rgb::of(lerp_oklab(green.color(), b, 0.2)).fits_srgb(), "a fifth of the way to white, still past sRGB");
    }

    /// Okhsl against P3 stores a P3 color, and places one where it came from; against sRGB, a P3
    /// color sits at its sRGB bytes' place.
    #[test]
    fn a_p3_pick_round_trips_through_its_place() {
        let at = Okhsl { h: 0.4, s: 0.98, l: 0.7 };
        let rgb = at.rgb(Gamut::P3);
        assert!(!rgb.fits_srgb(), "{rgb:?} is past sRGB");
        let back = Okhsl::of_rgb(Gamut::P3, rgb);
        assert!((back.h - at.h).abs() < 2e-3 && (back.s - at.s).abs() < 2e-3 && (back.l - at.l).abs() < 2e-3, "{back:?}");
        assert_eq!(Okhsl::of_rgb(Gamut::Srgb, rgb), Okhsl::of(Rgb::Srgb(rgb.srgb()).color()));
        let srgb = Rgb::Srgb([0x3f, 0x7e, 0xd0]);
        assert_eq!(Okhsl::of_rgb(Gamut::Srgb, srgb), Okhsl::of(srgb.color()), "an sRGB color sits where it always has");
    }

    /// Each byte is the one worked out, where it starts and just before, and between.
    #[test]
    fn a_looked_up_byte_is_the_encoded_one() {
        let worked_out = |x: f64| (encode_extended(x) * 255.0).round() as u8;
        let starts = (0..255).map(|b| decode_extended((f64::from(b) + 0.5) / 255.0));
        let near = starts.flat_map(|x| [x - 1e-9, x - 1e-15, x, x + 1e-15, x + 1e-9]);
        for x in near.chain((0..=100_000).map(|i| f64::from(i) / 100_000.0)) {
            assert_eq!(encoded_byte(x), worked_out(x), "{x}");
        }
    }

    /// Black on white is 21:1, a color on itself 1:1.
    #[test]
    fn contrast_is_wcags() {
        assert!((contrast(Color::BLACK, Color::WHITE) - 21.0).abs() < 1e-3);
        assert!((contrast(Color::WHITE, Color::WHITE) - 1.0).abs() < 1e-6);
    }

    /// Today's hairline in Light, black at .1 over white, comes back as that ink.
    #[test]
    fn the_ink_of_a_gray_over_white_is_black() {
        let ink = ink_over(over(Color::BLACK.alpha(0.1), Color::WHITE), Color::WHITE);
        assert!(ink.r < 1e-4 && ink.g < 1e-4 && ink.b < 1e-4);
        assert!((ink.a - 0.1).abs() < 1e-3);
    }
}
