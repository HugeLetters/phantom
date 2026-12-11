//! Which bytes of a file a GET asks for: its `Range` header (RFC 9110, section 14).

use std::ops::Range;

/// What a `Range` asks of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// All of it: there's no `Range`, or one that's to be ignored (not in bytes, malformed, or several).
    Whole,
    /// These bytes of it.
    Part(Range<u64>),
    /// None of it: it starts past the end.
    Nothing,
}

/// What `header`, a request's `Range`, asks of a file of `len` bytes.
pub fn asked(header: Option<&str>, len: u64) -> Asked {
    let Some((unit, range)) = header.and_then(|header| header.split_once('=')) else { return Asked::Whole };
    let Some((first, last)) = range.trim().split_once('-') else { return Asked::Whole };
    if !unit.trim().eq_ignore_ascii_case("bytes") {
        return Asked::Whole;
    }
    match (first.trim(), last.trim()) {
        ("", "") => Asked::Whole,
        // The last so many.
        ("", last) => match number(last) {
            None => Asked::Whole,
            Some(0) => Asked::Nothing,
            Some(_) if len == 0 => Asked::Nothing,
            Some(last) => Asked::Part(len.saturating_sub(last)..len),
        },
        (first, last) => {
            let Some(first) = number(first) else { return Asked::Whole };
            let last = match last {
                "" => Some(u64::MAX),
                last => number(last),
            };
            match last {
                None => Asked::Whole,
                Some(last) if last < first => Asked::Whole,
                Some(_) if first >= len => Asked::Nothing,
                Some(last) => Asked::Part(first..len.min(last.saturating_add(1))),
            }
        }
    }
}

/// The number `digits` are, however many; none: they aren't all digits.
fn number(digits: &str) -> Option<u64> {
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then(|| digits.parse().unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        /// A range asks for the bytes it names that the file has, as one byte at a time says.
        #[test]
        fn a_range_asks_for_the_bytes_it_names(len in 0u64..40, first in 0u64..50, last in 0u64..50) {
            let part = |named: &dyn Fn(u64) -> bool| {
                let bytes: Vec<u64> = (0..len).filter(|b| named(*b)).collect();
                bytes.first().map_or(Asked::Nothing, |from| Asked::Part(*from..*from + bytes.len() as u64))
            };
            prop_assert_eq!(asked(Some(&format!("bytes={first}-")), len), part(&|b| b >= first));
            prop_assert_eq!(asked(Some(&format!("bytes=-{last}")), len), part(&|b| b + last >= len));
            let both = if last < first { Asked::Whole } else { part(&|b| (first..=last).contains(&b)) };
            prop_assert_eq!(asked(Some(&format!("bytes={first}-{last}")), len), both);
        }

        /// Whatever it says, it asks for bytes the file has, at least one.
        #[test]
        fn a_range_never_leaves_the_file(header in "(bytes|Bytes| bytes|items)?=?[-0-9, ]{0,24}", len in any::<u64>()) {
            if let Asked::Part(range) = asked(Some(&header), len) {
                prop_assert!(range.start < range.end && range.end <= len, "{header:?} of {len}: {range:?}");
            }
        }
    }

    #[test]
    fn a_range_that_isnt_one_asks_for_the_whole_file() {
        for header in ["", "bytes", "bytes=", "bytes=-", "bytes=a-b", "bytes=1-b", "bytes=0-1,3-4", "bytes=+1-2", "items=0-1", "bytes=5-2"]
        {
            assert_eq!(asked(Some(header), 10), Asked::Whole, "{header:?}");
        }
        assert_eq!(asked(None, 10), Asked::Whole);
    }

    #[test]
    fn a_range_of_more_digits_than_a_number_holds_is_past_any_end() {
        let huge = "9".repeat(40);
        assert_eq!(asked(Some(&format!("bytes=2-{huge}")), 10), Asked::Part(2..10));
        assert_eq!(asked(Some(&format!("bytes=-{huge}")), 10), Asked::Part(0..10));
        assert_eq!(asked(Some(&format!("bytes={huge}-")), 10), Asked::Nothing);
        assert_eq!(asked(Some("bytes=0-18446744073709551615"), u64::MAX), Asked::Part(0..u64::MAX));
    }
}
