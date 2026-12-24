use super::*;
use crate::policy::tests::{policy, simple};

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|&name| name.into()).collect()
}

#[test]
fn the_words_follow_the_policy() {
    let mut policy = policy();
    let text = accepted(&policy, None);
    for part in [
        "issues with the label `donagent`.",
        "**Models:** `gemini-4-*` and `gpt-5.5-codex`.",
        "fit `*`, but not `scripts/`, `AGENTS.md`, and `src/main.rs`.",
        "up to 3 files and 50 lines, in 20 minutes. Each person can have 3 open",
        "none, so the word of the author is enough. A pull request that shows no sign",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    policy.require_label = false;
    assert!(accepted(&policy, None).contains("without a required label"));
    policy.claim = Some(3);
    policy.jobs = crate::job::tests::offering().jobs;
    policy.models = names(&["a", "b", "c", "d", "e", "f", "g"]);
    policy.simple = Some(simple("easy"));
    policy.ordinary = false;
    policy.evidence = Evidence::Recorded;
    policy.deny.clear();
    let text = accepted(&policy, None);
    for part in [
        "Whoever claims one has it for 3 hours. Machines can answer those with `compute`.",
        "`d`, `e`, and 2 more. With the label `easy`, also `z-ai/glm-5.3`.",
        "**Files:** those that fit `*`.",
        "could forge. No pull request passes without a record",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    policy.models.clear();
    policy.simple = None;
    policy.open = false;
    let text = accepted(&policy, None);
    assert!(text.contains("**Work:** none, since") && text.contains("**Models:** any."));
}

#[test]
fn the_files_show_what_is_open() {
    let files = names(&[
        ".github/workflows/ci.yml",
        "Cargo.toml",
        "README.md",
        "docs/a.md",
        "docs/b/c.md",
        "scripts/build",
        "src/lib.rs",
        "src/main.rs",
    ]);
    let mut policy = policy();
    assert_eq!(
        opened(&policy, Some(&files)),
        "4 of 8. Open as a whole: `README.md` and `docs/`. Open in part: `src/`"
    );
    policy.allow.push("Cargo.toml".into());
    let text = opened(&policy, Some(&files));
    assert!(text.starts_with("5 of 8.") && text.ends_with("what agents do: `Cargo.toml`"));
    policy.allow = names(&["none/"]);
    assert_eq!(opened(&policy, Some(&files)), "0 of 8");
}

#[test]
fn patterns_without_a_file_are_named() {
    let files = names(&["Cargo.toml", "scripts/build", "src/lib.rs", "tests/a.rs"]);
    let mut policy = policy();
    policy.deny = names(&["scripts/", ".claude/", "AGENTS.md", "/build.rs"]);
    policy.tests = names(&["tests/"]);
    assert_eq!(patterns(&policy, &files), Vec::<String>::new());
    policy.allow = names(&["scr/", "src/", "*.toml", "scripts/"]);
    policy.deny.push("script/".into());
    policy.tests.push("test/".into());
    let wrong = patterns(&policy, &files);
    let starts = [
        "`allow` opens no file with `scr/`, `*.toml`, and `scripts/`.",
        "`deny` has no file for `script/`.",
        "`tests` has no file for `test/`.",
    ];
    assert_eq!(wrong.len(), starts.len());
    for (text, start) in wrong.iter().zip(starts) {
        assert!(text.starts_with(start), "{text}");
    }
}

#[test]
fn a_setting_needs_its_workflow() {
    let mut policy = policy();
    let at = |all: &[&str]| -> Vec<String> {
        let path = |name: &&str| format!(".github/workflows/{name}.yml");
        all.iter().map(path).collect()
    };
    for (all, wrong) in [(&["evidence"][..], 0), (&["intake"], 0), (&["submit"], 1)] {
        assert_eq!(workflows(&policy, &at(all)).len(), wrong, "{all:?}");
    }
    policy.claim = Some(3);
    policy.board = Some(1);
    policy.text = true;
    policy.submit = true;
    assert!(workflows(&policy, &at(&["intake", "submit"])).is_empty());
    let wrong = workflows(&policy, &at(&["evidence"]));
    let starts = [
        "`claim` needs",
        "Only `intake.yml` uses `board` and `text`",
        "`submit` needs",
    ];
    assert_eq!(wrong.len(), starts.len());
    for (text, start) in wrong.iter().zip(starts) {
        assert!(text.starts_with(start), "{text}");
    }
}

#[test]
fn a_project_with_submodules_hears_that_they_are_empty() {
    let mut policy = policy();
    let files = names(&[".gitmodules", "a.txt"]);
    let text = submodules(&policy, &files).unwrap();
    assert!(text.contains("`submodules = true`"), "{text}");
    assert!(submodules(&policy, &names(&["a.txt", "sub/.gitmodules"])).is_none());
    policy.environment.submodules = true;
    assert!(submodules(&policy, &files).is_none());
}

#[test]
fn a_label_has_to_be_there_in_the_same_spelling() {
    let mut policy = policy();
    assert!(missing(&policy, &names(&["bug", "donagent"])).is_none());
    policy.simple = Some(simple("easy"));
    let text = missing(&policy, &names(&["Donagent", "easy"])).unwrap();
    assert!(text.contains("no label `donagent`, in exactly"), "{text}");
    let text = missing(&policy, &[]).unwrap();
    assert!(text.contains("`donagent` and `easy`"), "{text}");
}
