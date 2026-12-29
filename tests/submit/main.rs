//! Checks the scripts that turn the run of a contributor into a pull request of the project.
use std::{
    path::Path,
    process::{Command, Output},
};

use scripts::ready;
use serde_json::{Value, json};

#[path = "../scripts/again.rs"]
mod again;
mod check;
mod open;
#[path = "../scripts/mod.rs"]
mod scripts;

/// Runs a script with a stand-in for the program of GitHub, which writes down each change.
fn script(home: &Path, name: &str, arguments: &[&str], event: &Value) -> Output {
    let answers = r#"case "$*" in
*pulls?state=open*) cat others.json ;;
*PATCH*) echo "$*" >>calls.txt ;;
*repos/example/sample/pulls*) echo "$*" >>calls.txt; cat pulls.txt ;;
*--method*) echo "$*" >>calls.txt ;;
*comments*) echo '[]' ;;
*collaborators/*/permission*) echo '{"permission":"none"}' ;;
*donagent-moderation.json*) echo '{}' ;;
*labels=donagent-quality*) echo '[]' ;;
*labels=donagent-blocked*) cat marked.json ;;
'pr list'*) cat submitted.json ;;
*) exit 1 ;;
esac"#;
    scripts::program(home, "gh", answers);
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
    .env("GITHUB_RUN_ID", "1")
    .envs(scripts::GIT)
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
fn whoever_asked_hears_of_a_failure_too() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let output = script(home, "failed", &[], &event("/donagent take"));
    assert!(output.status.success(), "{output:?}");
    let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
    assert!(calls.contains("repos/example/sample/issues/7/comments"));
    assert!(calls.contains("body=@someone, ") && calls.contains("/actions/runs/1)"));
}

#[test]
fn a_project_with_the_other_hash_gets_the_same() {
    again::with_sha_256(&["a_change_becomes"]);
}
