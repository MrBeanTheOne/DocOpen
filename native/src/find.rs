//! Text search for the find bar.
use std::ops::Range;

/// Every match, left to right, not overlapping.
pub fn find_all(text: &str, query: &str, match_case: bool) -> Vec<Range<usize>> {
    if query.is_empty() {
        return vec![];
    }
    let exact = |hay: &str, q: &str| hay.match_indices(q).map(|(i, _)| i..i + q.len()).collect();
    if match_case {
        return exact(text, query);
    }
    if query.is_ascii() {
        // Lowering ASCII only keeps every byte in place.
        return exact(&text.to_ascii_lowercase(), &query.to_ascii_lowercase());
    }
    // Accented and other letters can change length when lowered, so compare as we go.
    let q: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    let mut out = vec![];
    let mut from = 0;
    for (start, c) in text.char_indices() {
        if start < from || c.to_lowercase().next() != Some(q[0]) {
            continue;
        }
        let mut left = &q[..];
        for (i, c) in text[start..].char_indices() {
            let lower: Vec<char> = c.to_lowercase().collect();
            let Some(rest) = left.strip_prefix(&lower[..]) else { break };
            left = rest;
            if left.is_empty() {
                from = start + i + c.len_utf8();
                out.push(start..from);
                break;
            }
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)] // one match is a list of one range
mod tests {
    use super::*;

    #[test]
    fn finds() {
        assert_eq!(find_all("aAaa", "aa", true), [2..4]);
        assert_eq!(find_all("aAaa", "aa", false), [0..2, 2..4]);
        assert_eq!(find_all("Été, ÉTÉ, ete", "été", false), [0..5, 7..12]);
        assert_eq!(find_all("Été", "été", true), []);
        assert_eq!(find_all("İx é", "É", false), [4..6]);
        assert_eq!(find_all("abc", "", false), []);
    }
}
