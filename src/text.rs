//! Checks on text from strangers: the issues and pull requests that people open, and the lines that an agent writes.
use std::path::Path;

use anyhow::{Context as _, Result, ensure};
use serde_json::Value;

const CREDENTIALS: [&str; 14] = [
    "PRIVATE KEY-----",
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
    "AIzaSy",
    "xoxb-",
    "glpat-",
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

/// Whether a reader sees all of the text.
pub fn visible(text: &str) -> bool {
    // A return without a new line ends a line for some languages, but not for most readers.
    !text.replace("\r\n", "\n").chars().any(hidden)
}

/// The text without what a reader cannot see.
pub fn clean(text: &str) -> String {
    text.chars().filter(|c| !hidden(*c)).collect()
}

/// Whether some of the text starts like a key or a token.
pub fn secret(text: &str) -> bool {
    CREDENTIALS.iter().any(|start| {
        text.match_indices(start).any(|(at, _)| {
            let after = at + start.len();
            // The name of a prefix alone, as in this list, is not a credential.
            *start == "PRIVATE KEY-----"
                || text.get(after..).is_some_and(|rest| {
                    rest.chars()
                        .take(12)
                        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
                        .count()
                        == 12
                })
        })
    })
}

fn substantive(text: &str) -> bool {
    text.chars().filter(|c| c.is_alphanumeric()).take(4).count() == 4
        && !matches!(
            text.trim().to_ascii_lowercase().as_str(),
            "none" | "todo" | "test" | "tbd"
        )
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
    if title.chars().count() > 100 || title.contains(['\n', '\r']) || !substantive(&shown(title)) {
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
    if secret(title) || secret(body) {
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
        assert!(secret("-----BEGIN PRIVATE KEY-----"));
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
