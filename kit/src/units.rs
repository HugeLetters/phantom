//! A value's figures and their units, told apart: "756.0 MiB" is a figure and its unit, for a style that sets the two
//! in faces of their own.

use rune::{Color, El, TextStyle, row};

use super::{Cut, Figures, TextData, Ui, signed_size};

/// A value's parts, and whether each is a unit: its figures and words, and the units after figures. The space between
/// a figure and its unit is the unit's, so it's set as small.
pub fn with_units(value: &str) -> Vec<(String, bool)> {
    spaced(parts(value))
}

fn parts(value: &str) -> Vec<(String, bool)> {
    let mut parts: Vec<(String, bool)> = Vec::new();
    let mut counted = false;
    let mut add = |piece: &str, is_unit: bool| match parts.last_mut() {
        Some((text, was)) if *was == is_unit => text.push_str(piece),
        _ => parts.push((piece.to_owned(), is_unit)),
    };
    for word in value.split_inclusive(' ') {
        let body = word.trim_end();
        let number = body.starts_with(|c: char| c.is_ascii_digit());
        // A word after a figure is its unit, and so is set the dot between two; a sign (an arrow, a dash) isn't.
        let is_unit = body == "·" || (!number && counted && body.starts_with(char::is_alphabetic));
        counted |= number;
        match body.strip_suffix('%').filter(|_| number) {
            Some(figure) => {
                add(figure, false);
                add(&word[figure.len()..], true);
            }
            None => add(word, is_unit),
        }
    }
    parts
}

/// The space between two parts belongs to the unit's side, set small.
fn spaced(mut parts: Vec<(String, bool)>) -> Vec<(String, bool)> {
    for i in 1..parts.len() {
        if parts[i].1 && parts[i - 1].0.ends_with(' ') {
            let kept = parts[i - 1].0.trim_end().len();
            let space = parts[i - 1].0.split_off(kept);
            parts[i].0.insert_str(0, &space);
        }
    }
    parts
}

impl Ui {
    /// The value `d` in `parts`, each in its face and ink and `gap` apart, on one line `line` tall. A column dragged
    /// narrow cuts each part in its box, and in a column the first may reach into the padding before it, where a face is
    /// wide ("1023.9 MiB/s").
    pub fn in_parts(&self, d: &TextData, parts: Vec<(String, TextStyle, Color)>, gap: f32, line: f32) -> El {
        let parts = parts.into_iter().map(|(t, font, ink)| {
            let (w, t) = (signed_size(&t, font, None).0, self.signed(&t, font, ink).a11y_hidden());
            if d.cut == Cut::Never { t.w(w) } else { t.truncate().max_w(w.ceil()).min_w(0.0) }
        });
        let row = row().items_baseline().gap(gap).h(line).min_w(0.0).children(parts.collect::<Vec<_>>());
        if d.figures == Figures::Column { row.ml(-self.spacing.cell_pad) } else { row }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_values_units_are_set_apart_from_its_figures() {
        let split = with_units;
        let figure = |t: &str| (t.to_owned(), false);
        let unit = |t: &str| (t.to_owned(), true);
        assert_eq!(split("756.0 MiB"), [figure("756.0"), unit(" MiB")]);
        assert_eq!(split("12 items"), [figure("12"), unit(" items")]);
        assert_eq!(split("100%"), [figure("100"), unit("%")]);
        assert_eq!(split("Normal"), [figure("Normal")]);
        assert_eq!(split("1h 5m"), [figure("1h 5m")]);
        assert_eq!(split("–"), [figure("–")]);
        assert_eq!(split("1.7 GiB · 38.0 MiB Off"), [figure("1.7"), unit(" GiB · "), figure("38.0"), unit(" MiB Off")]);
        assert_eq!(split("· 38.0 MiB Off"), [unit("· "), figure("38.0"), unit(" MiB Off")]);
        assert_eq!(split("↓ 68.0 MiB/s · ↑ 1.5 MiB/s"), [figure("↓ 68.0"), unit(" MiB/s · "), figure("↑ 1.5"), unit(" MiB/s")]);
    }
}
