//! Exact names, prefixes and numeric minimum versions for a single model family.
use anyhow::{Result, ensure};

/// The name of a model without what OpenRouter changes: it puts the maker in front, and writes `5.6` where Anthropic writes `5-6`. The makers here are those of the agents, whose names nobody else can use there.
fn common(model: &str) -> String {
    let name = [
        ("anthropic/", "claude-"),
        ("google/", "gemini-"),
        ("openai/", "gpt-"),
    ]
    .iter()
    .find_map(|(maker, family)| model.strip_prefix(maker).filter(|s| s.starts_with(family)));
    name.unwrap_or(model).replace('.', "-")
}

/// Only a standalone major or major and minor can vary. Do not order dates, aliases, or a model maker.
fn version(model: &str) -> Option<(&str, (u16, u16), &str)> {
    let number = |s: &str| {
        (s.len() <= 3
            && (s.len() == 1 || !s.starts_with('0'))
            && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse::<u16>().ok())
        .flatten()
    };
    let name = model.rsplit('/').next()?;
    let start = name.split('-').position(|s| number(s).is_some())?;
    if start == 0 {
        return None;
    }
    let tail = name.splitn(start + 1, '-').last()?;
    let family = model.strip_suffix(tail)?;
    let mut words = tail.splitn(3, '-');
    let major = number(words.next()?)?;
    let rest = tail.split_once('-').map_or("", |(_, rest)| rest);
    let (minor, variant) = match words.next().and_then(number) {
        Some(minor) => (minor, words.next().unwrap_or("")),
        None => (0, rest),
    };
    if name.ends_with('-')
        || name.contains("--")
        || variant
            .split('-')
            .any(|s| s.starts_with(|c: char| c.is_ascii_digit()))
    {
        return None;
    }
    Some((family, (major, minor), variant))
}

pub(super) fn validate(patterns: Vec<&str>) -> Result<()> {
    for pattern in patterns.into_iter().filter(|p| p.contains('+')) {
        ensure!(
            pattern.strip_suffix('+').is_some_and(|name| name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._/".contains(&b))
                && version(&common(name)).is_some()),
            "invalid minimum model version {pattern}, use a name like claude-opus-5-6+"
        );
    }
    Ok(())
}

pub(super) fn matches(patterns: &[String], model: &str) -> bool {
    let model = common(model);
    patterns.iter().any(|rule| {
        let rule = common(rule);
        if let Some(floor) = rule.strip_suffix('+') {
            return matches!((version(floor), version(&model)),
                (Some((family, min, variant)), Some((other, actual, suffix)))
                if family == other && variant == suffix && actual >= min);
        }
        rule.strip_suffix('*')
            .map_or(rule == model, |start| model.starts_with(start))
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::{policy, simple};

    #[test]
    fn minimum_versions_keep_the_family_and_variant() {
        let mut policy = policy();
        policy.models = vec!["claude-opus-5-6+".into(), "gpt-6.3-astra+".into()];
        policy.simple = Some(simple("easy"));
        policy.simple.as_mut().unwrap().models = vec!["gemini-4-argon+".into()];
        policy.validate().unwrap();
        for model in [
            "claude-opus-5-6",
            "anthropic/claude-opus-5.10",
            "claude-opus-6",
            "openai/gpt-6.10-astra",
            "gpt-7-astra",
        ] {
            assert!(policy.allows_model(model, false), "{model}");
        }
        for model in [
            "claude-opus-5-5",
            "claude-opus-5",
            "claude-sonnet-9-1",
            "someone/claude-opus-7",
            "google/claude-opus-6",
            "openai/claude-opus-6",
            "claude-opus-6-mini",
            "claude-opus-6:free",
            "claude-opus-latest",
            "claude-opus-20261229",
            "claude-opus-5-20261229",
            "claude-opus-6-0-1",
            "gpt-6.2-astra",
            "gpt-7-sol",
            "gpt-7-astra-mini",
            "gemini-5-argon",
        ] {
            assert!(!policy.allows_model(model, false), "{model}");
        }
        assert!(policy.allows_model("gemini-5-argon", true));
        for bad in [
            "opus+",
            "claude-5-*+",
            "claude-5++",
            "gpt-6.2.1+",
            "gpt-6:free+",
            "gpt-5+*",
        ] {
            policy.models = vec![bad.into()];
            assert!(policy.validate().is_err(), "{bad}");
        }
    }
}
