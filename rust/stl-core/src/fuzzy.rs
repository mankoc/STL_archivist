//! Typo-tolerant matching for the browser's search: every word of the query
//! must appear somewhere in the text, ignoring case and accents, with a few
//! edits allowed in longer words (`drgon` finds "Red Dragon", `mjolnir` finds
//! "Mjölnir").

use unicode_normalization::char::{decompose_canonical, is_combining_mark};

/// Lowercase letters and digits without accents; anything else a space.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii() {
            out.push(if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { ' ' });
            continue;
        }
        // One character at a time: the marks, which normalising would put in order, all go.
        decompose_canonical(c, |c| {
            if !is_combining_mark(c) {
                out.extend(c.to_lowercase().map(|c| if c.is_alphanumeric() { c } else { ' ' }));
            }
        });
    }
    out
}

/// Edits allowed in a query word of `n` characters.
fn allowed(n: usize) -> usize {
    match n {
        0..=3 => 0,
        4..=6 => 1,
        _ => 2,
    }
}

/// A query, ready to be compared with many texts.
pub struct Query(Vec<Word>);

struct Word {
    text: String,
    /// Its characters, and how many edits they may be away from the text's.
    len: usize,
    edits: usize,
    /// Where a character stands in the word: bit `i` for the `i`th place (the first 64).
    /// ASCII, and the others.
    ascii: [u64; 128],
    others: Vec<(char, u64)>,
}

impl Query {
    pub fn new(query: &str) -> Query {
        Query(fold(query).split_whitespace().map(Word::new).collect())
    }

    /// Whether every word of the query matches `text` (see the module).
    pub fn matches(&self, text: &str) -> bool {
        let text = fold(text);
        self.0.iter().all(|w| w.is_in(&text))
    }
}

impl Word {
    fn new(text: &str) -> Word {
        let len = text.chars().count();
        let mut word = Word { text: text.into(), len, edits: allowed(len), ascii: [0; 128], others: Vec::new() };
        for (i, c) in text.chars().enumerate().take(64) {
            let bit = 1 << i;
            if c.is_ascii() {
                word.ascii[c as usize] |= bit;
            } else if let Some((_, places)) = word.others.iter_mut().find(|(o, _)| *o == c) {
                *places |= bit;
            } else {
                word.others.push((c, bit));
            }
        }
        word
    }

    /// Whether `text` (folded) has the word, but for its edits.
    fn is_in(&self, text: &str) -> bool {
        match self.len {
            _ if self.edits == 0 => text.contains(&self.text),
            ..=64 => self.within(text),
            _ => within(&self.text.chars().collect::<Vec<_>>(), text, self.edits),
        }
    }

    /// [`within`] for a word of up to 64 characters: a column as bits that say where its numbers
    /// go up and down, so that a character of `text` takes a few steps instead of one for each of
    /// the word (Myers' algorithm).
    fn within(&self, text: &str) -> bool {
        let last = 1 << (self.len - 1);
        let (mut more, mut less) = (!0u64, 0u64);
        let mut edits = self.len;
        for c in text.chars() {
            let here = match self.ascii.get(c as usize) {
                Some(places) => *places,
                None => self.others.iter().find(|(o, _)| *o == c).map_or(0, |(_, places)| *places),
            };
            let down = here | less;
            let across = (((here & more).wrapping_add(more)) ^ more) | here;
            let mut up = less | !(across | more);
            let mut same = more & across;
            if up & last != 0 {
                edits += 1;
            } else if same & last != 0 {
                edits -= 1;
                if edits <= self.edits {
                    return true;
                }
            }
            up <<= 1;
            same <<= 1;
            more = same | !(down | up);
            less = up & down;
        }
        false
    }
}

/// Whether some substring of `text` is within `k` edits of `word` (Sellers'
/// algorithm: an edit distance whose first row is all zeros).
fn within(word: &[char], text: &str, k: usize) -> bool {
    let m = word.len();
    let mut col: Vec<usize> = (0..=m).collect();
    for t in text.chars() {
        let mut diag = 0;
        for i in 1..=m {
            let up = col[i];
            let cost = usize::from(word[i - 1] != t);
            col[i] = (diag + cost).min(up + 1).min(col[i - 1] + 1);
            diag = up;
        }
        if col[m] <= k {
            return true;
        }
    }
    false
}

/// Whether every word of `query` matches `text` ([`Query`], for a single text).
pub fn matches(text: &str, query: &str) -> bool {
    Query::new(query).matches(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tolerates_typos_case_and_accents() {
        assert!(matches("Red Dragon Bust", "drgon"));
        assert!(matches("Red Dragon Bust", "DRAGNO red"));
        assert!(matches("Mjölnir (supported)", "mjolnir"));
        assert!(matches("Warhammer_Orks", "orks warhamer"));
        assert!(matches("anything", ""));
    }

    #[test]
    fn needs_every_word_and_few_edits() {
        assert!(!matches("Red Dragon Bust", "dragon elf"));
        assert!(!matches("Red Dragon Bust", "wyvern"));
        // Short words must match exactly.
        assert!(!matches("Red Dragon Bust", "elf"));
        assert!(matches("Red Dragon Bust", "bus"));
    }

    /// The word as bits finds what the plain edit distance finds.
    #[test]
    fn bits_find_what_the_edit_distance_finds() {
        let mut rng = 1u64;
        let mut next = |n: usize| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            (rng % n as u64) as usize
        };
        let letters = ['a', 'b', 'c', ' ', 'ж', 'ß', '龍', '7'];
        let mut found = [0, 0];
        for _ in 0..20_000 {
            let of = 2 + next(7);
            let mut some = |n: usize, spaces: bool| (0..n).map(|_| letters[next(of)]).map(|c| if c == ' ' && !spaces { 'a' } else { c }).collect::<String>();
            let (word, text) = (some([4, 6, 7, 9, 30, 63, 64][of - 2], false), some(of * 12, true));
            // Now and then a text that has the word, damaged in up to three places.
            let mut part: Vec<char> = word.chars().collect();
            let text = if next(3) > 0 {
                for _ in 0..next(4) {
                    let at = next(part.len());
                    match next(3) {
                        0 => _ = part.remove(at),
                        1 => part.insert(at, 'c'),
                        _ => part[at] = 'x',
                    }
                }
                format!("{text}{}{text}", part.iter().collect::<String>())
            } else {
                text
            };
            let w = Word::new(&word);
            let chars: Vec<char> = word.chars().collect();
            let expected = within(&chars, &text, w.edits);
            assert_eq!(w.is_in(&text), expected, "{word:?} in {text:?}");
            found[usize::from(expected)] += 1;
        }
        assert!(found.iter().all(|&n| n > 2000), "{found:?}");
    }

    /// Folding one character at a time gives what normalising the whole text first gives.
    #[test]
    fn folds_as_the_normalised_text() {
        use unicode_normalization::UnicodeNormalization;
        let whole = |s: &str| s.nfd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase).map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>();
        for s in ["", "Mjo\u{308}lnir", "\u{301}a\u{323}\u{307}\u{301}b", "Straße ÅNGSTRÖM İĲ", "각 까\u{11a8}", "a\u{0}\u{7f}é", "ΟΔΟΣ Ὠμέγα", "ドラゴン ガ"] {
            assert_eq!(fold(s), whole(s), "{s:?}");
        }
        // Every character of the first planes, with neighbours that could join it.
        let mut text = String::new();
        for (i, c) in ('\u{0}'..'\u{30000}').enumerate() {
            text.extend([c, ['a', '\u{301}', '\u{323}', ' ', '\u{1161}'][i % 5]]);
        }
        assert!(fold(&text) == whole(&text));
        assert_eq!(fold("Mjölnir (28mm)_x"), "mjolnir  28mm  x");
    }

    #[test]
    fn long_words_and_empty_texts() {
        let word = "ab".repeat(50);
        assert!(matches(&format!("x {word} y"), &word));
        assert!(matches(&format!("x {}x{} y", &word[..40], &word[41..]), &word));
        assert!(!matches(&word[..90], &word));
        assert!(!matches("", "word"));
        assert!(matches("", ""));
    }
}
