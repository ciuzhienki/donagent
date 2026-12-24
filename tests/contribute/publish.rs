//! The next step at the end of a run.
use std::path::Path;

use serde_json::{Value, json};

use crate::{
    git,
    scripts::{HEAD, ready, script},
    write,
};

/// Prepares what the last job of a run has, and returns what the script prints for this plan.
pub fn publish(home: &Path, change: Value) -> String {
    publish_words(home, change, "Now the sum is right. [ci skip]")
}

/// The same with other words of the agent.
fn publish_words(home: &Path, change: Value, words: &str) -> String {
    summary(home, change, words, "+a\n b\r# c\n", false)
}

fn summary(home: &Path, change: Value, words: &str, patch: &str, rehearsal: bool) -> String {
    for name in ["you/sample.git", "run"] {
        if home.join(name).exists() {
            std::fs::remove_dir_all(home.join(name)).unwrap();
        }
    }
    let files = home.join("run/files");
    write(&files.join("a.txt"), "one\n");
    git(&files, &["init", "--quiet", "--initial-branch=main"]);
    git(&files, &["add", "--all"]);
    git(&files, &["commit", "--quiet", "--no-verify", "-m", "x"]);
    let base = git(&files, &["rev-parse", "HEAD"]);
    git(
        home,
        &["clone", "--quiet", "--bare", "run/files", "you/sample.git"],
    );
    write(&files.join("a.txt"), "two\n");
    git(&files, &["add", "--all"]);
    let tree = git(&files, &["write-tree"]);
    std::fs::rename(files.join(".git"), home.join("run/base.git")).unwrap();
    let mut plan = json!({
        "repository": {"name": "example/sample"}, "fork": "you/sample", "way": "push", "base": base, "branch": null,
        "title": "Fix the \"sum\" [skip ci] & more", "task": {"kind": "issue", "number": 7},
        "agent": "claude", "release": {"version": "1.0"}, "model": "claude-opus-5-6",
        "policy": {"environment": {"test": "make test"}},
    });
    let changes = change.as_object().unwrap().clone();
    plan.as_object_mut().unwrap().extend(changes);
    write(&home.join("run/plan.json"), &plan.to_string());
    let change = json!({"tree": tree, "patch": "sample-digest"}).to_string();
    write(&home.join("run/change.json"), &change);
    write(&home.join("run/answer.json"), &json!(words).to_string());
    write(&home.join("run/change.patch"), patch);
    let facts = [
        ("GITHUB_REPOSITORY", "you/runs"),
        ("GITHUB_RUN_ID", "5"),
        ("GITHUB_ACTOR", "you"),
        ("GITHUB_ACTOR_ID", "3"),
        ("PROOF", "https://github.com/you/runs/attestations/1"),
        ("WORKFLOW_REPOSITORY", "ciuzhienki/donagent"),
        ("WORKFLOW_SHA", HEAD),
        ("REHEARSE", if rehearsal { "true" } else { "false" }),
    ];
    let cases = "*'repos/example/sample --jq .default_branch') echo release/1 ;;\n";
    let output = script(home, "contribute/publish", &["run"], cases, &facts);
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn a_preview_identifies_partial_changes_and_stops_after_rehearsal() {
    if !ready() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let way = json!({"way": "send"});
    let patch = format!("+{}\n+last line\n", "x".repeat(500_000));
    let text = summary(home, way, "Answer", &patch, false);
    assert!(text.contains("Only the first part") && text.contains("donagent-change-sample-digest"));
    assert!(text.contains("bash send ") && !text.contains("+last line"));
    assert_eq!(
        std::fs::read_to_string(home.join("run/send/change.patch")).unwrap(),
        patch
    );
    for mode in ["send", "submit", "push"] {
        let text = summary(home, json!({"way": mode}), "Answer", "+last line\n", true);
        assert!(
            text.contains("Rehearsal") && text.contains("+last line"),
            "{text}"
        );
        assert!(
            !text.contains("Next step") && !text.contains("Only the first part"),
            "{text}"
        );
        assert!(!home.join("run/send").exists());
        assert_eq!(
            git(&home.join("you/sample.git"), &["branch", "--list"]),
            "* main"
        );
    }
    let plan = json!({"way": "submit", "task": {"kind":"pull", "number":9}});
    let text = publish(home, plan);
    assert!(
        text.contains("/example/sample/pull/9)") && text.contains("adds the change"),
        "{text}"
    );
}

#[test]
fn a_run_ends_with_the_next_step() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let branch = "refs/heads/donagent/issue-7-5";
    let text = publish(home, json!({}));
    let commit = git(&home.join("you/sample.git"), &["rev-parse", branch]);
    assert!(
        text.contains(&format!("/you/sample/commit/{commit}")),
        "{text}"
    );
    // The branch of the project goes first, and then that of the fork.
    let link = "/example/sample/compare/release/1...you:sample:donagent/issue-7-5?quick_pull=1&title=Fix%20the%20%22sum%22%20%28skip%20ci%29%20%26%20more&body=";
    assert!(text.contains(link), "{text}");
    assert!(text.contains("attestations%2F1"), "{text}");
    let end = "%0A%0A%23%23%20Use%20of%20AI%0A%0Aclaude%201.0%20with%20claude-opus-5-6%20wrote%20this%20change%20and%20its%20summary.%0A%0ACloses%20%237)";
    assert!(text.contains(end), "{text}");
    let message = git(
        &home.join("you/sample.git"),
        &["log", "-1", "--format=%an %ae%n%B", &commit],
    );
    let start =
        "you 3+you@users.noreply.github.com\nFix the \"sum\" (skip ci) & more\n\nclaude 1.0 with";
    assert!(message.starts_with(start), "{message}");
    // Neither the title nor the words of the agent turn off the checks.
    let words = ["%5Bskip", "%5Bci"].map(|word| text.contains(word));
    assert!(words == [false; 2] && !message.contains('['), "{text}");

    // A job has no agent, and an issue can have many answers.
    publish(home, json!({"way": "send", "job": "count"}));
    let body = std::fs::read_to_string(home.join("run/send/body.md")).unwrap();
    let end = "\n\nThis is an answer for #7.\n";
    assert!(
        body.contains(") of the job count. GitHub signed") && body.ends_with(end),
        "{body}"
    );
    assert!(!body.contains("AI"), "{body}");

    // An answer to a review goes into the branch of the pull request.
    let task = json!({"kind": "pull", "number": 9});
    let text = publish(home, json!({"task": task, "branch": "fix"}));
    let link = "/you/sample/compare/fix...donagent/pull-9-5?quick_pull=1&title=Answer%20the%20feedback%20on%20pull%20request%209&body=";
    assert!(text.contains(link), "{text}");

    // The project opens this one itself, so the script pushes nothing.
    let text = publish(home, json!({"way": "submit", "fork": "example/sample"}));
    let comment = format!(
        "/donagent submit file://{}/you/runs/actions/runs/5",
        home.display()
    );
    assert!(text.contains(&comment), "{text}");
    // No line of the change leaves its block.
    assert!(text.ends_with("## Change\n\n    +a\n     b# c\n"), "{text}");
    let branches = git(&home.join("you/sample.git"), &["branch", "--list"]);
    assert_eq!(branches, "* main");
}

#[test]
fn a_change_has_the_name_that_the_agent_gave_it() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let words = "Title: Add up \"all\" numbers [skip ci]\n\nNow the sum is right.\n";
    let text = publish_words(home, json!({}), words);
    let link = "?quick_pull=1&title=Add%20up%20%22all%22%20numbers%20%28skip%20ci%29&body=%23%23%20Summary%0A%0ANow%20the%20sum%20is%20right.%0A%0A%23%23%20Tests";
    assert!(text.contains(link), "{text}");
    let branch = "refs/heads/donagent/issue-7-5";
    let message = git(
        &home.join("you/sample.git"),
        &["log", "-1", "--format=%B", branch],
    );
    let start =
        "Add up \"all\" numbers (skip ci)\n\nclaude 1.0 with claude-opus-5-6 worked on issue 7";
    assert!(message.starts_with(start), "{message}");

    // So has one for a pull request, whose own title stays.
    let task = json!({"kind": "pull", "number": 9});
    let plan = json!({"way": "send", "task": task, "branch": "fix"});
    publish_words(home, plan, words);
    let message = std::fs::read_to_string(home.join("run/send/message")).unwrap();
    assert!(
        message.starts_with("Add up \"all\" numbers (skip ci)\n\nclaude 1.0 with"),
        "{message}"
    );

    // The contributor sees what the project will say in their name.
    let plan = json!({"way": "submit", "fork": "example/sample"});
    let text = publish_words(home, plan, words);
    let part = "\n\n## Add up \"all\" numbers (skip ci)\n\nNow the sum is right.\n\n## Change\n";
    assert!(text.contains(part), "{text}");
}
