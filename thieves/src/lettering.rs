//! Ransom letters for a text ([SPEC: Type](../../design/persona5/SPEC.md#type)): the first letter
//! large in the serif, some vowels small in it, a few letters in other faces, and one letter inverted in
//! a box. The letters stand upright, and are picked from the whole text, so a name looks the same at
//! every width, cut or not, on every frame and after a restart.

use rune::{Color, El, Family, Span, TextStyle, row, text};

use super::fonts;
use super::shapes::{key_seed, noise};
use kit::Cut;

/// The faces some letters take instead of the one most are set in, as the pause menu mixes them, each
/// with its weight and cap height: the three bundled ones.
pub(super) const MIXED: [(&str, f32, f32); 3] =
    [(fonts::GEOMETRIC, 800.0, 0.70), (fonts::SERIF, 900.0, 0.72), (fonts::ROUNDED, 700.0, 0.72)];

/// The face most of a text's letters are set in.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Base {
    /// Nunito Bold: names.
    Rounded,
    /// Jost Heavy: titles and headings.
    Geometric,
}

impl Base {
    pub(super) fn style(self, size: f32) -> TextStyle {
        match self {
            Base::Rounded => face(fonts::ROUNDED, size, 700.0),
            Base::Geometric => face(fonts::GEOMETRIC, size, 800.0),
        }
    }
}

fn face(family: &'static str, size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).family(Family::Named(family))
}

/// Letters set in one face, side by side, or one in its box.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Glyph {
    pub text: String,
    pub font: TextStyle,
    pub boxed: bool,
    pub width: f32,
}

/// What a boxed letter has on each side, of the text's size.
const PAD: f32 = 0.11;

/// Latin, which the serif has.
fn latin(c: char) -> bool {
    c.is_ascii_alphabetic() || ('\u{c0}'..='\u{17f}').contains(&c)
}

/// Cyrillic, which the serif lacks: the geometric face takes its part.
fn cyrillic(c: char) -> bool {
    ('\u{400}'..='\u{4ff}').contains(&c)
}

/// Kana and ideographs, but for the long-vowel dash and the small kana: boxed, never restyled.
fn japanese(c: char) -> bool {
    (('\u{3041}'..='\u{30fa}').contains(&c) || ('\u{4e00}'..='\u{9fff}').contains(&c))
        && !"ぁぃぅぇぉっゃゅょァィゥェォッャュョ".contains(c)
}

/// A mark that's part of the letter before it (macOS writes "й" as two).
fn mark(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36f}' | '\u{3099}' | '\u{309a}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20ff}' | '\u{fe00}'..='\u{fe2f}' | '\u{200d}')
}

/// Right to left, which letters set one beside another would put out of order.
fn right_to_left(c: char) -> bool {
    matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}' | '\u{10800}'..='\u{10fff}')
}

fn vowel(c: char) -> bool {
    "AEIOUYАЕЁИОУЫЭЮЯ".contains(c.to_uppercase().next().unwrap_or(c))
}

/// Where the inverted letter is looked for first: near the start, which a cut keeps.
const NEAR: usize = 10;

/// Which letter is inverted: never the first, not one of a file's extension, and no thin letter or one
/// that hangs below the line where there's another.
fn inverted(chars: &[char], seed: u32) -> Option<usize> {
    let n = chars.len();
    let letter = |k: usize| latin(chars[k]) || cyrillic(chars[k]) || japanese(chars[k]);
    let first = (0..n).find(|&k| !chars[k].is_whitespace()).unwrap_or(0);
    let ext = chars.iter().rposition(|&c| c == '.').filter(|&d| n - d <= 6 && n - d > 1).unwrap_or(n);
    let mut pool: Vec<usize> = (first + 1..ext).filter(|&k| letter(k) && !"iljtfrIgpqyQruфцщ".contains(chars[k])).collect();
    let word = |k: usize| {
        let from = (0..k).rev().find(|&j| !letter(j)).map_or(0, |j| j + 1);
        (k..n).find(|&j| !letter(j)).unwrap_or(n) - from
    };
    if pool.iter().any(|&k| word(k) > 2) && !pool.iter().any(|&k| japanese(chars[k])) {
        pool.retain(|&k| word(k) > 2 || chars[k].is_uppercase());
    }
    if pool.is_empty() {
        pool = (first + 1..n).filter(|&k| letter(k)).collect();
    }
    // The extension of a file named inside a sentence ("S01E01.mkv of …").
    let inner = |k: usize| {
        let dot = (0..k).rev().find(|&j| !chars[j].is_alphanumeric());
        let end = (k..n).find(|&j| !chars[j].is_alphanumeric()).unwrap_or(n);
        dot.is_some_and(|d| d > 0 && chars[d] == '.' && !chars[d - 1].is_whitespace() && end - d <= 6)
    };
    let pick = |pool: &[usize]| {
        let from = (seed / 3) as usize;
        let nth = |i: usize| pool[(from + i) % pool.len()];
        (0..pool.len()).map(nth).find(|&k| !inner(k)).or((!pool.is_empty()).then(|| nth(0)))
    };
    let near: Vec<usize> = pool.iter().copied().filter(|&k| k < NEAR).collect();
    pick(&pool).filter(|&k| k < NEAR).or_else(|| pick(&near)).or_else(|| pick(&pool))
}

/// What a text's letters are picked by: all of it, however much is shown.
fn seed(whole: &[char]) -> u32 {
    key_seed(&whole.iter().collect::<String>())
}

/// How each letter of `whole` is set: its face, and whether it's the inverted one.
fn styles(whole: &[char], base: Base, size: f32) -> Vec<(TextStyle, bool)> {
    let n = whole.len();
    let plain = base.style(size);
    if whole.iter().any(|&c| right_to_left(c)) {
        return vec![(plain, false); n];
    }
    let seed = seed(whole);
    let letter = |k: usize| latin(whole[k]) || cyrillic(whole[k]);
    let first = (0..n).find(|&k| !whole[k].is_whitespace()).unwrap_or(0);
    let rnd = |k: usize, salt: u32| noise(seed.wrapping_add(k as u32 * 13).wrapping_add(salt));
    let boxed = inverted(whole, seed);
    // The small serif letters: some vowels of each word, by chance, at most half of the word, and at
    // least one in the text.
    let mut slab = vec![false; n];
    let mut k = 0;
    while k < n {
        if !letter(k) {
            k += 1;
            continue;
        }
        let end = (k..n).find(|&j| !letter(j)).unwrap_or(n);
        for j in (k..end).filter(|&j| j != first && vowel(whole[j]) && rnd(j, 9) > 0.35).take((end - k) / 2) {
            slab[j] = true;
        }
        k = end;
    }
    let after: Vec<usize> = (first + 1..n).filter(|&k| letter(k)).collect();
    if !slab.contains(&true) && !after.is_empty() {
        slab[after[(seed / 7) as usize % after.len()]] = true;
    }
    (0..n)
        .map(|k| {
            let c = whole[k];
            let font = if !(letter(k) || k == first && c.is_ascii_digit()) {
                plain
            } else {
                let serif = if cyrillic(c) { (fonts::GEOMETRIC, 800.0) } else { (fonts::SERIF, 900.0) };
                let serif = |size: f32| face(serif.0, size, serif.1);
                if k == first {
                    serif(size * 18.0 / 14.0)
                } else if slab[k] {
                    serif(size * 14.5 / 14.0)
                } else if rnd(k, 0) > 0.6 {
                    let cap = size * 0.75;
                    let (family, weight, ratio) = MIXED[(rnd(k, 4) * MIXED.len() as f32) as usize % MIXED.len()];
                    match family {
                        fonts::SERIF => serif(cap / ratio),
                        fonts::ROUNDED => base.style(cap / ratio),
                        _ => face(family, cap / ratio, weight),
                    }
                } else {
                    plain
                }
            };
            (font, boxed == Some(k))
        })
        .collect()
}

/// Which of `whole`'s letters each of `shown`'s is: `shown` is `whole`, or a start and an end of it
/// round a "…". `None` for the "…", and for all of a `shown` that's another text.
fn places(whole: &[char], shown: &[char]) -> Vec<Option<usize>> {
    let (n, m) = (whole.len(), shown.len());
    if whole == shown {
        return (0..m).map(Some).collect();
    }
    let cut = (0..m).filter(|&at| shown[at] == '…').find(|&at| whole.starts_with(&shown[..at]) && whole.ends_with(&shown[at + 1..]));
    match cut {
        Some(at) => (0..m).map(|k| (k < at).then_some(k).or_else(|| (k > at).then(|| n + k - m))).collect(),
        None => vec![None; m],
    }
}

/// `shown`, all of `whole` or what of it there's room for, in ransom letters of `size`, each `line` high.
pub(super) fn glyphs(whole: &str, shown: &str, base: Base, size: f32, line: f32) -> Vec<Glyph> {
    let whole: Vec<char> = whole.chars().collect();
    let styles = styles(&whole, base, size);
    set_as(&whole, shown, &styles, base, size, line)
}

/// [`glyphs`] with no letter cut out but the inverted one, which is the one `glyphs` inverts: the rest in
/// `base`'s face.
pub(super) fn inverted_glyphs(whole: &str, shown: &str, base: Base, size: f32, line: f32) -> Vec<Glyph> {
    let whole: Vec<char> = whole.chars().collect();
    let plain = base.style(size);
    let boxed = match whole.iter().any(|&c| right_to_left(c)) {
        true => None,
        false => inverted(&whole, seed(&whole)),
    };
    let styles: Vec<(TextStyle, bool)> = (0..whole.len()).map(|k| (plain, boxed == Some(k))).collect();
    set_as(&whole, shown, &styles, base, size, line)
}

/// The glyphs of `shown`, each letter of `whole` set as `styles` says.
fn set_as(whole: &[char], shown: &str, styles: &[(TextStyle, bool)], base: Base, size: f32, line: f32) -> Vec<Glyph> {
    let chars: Vec<char> = shown.chars().collect();
    let at = places(whole, &chars);
    let mut out: Vec<Glyph> = Vec::new();
    for (k, &c) in chars.iter().enumerate() {
        if mark(c)
            && let Some(last) = out.last_mut()
        {
            last.text.push(c);
            continue;
        }
        let (font, boxed) = at[k].map_or((base.style(size), false), |i| styles[i]);
        let font = font.lh(line);
        match out.last_mut() {
            // One run for neighbours in one face.
            Some(last) if !boxed && !last.boxed && last.font == font => last.text.push(c),
            _ => out.push(Glyph { text: c.to_string(), font, boxed, width: 0.0 }),
        }
    }
    for g in &mut out {
        let pad = if g.boxed { 2.0 * PAD * size } else { 0.0 };
        g.width = rune::text::advance(&g.text, g.font) + pad;
    }
    out
}

pub(super) fn width(glyphs: &[Glyph]) -> f32 {
    glyphs.iter().map(|g| g.width).sum()
}

/// `glyphs` on lines `room` wide, broken after spaces; a word wider than that has a line of its own. The
/// space a line was broken after is left out, so a line is as wide as what's seen of it.
pub(super) fn wrap(glyphs: Vec<Glyph>, room: f32) -> Vec<Vec<Glyph>> {
    let mut lines: Vec<Vec<Glyph>> = vec![Vec::new()];
    for mut word in words(glyphs) {
        let line = lines.last_mut().expect("there's always a line");
        let space = word.last().map_or(0.0, |g| g.width - unspaced(g).width);
        if !line.is_empty() && width(line) + width(&word) - space > room {
            lines.push(Vec::new());
        }
        lines.last_mut().expect("there's always a line").append(&mut word);
    }
    for line in &mut lines {
        while line.len() > 1 && line.last().is_some_and(|g| g.text.trim_end_matches(' ').is_empty()) {
            line.pop();
        }
        if let Some(last) = line.last_mut() {
            *last = unspaced(last);
        }
    }
    lines
}

/// `glyph` without the spaces it ends with.
fn unspaced(glyph: &Glyph) -> Glyph {
    let kept = glyph.text.trim_end_matches(' ');
    if kept.len() == glyph.text.len() {
        return glyph.clone();
    }
    Glyph { text: kept.to_owned(), width: rune::text::advance(kept, glyph.font), ..glyph.clone() }
}

/// `glyphs` word by word, each with the space after it.
pub(super) fn words(glyphs: Vec<Glyph>) -> Vec<Vec<Glyph>> {
    let mut words = vec![Vec::new()];
    for glyph in glyphs.into_iter().flat_map(split) {
        let ends = glyph.text.ends_with(' ');
        words.last_mut().expect("there's always a word").push(glyph);
        if ends {
            words.push(Vec::new());
        }
    }
    words.retain(|word| !word.is_empty());
    words
}

/// A run cut after each of its spaces.
fn split(glyph: Glyph) -> Vec<Glyph> {
    if glyph.boxed || !glyph.text.trim_end().contains(' ') {
        return vec![glyph];
    }
    let part = |text: &str| Glyph { text: text.to_owned(), width: rune::text::advance(text, glyph.font), ..glyph.clone() };
    glyph.text.split_inclusive(' ').map(part).collect()
}

/// One line of `glyphs`, `height` high, in `ink` on `ground`, which the boxed letter's are swapped for.
/// A rich text on either side of the boxed letter, not an element a letter: a list of names scrolls
/// about as fast as one in a single face. Where its box is narrower, Rune cuts the last of them as
/// `cut` says, so no one has to know the box's width. A screen reader hears none of it: whoever places it
/// says the text.
pub(super) fn line(glyphs: &[Glyph], ink: Color, ground: Color, height: f32, cut: Cut) -> El {
    let boxed = glyphs.iter().position(|g| g.boxed);
    let (before, rest) = glyphs.split_at(boxed.unwrap_or(glyphs.len()));
    let after = rest.get(1..).unwrap_or_default();
    let mut parts = vec![run(before, ink, if after.is_empty() { cut } else { Cut::Never })];
    if let Some(g) = rest.first() {
        let letter = text(g.text.clone()).font(g.font).color(ground).a11y_hidden();
        parts.push(Some(row().w(g.width).justify_center().items_baseline().fill(ink).child(letter)));
        parts.push(run(after, ink, cut));
    }
    let line = row().items_baseline().min_w(0.0).shrink().children(parts.into_iter().flatten().collect::<Vec<_>>());
    let place = row().h(height).center_y().child(line);
    let width = width(glyphs);
    match cut {
        Cut::Never | Cut::Wrap => place.w(width),
        Cut::End | Cut::Middle | Cut::Path => place.w_full().max_w(width).min_w(0.0).shrink(),
    }
}

/// `glyphs`, none of them boxed, as one rich text, cut in its box as `cut` says.
fn run(glyphs: &[Glyph], ink: Color, cut: Cut) -> Option<El> {
    let first = glyphs.first()?;
    let content: String = glyphs.iter().map(|g| g.text.as_str()).collect();
    let (mut spans, mut families) = (Vec::new(), Vec::new());
    let mut start = 0;
    for g in glyphs {
        let range = start..start + g.text.len();
        start = range.end;
        spans.push(Span::new(range.start, range.end).size(g.font.size).weight(g.font.weight));
        if let Family::Named(family) = g.font.family {
            families.push((range, family));
        }
    }
    let run = text(content).font(first.font).color(ink).spans(spans).span_families(families).w(width(glyphs)).a11y_hidden();
    Some(match cut {
        Cut::Never | Cut::Wrap => run,
        Cut::End => run.truncate(),
        Cut::Middle | Cut::Path => run.truncate_middle(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each letter of `shown` with its face and whether it's boxed.
    fn set(whole: &str, shown: &str) -> Vec<(char, TextStyle, bool)> {
        let glyphs = glyphs(whole, shown, Base::Rounded, 14.0, 18.0);
        glyphs.iter().flat_map(|g| g.text.chars().map(|c| (c, g.font, g.boxed))).collect()
    }

    #[test]
    fn a_cut_name_keeps_its_letters() {
        let name = "Big Buck Bunny (2008)";
        let whole = set(name, name);
        assert_eq!(whole, set(name, name), "the same every time");
        for (shown, head, tail) in [("Big Bu…(2008)", 6, 6), ("Big Buck…", 8, 0), ("B…)", 1, 1)] {
            let cut = set(name, shown);
            assert_eq!(cut[..head], whole[..head], "{shown}: its start");
            assert_eq!(cut[cut.len() - tail..], whole[whole.len() - tail..], "{shown}: its end");
        }
    }

    #[test]
    fn one_letter_is_boxed_near_the_start_and_never_the_first() {
        for name in ["Big Buck Bunny (2008)", "Сезон 5 - Дорога домой", "シーズン6 - 長い道のり", "debian-13.7.0-amd64-netinst.iso"]
        {
            let letters = set(name, name);
            let boxed: Vec<usize> = (0..letters.len()).filter(|&i| letters[i].2).collect();
            assert!(matches!(boxed[..], [at] if at > 0 && at < NEAR), "{name}: {boxed:?}");
        }
    }

    #[test]
    fn inverted_only_boxes_ransoms_letter_and_sets_the_rest_plain() {
        let plain = Base::Rounded.style(14.0).lh(18.0);
        let names =
            ["Big Buck Bunny (2008)", "Сезон 5 - Дорога домой", "シーズン6 - 長い道のり", "debian-13.7.0-amd64-netinst.iso", "שלום Big"];
        for name in names {
            for shown in [name.to_owned(), format!("{}…", name.chars().take(9).collect::<String>())] {
                let inverted: Vec<(char, TextStyle, bool)> = inverted_glyphs(name, &shown, Base::Rounded, 14.0, 18.0)
                    .iter()
                    .flat_map(|g| g.text.chars().map(|c| (c, g.font, g.boxed)))
                    .collect();
                let boxed = |set: &[(char, TextStyle, bool)]| set.iter().map(|&(c, _, boxed)| (c, boxed)).collect::<Vec<_>>();
                assert_eq!(boxed(&inverted), boxed(&set(name, &shown)), "{shown}");
                assert!(inverted.iter().all(|&(_, font, _)| font == plain), "{shown}");
            }
        }
    }

    #[test]
    fn what_would_come_apart_stays_whole() {
        // Right to left.
        assert_eq!(glyphs("שלום Big", "שלום Big", Base::Rounded, 14.0, 18.0).len(), 1);
        // A mark stays with its letter.
        let name = "Музеи\u{306}ные записи";
        assert!(glyphs(name, name, Base::Rounded, 14.0, 18.0).iter().all(|g| !g.text.starts_with('\u{306}')));
    }

    #[test]
    fn lines_break_after_spaces() {
        let name = "Move Series poster to";
        let all = glyphs(name, name, Base::Geometric, 20.0, 22.0);
        let whole = width(&all);
        let lines = wrap(all, whole * 0.6);
        assert!(lines.len() > 1 && lines.iter().all(|l| width(l) <= whole * 0.6), "{lines:?}");
        // The space a line is broken after is left out.
        let text = |line: &Vec<Glyph>| line.iter().map(|g| g.text.as_str()).collect::<String>();
        assert_eq!(lines.iter().map(text).collect::<Vec<_>>().join(" "), name);
    }
}
