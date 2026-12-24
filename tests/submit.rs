//! Checks the scripts that turn the run of a contributor into a pull request of the project.
use std::{
    os::unix::fs::PermissionsExt as _,
    path::Path,
    process::{Command, Output},
};

use scripts::ready;
use serde_json::{Value, json};

mod scripts;

/// Runs a script with a stand-in for the program of GitHub, which writes down each change.
fn script(home: &Path, name: &str, arguments: &[&str], event: &Value) -> Output {
    let program = home.join("gh");
    let answers = r#"#!/bin/sh
case "$*" in
*pulls?state=open*) cat others.json ;;
*PATCH*) echo "$*" >>calls.txt ;;
*repos/example/sample/pulls*) echo "$*" >>calls.txt; cat pulls.txt ;;
*--method*) echo "$*" >>calls.txt ;;
*comments*) echo '[]' ;;
*labels=donagent-blocked*) cat marked.json ;;
'pr list'*) cat submitted.json ;;
*) exit 1 ;;
esac
"#;
    std::fs::write(&program, answers).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(home.join("event.json"), event.to_string()).unwrap();
    let path = format!("{}:{}", home.display(), std::env::var("PATH").unwrap());
    Command::new(format!(
        "{}/scripts/submit/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .args(arguments)
    .env("PATH", path)
    .env("GITHUB_EVENT_PATH", home.join("event.json"))
    .env("GITHUB_REPOSITORY", "example/sample")
    .env("GITHUB_SERVER_URL", format!("file://{}", home.display()))
    .current_dir(home)
    .output()
    .unwrap()
}

fn event(comment: &str) -> Value {
    json!({
        "issue": {"number": 7, "state": "open"}, "repository": {"default_branch": "main"},
        "comment": {"body": comment, "user": {"login": "someone", "id": 3, "type": "User"}},
    })
}

fn git(directory: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=x", "-c", "user.email=x@localhost"])
        .arg("-C")
        .arg(directory)
        .args(arguments)
        .output()
        .unwrap();
    assert!(output.status.success(), "{arguments:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

#[test]
fn only_branches_of_closed_submissions_go() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let pull = |state: &str, commit: &str, login: &str| json!({"state": state, "head": {"sha": commit}, "user": {"login": login}});
    let robot = "github-actions[bot]";
    for (index, (branch, pulls, below, goes)) in [
        (
            "donagent/3/issue-7-9",
            json!([pull("closed", "a", robot)]),
            0,
            true,
        ),
        // It is still open, or was opened again for the same branch.
        (
            "donagent/3/issue-7-9",
            json!([pull("open", "a", robot)]),
            0,
            false,
        ),
        (
            "donagent/3/issue-7-9",
            json!([pull("closed", "a", robot), pull("open", "a", robot)]),
            0,
            false,
        ),
        // Someone pushed a commit since, or opened the pull request without Submit.
        (
            "donagent/3/issue-7-9",
            json!([pull("closed", "b", robot)]),
            0,
            false,
        ),
        (
            "donagent/3/issue-7-9",
            json!([pull("closed", "a", "someone")]),
            0,
            false,
        ),
        // Another run is about to open it, and another pull request builds on it.
        ("donagent/3/issue-7-9", json!([]), 0, false),
        (
            "donagent/3/issue-7-9",
            json!([pull("closed", "a", robot)]),
            1,
            false,
        ),
        // Runs in the project itself name their branches like this.
        (
            "donagent/issue-7-9",
            json!([pull("closed", "a", robot)]),
            0,
            false,
        ),
        (
            "donagent/3/other",
            json!([pull("closed", "a", robot)]),
            0,
            false,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let cases = format!(
            "*matching-refs*) echo 'a {branch}' ;;\n*state=all*'head=example:{branch}'*) echo '{pulls}' ;;\n*state=open*'base={branch}'*) echo {below} ;;\n"
        );
        let output = scripts::script(home, "submit/clean", &[], &cases, &[]);
        assert!(output.status.success(), "{index} {output:?}");
        let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
        let call = format!("--method DELETE repos/example/sample/git/refs/heads/{branch} ");
        assert_eq!(calls.contains(&call), goes, "{index} {calls}");
        assert_eq!(calls.is_empty(), !goes);
    }
}

#[test]
fn only_a_link_to_a_run_is_taken_from_a_comment() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let ask = |event: &Value, marked: Value, submitted: Value| {
        std::fs::write(home.join("marked.json"), marked.to_string()).unwrap();
        std::fs::write(home.join("submitted.json"), submitted.to_string()).unwrap();
        let output = script(home, "ask", &[], event);
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let (good, none) = (
        "/donagent submit https://github.com/someone/donagent/actions/runs/9",
        json!([]),
    );
    let found = "run=someone/donagent/actions/runs/9\n";
    for text in [good.to_owned(), format!("{good}/attempts/2 \n")] {
        assert_eq!(ask(&event(&text), none.clone(), none.clone()), found);
    }
    for text in [
        "/donagent submit",
        "/donagent submit https://example.org/a/b/actions/runs/9",
        "/donagent submit https://github.com/a/../actions/runs/9",
        "/donagent submit https://github.com/a/b/actions/runs/9\nrun=x",
        "/donagent submit https://github.com/a/$(id)/actions/runs/9",
    ] {
        assert_eq!(ask(&event(text), none.clone(), none.clone()), "", "{text}");
    }
    // The label on anything of the person, or on what the project opened for them, blocks them.
    let label = |branch: &str| json!([{"headRefName": branch, "isCrossRepository": false}]);
    let good = event(good);
    assert_eq!(ask(&good, json!([{"number": 1}]), none.clone()), "");
    assert_eq!(ask(&good, none.clone(), label("donagent/3/issue-1-2")), "");
    assert_eq!(ask(&good, none, label("donagent/33/issue-1-2")), found);
}

#[test]
fn a_change_becomes_one_commit_on_a_new_branch() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let project = home.join("example/sample.git");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("a.txt"), "one\n").unwrap();
    git(&project, &["init", "--quiet", "--initial-branch=main"]);
    git(&project, &["add", "--all"]);
    git(&project, &["commit", "--quiet", "--no-verify", "-m", "x"]);
    let base = git(&project, &["rev-parse", "HEAD"]);
    std::fs::write(project.join("a.txt"), "two\n").unwrap();
    let patch = git(&project, &["diff", "--full-index"]) + "\n";
    git(&project, &["add", "--all"]);
    let tree = git(&project, &["write-tree"]);

    let open = |name: &str, kind: &str, tree: &str, pulls: &str| {
        let directory = home.join(name);
        std::fs::create_dir(&directory).unwrap();
        let facts = json!({
            "kind": kind, "number": 7, "base": base, "tree": tree, "patch": "p",
            "branch": format!("donagent/3/issue-7-{name}"), "title": "Fix `$(id)`", "message": "Words", "pulls": 2, "single": true,
        });
        for (file, text) in [
            ("submission.json", facts.to_string()),
            ("body.md", "Text".into()),
            ("change.patch", patch.clone()),
        ] {
            std::fs::write(directory.join(file), text).unwrap();
        }
        std::fs::write(home.join("pulls.txt"), pulls).unwrap();
        let others = home.join("others.json");
        if !others.exists() {
            std::fs::write(others, "[]").unwrap();
        }
        std::fs::write(home.join("calls.txt"), "").unwrap();
        let output = script(home, "open", &[directory.to_str().unwrap()], &event(""));
        let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
        let printed = String::from_utf8(output.stdout.clone()).unwrap();
        assert!(printed.is_empty() || output.status.success(), "{output:?}");
        (output.status.success(), printed, calls)
    };
    let (good, printed, calls) = open("1", "issue", &tree, "12\n");
    assert!(good && printed == "number=12\n", "{printed}");
    assert!(calls.contains("head=donagent/3/issue-7-1") && calls.contains("base=main"));
    let format = "--format=%P|%T|%an|%ae|%cn|%s";
    let commit = git(&project, &["log", "-1", format, "donagent/3/issue-7-1"]);
    let person = "someone|3+someone@users.noreply.github.com|github-actions[bot]";
    assert_eq!(commit, format!("{base}|{tree}|{person}|Fix `$(id)`"));

    // Another submission at the same time was faster, so this one gives way. Its own number is 12.
    let other = |number: u64, login: &str, id: u64, branch: &str, fork: u64| json!({"number": number, "user": {"login": login, "id": id}, "head": {"ref": branch, "repo": {"id": fork}}, "base": {"repo": {"id": 1}}});
    let robot = "github-actions[bot]";
    for (index, (others, reason)) in [
        (
            vec![other(11, robot, 9, "donagent/3/issue-7-8", 1)],
            "#11 is open for this issue",
        ),
        (
            vec![
                other(10, robot, 9, "donagent/3/issue-5-8", 1),
                other(11, "someone", 3, "donagent/issue-6-8", 2),
            ],
            "the limit is 2",
        ),
        // Later ones, those of others, and what only looks like a submission do not count.
        (
            vec![
                other(13, robot, 9, "donagent/3/issue-7-8", 1),
                other(10, robot, 9, "donagent/33/issue-7-8", 1),
                other(9, robot, 9, "donagent/3/issue-7-8", 2),
                other(8, "other", 4, "donagent/issue-7-8", 2),
                other(7, robot, 9, "donagent/3/issue-77-8", 1),
            ],
            "",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        std::fs::write(home.join("others.json"), json!(others).to_string()).unwrap();
        let name = format!("4{index}");
        let (good, _, calls) = open(&name, "issue", &tree, "12\n");
        let branch = git(
            &project,
            &["branch", "--list", &format!("donagent/3/issue-7-{name}")],
        );
        assert_eq!(good, reason.is_empty(), "{calls}");
        assert_eq!(branch.is_empty(), !good);
        assert_eq!(calls.contains("PATCH repos/example/sample/pulls/12"), !good);
        let answer = home.join(&name).join("comment.md");
        assert!(std::fs::read_to_string(answer).unwrap().contains(reason));
    }
    std::fs::remove_file(home.join("others.json")).unwrap();

    // A patch that gives other files than the record says goes nowhere.
    let (good, _, calls) = open("2", "issue", &base, "13\n");
    assert!(!good && calls.is_empty(), "{calls}");
    assert!(git(&project, &["branch", "--list", "donagent/3/issue-7-2"]).is_empty());

    // The change of a run on a pull request joins its branch, but only while nothing else has.
    git(&project, &["branch", "donagent/3/issue-7-3", &base]);
    let (good, printed, calls) = open("3", "pull", &tree, "");
    assert!(good && printed == "number=7\n", "{printed}");
    assert!(calls.contains("issues/7/comments") && !calls.contains("/pulls"));
    let newer = git(&project, &["rev-parse", "donagent/3/issue-7-3"]);
    assert_eq!(git(&project, &["rev-parse", &format!("{newer}^")]), base);
    std::fs::remove_dir_all(home.join("3")).unwrap();
    std::fs::write(project.join("a.txt"), "three\n").unwrap();
    git(
        &project,
        &["checkout", "--quiet", "--force", "donagent/3/issue-7-3"],
    );
    git(
        &project,
        &[
            "commit",
            "--quiet",
            "--no-verify",
            "--allow-empty",
            "-m",
            "y",
        ],
    );
    let newest = git(&project, &["rev-parse", "HEAD"]);
    let (good, _, calls) = open("3", "pull", &tree, "");
    assert!(!good && calls.contains("issues/7/comments"), "{calls}");
    assert_eq!(
        git(&project, &["rev-parse", "donagent/3/issue-7-3"]),
        newest
    );
}
