//! Checks that the scripts and the workflows call the program with commands and options that it has, and send people to parts of the guides that are there, and that the guides agree with each other. Nothing else notices a mistake where no test goes.
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    process::Command,
};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");
/// Where the scripts and the workflows are.
const PLACES: [&str; 2] = ["scripts", ".github/workflows"];

/// The files in these folders and below, with their names.
fn sources(folders: &[&str]) -> Vec<(String, String)> {
    let mut folders: Vec<_> = folders.iter().map(|&name| name.to_owned()).collect();
    let mut found = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(Path::new(ROOT).join(&folder)).unwrap() {
            let entry = entry.unwrap();
            let name = format!("{folder}/{}", entry.file_name().to_str().unwrap());
            if entry.file_type().unwrap().is_dir() {
                folders.push(name);
            } else {
                let text = std::fs::read_to_string(entry.path()).unwrap();
                // A line that ends like this goes on in the next one.
                found.push((name, text.replace("\\\n", " ")));
            }
        }
    }
    found
}

/// The text up to the parenthesis that closes the first one, which is open already.
fn inside(text: &str) -> &str {
    let mut depth = 1;
    for (index, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return text.split_at(index).0;
        }
    }
    text
}

/// The text without what other commands in it print, as those have options of their own.
fn alone(text: &str) -> String {
    match text.split_once("$(") {
        Some((start, rest)) => {
            let skipped = inside(rest).len();
            start.to_owned() + &alone(rest.get(skipped + 1..).unwrap_or_default())
        }
        None => text.to_owned(),
    }
}

/// The options in a call, also those that arrays of the script add.
fn options(call: &str, script: &str) -> BTreeSet<String> {
    let (mut texts, mut arrays, mut found) =
        (vec![call.to_owned()], BTreeSet::new(), BTreeSet::new());
    while let Some(text) = texts.pop() {
        for part in text.split("--").skip(1) {
            let mut words = part.split(|c: char| !c.is_ascii_lowercase() && c != '-');
            found.insert(format!("--{}", words.next().unwrap()));
        }
        let Some((before, _)) = text.rsplit_once("[@]") else {
            continue;
        };
        for part in before.split("[@]") {
            let name = part.rsplit("${").next().unwrap();
            if !arrays.insert(name.to_owned()) {
                continue;
            }
            for sign in [format!("{name}=("), format!("{name}+=(")] {
                texts.extend(script.split(&sign).skip(1).map(|rest| alone(inside(rest))));
            }
        }
    }
    found.remove("--");
    found
}

/// The options of a command, unless the program has none with this name.
fn known(command: &str) -> Option<String> {
    let output = Command::new(env!("CARGO_BIN_EXE_donagent"))
        .args([command, "--help"])
        .output()
        .unwrap();
    let help = String::from_utf8(output.stdout).unwrap();
    output.status.success().then(|| help + "\n")
}

#[test]
fn every_call_of_the_program_fits_it() {
    let mut commands = BTreeMap::new();
    for (name, text) in sources(&PLACES) {
        for line in text.lines().filter(|line| !line.trim().starts_with('#')) {
            for call in line.split("bin/donagent").skip(1) {
                let call = call.trim_start_matches('"');
                let Some(call) = call.strip_prefix(' ') else {
                    continue;
                };
                let call = alone(call);
                // What follows belongs to another command.
                let call = call.split(['|', '>', ';', ')']).next().unwrap();
                let (command, rest) = call.split_once(' ').unwrap();
                let help = commands
                    .entry(command.to_owned())
                    .or_insert_with_key(|command| known(command));
                let help = help
                    .as_ref()
                    .unwrap_or_else(|| panic!("{name}: no command {command}"));
                let given = options(rest, &text);
                // The first line names each option that a call needs.
                let usage = help.lines().find(|line| line.starts_with("Usage: "));
                for needed in usage.unwrap().split(" --").skip(1) {
                    let needed = format!("--{}", needed.split(' ').next().unwrap());
                    assert!(given.contains(&needed), "{name}: {command} needs {needed}");
                }
                for option in given {
                    let listed = [" ", "\n", "\r"].map(|end| format!(" {option}{end}"));
                    assert!(
                        listed.iter().any(|option| help.contains(option)),
                        "{name}: {command} has no option {option}"
                    );
                }
            }
        }
    }
    // A mistake in this test could find no calls at all.
    assert!(commands.len() > 15, "{:?}", commands.keys());
}

/// The part of a page that GitHub gives a heading.
fn anchor(heading: &str) -> String {
    let words = heading.trim_start_matches('#').trim().to_lowercase();
    let kept = |c: &char| c.is_alphanumeric() || matches!(c, ' ' | '-');
    words
        .chars()
        .filter(kept)
        .collect::<String>()
        .replace(' ', "-")
}

#[test]
fn every_link_to_a_guide_leads_there() {
    let mut found = 0;
    // The program writes some of the links itself.
    for (name, text) in sources(&[&PLACES[..], &["src"]].concat()) {
        for (index, _) in text.match_indices(".md#") {
            let (before, after) = text.split_at(index);
            let plain = |c: char| c.is_ascii_alphanumeric() || c == '-';
            let guide = before.rsplit(|c| !plain(c)).next().unwrap();
            let after = after.trim_start_matches(".md#");
            let part = after.split(|c| !plain(c)).next().unwrap();
            let page = std::fs::read_to_string(format!("{ROOT}/docs/{guide}.md"))
                .unwrap_or_else(|_| panic!("{name}: no guide {guide}"));
            let mut headings = page.lines().filter(|line| line.starts_with('#'));
            assert!(
                headings.any(|line| anchor(line) == part),
                "{name}: {guide} has no part {part}"
            );
            found += 1;
        }
    }
    assert!(found > 5, "{found}");
}

#[test]
fn the_policy_in_the_guide_allows_each_trigger() {
    let guide = std::fs::read_to_string(format!("{ROOT}/docs/setup.md")).unwrap();
    let (_, rest) = guide.split_once("--input - <<'END'\n").unwrap();
    let policy: serde_json::Value =
        serde_json::from_str(rest.split_once("\nEND\n").unwrap().0).unwrap();
    let texts = |path: &str| -> BTreeSet<String> {
        let list = policy.pointer(path).and_then(serde_json::Value::as_array);
        let texts = list.unwrap().iter().map(|text| text.as_str().unwrap());
        texts.map(str::to_owned).collect()
    };
    let (mut files, mut triggers) = (BTreeSet::new(), BTreeSet::new());
    for part in guide.split("```yaml\n").skip(1) {
        let example = part.split("```").next().unwrap();
        let on = example.split_once("\non:\n");
        let Some((_, on)) = on.filter(|(_, on)| on.contains("pull_request_target")) else {
            continue;
        };
        let lines = on.lines().take_while(|line| line.starts_with(' '));
        let names = lines.filter(|line| !line.starts_with("   "));
        triggers.extend(names.map(|line| line.trim().trim_end_matches(':').to_owned()));
        let (_, uses) = example.split_once("/workflows/").unwrap();
        let name = uses.split_once('@').unwrap().0;
        files.insert(format!(".github/workflows/{name}"));
    }
    assert_eq!(files.len(), 2, "{files:?}");
    assert_eq!(texts("/conditions/workflow_path/include"), files);
    assert_eq!(texts("/rules/0/parameters/allowed_events"), triggers);
}
