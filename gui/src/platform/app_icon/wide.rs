//! An icon drawing that keeps Display P3 (#1029). Its SVG writes a color past sRGB as CSS's
//! `color(display-p3 r g b)`, which Rune's SVG renderer can only clip to sRGB. [`wide`] rewrites
//! the drawing so each color is its encoded Display P3 bytes as a plain `#rrggbb`; what's rendered
//! from that is Display P3's pixels, which the caller tags as such (the Dock's PNG, the preview's
//! `Pixels`). Resvg blends in encoded space, so a gradient between two P3 bytes is the gradient
//! between the two colors, as it is for sRGB ones.

/// The rows of the matrix from linear sRGB to linear Display P3 (CSS Color 4's), a copy of
/// `style::oklab::SRGB_TO_P3` so this file stands alone (`tests/appkit.rs` includes it by path).
const SRGB_TO_P3: [[f64; 3]; 3] = [
    [0.8224619687143623, 0.1775380312856377, 0.0],
    [0.0331941988509616, 0.9668058011490384, 0.0],
    [0.0170826307211200, 0.0723974406639635, 0.9105199286149165],
];

/// Encoded sRGB channels as encoded Display P3 ones (the sRGB curve is Display P3's too).
fn srgb_to_p3(srgb: [f64; 3]) -> [f64; 3] {
    let decode = |c: f64| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    let encode = |c: f64| if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    let linear = srgb.map(decode);
    SRGB_TO_P3.map(|row| encode(row.iter().zip(linear).map(|(m, c)| m * c).sum::<f64>().clamp(0.0, 1.0)))
}

const CALL: &str = "color(display-p3";
/// Stands for the `#` of a color already in P3's bytes while the sRGB ones are converted.
const DONE: char = '\u{1}';

/// `svg`, if it has a `color(display-p3 …)`, with every color as Display P3's bytes (`#rrggbb`
/// colors, which are sRGB, converted); `None` for a drawing that's all sRGB, which renders as it is.
pub fn wide(svg: &str) -> Option<String> {
    if !svg.contains(CALL) {
        return None;
    }
    let called = calls(svg);
    let mut out = String::with_capacity(called.len());
    let mut rest = called.as_str();
    while let Some(at) = rest.find('#') {
        out.push_str(&rest[..at]);
        let hex = rest[at + 1..].get(..6).filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()));
        let boundary = rest[at + 7..].chars().next().is_none_or(|c| !c.is_ascii_hexdigit());
        match hex.filter(|_| boundary) {
            Some(hex) => {
                let srgb = [0, 2, 4].map(|i| f64::from(u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0)) / 255.0);
                let p3 = srgb_to_p3(srgb).map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
                out.push_str(&format!("#{:02x}{:02x}{:02x}", p3[0], p3[1], p3[2]));
                rest = &rest[at + 7..];
            }
            None => {
                out.push('#');
                rest = &rest[at + 1..];
            }
        }
    }
    out.push_str(rest);
    Some(out.replace(DONE, "#"))
}

/// Each `color(display-p3 r g b)` of `svg` as its bytes, `#` written as [`DONE`].
fn calls(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(at) = rest.find(CALL) {
        out.push_str(&rest[..at]);
        let after = &rest[at + CALL.len()..];
        let parsed = after.find(')').and_then(|end| {
            let channels: Vec<f64> = after[..end].split_ascii_whitespace().map(|n| n.parse().ok()).collect::<Option<_>>()?;
            let [r, g, b]: [f64; 3] = channels.try_into().ok()?;
            [r, g, b].iter().all(|c| (0.0..=1.0).contains(c)).then_some((end, [r, g, b]))
        });
        match parsed {
            Some((end, channels)) => {
                let [r, g, b] = channels.map(|c| (c * 255.0).round() as u8);
                out.push_str(&format!("{DONE}{r:02x}{g:02x}{b:02x}"));
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(CALL);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_all_srgb_drawing_is_left_alone() {
        assert_eq!(wide(r##"<stop stop-color="#2a2a2c"/>"##), None);
    }

    /// A color past sRGB becomes its P3 bytes; an sRGB one is converted to its P3 bytes (gray is
    /// gray in both), so the whole drawing is in P3's.
    #[test]
    fn every_color_becomes_p3_bytes() {
        let svg = r##"<a fill="color(display-p3 0 1 0)"/><b fill="#808080"/><c fill="#ff0000"/><d stroke="#ffffff22"/>"##;
        let wide = wide(svg).expect("it has a P3 color");
        assert!(wide.contains(r##"<a fill="#00ff00"/>"##), "{wide}");
        assert!(wide.contains(r##"<b fill="#808080"/>"##), "{wide}");
        // sRGB red is inside P3: its P3 bytes are less red, and not zero elsewhere.
        assert!(wide.contains(r##"<c fill="#ea3323"/>"##), "{wide}");
        assert!(wide.contains("#ffffff22"), "an 8-digit hex isn't a 6-digit one: {wide}");
        assert!(!wide.contains("display-p3") && !wide.contains(DONE));
    }

    /// This file keeps its own copy of the sRGB to P3 conversion (it stands alone): it must agree with the
    /// kit's, byte for byte, for every gray and a few colors.
    #[test]
    fn the_wide_drawings_conversion_agrees_with_the_kits() {
        for srgb in [[255, 0, 0], [0, 255, 0], [0, 0, 255], [47, 127, 227], [217, 79, 138], [128, 128, 128], [10, 215, 207]] {
            let want = kit::style::oklab::srgb_to_p3(srgb.map(|c| f64::from(c) / 255.0)).map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
            let svg = format!(r##"<a fill="color(display-p3 0 0 0)" stop-color="#{:02x}{:02x}{:02x}"/>"##, srgb[0], srgb[1], srgb[2]);
            let wide = wide(&svg).expect("it has a P3 color");
            assert!(wide.contains(&format!("stop-color=\"#{:02x}{:02x}{:02x}\"", want[0], want[1], want[2])), "{srgb:?}: {wide}");
        }
    }
}
