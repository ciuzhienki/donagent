//! Makes the words of an agent safe to show on GitHub, which acts on some of them and hides others.
use crate::{text, verify::quote};

/// The most characters for the words of the agent in the link that opens the pull request. GitHub refuses links of about 7000, and the check of a description more than 4000 without the encoding.
const LINK: usize = 3600;

/// The names of languages that may follow the start of a block of code, where they only choose colors. GitHub draws what some others hold, such as `mermaid`, and shows no further word there.
const LANGUAGES: &str = "bash c console cpp css diff go html java javascript js json kotlin php python rs ruby rust sh shell sql swift text toml ts tsx txt typescript xml yaml yml";

/// The most files to name that a change leaves out.
const NAMES: usize = 10;

/// The start of the line in which an agent names its change.
const NAME: &str = "Title: ";

/// The name that an agent gives its change in one of the first lines, if it is fit for a title, and its other words.
pub fn named(text: &str) -> (Option<String>, String) {
    let marks = ['#', '*', '`', '"', ' ', '\t'];
    let name = |line: &str| {
        let name = line.trim_start_matches(marks).strip_prefix(NAME.trim())?;
        // Some agents put the word before it, or all of it, in bold.
        let name = name.trim_start_matches("**").trim();
        let name = name.trim_matches(|c| c == '*' || c == '"').trim();
        text::title(name).then(|| name.to_owned())
    };
    let mut lines: Vec<_> = text.lines().collect();
    let mut first = lines.iter().take(5).enumerate();
    let found = first.find_map(|(at, line)| Some((at, name(line)?)));
    let Some((at, name)) = found else {
        return (None, text.to_owned());
    };
    lines.remove(at);
    (Some(name), lines.join("\n").trim().to_owned())
}

/// The words of the agent, fit for the description of a pull request that a person reads and opens, and the files that are left out of its change. They start with a line for the name of the change only if the agent gave it one that is fit.
pub fn answer(text: &str, left: &[String]) -> String {
    let (name, text) = named(&text::clean(text));
    let name = name.map(|name| plain(&name));
    let name = name.filter(|name| text::title(name) && text::secret(name).is_none());
    let words = summary(&text, left);
    match name {
        Some(name) => format!("{NAME}{name}\n\n{words}"),
        // The script that publishes the change takes any such line for a fit name.
        None => words.trim_start_matches(NAME).to_owned(),
    }
}

fn summary(text: &str, left: &[String]) -> String {
    let mut names = Vec::new();
    let mut room = LINK / 2;
    for name in left.iter().take(NAMES).map(|name| quote(name)) {
        let Some(rest) = room.checked_sub(size(&name)) else {
            break;
        };
        room = rest;
        names.push(name);
    }
    if names.is_empty() {
        return shown(text, LINK);
    }
    let more = left.len() - names.len();
    if more > 0 {
        names.push(format!("{more} more"));
    }
    let note = format!(
        "\n\nThe agent changed other files too, which this leaves as they were: {}. Agents may only change text, and only where the project allows it.",
        names.join(", ")
    );
    shown(text, LINK.saturating_sub(size(&note))) + &note
}

/// The characters that a text takes in a link.
fn size(text: &str) -> usize {
    text.chars().map(length).sum()
}

/// The characters that a sign takes in a link.
fn length(c: char) -> usize {
    if c.is_ascii_alphanumeric() {
        1
    } else {
        3 * c.len_utf8()
    }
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

/// Whether the signs around code pair up on each line in the one way in which GitHub reads them too. Then nothing between two of them is markup.
fn paired(text: &str) -> bool {
    let plain = |line: &str| {
        let signs = line.matches('`').count();
        signs == 0 || signs.is_multiple_of(2) && !line.contains('|')
    };
    !text.contains("``") && !text.contains("\\`") && text.lines().all(plain)
}

/// Whether a formula could start after a dollar sign, if this text follows it. A formula can hide words, and ends with such a sign in the same paragraph.
fn formula(rest: &str) -> bool {
    let end = rest.find('$').and_then(|end| rest.get(..end));
    !rest.starts_with([' ', '\t', '\n']) && end.is_some_and(|words| !words.contains("\n\n"))
}

/// Breaks what GitHub would act on or hide. Its own signs for others, such as `&#64;` and `\-`, must not bring any of that back.
fn plain(text: &str) -> String {
    let mut safe = String::with_capacity(text.len());
    let paired = paired(text);
    // Whether this is inside of code.
    let mut code = false;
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
            // These signs call people, and link or close issues, as in `@someone`, `#12`, and `GH-12`. A message of a commit can repeat them without the signs around code, and calls nobody.
            '@' if !code => safe.push_str("(at)"),
            '#' if number => safe.push_str("no. "),
            '-' if number && start.is_some_and(|start| start.eq_ignore_ascii_case("gh")) => {
                safe.truncate(end);
                safe.push(' ');
            }
            '&' if entity(rest) => safe.push_str("& "),
            // A tag can hide words, and a comment, a declaration, or an instruction what follows.
            '<' if !code
                && next
                    .is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?')) =>
            {
                safe.push_str("< ");
            }
            // So can the title of a link, an image, and a note that nothing leads to.
            ']' if !code && matches!(next, Some('(' | ':')) => safe.push_str("] "),
            '$' if !code && formula(rest) => safe.push_str("$ "),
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
        code ^= paired && c == '`';
    }
    safe
}

/// Finds where the text after the start of a block of code has to move to the next line, because GitHub would not show all of it.
fn note(line: &str) -> Option<usize> {
    let start = ["```", "~~~"].iter().filter_map(|sign| line.find(sign));
    let rest = line.get(start.min()?..)?;
    let note = rest.trim_start_matches(rest.chars().next()?);
    let known = LANGUAGES.split(' ').any(|known| known == note.trim());
    // With one more sign, this is code within a line.
    let within = rest.starts_with('`') && note.contains('`');
    (!known && !within && !note.trim().is_empty()).then(|| line.len() - note.len())
}

/// The number of cells in a row of a table.
fn cells(row: &str) -> usize {
    let row = row.trim_matches([' ', '\t', '>']);
    let row = row.strip_prefix('|').unwrap_or(row);
    row.strip_suffix('|').unwrap_or(row).matches('|').count() + 1
}

/// Whether a line sets the columns of a table.
fn columns(line: &str) -> bool {
    let known = line.chars().all(|c| "|:- \t>".contains(c));
    known && line.contains('-') && line.contains(['|', ':'])
}

/// Changes the lines of which GitHub would hide a part, or which would look like a heading of the page around them.
fn lines(text: &str) -> String {
    let mut safe = Vec::new();
    let mut rest = text.lines();
    while let Some(line) = rest.next() {
        let mut rows = rest.clone().take_while(|row| !row.trim().is_empty());
        // A row can have more cells than the table has columns, and nobody would see them.
        if columns(line) && rows.any(|row| cells(row) > cells(line)) {
            safe.push("");
        }
        let bare = line.trim_start();
        let line = if bare.starts_with('#') {
            bare.trim_start_matches(['#', ' '])
        } else {
            line
        };
        if let Some((start, note)) = note(line).and_then(|at| line.split_at_checked(at)) {
            safe.extend([start, note]);
        } else {
            safe.push(line);
        }
    }
    safe.join("\n")
}

/// The words of an agent without what GitHub would act on, and at most as many characters as fit in a link with this much room.
pub fn shown(text: &str, mut room: usize) -> String {
    let text = text::clean(text);
    let text = text.trim();
    // Few characters take no room, so the rest would hardly fit.
    let start: String = text.chars().take(2 * room).collect();
    // A review can quote what someone should not have added.
    let known = text::redact(&start);
    if text.is_empty() || text::secret(&known).is_some() {
        return "The agent left no summary that can be shown.".into();
    }
    let safe = plain(&lines(&known));
    let fits = |c: &char| {
        let left = room.checked_sub(length(*c));
        room = left.unwrap_or(0);
        left.is_some()
    };
    let short: String = safe.chars().take_while(fits).collect();
    if short.len() == safe.len() && start.len() == text.len() {
        return safe;
    }
    // What was code stays code, although its end is gone.
    let whole = short.matches('`').count().is_multiple_of(2);
    let end = if whole { "…" } else { "…`" };
    short + end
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
                "Closes no. 12, see ![x] (https:// example.org) in C#",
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
                "[x] (// a.org) [x] (https:// a.org) [x] (/// a.org) // b/c",
            ),
            ("", none),
            ("a\u{200b}b", "ab"),
            (
                "Line 2 adds\n`ghp_a1B2c3D4e5F6g7H8` and more",
                "Line 2 adds\nghp_[...] and more",
            ),
            ("-----BEGIN PRIVATE KEY-----\na1B2", none),
        ] {
            assert_eq!(answer(text, &[]), expected);
        }
        assert_eq!(answer(&"x".repeat(LINK), &[]), "x".repeat(LINK));
        assert_eq!(answer(&"x ".repeat(LINK), &[]), "x ".repeat(LINK / 4) + "…");
        assert_eq!(answer(&"字".repeat(LINK), &[]), "字".repeat(LINK / 9) + "…");
        assert_eq!(answer(&"#".repeat(3 * LINK), &[]), "…");
        // Without its end, a name in code would call someone.
        let code = format!("`{}`", "@a ".repeat(LINK / 5));
        assert!(answer(&code, &[]).ends_with(" @a…`"));
    }

    #[test]
    fn an_agent_can_name_its_change() {
        for (text, expected) in [
            ("Title: Parse empty input\n\nDone.", "Parse empty input"),
            ("**Title:** Parse `a`\nDone.", "Parse `a`"),
            (
                "Done:\n\n## Title: **Parse empty input**\n\nDone.",
                "Parse empty input",
            ),
            (
                "Title: Fix #12 for @a\u{200b}b\n\nDone.",
                "Fix no. 12 for (at)ab",
            ),
            ("**Title: \"Parse it\"**\n\nDone.", "Parse it"),
        ] {
            let text = answer(text, &["a.lock".into()]);
            let (name, words) = named(&text);
            assert_eq!(name.as_deref(), Some(expected));
            assert!(
                text.starts_with(&format!("Title: {expected}\n\nDone")),
                "{text}"
            );
            assert!(
                words.contains("Done") && words.contains("`a.lock`"),
                "{words}"
            );
            // Submit gets these words back.
            assert_eq!(answer(&text, &[]), text);
        }
        let none = "The agent left no summary that can be shown.";
        assert_eq!(
            answer("Title: Parse it", &[]),
            format!("Title: Parse it\n\n{none}")
        );
        for text in [
            "Done.".into(),
            "Title: x\n\nDone.".into(),
            format!("Title: {}\n\nDone.", "x".repeat(101)),
            format!("Title: Use ghp_{}\n\nDone.", "a1B2".repeat(9)),
            "# Title: x\n\nDone.".into(),
            "Title: <!-- Parse it -->\nTitle: x\n\nDone.".into(),
            "The new\nfield\nhas\nthis\nform:\nTitle: Parse it".into(),
        ] {
            let words = answer(&text, &[]);
            assert_eq!(named(&words).0, None, "{text}");
            assert!(!words.starts_with("Title:"), "{words}");
        }
    }

    #[test]
    fn people_see_what_a_change_leaves_out() {
        let names = |count: usize| -> Vec<String> {
            (0..count).map(|number| format!("{number}/@a")).collect()
        };
        let text = answer("Fixed it.", &["a`b\u{200b}.lock".into(), "[x](y)".into()]);
        let start = "Fixed it.\n\nThe agent changed other files too, which this leaves as they were: `a b\u{fffd}.lock`, `[x](y)`. Agents";
        assert!(text.starts_with(start), "{text}");
        assert!(answer("", &names(10)).contains(", `9/@a`. Agents"));
        assert!(answer("", &names(12)).contains(", `9/@a`, 2 more. Agents"));
        // A link still has room for both.
        for left in [names(12), vec!["\u{1f600}".repeat(200); 9]] {
            let text = answer(&"x".repeat(LINK), &left);
            assert!((LINK - 9..=LINK + 9).contains(&size(&text)), "{text}");
            assert!(text.starts_with("xxx") && text.contains(" more. Agents"));
        }
        // Words that Submit gets back do not change.
        assert_eq!(answer(&text, &[]), text);
    }

    #[test]
    fn nothing_that_an_agent_writes_is_hidden() {
        for (text, expected) in [
            ("a <b title=\"x\">c</b>", "a < b title=\"x\">c< /b>"),
            ("[x]: a 'b'\n\n[^1]: c", "[x] : a 'b'\n\n[^1] : c"),
            ("```mermaid\n%% x\n```", "```\nmermaid\n%% x\n```"),
            ("> ~~~~ text x\n> a", "> ~~~~\n text x\n> a"),
            ("```rust\nlet a;\n```", "```rust\nlet a;\n```"),
            ("a ```x``` b", "a ```x``` b"),
            ("a $\\phantom{x}$ b", "a $ \\phantom{x}$ b"),
            ("$$x$$, $`x`$, $5%x$.", "$ $ x$ $ , $ `x`$ , $ 5%x$."),
            ("$\u{a0}x$ and $A", "$ \u{a0}x$ and $A"),
            ("$1 is less\n\nthan $2", "$1 is less\n\nthan $2"),
            ("| a |\n| - |\n| b | c |", "| a |\n\n| - |\n| b | c |"),
            (
                "| a |\n| - |\n| b |\n\nc | d",
                "| a |\n| - |\n| b |\n\nc | d",
            ),
            ("- a\n  - b\n    # c", "- a\n  - b\nc"),
            // Between the signs for code, all of this is only text.
            (
                "`Vec<T>` `a[0](b)` `@x/y` `$A` `^b$` `[c]: d` <e>",
                "`Vec<T>` `a[0](b)` `@x/y` `$A` `^b$` `[c]: d` < e>",
            ),
            // But not if GitHub could see other pairs of them.
            ("`<a>` `", "`< a>` `"),
            ("a ` b\nc `<a>` d `", "a ` b\nc `< a>` d `"),
            ("\\`<a>`", "\\`< a>`"),
            ("| `a | <a>` |", "| `a | < a>` |"),
        ] {
            assert_eq!(answer(text, &[]), expected);
        }
    }
}
