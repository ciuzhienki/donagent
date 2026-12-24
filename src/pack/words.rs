//! Makes the words of an agent safe to show on GitHub, which acts on some of them and hides others.
use crate::text;

/// The most characters for the words of the agent in the link that opens the pull request. GitHub refuses links of about 7000, and the check of a description more than 4000 without the encoding.
const LINK: usize = 3600;

/// The words of the agent, fit for the description of a pull request that a person reads and opens.
pub fn answer(text: &str) -> String {
    shown(text, LINK)
}

/// Whether the text after a `&` makes it stand for another sign, as in `&commat;` and `&#x40;`.
fn entity(rest: &str) -> bool {
    let after = rest.trim_start_matches(|c: char| c.is_ascii_alphanumeric());
    rest.starts_with('#') || after.len() < rest.len() && after.starts_with(';')
}

/// Whether a dot after the text would start an address that GitHub links without a scheme.
fn www(before: &str) -> bool {
    let start = before.len().checked_sub(3).and_then(|at| before.get(at..));
    start.is_some_and(|start| start.eq_ignore_ascii_case("www"))
}

/// Breaks what GitHub would act on or hide. Its own signs for others, such as `&#64;` and `\-`, must not bring any of that back.
fn plain(text: &str) -> String {
    let mut safe = String::with_capacity(text.len());
    let mut rest = text.chars();
    while let Some(c) = rest.next() {
        let rest = rest.as_str();
        let next = rest.chars().next();
        let number = next.is_some_and(|next| next.is_ascii_digit());
        // A backslash before a sign does not show on the page.
        let shown = safe.trim_end_matches('\\');
        let end = shown.len();
        let start = end.checked_sub(2).and_then(|at| shown.get(at..));
        match c {
            // These signs call people, and link or close issues, as in `@someone`, `#12`, and `GH-12`.
            '@' => safe.push_str("(at)"),
            '#' if number => safe.push_str("no. "),
            '-' if number && start.is_some_and(|start| start.eq_ignore_ascii_case("gh")) => {
                safe.truncate(end);
                safe.push(' ');
            }
            '&' if entity(rest) => safe.push_str("& "),
            // A comment, a declaration, or an instruction hides what follows.
            '<' if matches!(next, Some('!' | '?')) => safe.push_str("< "),
            // Links do the same as numbers, and images can tell who looks at them.
            '/' if shown.ends_with([':', '/']) => {
                safe.truncate(end);
                safe.push('/');
                if safe.ends_with("//") && next.is_some_and(|c| c != '/' && !c.is_whitespace()) {
                    safe.push(' ');
                }
            }
            '.' if next.is_some_and(char::is_alphanumeric) && www(&safe) => safe.push_str(" ."),
            c => safe.push(c),
        }
    }
    safe
}

/// The words of an agent without what GitHub would act on, and at most as many characters as fit in a link with this much room.
pub fn shown(text: &str, mut room: usize) -> String {
    let text = text.trim();
    if text.is_empty() || !text::visible(text) || text::secret(text) {
        return "The agent left no summary that can be shown.".into();
    }
    let lines: Vec<_> = text
        .lines()
        .map(|line| line.trim_start_matches(['#', ' ']))
        .collect();
    let safe = plain(&lines.join("\n"));
    let fits = |c: &char| {
        let length = if c.is_ascii_alphanumeric() {
            1
        } else {
            3 * c.len_utf8()
        };
        let left = room.checked_sub(length);
        room = left.unwrap_or(0);
        left.is_some()
    };
    let short: String = safe.chars().take_while(fits).collect();
    if short.len() < safe.len() {
        short + "…"
    } else {
        safe
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_of_an_agent_are_made_safe() {
        let none = "The agent left no summary that can be shown.";
        for (text, expected) in [
            (
                "Fixed it.\n\n## Tests\nAll pass, @someone\n",
                "Fixed it.\n\nTests\nAll pass, (at)someone",
            ),
            (
                "Closes #12, see ![x](https://example.org) in C#",
                "Closes no. 12, see ![x](https:// example.org) in C#",
            ),
            (
                "Fixes gh-12 on 字-1, a<<!--!-- b",
                "Fixes gh 12 on 字-1, a<< !--!-- b",
            ),
            (
                "&#x40;a &commat;a &#64;a &num;1 GH\\-1 GH&#x2d;1",
                "& #x40;a & commat;a & no. 64;a & num;1 GH 1 GH& #x2d;1",
            ),
            ("a && b &c; d & e;", "a && b & c; d & e;"),
            ("a <?x b <!X c", "a < ?x b < !X c"),
            ("www.a.org", "www .a.org"),
            (
                "[x](//a.org) [x](https:\\/\\/a.org) [x](///a.org) // b/c",
                "[x](// a.org) [x](https:// a.org) [x](/// a.org) // b/c",
            ),
            ("", none),
            ("a\u{200b}b", none),
        ] {
            assert_eq!(answer(text), expected);
        }
        assert_eq!(answer(&"x".repeat(LINK)), "x".repeat(LINK));
        assert_eq!(answer(&"x ".repeat(LINK)), "x ".repeat(LINK / 4) + "…");
        assert_eq!(answer(&"字".repeat(LINK)), "字".repeat(LINK / 9) + "…");
    }
}
