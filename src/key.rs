//! Reads a key, and says why a provider may refuse it without showing any part of it, as others may read the log.
use std::io::{Read, stdin};

use anyhow::{Context as _, Result, ensure};
use serde_json::Value;

use crate::provider::Provider;

/// The words of providers that may reach a log. Any other could be a part of the key, or name an account or a person.
const PLAIN: &str = "a access account add allowed an and api are as at auth authentication authorization authorized balance be bearer been billing can cannot check claude code consumer credential credentials credit credits current currently denied details disabled does enabled exceeded existing expired for found has have header in incorrect insufficient invalid is it key limit low missing model more must new no not oauth obtain of on only or organization other pass permission plan please project provided quota reached reason refresh renew requests revoked supported suspended the this to token too total usage use used user valid verified with x-api-key you your";

/// Reads a key that may have been copied from a terminal, where a long one takes more than one line.
pub fn read(source: impl Read) -> Result<String> {
    let mut text = String::new();
    source.take(4096).read_to_string(&mut text)?;
    let key: String = text.lines().map(str::trim).collect();
    ensure!(
        !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_graphic()),
        "the secret is empty or holds more than a key"
    );
    Ok(key)
}

/// Fails if there is no key, before a run prepares anything for it.
pub fn check(provider: Provider) -> Result<()> {
    let name = provider.name();
    let key =
        read(stdin()).with_context(|| format!("the environment donagent has no key for {name}"))?;
    if let Some(start) = provider.start().filter(|start| !key.starts_with(start)) {
        println!(
            "::warning::The key for {name} does not start with {start}, as they do for this provider."
        );
    }
    Ok(())
}

/// Repeats the plain words of the reason in a reply, and compares the key with others of its provider.
pub fn refused(provider: Provider, key: &str, reply: &str) -> String {
    let reply = serde_json::from_str::<Value>(reply).unwrap_or_default();
    let reason = reply.pointer("/error/message").and_then(Value::as_str);
    let plain = |word: &str| {
        let word = word.trim_matches([',', '.', ':', ';', '\'', '(', ')']);
        PLAIN
            .split(' ')
            .any(|known| word.eq_ignore_ascii_case(known))
    };
    let words = reason.unwrap_or("no reason").split_whitespace().take(50);
    let words = words.map(|word| if plain(word) { word } else { "[...]" });
    let look = provider.start().map(|start| {
        let does = if key.starts_with(start) {
            "starts"
        } else {
            "does not start"
        };
        format!(" and {does} with {start}, as they do for this provider")
    });
    format!(
        "it says: {}\nthe key in the secret has {} characters{}",
        words.collect::<Vec<_>>().join(" "),
        key.len(),
        look.unwrap_or_default()
    )
}

/// Whether a word is the number of an account, or the address of a person.
fn names(word: &str) -> bool {
    let starts = ["acct_", "org-", "org_", "proj_", "user-", "user_"];
    let after = starts.iter().find_map(|start| word.strip_prefix(start));
    let number = after.is_some_and(|rest| {
        rest.len() >= 16 || rest.len() >= 6 && rest.contains(|c: char| c.is_ascii_digit())
    });
    let lengths = word.split('-').map(str::len);
    let hex = |c: char| c.is_ascii_hexdigit() || c == '-';
    let uuid = lengths.eq([8, 4, 4, 4, 12]) && word.chars().all(hex);
    number || uuid || word.contains('@')
}

/// Hides whose account it is in what a provider says, since an agent can repeat that where others read it.
pub fn nameless(text: &str) -> String {
    let end = |c: char| !(c.is_ascii_alphanumeric() || "-_.@+".contains(c));
    let hide = |part: &str| {
        let word = part.trim_end_matches(end);
        let rest = part.get(word.len()..).unwrap_or_default();
        // No count of tokens is as long as the number of a project.
        if word.len() >= 10 && word.bytes().all(|byte| byte.is_ascii_digit()) {
            format!("0{rest}")
        } else if names(word.trim_end_matches('.')) {
            format!("[...]{rest}")
        } else {
            part.to_owned()
        }
    };
    text.split_inclusive(end).map(hide).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_key_may_come_in_lines_but_not_among_words() {
        assert_eq!(
            read(&b" sk-ant-\r\n  oat01\n\n"[..]).unwrap(),
            "sk-ant-oat01"
        );
        for text in ["", " \n", "key: sk-ant", "sk-\u{e9}"] {
            assert!(read(text.as_bytes()).is_err(), "{text}");
        }
    }

    #[test]
    fn an_error_does_not_tell_whose_account_it_is() {
        for (text, expected) in [
            (
                "Rate limit reached for gpt-6 in organization org-a1B2c3D4e5F6 on tokens per min (TPM): Limit 30000, Used 29000.",
                "Rate limit reached for gpt-6 in organization [...] on tokens per min (TPM): Limit 30000, Used 29000.",
            ),
            (
                "your organization's rate limit (org: 0f8fad5b-d9cb-469f-a165-70867728950e, model: claude-opus-5-6)",
                "your organization's rate limit (org: [...], model: claude-opus-5-6)",
            ),
            (
                r#"{"code":429,"user_id":"user_2abcDEF9","consumer":"projects/123456789012","at":1798133183}"#,
                r#"{"code":429,"user_id":"[...]","consumer":"projects/0","at":0}"#,
            ),
            ("ask someone@example.org.", "ask [...]"),
            (
                "prompt is too long: 213000 tokens > 200000 maximum, see user-provided org-level",
                "prompt is too long: 213000 tokens > 200000 maximum, see user-provided org-level",
            ),
        ] {
            assert_eq!(nameless(text), expected);
        }
    }

    #[test]
    fn a_refusal_says_why_but_shows_no_secrets() {
        let reply = |message: &str| json!({"error": {"message": message}}).to_string();
        for (provider, key, text, reason, look) in [
            (
                Provider::Subscription,
                "sk-ant-oat01-x",
                reply("OAuth token has expired."),
                "it says: OAuth token has expired.",
                "has 14 characters and starts with sk-ant-oat,",
            ),
            (
                Provider::Subscription,
                "sk-ant-api03-x",
                reply("Invalid bearer token"),
                "it says: Invalid bearer token",
                "does not start with sk-ant-oat,",
            ),
            (
                Provider::OpenAi,
                "sk-x",
                reply(
                    "Incorrect API key provided: sk-proj-****abcd. Check https://example.org for Someone in org-abcd (Acme).",
                ),
                "it says: Incorrect API key provided: [...] Check [...] for [...] in [...] [...]",
                "starts with sk-,",
            ),
            (
                Provider::Anthropic,
                "sk-ant-api03-x",
                reply("invalid x-api-key"),
                "it says: invalid x-api-key",
                "starts with sk-ant-api,",
            ),
            (
                Provider::Gemini,
                "AB-123",
                "<html>".into(),
                "it says: no reason",
                "has 6 characters",
            ),
        ] {
            let said = refused(provider, key, &text);
            let (first, second) = said.split_once('\n').unwrap();
            assert_eq!(first, reason);
            assert!(second.contains(look) && !said.contains(key), "{said}");
        }
    }
}
