//! Bounded text checks shared by the service, the CLI, and GitHub Actions.
#![forbid(unsafe_code)]

use std::{fs::File, io::Read, path::Path};

use anyhow::{Context, Result, ensure};
use serde_json::Value;

pub fn safe_text(text: &str) -> bool {
    !text.chars().any(|c| {
        (c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
            || matches!(c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
    }) && !["PRIVATE KEY-----", "github_pat_", "ghp_", "ghs_", "gho_", "ghu_", "ghr_"]
        .iter().any(|word| text.contains(word))
}

fn substantive(text: &str) -> bool {
    text.chars().filter(|c| c.is_alphanumeric()).take(4).count() == 4
        && !matches!(
            text.trim().to_ascii_lowercase().as_str(),
            "none" | "todo" | "test" | "tbd"
        )
}

fn visible(mut text: &str) -> String {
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

pub fn check_text(title: &str, body: &str, pr: bool) -> Vec<&'static str> {
    let mut issues = Vec::new();
    if title.chars().count() > 100 || title.contains(['\n', '\r']) || !substantive(&visible(title))
    {
        issues.push("Use a single-line title with 4 to 100 characters");
    }
    let content = visible(body);
    if body.chars().count() > 4000
        || content
            .chars()
            .filter(|c| !c.is_whitespace())
            .take(20)
            .count()
            < 20
        || !substantive(&content)
    {
        issues.push("Use 20 to 4000 characters with meaningful body text");
    }
    if !safe_text(title) || !safe_text(body) {
        issues.push("Remove credentials or hidden control characters");
    }
    if body.matches("://").count() > 10 {
        issues.push("Limit the body to ten links");
    }
    if pr {
        let (mut summary, mut tests) = (false, false);
        let mut section = "";
        for line in content.lines().map(str::trim) {
            match line {
                "## Summary" | "## 变更" => section = "summary",
                "## Tests" | "## 测试" => section = "tests",
                _ if line.starts_with('#') => section = "",
                _ if substantive(line) => {
                    summary |= section == "summary";
                    tests |= section == "tests";
                }
                _ => {}
            }
        }
        if !summary || !tests {
            issues.push("Describe the change under ## Summary and its checks under ## Tests");
        }
    }
    issues
}

pub fn text_fields(item: &Value) -> Result<(&str, &str)> {
    let title = item
        .get("title")
        .and_then(Value::as_str)
        .context("Missing title")?;
    let body = match item.get("body") {
        None | Some(Value::Null) => "",
        Some(v) => v.as_str().context("Invalid body")?,
    };
    Ok((title, body))
}

pub fn check_file(path: &Path) -> Result<()> {
    let mut data = Vec::new();
    File::open(path)?
        .take(1024 * 1024 + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() <= 1024 * 1024, "Event exceeds 1 MiB");
    let payload: Value = serde_json::from_slice(&data)?;
    let pr = payload.get("pull_request");
    let item = pr
        .or_else(|| payload.get("issue"))
        .context("Expected a GitHub issue or PR")?;
    let (title, body) = text_fields(item)?;
    let problems = check_text(title, body, pr.is_some());
    ensure!(problems.is_empty(), "{}", problems.join(", "));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_and_whitespace_cannot_pad_a_submission() {
        for body in [
            "short<!-- hidden text that should not count -->",
            "short                       body",
        ] {
            assert!(!check_text("Fix setup issue", body, false).is_empty());
        }
        assert!(check_text("Fix setup issue", "0123456789 0123456789", false).is_empty());
        for body in [
            "## Summary\nExample change\n## Tests\n<!--\nTests passed\n-->",
            "## Summary\nExample change\n<!--## Tests\nVerified this.",
            &format!(
                "## Summary\nExample change\n## Tests\nVerified this.{}",
                " ".repeat(4000)
            ),
        ] {
            assert!(!check_text("Fix setup issue", body, true).is_empty());
        }
    }
}
