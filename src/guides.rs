//! Shows what a project says about AI, from the texts that it has for people who want to help. A project without rules for agents may still refuse their work, or want to know who used them, and nobody should learn that only after a run.
use std::{fmt::Write as _, path::PathBuf};

use anyhow::Result;
use serde_json::Value;

use crate::text;

/// The names that queries/guides.graphql gives to the texts, and the files that have them, the most telling first. GitHub finds those without a path by itself, and tells the address.
const GUIDES: [(&str, &str, bool); 10] = [
    ("policy", "AI_POLICY.md", true),
    ("policyInGithub", ".github/AI_POLICY.md", true),
    ("policyInDocs", "docs/AI_POLICY.md", true),
    ("contributing", "Guide for contributors", false),
    ("template", "PULL_REQUEST_TEMPLATE.md", true),
    ("templateInGithub", ".github/PULL_REQUEST_TEMPLATE.md", true),
    ("smallTemplate", "pull_request_template.md", true),
    (
        "smallTemplateInGithub",
        ".github/pull_request_template.md",
        true,
    ),
    ("agents", "AGENTS.md", true),
    ("conduct", "Code of conduct", false),
];
/// Words in lower case that hardly come up unless someone talks about AI. The abbreviation itself has to be in capitals, since other languages have a word like it.
const WORDS: [&str; 14] = [
    "agentic",
    "aigc",
    "chatgpt",
    "claude",
    "codex",
    "copilot",
    "gemini",
    "genai",
    "generative",
    "llm",
    "llms",
    "openai",
    "slop",
    "vibe",
];
const PHRASES: [&str; 2] = ["artificial intelligence", "language model"];
/// The most characters from one file, and in one line. Nobody reads more before a run, and GitHub does not wrap the lines of code.
const LONGEST: usize = 5000;
const WIDTH: usize = 100;

#[derive(clap::Args)]
pub struct Options {
    /// The project, as in owner/name
    #[arg(long)]
    project: String,
    /// The answer of GitHub to queries/guides.graphql
    answer: PathBuf,
}

/// Prints the parts about AI. Without an answer, it says so, since a run does not depend on them.
pub fn run(options: &Options) -> Result<()> {
    let answer = std::fs::read(&options.answer)?;
    let answer = serde_json::from_slice(&answer).unwrap_or_default();
    print!("{}", report(&options.project, &answer)?);
    Ok(())
}

fn report(project: &str, answer: &Value) -> Result<String> {
    let mut output = String::from("## What the project says about AI\n\n");
    let Some(guides) = answer
        .pointer("/data/repository")
        .filter(|guides| guides.is_object())
    else {
        writeln!(
            output,
            "GitHub did not show the guides of `{project}`, so read them yourself. Some projects refuse what AI wrote, and others want to know how you used it."
        )?;
        return Ok(output);
    };
    let mut found = String::new();
    for (key, name, path) in GUIDES {
        let field = |field| {
            let text = guides.get(key).and_then(|guide| guide.get(field));
            text.and_then(Value::as_str)
        };
        let Some(guide) = field("text").or_else(|| field("body")) else {
            continue;
        };
        let parts = parts(&text::clean(guide), key);
        if parts.is_empty() {
            continue;
        }
        let address = if path {
            Some(format!("https://github.com/{project}/blob/HEAD/{name}"))
        } else {
            field("url").filter(|url| plain(url)).map(str::to_owned)
        };
        let title = address.map_or_else(|| name.to_owned(), |url| format!("[{name}]({url})"));
        writeln!(found, "\n{title}:\n\n{}", text::fenced(&parts))?;
    }
    if found.is_empty() {
        writeln!(
            output,
            "Donagent found nothing about AI in the guides of `{project}` on GitHub, but the project may say more elsewhere. If you are not sure that it wants such work, ask in the issue first."
        )?;
    } else {
        writeln!(
            output,
            "These parts of the guides of `{project}` mention AI. Read them before the run uses your key, since they apply to you and to what you open there.\n{}",
            found.trim_end()
        )?;
    }
    Ok(output)
}

/// Whether an address leads to GitHub and has nothing that could end a link.
fn plain(url: &str) -> bool {
    let usual = |c: char| c.is_ascii_alphanumeric() || "/._-%".contains(c);
    url.strip_prefix("https://github.com/")
        .is_some_and(|path| path.chars().all(usual))
}

/// A heading, which has a level, a paragraph, or an item of a list.
struct Block {
    level: Option<usize>,
    text: String,
}

/// Whether a line starts an item of a list, or gives the address for a name.
fn item(line: &str) -> bool {
    let mark = line.split_whitespace().next().unwrap_or_default();
    let number = mark.strip_suffix(['.', ')']).unwrap_or_default();
    matches!(mark, "-" | "*" | "+")
        || (!number.is_empty() && number.chars().all(|c| c.is_ascii_digit()))
        || (line.starts_with('[') && line.contains("]: "))
}

/// Splits Markdown or reStructuredText, whose authors often end lines within a sentence.
fn blocks(guide: &str) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    let (mut open, mut code) = (false, false);
    for line in guide.lines() {
        let line = line
            .trim_start_matches(|c: char| c == '>' || c.is_whitespace())
            .trim_end();
        let fence = line.starts_with("```") || line.starts_with("~~~");
        code ^= fence;
        if line.is_empty() || fence {
            open = false;
            continue;
        }
        let first = line.chars().next().unwrap_or_default();
        let ruler = "=-~^*#".contains(first) && line.chars().all(|c| c == first);
        if ruler && !code && line.len() > 2 {
            // Such a line below a title makes a heading of it.
            if let (true, Some(title)) = (open, blocks.last_mut()) {
                title.level = Some(if first == '=' { 1 } else { 2 });
            }
            open = false;
            continue;
        }
        let level = line.chars().take_while(|c| *c == '#').count();
        let heading = !code && level > 0 && line.chars().nth(level) == Some(' ');
        match blocks.last_mut() {
            Some(block) if open && !heading && !item(line) => {
                block.text.push(' ');
                block.text.push_str(line);
            }
            _ => blocks.push(Block {
                level: heading.then_some(level),
                text: line.to_owned(),
            }),
        }
        open = !heading;
    }
    blocks
}

fn about_ai(text: &str) -> bool {
    let words = |text: &str, known: &[&str]| {
        text.split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| known.contains(&word))
    };
    let lower = text.to_lowercase();
    words(text, &["AI"])
        || words(&lower, &WORDS)
        || PHRASES.iter().any(|phrase| lower.contains(phrase))
}

/// The parts of a guide that mention AI, with all that is below such a heading, and the list after such a line. Dots stand for the rest.
fn parts(guide: &str, key: &str) -> String {
    let mut output = String::new();
    let mut left = LONGEST;
    // The heading above, if all below it counts. The title of a file does not say what each part is about, except for a policy on AI, and most headings for agents are about code.
    let mut section = key.starts_with("policy").then_some(0);
    let rules = |heading: &str| {
        let heading = heading.to_lowercase();
        key != "agents" || heading.contains("policy") || heading.contains("disclos")
    };
    let (mut titled, mut list, mut gap) = (false, false, false);
    for block in blocks(guide) {
        let mention = about_ai(&block.text);
        if let Some(level) = block.level {
            if section.is_some_and(|above| level <= above) {
                section = None;
            }
            if section.is_none() && mention && titled && rules(&block.text) {
                section = Some(level);
            }
            titled = true;
        }
        let item = item(&block.text);
        if section.is_none() && !mention && !(list && item) {
            list &= item;
            gap = true;
            continue;
        }
        if gap && !output.is_empty() {
            output.push_str("[...]\n\n");
        }
        gap = false;
        let introduces = block.text.trim_end_matches(['*', '_']).ends_with(':');
        list = (list && item) || (mention && introduces);
        let mut whole = true;
        let words = block.text.split_whitespace().take_while(|word| {
            let rest = left.checked_sub(word.chars().count() + 1);
            whole = rest.is_some();
            left = rest.unwrap_or_default();
            whole
        });
        output.push_str(&wrap(words));
        output.push_str("\n\n");
        if !whole {
            gap = true;
            break;
        }
    }
    if gap && !output.is_empty() {
        output.push_str("[...]");
    }
    output.trim_end().to_owned()
}

/// Ends a line before a word that would make it too long.
fn wrap<'a>(words: impl Iterator<Item = &'a str>) -> String {
    let mut output = String::new();
    let mut width = 0;
    for word in words {
        let length = word.chars().count();
        if width > 0 {
            let fits = width + length < WIDTH;
            output.push(if fits { ' ' } else { '\n' });
            width = if fits { width + 1 } else { 0 };
        }
        output.push_str(word);
        width += length;
    }
    output
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_words_about_ai_count() {
        for text in [
            "No AI, please",
            "Is it AI-generated?",
            "使用AI生成的代码",
            "an LLM wrote it",
            "ChatGPT and Copilot",
            "vibe-coded slop",
            "a large language model",
        ] {
            assert!(about_ai(text), "{text}");
        }
        for text in [
            "J'ai dit",
            "the MAIN branch",
            "maintain it by email",
            "ALLMAN style",
            "models of the language",
        ] {
            assert!(!about_ai(text), "{text}");
        }
    }

    #[test]
    fn a_guide_shows_what_has_to_do_with_ai() {
        let guide = "# Contributing with AI or without\n\nRun the tests.\n\nUse of an\nLLM is fine.\n\n\
            - Use tabs.\n- Name the\n  AI tools.\n\n\
            ## Commits\n\nSign them.\n\nAI agents **must not**:\n\n* push\n* merge\n\nBe kind.\n\n\
            ## AI policy\n\nTell us about it.\n\n```sh\n# no heading\n```\n\n### Limits\n\nNo pictures.\n\n\
            ## Tests\n\nRun them all.\n\n[AI]: https://example.org/ai\n[tests]: https://example.org/tests\n";
        let expected = "# Contributing with AI or without\n\n[...]\n\nUse of an LLM is fine.\n\n\
            [...]\n\n- Name the AI tools.\n\n\
            [...]\n\nAI agents **must not**:\n\n* push\n\n* merge\n\n\
            [...]\n\n## AI policy\n\nTell us about it.\n\n# no heading\n\n### Limits\n\nNo pictures.\n\n\
            [...]\n\n[AI]: https://example.org/ai\n\n[...]";
        assert_eq!(parts(guide, "contributing"), expected);
        // Projects in Python often use the other syntax, and some of these headings are for code.
        let other = "=====\nHelp\n=====\n\nHello.\n\nAI tools\n--------\n\nAsk first.\n\nStyle\n-----\n\nTabs.\n";
        let expected = "AI tools\n\nAsk first.\n\n[...]";
        assert_eq!(parts(other, "contributing"), expected);
        assert_eq!(parts(other, "agents"), "AI tools\n\n[...]");
        let agents = "# Agents\n\n## AI Policy\n\nAsk first.\n";
        assert_eq!(parts(agents, "agents"), "## AI Policy\n\nAsk first.");
        assert_eq!(parts("# Help\n\nRun the tests.\n", "contributing"), "");
    }

    #[test]
    fn a_policy_counts_as_a_whole_up_to_a_limit() {
        let policy = "# Policy\n\nWe want people.\n\n# More\n\nAsk first.\n";
        assert_eq!(parts(policy, "policy"), policy.trim_end());
        let long = "word ".repeat(LONGEST);
        let text = parts(&format!("Start.\n\n{long}\n\nThe end."), "policy");
        assert!(text.starts_with("Start.\n\nword word") && text.ends_with("word\n\n[...]"));
        assert!(text.len() <= LONGEST + 20, "{}", text.len());
        assert!(text.lines().all(|line| line.len() <= WIDTH));
    }

    #[test]
    fn nothing_in_a_guide_is_markup() {
        let guide = "Our AI\u{202e} rules: ```` ![x](https://example.org/x) ````\n<!-- bye -->";
        for (url, start) in [
            (
                "https://github.com/o/r/blob/main/docs/a%20b.md",
                "[Guide for contributors](https://github.com/o/r/blob/main/docs/a%20b.md):",
            ),
            (
                "https://github.com/o/r/blob/x)[y](https://example.org/a.md",
                "Guide for contributors:",
            ),
            ("https://example.org/a.md", "Guide for contributors:"),
        ] {
            let guides =
                json!({"contributing": {"url": url, "body": guide}, "conduct": null, "policy": {}});
            let text = report("o/r", &json!({"data": {"repository": guides}})).unwrap();
            let (_, shown) = text.split_once("open there.\n\n").unwrap();
            assert!(shown.starts_with(start), "{shown}");
            let code = "`````text\nOur AI rules: ```` ![x](https://example.org/x) ```` <!-- bye -->\n`````";
            assert!(shown.ends_with(&format!("\n\n{code}\n")), "{shown}");
        }
    }

    #[test]
    fn people_learn_when_there_is_nothing_to_show() {
        let guides = json!({"contributing": {"url": "https://github.com/o/r", "body": "Hello"}});
        for (answer, part) in [
            (json!({"data": {"repository": guides}}), "found nothing"),
            (json!({"data": {"repository": null}}), "did not show"),
            (Value::Null, "did not show"),
        ] {
            let text = report("o/r", &answer).unwrap();
            assert!(text.contains(part) && text.contains("`o/r`"), "{text}");
        }
    }
}
