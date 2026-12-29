//! Finds words that people take for others, since some of their letters come from another alphabet. GitHub warns of text that runs backwards, but not of these.

/// Letters that most fonts draw like the one of ASCII before them. They come from Cyrillic, Greek, Armenian, Cherokee, and a rarer alphabet, from phonetics, and from the signs for Roman numbers.
const ALIKE: [(char, &str); 48] = [
    ('a', "\u{430}\u{251}"),
    ('c', "\u{441}\u{3f2}\u{1d04}\u{217d}"),
    ('d', "\u{501}\u{217e}"),
    ('e', "\u{435}"),
    ('g', "\u{261}\u{581}"),
    ('h', "\u{4ba}\u{4bb}\u{570}"),
    ('i', "\u{456}\u{2170}"),
    ('j', "\u{458}\u{3f3}"),
    ('l', "\u{4cf}\u{1c0}\u{217c}"),
    ('m', "\u{217f}"),
    ('n', "\u{578}"),
    ('o', "\u{43e}\u{3bf}\u{585}\u{1d0f}"),
    ('p', "\u{440}"),
    ('q', "\u{51b}\u{566}"),
    ('s', "\u{455}\u{a731}"),
    ('u', "\u{57d}"),
    ('v', "\u{475}\u{3bd}\u{1d20}\u{2174}"),
    ('w', "\u{51d}\u{1d21}"),
    ('x', "\u{445}\u{2179}"),
    ('y', "\u{443}\u{4af}"),
    ('z', "\u{1d22}"),
    ('A', "\u{410}\u{391}\u{13aa}\u{a4ee}"),
    ('B', "\u{412}\u{392}\u{13f4}\u{a4d0}"),
    ('C', "\u{421}\u{3f9}\u{13df}\u{216d}\u{a4da}"),
    ('D', "\u{13a0}\u{216e}\u{a4d3}"),
    ('E', "\u{415}\u{395}\u{13ac}\u{a4f0}"),
    ('F', "\u{a4dd}"),
    ('G', "\u{50c}\u{13c0}\u{a4d6}"),
    ('H', "\u{41d}\u{397}\u{13bb}\u{a4e7}"),
    ('I', "\u{406}\u{4c0}\u{399}\u{2160}\u{a4f2}"),
    ('J', "\u{408}\u{37f}\u{13ab}\u{a4d9}"),
    ('K', "\u{41a}\u{39a}\u{13e6}\u{212a}\u{a4d7}"),
    ('L', "\u{13de}\u{216c}\u{a4e1}"),
    ('M', "\u{41c}\u{39c}\u{13b7}\u{216f}\u{a4df}"),
    ('N', "\u{39d}\u{a4e0}"),
    ('O', "\u{41e}\u{39f}\u{555}\u{a4f3}"),
    ('P', "\u{420}\u{3a1}\u{13e2}\u{a4d1}"),
    ('Q', "\u{51a}"),
    ('R', "\u{a4e3}"),
    ('S', "\u{405}\u{54f}\u{13da}\u{a4e2}"),
    ('T', "\u{422}\u{3a4}\u{13a2}\u{a4d4}"),
    ('U', "\u{54d}\u{a4f4}"),
    ('V', "\u{474}\u{13d9}\u{2164}\u{a4e6}"),
    ('W', "\u{51c}\u{13b3}\u{a4ea}"),
    ('X', "\u{425}\u{3a7}\u{2169}\u{a4eb}"),
    ('Y', "\u{423}\u{4ae}\u{3a5}\u{a4ec}"),
    ('Z', "\u{396}\u{13c3}\u{a4dc}"),
    ('!', "\u{1c3}"),
];

/// Where the letters for mathematics start whose styles look like code, first the capital ones. Python takes them for those of ASCII.
const STYLES: [u32; 2] = [0x1d5a0, 0x1d670];

/// The sign of ASCII that people take a letter for.
fn seems(c: char) -> Option<char> {
    if c.is_ascii() {
        return None;
    }
    let mut styles = STYLES.into_iter();
    let place = styles.find_map(|start| u32::from(c).checked_sub(start).filter(|&n| n < 52));
    let letter = place.and_then(|n| ('A'..='Z').chain('a'..='z').nth(usize::try_from(n).ok()?));
    let mut listed = ALIKE.iter().filter(|(_, others)| others.contains(c));
    letter.or_else(|| listed.next().map(|&(plain, _)| plain))
}

/// The words of a line that look like others: each with the codes of such letters in their place, and as people read it.
pub fn disguised(line: &str) -> Vec<(String, String)> {
    // In a text in such an alphabet, a word of only these letters is nothing special, and the other letters there show what it is.
    let plain = |c: char| c.is_ascii() || !c.is_alphabetic() || seems(c).is_some();
    let foreign = !line.chars().all(plain);
    let words = line.split(|c: char| !c.is_alphanumeric() && c != '_');
    let odd = |word: &&str| {
        word.chars().any(|c| seems(c).is_some())
            && (!foreign || word.contains(|c: char| c.is_ascii_alphabetic()))
    };
    let code = |c: char| seems(c).map_or_else(|| c.into(), |_| format!("[U+{:04X}]", u32::from(c)));
    let both = |word: &str| {
        let read = word.chars().map(|c| seems(c).unwrap_or(c)).collect();
        (word.chars().map(code).collect(), read)
    };
    words.filter(odd).map(both).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_of_another_alphabet_are_found() {
        for (line, code, read) in [
            ("if (is\u{410}dmin(user)) {", "is[U+0410]dmin", "isAdmin"),
            (
                "\u{440}\u{430}\u{455}\u{455} = 1",
                "[U+0440][U+0430][U+0455][U+0455]",
                "pass",
            ),
            ("if (test\u{1c3}=ENV) {", "test[U+01C3]", "test!"),
            // Python runs `eval` here.
            (
                "\u{1d68e}\u{1d69f}\u{1d68a}\u{1d695}(text)",
                "[U+1D68E][U+1D69F][U+1D68A][U+1D695]",
                "eval",
            ),
            ("\u{1d5a0}\u{1d5d3}", "[U+1D5A0][U+1D5D3]", "Az"),
            // Words of the same alphabet around it do not hide it.
            (
                "x = \u{440}ass # \u{43f}\u{430}\u{440}\u{43e}\u{43b}\u{44c}",
                "[U+0440]ass",
                "pass",
            ),
        ] {
            assert_eq!(disguised(line), [(code.into(), read.into())], "{line}");
        }
    }

    #[test]
    fn usual_text_in_any_language_passes() {
        for line in [
            "let pass = isAdmin(user);",
            "\u{412}\u{441}\u{435} \u{444}\u{430}\u{439}\u{43b}\u{44b} \u{438} API",
            "\u{7528}\u{6237}ID \u{548c} userName",
            "na\u{ef}ve caf\u{e9} \u{394}t = 3 \u{3bc}s",
            "\u{1d4a9}(0, 1) \u{2264} \u{211d}",
        ] {
            assert_eq!(disguised(line), [], "{line}");
        }
    }

    #[test]
    fn each_letter_is_listed_once() {
        let all: Vec<_> = ALIKE
            .iter()
            .flat_map(|(_, others)| others.chars())
            .collect();
        for c in &all {
            assert!(!c.is_ascii() && c.is_alphabetic(), "{c:?}");
            assert_eq!(all.iter().filter(|other| *other == c).count(), 1, "{c:?}");
        }
    }
}
