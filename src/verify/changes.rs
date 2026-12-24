//! Shows what a pull request does to the tests of the project. It only informs, as no program can tell a better test from a weaker one.
use std::{collections::HashMap, path::Path};

use anyhow::Result;
use serde::Deserialize;

use super::{Retest, cell, quote};
use crate::{paths::tested, policy::Policy, record::read};

/// How many files and lines the comment shows. The page of the pull request has the rest.
const FILES: usize = 30;
const LINES: usize = 20;
/// GitHub lists no more files than this.
const LISTED: usize = 3000;
/// Words with which common test programs leave out a test.
const OFF: [&str; 12] = [
    "disabled",
    "ignore",
    "ignored",
    "skip",
    "skip_if",
    "skipif",
    "skipnow",
    "skipped",
    "todo",
    "xdescribe",
    "xfail",
    "xit",
];

/// A file of a pull request, as GitHub lists it.
#[derive(Deserialize)]
struct File {
    filename: String,
    previous_filename: Option<String>,
    status: String,
    additions: usize,
    deletions: usize,
    /// Absent for binary and very large files.
    patch: Option<String>,
}

impl File {
    fn tests(&self, policy: &Policy) -> bool {
        let names = [Some(&self.filename), self.previous_filename.as_ref()];
        let mut names = names.into_iter().flatten();
        names.any(|name| tested(&policy.tests, name))
    }

    /// The lines that the change adds with `+`, or removes with `-`.
    fn lines(&self, sign: char) -> impl Iterator<Item = &str> {
        let patch = self.patch.as_deref().unwrap_or_default();
        patch
            .lines()
            .filter_map(move |line| line.strip_prefix(sign))
    }

    /// Whether GitHub shows each line of the change.
    fn whole(&self) -> bool {
        let same = self.status == "renamed" && self.additions + self.deletions == 0;
        same || self.patch.is_some()
            && self.lines('+').count() == self.additions
            && self.lines('-').count() == self.deletions
    }
}

/// Lists lines, as many as fit.
fn list(title: &str, lines: &[(&str, &str)]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut text = format!("\n{title}\n\n");
    for (file, line) in lines.iter().take(LINES) {
        text += &format!("- {}: {}\n", quote(file), quote(line));
    }
    if let Some(more) = lines.len().checked_sub(LINES).filter(|&more| more > 0) {
        text += &format!("- and {more} more\n");
    }
    text
}

/// What Preflight found when it ran the changed tests without the rest of the change. An older result says nothing about the merge of today.
fn alone(policy: &Policy, retest: Option<&Retest>) -> Result<&'static str> {
    let environment = policy.environment.digest()?;
    let retest = retest.filter(|retest| retest.passed(&environment));
    Ok(
        match retest.and_then(|retest| retest.status.word("alone:")) {
            Some("failed") => {
                "Without the rest of the change, the changed tests fail, while the old ones pass. So the changed ones depend on it."
            }
            Some("passed") => {
                "**Without the rest of the change, the changed tests pass too,** so they do not show that it works. That is normal if the change should not alter what the program does."
            }
            Some("broken") => {
                "The tests of the default branch fail even without this change, so nobody can tell if the changed tests depend on it."
            }
            _ => {
                "Not checked for the default branch as it is now. Preflight can tell if the changed tests fail without the rest of the change."
            }
        },
    )
}

/// The part of the comment about tests, if the policy says which files those are.
pub fn section(policy: &Policy, proofs: &Path, retest: Option<&Retest>) -> Result<String> {
    if policy.tests.is_empty() {
        return Ok(String::new());
    }
    let title = "\n## Changes to tests\n\n";
    let Ok(files) = read::<Vec<File>>(&proofs.join("files.json")) else {
        return Ok(format!("{title}GitHub did not list the changed files.\n"));
    };
    let all = files.len();
    let files: Vec<_> = files.iter().filter(|file| file.tests(policy)).collect();
    let mut text = title.to_owned();
    if all >= LISTED {
        text += "GitHub does not list all files of such a large change, so some may be missing here.\n\n";
    }
    if files.is_empty() {
        return Ok(text + "The change has no tests.\n");
    }
    text += "| File | Change | Lines added | Lines removed |\n| --- | --- | --- | --- |\n";
    for file in files.iter().take(FILES) {
        let from = file.previous_filename.as_ref();
        let from = from.map_or(String::new(), |name| format!(" from {}", cell(name)));
        text += &format!(
            "| {} | {}{from} | {} | {} |\n",
            cell(&file.filename),
            file.status.replace(|c: char| !c.is_ascii_lowercase(), " "),
            file.additions,
            file.deletions
        );
    }
    if let Some(more) = files.len().checked_sub(FILES).filter(|&more| more > 0) {
        text += &format!("\nAnd {more} more files.\n");
    }

    // A line that only moved is not gone.
    let mut added = HashMap::<_, usize>::new();
    for line in files.iter().flat_map(|file| file.lines('+')) {
        *added.entry(line.trim()).or_default() += 1;
    }
    let (mut gone, mut off) = (Vec::new(), Vec::new());
    for file in &files {
        for line in file.lines('-').map(str::trim) {
            match added.get_mut(line) {
                Some(count) if *count > 0 => *count -= 1,
                _ if line.contains(char::is_alphanumeric) => {
                    gone.push((file.filename.as_str(), line));
                }
                _ => {}
            }
        }
        for line in file.lines('+').map(str::trim) {
            let lower = line.to_lowercase();
            let mut words = lower.split(|c: char| !c.is_alphanumeric() && c != '_');
            if words.any(|word| OFF.contains(&word)) {
                off.push((file.filename.as_str(), line));
            }
        }
    }
    text += &list("These lines are gone from tests:", &gone);
    text += &list("These new lines may switch a test off:", &off);
    let hidden: Vec<_> = files.iter().filter(|file| !file.whole()).collect();
    if !hidden.is_empty() {
        text += "\nGitHub does not show all lines of these files, so look at them yourself:\n\n";
        for file in hidden.iter().take(FILES) {
            text += &format!("- {}\n", quote(&file.filename));
        }
    }
    if files.len() < all {
        text += &format!("\n{}\n", alone(policy, retest)?);
    }
    Ok(text)
}
