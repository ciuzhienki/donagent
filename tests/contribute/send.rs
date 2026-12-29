//! Publishes the change of a run from the machine of the contributor.
use std::{fs::File, path::Path};

use serde_json::{Value, json};

use crate::{
    git, program,
    publish::publish,
    scripts::{HEAD, command, ready, script},
    write,
};

pub(super) const RUN: &str = "https://github.com/you/runs/actions/runs/5";

mod github;
pub(super) mod proof;

/// Makes the project of a finished run, whose files the workflow handed over.
fn finish(home: &Path, task: &Value) {
    let plan = json!({"way": "send", "fork": "example/sample", "task": task});
    let text = publish(home, plan);
    let commands = format!(
        "curl --fail --remote-name https://raw.githubusercontent.com/ciuzhienki/donagent/{HEAD}/scripts/send &&\nbash send file://{}/you/runs/actions/runs/5\n",
        home.display()
    );
    assert!(text.contains(&commands), "{text}");
    assert!(text.ends_with("## Change\n\n    +a\n     b# c\n"), "{text}");
    let (from, to) = ("run/base.git", "github/example/sample.git");
    git(home, &["clone", "--quiet", "--bare", from, to]);
    let change = std::fs::read_to_string(home.join("run/change.json")).unwrap();
    let change: Value = serde_json::from_str(&change).unwrap();
    let tree = change["tree"].as_str().unwrap();
    let patch = git(&home.join(from), &["diff", "--binary", "HEAD", tree]);
    write(&home.join("run/send/change.patch"), &format!("{patch}\n"));
    write(&home.join("project.json"), r#"{"id":10}"#);
    proof::signed(home, task, false);
    program(&home.join("sleep"), "#!/bin/sh\n[ \"$1\" = 1 ]\n");
    let mut work = json!({"state": "open", "number": task["number"], "user": {"id": 3}});
    if task["kind"] == "pull" {
        work["head"] = json!({
            "repo": {"full_name": "you/sample"}, "ref": "fix", "sha": git(&home.join(from), &["rev-parse", "HEAD"])
        });
        work["base"] = json!({"repo": {"full_name": "example/sample"}});
    } else {
        work["html_url"] = json!("https://github.com/example/sample/issues/7");
    }
    write(&home.join("work.json"), &work.to_string());
}

/// Sends the run, answers the question, and returns what the script prints and the calls that change something.
fn send(home: &Path, arguments: &[&str], answer: &str) -> (bool, String, String) {
    to(home, "example/sample", "you/sample", arguments, answer)
}

pub(super) fn to(
    home: &Path,
    project: &str,
    fork: &str,
    arguments: &[&str],
    answer: &str,
) -> (bool, String, String) {
    write(&home.join("answer"), answer);
    // Neither the settings nor the hooks of the person may change what they publish.
    write(
        &home.join(".gitconfig"),
        &format!(
            "[apply]\n\twhitespace = fix\n[core]\n\tautocrlf = true\n\thooksPath = {}\n[url \"file://{}/github/\"]\n\tinsteadOf = https://github.com/\n",
            home.join("hooks").display(),
            home.display()
        ),
    );
    // A version manager may need its own settings to find jq.
    let own = std::env::var("HOME").unwrap();
    let editor = format!("{} --wait", home.join("editor").display());
    let facts = [
        ("HOME", home.to_str().unwrap()),
        ("OWN_HOME", &own),
        ("GIT_EDITOR", &editor),
    ];
    let cases = github::replies(project, fork);
    let mut command = command(home, "send", arguments, &cases, &facts);
    let index = home.join("local-index");
    let output = command
        .env("GIT_INDEX_FILE", &index)
        .stdin(File::open(home.join("answer")).unwrap())
        .output()
        .unwrap();
    assert!(!index.exists());
    let printed = [output.stdout, output.stderr].concat();
    let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
    (
        output.status.success(),
        String::from_utf8(printed).unwrap(),
        calls,
    )
}

#[test]
fn a_contributor_publishes_a_run_from_their_machine() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    finish(home, &json!({"kind": "issue", "number": 7}));
    let trap = home.join("trap");
    program(
        &home.join("hooks/pre-push"),
        &format!("#!/bin/sh\ntouch {}\n", trap.display()),
    );

    // Nothing happens before the answer, which comes after the change and the text of the pull request.
    for answer in ["n\n", "yesterday\n", "\n", ""] {
        let (sent, printed, calls) = send(home, &[RUN], answer);
        assert!(!sent && calls.is_empty(), "{printed} {calls}");
        let change = printed.find("\n-one\n+two\n").unwrap();
        let text = printed.find("Now the sum is right.").unwrap();
        assert!(change < text, "{printed}");
        assert!(
            printed.contains("https://github.com/example/sample/issues/7"),
            "{printed}"
        );
        assert!(printed.contains("donagent/issue-7-5"), "{printed}");
        assert!(printed.contains(&format!("{RUN}/attempts/2")), "{printed}");
        assert!(
            printed.contains("you <3+you@users.noreply.github.com>"),
            "{printed}"
        );
    }
    for link in [RUN.to_owned(), format!("{RUN}/attempts/2/")] {
        let (sent, printed, calls) = send(home, &[&link, "--draft", "--dry-run"], "yes\n");
        assert!(sent && calls.is_empty(), "{printed} {calls}");
        assert!(
            printed.contains("Preview only") && printed.contains("+two"),
            "{printed}"
        );
        assert!(!home.join("github/you/sample.git").exists());
    }

    // If opening the pull request fails, a second start picks up at the same commit.
    let branch = "refs/heads/donagent/issue-7-5";
    write(&home.join("fail"), "");
    let mut commits = Vec::new();
    for retry in [false, true] {
        let (sent, printed, calls) = send(home, &[RUN, "--draft"], "y\n");
        assert_eq!(sent, retry, "{printed}");
        if retry {
            assert!(
                printed.ends_with("https://github.com/example/sample/pull/8\n"),
                "{printed}"
            );
        } else {
            assert!(
                printed.contains("donagent/issue-7-5 is on you/sample"),
                "{printed}"
            );
        }
        let start = "pr|create|--repo|example/sample|--head|you:donagent/issue-7-5|--title|Fix the \"sum\" (skip ci) & more|--body-file|";
        let (forks, create) = calls.split_once('\n').unwrap();
        assert!(forks.contains("default_branch_only=true"), "{calls}");
        assert!(
            create.starts_with(start) && create.ends_with("|--draft|"),
            "{calls}"
        );
        commits.push(git(
            &home.join("github/you/sample.git"),
            &["log", "-1", "--format=%H %P %T%n%an %ae%n%B", branch],
        ));
    }
    let [first, second] = commits.try_into().unwrap();
    assert_eq!(first, second);
    let read = |name: &str| std::fs::read_to_string(home.join("run").join(name)).unwrap();
    let plan: Value = serde_json::from_str(&read("plan.json")).unwrap();
    let change: Value = serde_json::from_str(&read("change.json")).unwrap();
    // The result lists this parent and these files.
    let [base, tree] = [&plan["base"], &change["tree"]].map(|hash| hash.as_str().unwrap());
    let text = format!(
        " {base} {tree}\nyou 3+you@users.noreply.github.com\nFix the \"sum\" (skip ci) & more\n\nclaude 1.0 with claude-opus-5-6 worked on issue 7 in "
    );
    assert!(first.contains(&text), "{first}");
    assert!(!trap.exists(), "a hook ran");
}

#[test]
fn a_project_gets_what_it_expects_of_each_pull_request() {
    if !ready() {
        return;
    }
    let signed = json!({"parents": [{}], "commit": {"message": "Fix\n\nSigned-off-by: a <b>\n"}});
    let merge = json!({"parents": [{}, {}], "commit": {"message": "Merge"}});
    let other = json!({"parents": [{}], "commit": {"message": "Fix"}});
    let few = json!([signed, other, other]);
    let most = json!([signed, merge, merge, signed, other]);
    let template = json!({"pullRequestTemplates": [{"body": "## Checklist\r\n\r\n- [ ] Tried"}]});
    let vouched = "\n\nSigned-off-by: you <3+you@users.noreply.github.com>";
    let filled = "\nCloses #7\n\n## Checklist\n\n- [ ] Tried\nI did.\n";
    for (guest, commits, answers, message, body) in [
        (true, &most, "y\ny\ny\n", vouched, filled),
        (true, &most, "n\n\ny\n", "/runs/5", "\nCloses #7\n"),
        // Nobody asks what the project does not need.
        (true, &few, "y\ny\n", "/runs/5", filled),
        (false, &few, "y\n", "/runs/5", "\nCloses #7\n"),
    ] {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        finish(home, &json!({"kind": "issue", "number": 7}));
        let facts = home.join("run/send/facts");
        let text = std::fs::read_to_string(&facts).unwrap();
        assert!(text.ends_with(" false\n"), "{text}");
        write(&facts, &text.replace("false", &guest.to_string()));
        proof::signed(home, &json!({"kind":"issue","number":7}), guest);
        write(&home.join("commits.json"), &commits.to_string());
        write(&home.join("templates.json"), &template.to_string());
        let editor = "#!/bin/sh\n[ \"$1\" = --wait ] && echo 'I did.' >>\"$2\"\n";
        program(&home.join("editor"), editor);
        let (sent, printed, _) = send(home, &[RUN], answers);
        assert!(sent, "{printed}");
        let fork = home.join("github/you/sample.git");
        let log = ["log", "-1", "--format=%B", "donagent/issue-7-5"];
        assert!(git(&fork, &log).trim_end().ends_with(message), "{printed}");
        let text = std::fs::read_to_string(home.join("body.md")).unwrap();
        assert!(text.ends_with(body), "{text}");
        assert!(printed.contains(body), "{printed}");
    }
}

#[test]
fn a_contributor_adds_a_run_to_their_pull_request() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    finish(home, &json!({"kind": "pull", "number": 9}));
    let (project, fork) = (
        "github/example/sample.git",
        home.join("github/you/sample.git"),
    );
    git(
        home,
        &[
            "clone",
            "--quiet",
            "--bare",
            project,
            "github/you/sample.git",
        ],
    );
    git(&fork, &["branch", "fix", "main"]);
    let work = home.join("work.json");
    let good: Value = serde_json::from_str(&std::fs::read_to_string(&work).unwrap()).unwrap();
    let base = git(&fork, &["rev-parse", "main"]);
    for (field, value, reason) in [
        ("/state", json!("closed"), "not open"),
        ("/user/id", json!(4), "author"),
        ("/number", json!(11), "pull request"),
        (
            "/base/repo/full_name",
            json!("other/project"),
            "pull request",
        ),
        ("/head/repo", Value::Null, "request 9 is gone."),
        ("/head/ref", json!("bad ref"), "branch"),
        (
            "/head/sha",
            json!("1".repeat(base.len())),
            "start a new run",
        ),
    ] {
        let mut bad = good.clone();
        *bad.pointer_mut(field).unwrap() = value;
        write(&work, &bad.to_string());
        let (sent, printed, calls) = send(home, &[RUN], "y\n");
        assert!(
            !sent && calls.is_empty() && printed.contains(reason),
            "{field}: {printed} {calls}"
        );
        assert_eq!(git(&fork, &["rev-parse", "fix"]), base);
    }
    write(&work, &good.to_string());
    let (sent, printed, calls) = send(home, &[RUN, "--dry-run"], "yes\n");
    assert!(
        sent && calls.is_empty() && printed.contains("Preview only"),
        "{printed} {calls}"
    );
    assert!(
        printed.contains("you/sample") && printed.contains("fix"),
        "{printed}"
    );
    assert_eq!(git(&fork, &["rev-parse", "fix"]), base);
    // While the contributor reads the change, the pull request can close.
    write(&home.join("later.json"), r#"{"state":"closed"}"#);
    let (sent, printed, calls) = send(home, &[RUN], "yes\n");
    assert!(
        !sent && calls.is_empty() && printed.contains("changed while"),
        "{printed} {calls}"
    );
    assert_eq!(git(&fork, &["rev-parse", "fix"]), base);
    write(&work, &good.to_string());
    let (sent, printed, calls) = send(home, &[RUN], "yes\n");
    assert!(sent && calls.is_empty(), "{printed} {calls}");
    assert!(printed.ends_with("/example/sample/pull/9\n"), "{printed}");
    let commit = git(&fork, &["log", "-1", "--format=%P %s", "fix"]);
    assert_eq!(
        commit,
        format!("{base} Answer the feedback on pull request 9")
    );
    let mut done = good.clone();
    done["head"]["sha"] = json!(git(&fork, &["rev-parse", "fix"]));
    write(&work, &done.to_string());
    let (sent, printed, calls) = send(home, &[RUN], "");
    assert!(
        sent && calls.is_empty() && printed.contains("already"),
        "{printed} {calls}"
    );
    write(&work, &good.to_string());

    // Someone has pushed to it since.
    let other = git(
        &fork,
        &["commit-tree", "main^{tree}", "-p", "main", "-m", "x"],
    );
    git(&fork, &["update-ref", "refs/heads/fix", &other]);
    let (sent, printed, _) = send(home, &[RUN], "y\n");
    assert!(!sent && printed.contains("start a new run"), "{printed}");
    assert_eq!(git(&fork, &["rev-parse", "fix"]), other);
    // The branch can also disappear after the last check. Publishing must not create it again.
    git(&fork, &["branch", "-D", "fix"]);
    let (sent, printed, _) = send(home, &[RUN], "y\n");
    assert!(!sent && printed.contains("start a new run"), "{printed}");
    assert_eq!(git(&fork, &["branch", "--list", "fix"]), "");

    // A contributor with write access can own a pull request on a branch of the project.
    let project = home.join(project);
    git(&project, &["branch", "topic/fix", "main"]);
    let mut inside = good;
    inside["head"]["repo"]["full_name"] = json!("example/sample");
    inside["head"]["ref"] = json!("topic/fix");
    write(&work, &inside.to_string());
    let (sent, printed, calls) = send(home, &[RUN], "Y\n");
    assert!(
        sent && calls.is_empty() && printed.contains("example/sample on branch topic/fix"),
        "{printed} {calls}"
    );
    assert_eq!(git(&project, &["rev-parse", "topic/fix^"]), base);
}

#[test]
fn only_the_listed_change_of_an_own_run_is_sent() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    finish(home, &json!({"kind": "issue", "number": 7}));
    for (run, reason) in [
        (
            "https://github.com/other/runs/actions/runs/5",
            "does not belong to you",
        ),
        (
            "https://github.com/you/runs/actions/runs/6",
            "left nothing to send",
        ),
        ("https://example.com/you/runs/actions/runs/5", "usage: "),
        ("https://github.com/you/runs/actions/runs/5x", "usage: "),
        (
            "https://github.com/you/runs/actions/runs/5/attempts/1",
            "latest attempt",
        ),
    ] {
        let (sent, printed, calls) = send(home, &[run], "y\n");
        assert!(
            !sent && calls.is_empty() && printed.contains(reason),
            "{printed}"
        );
    }
    for option in ["--repo=another/project", "-R", "--head", "-Hbranch"] {
        let (sent, printed, calls) = send(home, &[RUN, option], "y\n");
        assert!(
            !sent && calls.is_empty() && printed.contains("Leave out"),
            "{printed}"
        );
    }
    let patch = home.join("run/send/change.patch");
    let text = std::fs::read_to_string(&patch).unwrap();
    write(&patch, &text.replace("+two", "+three"));
    let (sent, printed, calls) = send(home, &[RUN], "y\n");
    assert!(!sent && calls.is_empty(), "{printed}");
    assert!(printed.contains("does not match"), "{printed}");
    let output = script(home, "send", &[], "", &[]);
    assert_eq!(output.status.code(), Some(2));
    // Without a login, the advice of GitHub CLI is all that anyone needs.
    let strange = "'api user'*) echo 'log in first' >&2; exit 4 ;;\n";
    let output = script(home, "send", &[RUN], strange, &[]);
    assert!(!output.status.success());
    assert_eq!(output.stderr, b"log in first\n");
}

#[test]
fn a_contributor_only_sends_a_complete_result_for_open_work() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    finish(home, &json!({"kind": "issue", "number": 7}));
    let refuse = |reason: &str| {
        let (sent, printed, calls) = send(home, &[RUN], "yes\n");
        assert!(
            !sent && calls.is_empty() && printed.contains(reason),
            "{reason}: {printed} {calls}"
        );
        assert!(!home.join("github/you/sample.git").exists());
    };
    for (name, field, value, reason) in [
        ("result", "actor", json!({"id": 4}), "who started"),
        ("result", "conclusion", Value::Null, "finish"),
        ("result", "conclusion", json!("failure"), "finish"),
        ("work", "state", json!("closed"), "open issue"),
        ("work", "pull_request", json!({}), "open issue"),
        (
            "work",
            "html_url",
            json!("https://github.com/example/sample/issues/9"),
            "open issue",
        ),
    ] {
        let file = home.join(format!("{name}.json"));
        let text = std::fs::read_to_string(&file).unwrap();
        let mut bad: Value = serde_json::from_str(&text).unwrap();
        bad[field] = value;
        write(&file, &bad.to_string());
        refuse(reason);
        write(&file, &text);
    }
    write(&home.join("later.json"), r#"{"state":"closed"}"#);
    refuse("open issue");
    let files = home.join("run/send");
    for name in ["facts", "change.patch", "message", "body.md"] {
        let file = files.join(name);
        let text = std::fs::read_to_string(&file).unwrap();
        write(&file, "");
        refuse(name);
        write(&file, &text);
    }
    write(&files.join("message"), "  \n\nOnly a body\n");
    refuse("title");
    write(&files.join("message"), "A title\n");
    let facts = files.join("facts");
    let text = std::fs::read_to_string(&facts).unwrap();
    for (field, value) in [
        (0, "example/.."),
        (1, "main"),
        (2, "12345"),
        (3, "other"),
        (4, "0"),
        (5, "later"),
        (6, ""),
        (6, "false extra"),
        (6, "false\nextra"),
    ] {
        let mut words: Vec<_> = text.split_whitespace().collect();
        words[field] = value;
        write(&facts, &format!("{}\n", words.join(" ")));
        refuse("facts");
    }
}
