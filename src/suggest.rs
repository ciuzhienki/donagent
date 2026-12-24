//! Suggests first rules for a project that has none, from the names of its files and a few facts in them. Preflight then tries these rules, and people change what does not fit.
use std::{fmt::Write as _, path::PathBuf};

use anyhow::{Context as _, Result};
use serde_json::Value;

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
/// Programs that a setup of JavaScript installs are here.
const PLACE: &str = "PATH=\"$HOME/bin:$PATH\"";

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
        "nothing in the root of the project tells how its tests run: no Cargo.toml, go.mod, pyproject.toml, setup.py, or requirements.txt, and no package.json with a test. Write the rules by hand, as docs/setup.md explains",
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

    /// The first numbers of the version in a file such as `.nvmrc`, as many as the names of images have.
    fn version(&self, name: &str, parts: usize) -> Option<String> {
        let text = self.read(name)?;
        let numbers: Vec<_> = text
            .trim()
            .trim_start_matches('v')
            .split('.')
            .take(parts)
            .take_while(|part| {
                (1..=3).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit())
            })
            .collect();
        (numbers.len() == parts).then(|| numbers.join("."))
    }

    /// The habit of the first language that fits. A project with more than one mostly has its tests in the first of these.
    fn habit(&self) -> Option<Habit> {
        self.rust()
            .or_else(|| self.go())
            .or_else(|| self.python())
            .or_else(|| self.javascript())
    }

    fn rust(&self) -> Option<Habit> {
        let locked = if self.has("Cargo.lock") {
            " --locked"
        } else {
            ""
        };
        let mut habit = Habit {
            image: "rust:1".into(),
            setup: format!("cargo fetch{locked}"),
            test: format!("cargo test --workspace{locked} --offline"),
            variables: vec![("CARGO_HOME", "/home/agent/.cargo")],
            code: &["*.rs"],
            ..Habit::default()
        };
        // The image has one toolchain, and only the home directory has room for another.
        if self.has("rust-toolchain.toml") || self.has("rust-toolchain") {
            habit.setup.insert_str(0, "rustup toolchain install && ");
            habit.variables.push(("RUSTUP_HOME", "/home/agent/.rustup"));
        }
        self.has("Cargo.toml").then_some(habit)
    }

    fn go(&self) -> Option<Habit> {
        self.has("go.mod").then(|| Habit {
            image: "golang:1".into(),
            setup: "go mod download".into(),
            test: "go test ./...".into(),
            variables: vec![("GOPATH", "/home/agent/go")],
            code: &["*.go"],
            tests: &["*_test.go"],
            ..Habit::default()
        })
    }

    fn python(&self) -> Option<Habit> {
        let facts: toml::Table = self
            .read("pyproject.toml")
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default();
        let package = self.has("setup.py")
            || facts.contains_key("project")
            || facts.contains_key("build-system");
        let lists = self.among(&[
            "requirements.txt",
            "requirements-dev.txt",
            "requirements-test.txt",
            "dev-requirements.txt",
            "test-requirements.txt",
        ]);
        if lists.is_empty() && !package {
            return None;
        }
        let manager = |name: &str, install: &str, run: &str| {
            let place = format!("\"$HOME/{name}/bin");
            (
                format!(
                    "python -m venv \"$HOME/{name}\" && {place}/pip\" install {name} && {place}/{name}\" {install}"
                ),
                format!("{place}/{name}\" {run} pytest"),
            )
        };
        let (setup, test) = if self.has("uv.lock") {
            manager("uv", "sync --locked", "run --no-sync")
        } else if self.has("poetry.lock") {
            manager("poetry", "install", "run")
        } else {
            let mut wanted = vec!["pytest".to_owned()];
            wanted.extend(lists.iter().map(|list| format!("-r {list}")));
            if package {
                wanted.extend(own(&facts));
            }
            (
                format!(
                    "python -m venv \"$HOME/venv\" && \"$HOME/venv/bin/pip\" install {}",
                    wanted.join(" ")
                ),
                "\"$HOME/venv/bin/python\" -m pytest".into(),
            )
        };
        let version = self
            .version(".python-version", 2)
            .or_else(|| newest(&facts));
        Some(Habit {
            image: format!("python:{}", version.as_deref().unwrap_or("3")),
            setup,
            test,
            packages: self.packages(),
            code: &["*.py"],
            tests: &["test_*.py", "*_test.py"],
            ..Habit::default()
        })
    }

    /// The directories with packages of Python that have a name of their own.
    fn packages(&self) -> Vec<String> {
        let names = self.names().into_iter();
        names
            .filter(|name| {
                name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    && !CODE.iter().chain(&TESTS).any(|known| known == name)
                    && self.has_directory(name)
                    && self.has(&format!("{name}/__init__.py"))
            })
            .map(|name| format!("{name}/"))
            .collect()
    }

    fn javascript(&self) -> Option<Habit> {
        let package: Value = serde_json::from_str(&self.read("package.json")?).ok()?;
        // What `npm init` writes only fails.
        let script = package.pointer("/scripts/test")?.as_str()?.trim();
        if script.is_empty() || script.contains("no test specified") {
            return None;
        }
        let version = self
            .version(".nvmrc", 1)
            .or_else(|| self.version(".node-version", 1));
        let mut habit = Habit {
            image: format!("node:{}", version.as_deref().unwrap_or("lts")),
            code: &["*.js", "*.mjs", "*.cjs", "*.ts", "*.tsx", "*.jsx"],
            tests: &["*.test.*", "*.spec.*"],
            ..Habit::default()
        };
        // A project that names its package manager also names the version, which `corepack` gets.
        let named = package.get("packageManager").and_then(Value::as_str);
        let named = named.and_then(|text| text.split_once('@'));
        let known = [
            ("bun.lock", "bun"),
            ("bun.lockb", "bun"),
            ("pnpm-lock.yaml", "pnpm"),
            ("yarn.lock", "yarn"),
        ];
        let manager = named.map(|(name, _)| name).or_else(|| {
            let mut known = known.into_iter();
            known.find_map(|(file, name)| self.has(file).then_some(name))
        });
        let with = |name: &str, options: &str| {
            let global = "npm install --global --prefix \"$HOME\"";
            let get = match named {
                // It does not know bun.
                Some(_) if name != "bun" => format!(
                    "{global} corepack && \"$HOME/bin/corepack\" enable --install-directory \"$HOME/bin\""
                ),
                _ => format!("{global} {name}"),
            };
            (
                format!("{get} && {PLACE} {name} install {options}"),
                format!("{PLACE} {name} run test"),
            )
        };
        let old = named.map_or(!self.has(".yarnrc.yml"), |(_, version)| {
            version.starts_with("1.")
        });
        (habit.setup, habit.test) = match manager {
            Some("bun") => with("bun", "--frozen-lockfile"),
            // The store has to be on the disk of the home directory, or it becomes part of the project.
            Some("pnpm") => with("pnpm", "--frozen-lockfile --store-dir \"$HOME/store\""),
            Some("yarn") if old => with("yarn", "--frozen-lockfile"),
            Some("yarn") => with("yarn", "--immutable"),
            _ if self.has("package-lock.json") || self.has("npm-shrinkwrap.json") => {
                ("npm ci".into(), "npm test".into())
            }
            _ => ("npm install --no-package-lock".into(), "npm test".into()),
        };
        Some(habit)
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

/// The newest Python that a package says it works with. Old dependencies often do not build with a later one.
fn newest(facts: &toml::Table) -> Option<String> {
    let project = facts.get("project");
    let poetry = facts.get("tool").and_then(|tool| tool.get("poetry"));
    let lists = [project, poetry].into_iter().flatten();
    let lists = lists.filter_map(|table| table.get("classifiers")?.as_array());
    lists
        .flatten()
        .filter_map(|text| {
            let minor = text
                .as_str()?
                .strip_prefix("Programming Language :: Python :: 3.")?;
            minor.parse::<u8>().ok()
        })
        .max()
        .map(|minor| format!("3.{minor}"))
}

/// What pip needs to install a package together with all that its tests need, as far as it says so.
fn own(facts: &toml::Table) -> Vec<String> {
    let named = |table: Option<&toml::Value>| -> Vec<&str> {
        let table = table.and_then(toml::Value::as_table);
        let known = ["dev", "test", "tests", "testing"].into_iter();
        known
            .filter(|name| table.is_some_and(|table| table.contains_key(*name)))
            .collect()
    };
    let groups = named(facts.get("dependency-groups"));
    let mut wanted: Vec<_> = groups
        .iter()
        .map(|group| format!("--group {group}"))
        .collect();
    let project = facts.get("project");
    let extras = named(project.and_then(|project| project.get("optional-dependencies")));
    wanted.push(if extras.is_empty() {
        "-e .".into()
    } else {
        format!("-e \".[{}]\"", extras.join(","))
    });
    wanted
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
