//! Shows which files of a pull request deserve the first look, and what it does to the tests of the project. It only informs, as no program can tell a better test from a weaker one.
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

use anyhow::Result;
use serde::Deserialize;

use super::{Retest, cell, comment::fold, letters::disguised, quote};
use crate::{
    paths::{powerful, tested},
    policy::Policy,
    record::read,
};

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
    /// Whether this is so for its name, or for the one that it had before.
    fn is(&self, good: impl Fn(&str) -> bool) -> bool {
        good(&self.filename) || self.previous_filename.as_deref().is_some_and(good)
    }

    /// The lines that the change adds with `+`, or removes with `-`.
    fn lines(&self, sign: char) -> impl Iterator<Item = &str> {
        let patch = self.patch.as_deref().unwrap_or_default();
        patch
            .lines()
            .filter_map(move |line| line.strip_prefix(sign))
    }

    /// The lines that the change adds, each with its number in the new file.
    fn numbered(&self) -> impl Iterator<Item = (usize, &str)> {
        let patch = self.patch.as_deref().unwrap_or_default();
        let mut next = 0;
        patch.lines().filter_map(move |line| {
            // The start of a part, as in `@@ -1,4 +7,4 @@`.
            if let Some((_, place)) = line.strip_prefix("@@ -").and_then(|at| at.split_once(" +")) {
                let number = place.split([',', ' ']).next();
                next = number.and_then(|text| text.parse().ok()).unwrap_or(0);
                return None;
            }
            let number = next;
            // Neither a line that is gone nor a remark, as on the end of the file, is in the new one.
            next += usize::from(!line.starts_with(['-', '\\']));
            line.strip_prefix('+').map(|line| (number, line))
        })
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

/// The parts of the comment about the changed files. The one about tests needs a policy that says which files those are.
pub fn sections(policy: &Policy, proofs: &Path, retest: Option<&Retest>) -> Result<String> {
    let Ok(files) = read::<Vec<File>>(&proofs.join("files.json")) else {
        return Ok("\nGitHub did not list the changed files, so look at all of them.\n".into());
    };
    let mut text = String::new();
    if files.len() >= LISTED {
        text += "\nGitHub does not list all files of such a large change, so some may be missing here.\n";
    }
    text += &first(&files, read(&proofs.join("folded.json")).ok());
    if !policy.tests.is_empty() {
        text += &tests(policy, &files, retest)?;
    }
    Ok(text)
}

/// Names the files that have power over people and programs that do not look at them, those whose changes GitHub does not show at first, and words that look like others.
fn first(files: &[File], folded: Option<Vec<String>>) -> String {
    let names = |title: &str, names: &[String]| {
        if names.is_empty() {
            return String::new();
        }
        let mut text = format!("\n{title}\n\n");
        for name in names.iter().take(LINES) {
            text += &format!("- {}\n", quote(name));
        }
        if let Some(more) = names.len().checked_sub(LINES).filter(|&more| more > 0) {
            text += &format!("- and {more} more\n");
        }
        text
    };
    let powerful = files.iter().filter(|file| file.is(powerful));
    let powerful: Vec<_> = powerful.map(|file| file.filename.clone()).collect();
    let known = folded.is_some();
    let mut text = names(
        "They decide what others download or run, or what other agents do:",
        &powerful,
    );
    text += &names(
        "GitHub takes them for generated files, and only shows their changes after a click. One line in a file can be enough for that:",
        &folded.unwrap_or_default(),
    );
    text += &fake(files);
    if !text.is_empty() {
        text.insert_str(0, "\n### Look at these files first\n");
    }
    if !known {
        text += "\nGitHub did not say which files it takes for generated ones. It only shows their changes after a click, so look for such files yourself.\n";
    }
    text
}

/// Lists new words that look like others, each once for a file.
fn fake(files: &[File]) -> String {
    let (mut known, mut lines) = (HashSet::new(), Vec::new());
    for file in files {
        let name = quote(&file.filename);
        let new = ["added", "copied", "renamed"].contains(&file.status.as_str());
        let named = new.then(|| (format!("The name {name}"), file.filename.as_str()));
        let added = file.numbered();
        let added = added.map(|(number, line)| (format!("{name}, line {number}"), line));
        for (place, text) in named.into_iter().chain(added) {
            for (code, read) in disguised(text) {
                if known.insert((&file.filename, code.clone())) {
                    let (code, read) = (quote(&code), quote(&read));
                    lines.push(format!("- {place}: {code} looks like {read}\n"));
                }
            }
        }
    }
    if lines.is_empty() {
        return String::new();
    }
    let mut text = String::from(
        "\nThese words look like others, but some of their letters come from another alphabet. People cannot tell them apart, while programs do:\n\n",
    );
    text.extend(lines.iter().take(LINES).map(String::as_str));
    if let Some(more) = lines.len().checked_sub(LINES).filter(|&more| more > 0) {
        text += &format!("- and {more} more\n");
    }
    text
}

fn tests(policy: &Policy, files: &[File], retest: Option<&Retest>) -> Result<String> {
    let all = files.len();
    let known = |name: &str| tested(&policy.tests, name);
    let files: Vec<_> = files.iter().filter(|file| file.is(known)).collect();
    if files.is_empty() {
        return Ok("\nThe change has no tests.\n".into());
    }
    let mut table = String::from(
        "| File | Change | Lines added | Lines removed |\n| --- | --- | --- | --- |\n",
    );
    for file in files.iter().take(FILES) {
        let from = file.previous_filename.as_ref();
        let from = from.map_or(String::new(), |name| format!(" from {}", cell(name)));
        table += &format!(
            "| {} | {}{from} | {} | {} |\n",
            cell(&file.filename),
            file.status.replace(|c: char| !c.is_ascii_lowercase(), " "),
            file.additions,
            file.deletions
        );
    }
    if let Some(more) = files.len().checked_sub(FILES).filter(|&more| more > 0) {
        table += &format!("\nAnd {more} more files.\n");
    }
    let sum = |count: fn(&File) -> usize| {
        let counts = files.iter().map(|file| count(file));
        counts.fold(0, usize::saturating_add)
    };
    let title = format!(
        "Files with tests: {}, with {} new lines and {} removed",
        files.len(),
        sum(|file| file.additions),
        sum(|file| file.deletions)
    );
    let mut text = format!("\n### Changes to tests\n{}", fold(&title, &table));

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
