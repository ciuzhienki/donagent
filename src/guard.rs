//! Looks for the key in what is about to leave the machine. The agent never sees the key, so a hit means that something else is broken.
use std::{collections::HashSet, io, path::PathBuf};

use anyhow::{Context as _, Result, ensure};

use crate::key;

/// How many characters in a row count as a part of the key. The start that all keys of a provider share is shorter.
const PART: usize = 20;
const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

#[derive(clap::Args)]
pub struct Options {
    #[arg(required = true)]
    files: Vec<PathBuf>,
}

/// Reads the key from standard input, and fails if one of the files holds it.
pub fn run(options: &Options) -> Result<()> {
    let parts = Parts::new(&key::read(io::stdin())?);
    for file in &options.files {
        let bytes =
            std::fs::read(file).with_context(|| format!("cannot read {}", file.display()))?;
        ensure!(
            !parts.found(&bytes),
            "{} holds the key or a part of it, so nothing of this run is published; revoke the key at the provider, and report this as a vulnerability of Donagent",
            file.display()
        );
    }
    Ok(())
}

/// The key as it is, backwards, in hex, and in Base64, each cut into all its parts.
struct Parts {
    known: HashSet<Vec<u8>>,
    lengths: Vec<usize>,
}

impl Parts {
    fn new(key: &str) -> Self {
        let hex = hex::encode(key);
        let mut forms = vec![
            key.into(),
            key.bytes().rev().collect(),
            hex.to_ascii_uppercase().into_bytes(),
            hex.into_bytes(),
        ];
        forms.extend((0..3).map(|before| base64(key.as_bytes(), before)));
        let mut known = HashSet::new();
        for form in forms {
            let form = plain(&form);
            let length = form.len().min(PART);
            if length > 0 {
                known.extend(form.windows(length).map(<[u8]>::to_vec));
            }
        }
        let lengths: HashSet<_> = known.iter().map(Vec::len).collect();
        Self {
            known,
            lengths: lengths.into_iter().collect(),
        }
    }

    fn found(&self, bytes: &[u8]) -> bool {
        let text = plain(bytes);
        self.lengths.iter().any(|length| {
            text.windows(*length)
                .any(|window| self.known.contains(window))
        })
    }
}

/// Only letters and digits, so that neither line breaks, nor the signs of a patch, nor the two alphabets of Base64 make a difference.
fn plain(bytes: &[u8]) -> Vec<u8> {
    let kept = bytes.iter().filter(|byte| byte.is_ascii_alphanumeric());
    kept.copied().collect()
}

/// The Base64 digits that depend on the key alone if some bytes come before it in the same text.
fn base64(key: &[u8], before: usize) -> Vec<u8> {
    let bits: Vec<_> = key
        .iter()
        .flat_map(|byte| (0..8).rev().map(move |bit| usize::from(byte >> bit & 1)))
        .skip(before * 4 % 6)
        .collect();
    let digits = bits.as_chunks::<6>().0.iter().filter_map(|six| {
        let value = six.iter().fold(0, |value, bit| value * 2 + bit);
        DIGITS.get(value).copied()
    });
    digits.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_found_in_each_form_but_not_in_other_text() {
        let key = format!("sk-ant-api03-{}", "Ab1_Cd2-Ef3Gh4Ij5Kl6Mn7Op8");
        let parts = Parts::new(&key);
        let backwards: String = key.chars().rev().collect();
        let (start, end) = key.split_at(15);
        for text in [
            format!("the key is {key}."),
            format!("the end of it: {end}"),
            format!("+{start}\n+{end}\n"),
            backwards,
            hex::encode(&key),
            hex::encode_upper(&key),
            // `KEY=`, `EY=`, and nothing before the key, in Base64.
            "S0VZPXNrLWFudC1hcGkwMy1BYjFfQ2QyLUVmM0doNElqNUtsNk1uN09wOA==".into(),
            "RVk9c2stYW50LWFwaTAzLUFiMV9DZDItRWYzR2g0SWo1S2w2TW43T3A4".into(),
            "c2stYW50LWFwaTAzLUFiMV9D\nZDItRWYzR2g0SWo1S2w2TW43T3A4".into(),
        ] {
            assert!(parts.found(text.as_bytes()), "{text}");
        }
        for text in [
            "",
            "sk-ant-api03-",
            "sk-ant-api03-another-key-of-the-same-provider",
            "https://github.com/ciuzhienki/donagent/actions/runs/51467154922",
        ] {
            assert!(!parts.found(text.as_bytes()), "{text}");
        }
        assert!(Parts::new("AB-123").found(b"AB-123"));
        assert!(!Parts::new("---").found(b"---"));
    }
}
