//! Suggests first rules for a project that has none, from the names of its files and a few facts in them. Preflight then tries these rules, and people change what does not fit.
use std::{fmt::Write as _, path::PathBuf};

use anyhow::{Context as _, Result};
use serde_json::Value;

mod habits;
#[cfg(test)]
mod tests;

/// Directories that often hold code, tests, or documents, and are safe to open to agents.
const CODE: [&str; 9] = [
    "src", "lib", "app", "apps", "packages", "crates", "cmd", "internal", "pkg",
];
const TESTS: [&str; 5] = ["test", "tests", "testing", "spec", "__tests__"];
const DOCUMENTS: [&str; 3] = ["docs", "doc", "examples"];
/// Nothing that is read here is longer in a real project.
const LONGEST: u64 = 1 << 20;

#[derive(clap::Args)]
pub struct Options {
    /// The files of the project
    directory: PathBuf,
}

/// How a project of one language usually runs its tests, inside a container whose only place to write is the home directory.
#[derive(Default)]
struct Habit {
    /// The image without its digest, which only a registry knows.
    image: String,
    setup: String,
    test: String,
    variables: Vec<(&'static str, &'static str)>,
    /// Directories of code whose names only this language gives away.
    packages: Vec<String>,
    /// Patterns for code, in case no directory seems to have it.
    code: &'static [&'static str],
    /// Patterns for tests beside the code.
    tests: &'static [&'static str],
}

/// Prints a policy whose image still needs its digest.
pub fn run(options: &Options) -> Result<()> {
    let project = Project(options.directory.clone());
    let habit = project.habit().context(
        "nothing in the root of the project tells how its tests run. Only the usual files of Rust, Go, Java, Kotlin, .NET, PHP, Ruby, Python, JavaScript, and CMake do that. Write the rules by hand, as docs/setup.md explains",
    )?;
    print!("{}", project.policy(&habit)?);
    Ok(())
}

/// The files of a stranger. Only names and a few facts of a known form go from here into a policy.
struct Project(PathBuf);

impl Project {
    fn has(&self, name: &str) -> bool {
        let facts = self.0.join(name).symlink_metadata();
        facts.is_ok_and(|facts| facts.is_file())
    }

    fn has_directory(&self, name: &str) -> bool {
        let facts = self.0.join(name).symlink_metadata();
        facts.is_ok_and(|facts| facts.is_dir())
    }

    /// All that is in the root, in a fixed order.
    fn names(&self) -> Vec<String> {
        let entries = std::fs::read_dir(&self.0).into_iter().flatten().flatten();
        let mut names: Vec<_> = entries
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        names.sort();
        names
    }

    fn read(&self, name: &str) -> Option<String> {
        let path = self.0.join(name);
        let facts = path.symlink_metadata().ok()?;
        (facts.is_file() && facts.len() <= LONGEST)
            .then(|| std::fs::read_to_string(path).ok())
            .flatten()
    }

    /// Those of these files that the project has.
    fn among<'a>(&self, names: &[&'a str]) -> Vec<&'a str> {
        let names = names.iter().copied();
        names.filter(|name| self.has(name)).collect()
    }

    /// The first numbers of the version in a file such as `.nvmrc`.
    fn version(&self, name: &str, parts: usize) -> Option<String> {
        numbers(self.read(name)?.trim(), parts)
    }

    /// The text of the policy. All that comes from the project is a name or a number of a known form.
    fn policy(&self, habit: &Habit) -> Result<String> {
        let directories = |names: &[&str]| -> Vec<String> {
            let names = names.iter().filter(|name| self.has_directory(name));
            names.map(|name| format!("{name}/")).collect()
        };
        let patterns = |patterns: &[&str]| -> Vec<String> {
            patterns.iter().map(|&pattern| pattern.into()).collect()
        };
        let mut allow = [directories(&CODE), habit.packages.clone()].concat();
        if allow.is_empty() {
            allow = patterns(habit.code);
        }
        let tests = directories(&TESTS);
        allow.extend(tests.iter().cloned());
        allow.extend(directories(&DOCUMENTS));
        let names = self.names();
        for (start, pattern) in [("readme.", "README.*"), ("changelog.", "CHANGELOG.*")] {
            if names
                .iter()
                .any(|name| name.to_lowercase().starts_with(start))
            {
                allow.push(pattern.into());
            }
        }

        let mut text = format!(
            "# What this project accepts from agents. The guide has all settings: https://github.com/ciuzhienki/donagent/blob/main/docs/policy.md\n\n# The label that offers an issue to agents.\nlabel = \"donagent\"\n# Only work with a signature of GitHub passes.\nevidence = \"attested\"\n# The only paths that agents may change. Hidden files, and those that others build with, such as manifests, stay closed unless this has their own name.\nallow = [{}]\n",
            list(&allow)
        );
        let tests = [tests, patterns(habit.tests)].concat();
        if !tests.is_empty() {
            writeln!(
                text,
                "# The tests, so that reviewers see what a change does to them.\ntests = [{}]",
                list(&tests)
            )?;
        }
        write!(
            text,
            "\n[limits]\nfiles = 10\nlines = 400\nminutes = 30\n# How many open pull requests from agents each person may have.\npulls = 2\n\n[environment]\nimage = {}\n{}# With network access, before an agent has changed anything.\nsetup = {}\n# Without network access, for the agent and for the final test.\ntest = {}\n",
            quote(&habit.image),
            if self.has(".gitmodules") {
                "# With the files of the submodules, which agents cannot change.\nsubmodules = true\n"
            } else {
                ""
            },
            quote(&habit.setup),
            quote(&habit.test)
        )?;
        if !habit.variables.is_empty() {
            text.push_str("\n[environment.variables]\n");
            for (name, value) in &habit.variables {
                writeln!(text, "{name} = {}", quote(value))?;
            }
        }
        Ok(text)
    }
}

/// The first numbers of a version, as many as the names of images have.
fn numbers(version: &str, parts: usize) -> Option<String> {
    let version = version.strip_prefix("ruby-").unwrap_or(version);
    let numbers: Vec<_> = version
        .trim_start_matches('v')
        .split('.')
        .take(parts)
        .take_while(|part| {
            (1..=3).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit())
        })
        .collect();
    (numbers.len() == parts).then(|| numbers.join("."))
}

fn list(names: &[String]) -> String {
    let names: Vec<_> = names.iter().map(|name| quote(name)).collect();
    names.join(", ")
}

/// A string for TOML, without backslashes if it has quotation marks but no apostrophe.
fn quote(text: &str) -> String {
    if text.contains('"') && !text.contains('\'') {
        format!("'{text}'")
    } else {
        Value::from(text).to_string()
    }
}
