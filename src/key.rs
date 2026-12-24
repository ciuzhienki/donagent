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
