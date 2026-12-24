//! Checks on text from strangers: the issues and pull requests that people open, and the lines that an agent writes.
use std::path::Path;

use anyhow::{Context as _, Result, ensure};
use serde_json::Value;

/// How keys and tokens of some widely used services start.
const CREDENTIALS: [&str; 22] = [
    "github_pat_",
    "ghp_",
    "ghs_",
    "gho_",
    "ghu_",
    "ghr_",
    "sk-proj-",
    "sk-svcacct-",
    "sk-ant-",
    "sk-or-v1-",
    // Google AI Studio only makes keys of the second kind since May 2026.
    "AIzaSy",
    "AQ.Ab",
    "xoxb-",
    "xoxp-",
    "xapp-",
    "glpat-",
    "npm_",
    "pypi-AgE",
    "hf_",
    "sk_live_",
    "rk_live_",
    "ya29.",
];

/// Whether a character is a control character, or one that hides or reorders others.
pub fn hidden(c: char) -> bool {
    (c.is_control() && !matches!(c, '\n' | '\t'))
        || matches!(
            c,
            '\u{00ad}'
                | '\u{034f}'
                | '\u{061c}'
                | '\u{115f}'
                | '\u{1160}'
                | '\u{17b4}'
                | '\u{17b5}'
        )
        || matches!(c, '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}')
        || matches!(c, '\u{3164}' | '\u{fe00}'..='\u{fe0e}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// The first character that a reader cannot see, if there is one.
pub fn unseen(text: &str) -> Option<char> {
    // A return without a new line ends a line for some languages, but not for most readers.
    text.replace("\r\n", "\n").chars().find(|c| hidden(*c))
}

/// Whether a reader sees all of the text.
pub fn visible(text: &str) -> bool {
    unseen(text).is_none()
}

/// The text without what a reader cannot see.
pub fn clean(text: &str) -> String {
    text.chars().filter(|c| !hidden(*c)).collect()
}

/// The words of others as a block of code, so that nothing in them is markup.
pub fn fenced(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max();
    let fence = "`".repeat(longest.unwrap_or(0).max(2) + 1);
    format!("{fence}text\n{}\n{fence}", text.trim_end())
}

/// Writes a number with a comma between each group of three digits.
pub fn grouped(number: u64) -> String {
    let mut text = number.to_string();
    let mut end = text.len();
    while end > 3 {
        end -= 3;
        text.insert(end, ',');
    }
    text
}

/// Whether the text after the start of a token could be the rest of one. Nothing at all, as in the list above, words like those of `hf_hub_download`, and a row of the same letter could not.
fn random(rest: &str) -> bool {
    let next: Vec<char> = rest.chars().take(12).collect();
    let part = |c: &char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    let mixed = |c: &char| c.is_ascii_digit() || c.is_ascii_uppercase();
    let same = |row: &[char]| row.iter().all(|c| Some(c) == row.first());
    next.len() == 12
        && next.iter().all(part)
        && next.iter().any(mixed)
        && !next.windows(6).any(same)
}

/// How something in the text starts that looks like a key or a token, if there is any.
pub fn secret(text: &str) -> Option<&'static str> {
    const PRIVATE: &str = "PRIVATE KEY-----";
    let token = |(at, start): (usize, &str)| {
        let (before, after) = text.split_at(at);
        // Some words end like this, as `highs_and_lows` does, but the n of a new line in a string is none.
        let escape = |end: &&str| before.ends_with(*end);
        let word =
            before.ends_with(char::is_alphanumeric) && !["\\n", "\\r", "\\t"].iter().any(escape);
        !word && after.strip_prefix(start).is_some_and(random)
    };
    let found = |start: &&str| text.match_indices(*start).any(token);
    let known = text.contains(PRIVATE).then_some(PRIVATE);
    known.or_else(|| CREDENTIALS.into_iter().find(found))
}

/// The text with only the start of each word that looks like a key or a token.
pub fn redact(text: &str) -> String {
    let hide = |word: &str| {
        let bare = word.trim_end();
        let space = word.strip_prefix(bare).unwrap_or_default();
        secret(bare).map_or_else(|| word.to_owned(), |start| format!("{start}[...]{space}"))
    };
    text.split_inclusive(char::is_whitespace)
        .map(hide)
        .collect()
}

fn substantive(text: &str) -> bool {
    text.chars().filter(|c| c.is_alphanumeric()).take(4).count() == 4
        && !matches!(
            text.trim().to_ascii_lowercase().as_str(),
            "none" | "todo" | "test" | "tbd"
        )
}

/// Whether an issue or a pull request can have this title.
pub fn title(text: &str) -> bool {
    text.chars().count() <= 100 && !text.contains(['\n', '\r']) && substantive(&shown(text))
}

/// The text without its HTML comments, which GitHub does not show.
fn shown(mut text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    while let Some((before, comment)) = text.split_once("<!--") {
        output.push_str(before);
        let Some((_, after)) = comment.split_once("-->") else {
            return output;
        };
        text = after;
    }
    output.push_str(text);
    output
}

pub fn problems(title: &str, body: &str, pull: bool) -> Vec<&'static str> {
    let mut problems = Vec::new();
    if !self::title(title) {
        problems.push("use a title of one line with 4 to 100 characters");
    }
    let content = shown(body);
    let length = content.chars().filter(|c| !c.is_whitespace()).count();
    if body.chars().count() > 4000 || length < 20 || !substantive(&content) {
        problems.push("use a description of 20 to 4000 characters");
    }
    if !visible(title) || !visible(body) {
        problems.push("remove the hidden characters");
    }
    if secret(title).or_else(|| secret(body)).is_some() {
        problems.push("remove the credentials, and revoke them");
    }
    if body.matches("://").count() > 10 {
        problems.push("use at most ten links");
    }
    if pull
        && !(section(&content, &["## Summary", "## 变更"])
            && section(&content, &["## Tests", "## 测试"]))
    {
        problems
            .push("describe the change under `## Summary` and how you checked it under `## Tests`");
    }
    problems
}

/// Whether a section with one of these headings has content.
fn section(content: &str, headings: &[&str]) -> bool {
    let mut inside = false;
    content.lines().map(str::trim).any(|line| {
        if line.starts_with('#') {
            inside = headings.contains(&line);
            return false;
        }
        inside && substantive(line)
    })
}

/// Checks the issue or pull request of a GitHub event.
pub fn check(event: &Path) -> Result<()> {
    let event: Value = serde_json::from_slice(&std::fs::read(event)?)?;
    let pull = event.get("pull_request");
    let item = pull
        .or_else(|| event.get("issue"))
        .context("the event has no issue or pull request")?;
    // The owner installed the program, and nobody could correct what it writes.
    if item.pointer("/user/type").and_then(Value::as_str) == Some("Bot") {
        return Ok(());
    }
    let field = |name| item.get(name).and_then(Value::as_str).unwrap_or_default();
    let problems = problems(field("title"), field("body"), pull.is_some());
    ensure!(problems.is_empty(), "please {}", problems.join("; "));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &str = "## Summary\nParse empty input\n## Tests\nAdded a case and ran it\n";

    #[test]
    fn digits_are_grouped_in_threes() {
        for (number, text) in [
            (0, "0"),
            (999, "999"),
            (1000, "1,000"),
            (9_000_000, "9,000,000"),
        ] {
            assert_eq!(grouped(number), text);
        }
    }

    #[test]
    fn usual_submissions_pass() {
        for (title, body, pull) in [
            ("Fix setup issue", BODY, true),
            (
                "修复空输入",
                "## 变更\n处理空输入时返回错误信息\n## 测试\n新增用例并运行通过",
                true,
            ),
            (
                "Fix setup issue",
                "It fails on an empty file, see the log",
                false,
            ),
            (
                "Mask ghp_ tokens",
                "Tokens that start with ghp_ or sk-ant- show up in the log",
                false,
            ),
        ] {
            assert_eq!(problems(title, body, pull), Vec::<&str>::new(), "{title}");
        }
    }

    #[test]
    fn empty_hidden_or_risky_text_fails() {
        let long = format!("{BODY}{}", " ".repeat(4000));
        let links = format!("{BODY}{}", "https://example.org ".repeat(11));
        let token = format!("{BODY}ghp_{}", "a1B2".repeat(9));
        for (title, body, part) in [
            ("todo", BODY, "title"),
            ("Fix\nsetup", BODY, "title"),
            (
                "Fix setup",
                "short<!-- text that nobody sees -->",
                "description",
            ),
            (
                "Fix setup",
                "short                         body",
                "description",
            ),
            ("Fix setup", long.as_str(), "description"),
            ("Fix setup", links.as_str(), "links"),
            ("Fix setup", token.as_str(), "credentials"),
            ("Fix \u{202e}setup", BODY, "hidden"),
            (
                "Fix setup",
                "## Summary\nParse empty input\n## Tests\n<!--\nran it\n-->",
                "Tests",
            ),
            (
                "Fix setup",
                "## Summary\nParse empty input\n<!--## Tests\nran it all",
                "Tests",
            ),
            (
                "Fix setup",
                "## Tests\nParse the empty input again",
                "Summary",
            ),
        ] {
            let found = problems(title, body, true).join(" ");
            assert!(found.contains(part), "{title:?} {body:?}: {found}");
        }
        for hidden in [
            "a\u{e0041}b",
            "a\u{e0101}b",
            "a\u{fe01}b",
            "a\u{3164}b",
            "a\u{fff0}b",
            "a\u{1d173}b",
            "// a\rb()",
            "// a\u{2028}b()",
            "a\u{85}b",
        ] {
            assert!(!visible(hidden), "{hidden:?}");
        }
        assert!(visible("\u{26a0}\u{fe0f} a\r\n\tb\n"));
    }

    #[test]
    fn a_token_is_more_than_its_start() {
        let long = "a1B2".repeat(9);
        for (text, start) in [
            (
                format!("-----BEGIN {}", "RSA PRIVATE KEY-----"),
                "PRIVATE KEY-----",
            ),
            (format!("GH_TOKEN=ghp_{long}"), "ghp_"),
            // Tokens of an app have the number of the app first.
            (format!("ghs_123456_{long}"), "ghs_"),
            (format!("key: AQ.Ab8R{long}"), "AQ.Ab"),
            (format!("\"a\\nsk-ant-api03-{long}\""), "sk-ant-"),
        ] {
            assert_eq!(secret(&text), Some(start), "{text}");
        }
        for text in [
            "highs_and_lows_2026 = 1",
            "highs_2026_and_lows = 1",
            "from huggingface_hub import hf_hub_download",
            "npm_config_registry",
            "ghp_xxxxxxxxxxxxxxxxxxxx",
            "sk-ant-api03-XXXXXXXXXXXX",
            "see FAQ.About2026AndLater",
            "ghp_ and more words",
        ] {
            assert_eq!(secret(text), None, "{text}");
        }
    }

    #[test]
    fn events_name_one_item() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("event.json");
        for (event, passes) in [
            (
                serde_json::json!({"issue": {"title": "Fix setup", "body": "It fails on an empty file"}}),
                true,
            ),
            (
                serde_json::json!({"issue": {"title": "Fix setup", "body": null}}),
                false,
            ),
            (
                serde_json::json!({"pull_request": {"title": "Fix setup", "body": BODY}}),
                true,
            ),
            (
                serde_json::json!({"pull_request": {"title": "Fix setup", "body": "It fails on an empty file"}}),
                false,
            ),
            (
                serde_json::json!({"pull_request": {"title": "Bump a from 1 to 2", "body": "", "user": {"type": "Bot"}}}),
                true,
            ),
            (serde_json::json!({"release": {}}), false),
        ] {
            std::fs::write(&path, event.to_string()).unwrap();
            assert_eq!(check(&path).is_ok(), passes, "{event}");
        }
    }
}
