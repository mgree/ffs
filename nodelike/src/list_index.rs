//! Ordering the entries of list directories.
//!
//! `ffs` and `pack` both turn a directory of files into a list, and they put
//! the elements in the same order: by the integer at the start of each name.

use std::cmp::Reverse;

/// Where an entry of a list directory goes, based on the integer at the
/// start of its name.
///
/// Integers compare numerically with no size limit, so there's nothing to
/// overflow: `9` comes before `10`, with or without padding. Names that don't
/// start with an integer sort after all names that do. Names with the same
/// index (like `7` and `007`) compare equal, so callers should break ties by
/// name, e.g., by sorting on `(ListIndex::of(name), name)`.
///
/// (The derived `Ord` relies on the order of the variants.)
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ListIndex {
    Negative(Reverse<Magnitude>),
    NonNegative(Magnitude),
    NotANumber,
}

/// An integer's absolute value, as decimal digits without leading zeros.
/// Comparing the number of digits first makes the derived `Ord` numeric.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Magnitude {
    len: usize,
    digits: String,
}

impl ListIndex {
    pub fn of(name: &str) -> Self {
        let (negative, rest) = match name.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, name),
        };
        let num_digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if num_digits == 0 {
            return ListIndex::NotANumber;
        }

        let digits = rest[..num_digits].trim_start_matches('0');
        let magnitude = Magnitude {
            len: digits.len(),
            digits: digits.to_owned(),
        };
        // -0 is just 0
        if negative && !digits.is_empty() {
            ListIndex::Negative(Reverse(magnitude))
        } else {
            ListIndex::NonNegative(magnitude)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ListIndex;

    #[test]
    fn list_index_order() {
        let mut names = vec![
            "x",
            "10",
            "-2",
            "9",
            "007",
            "2b",
            "-10",
            "0",
            "-0",
            "2a",
            "99999999999999999999999999",
            "-99999999999999999999999999",
            "",
            "-",
        ];
        names.sort_by_key(|name| (ListIndex::of(name), name.to_string()));
        assert_eq!(
            names,
            vec![
                "-99999999999999999999999999",
                "-10",
                "-2",
                "-0",
                "0",
                "2a",
                "2b",
                "007",
                "9",
                "10",
                "99999999999999999999999999",
                "",
                "-",
                "x",
            ]
        );
    }

    #[test]
    fn list_index_equal_values() {
        assert_eq!(ListIndex::of("7"), ListIndex::of("007"));
        assert_eq!(ListIndex::of("0"), ListIndex::of("-0"));
        assert_eq!(ListIndex::of("3_three"), ListIndex::of("3"));
        assert_eq!(ListIndex::of("abc"), ListIndex::of("-x"));
    }
}
