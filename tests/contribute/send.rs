//! Publishes the change of a run from the machine of the contributor.
use std::{fs::File, path::Path};

use serde_json::{Value, json};

use crate::{
    git, program,
    publish::publish,
    scripts::{HEAD, command, ready, script},
    write,
};

const RUN: &str = "https://github.com/you/runs/actions/runs/5";

/// What GitHub and its client do. A new fork needs a moment, and has all commits of the project, but no branch with the newest ones.
const CASES: &str = r#"'api user --jq'*) echo you 3 ;;
'run download 5 --repo you/runs --name donagent-send --dir '*) for last; do :; done; cp run/send/* "$last" ;;
*'repos/example/sample/forks'*)
  echo "$*" >>calls.txt
  [ -d github/you/sample.git ] || {
    git init --quiet --bare --object-format="$(git --git-dir=github/example/sample.git rev-parse --show-object-format)" github/you/sample.git
    echo "$PWD/github/example/sample.git/objects" >github/you/sample.git/objects/info/alternates
  }
  echo you/sample ;;
*'repos/you/sample/git/refs'*)
  [ -e created ] || { touch created; echo 'gh: Git Repository is empty. (HTTP 409)' >&2; exit 1; }
  for word; do case $word in ref=*) ref=${word#ref=} ;; sha=*) sha=${word#sha=} ;; esac; done
  ! git --git-dir=github/you/sample.git show-ref --quiet --verify "$ref" || { echo 'gh: Reference already exists (HTTP 422)' >&2; exit 1; }
  git --git-dir=github/you/sample.git update-ref "$ref" "$sha" ;;
*'repos/example/sample/pulls/9'*) [ -e gone ] && echo null fix || echo you/sample fix ;;
*'repos/example/sample/commits?per_page=30 --jq '*) [ ! -e commits.json ] || HOME=$OWN_HOME jq --raw-output "$4" commits.json ;;
'repo view example/sample --json pullRequestTemplates --jq '*) HOME=$OWN_HOME jq --raw-output "$7" templates.json ;;
'pr create'*)
  printf '%s|' "$@" >>calls.txt
  for word; do case $word in */body.md) cp "$word" body.md ;; esac; done
  echo https://github.com/example/sample/pull/8 ;;
'auth git-credential'*) ;;
"#;

/// Makes the project of a finished run, whose files the workflow handed over.
fn finish(home: &Path, task: &Value) {
    let plan = json!({"way": "send", "fork": "example/sample", "task": task});
    let text = publish(home, plan);
    let commands = format!(
        "curl --remote-name https://raw.githubusercontent.com/ciuzhienki/donagent/{HEAD}/scripts/send\nbash send file://{}/you/runs/actions/runs/5\n",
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
}

/// Sends the run, answers the question, and returns what the script prints and the calls that change something.
fn send(home: &Path, arguments: &[&str], answer: &str) -> (bool, String, String) {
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
    let mut command = command(home, "send", arguments, CASES, &facts);
    let output = command
        .stdin(File::open(home.join("answer")).unwrap())
        .output()
        .unwrap();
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
    for answer in ["n\n", "\n", ""] {
        let (sent, printed, calls) = send(home, &[RUN], answer);
        assert!(!sent && calls.is_empty(), "{printed} {calls}");
        let change = printed.find("\n-one\n+two\n").unwrap();
        let text = printed.find("Now the sum is right.").unwrap();
        assert!(change < text, "{printed}");
    }

    // A second start goes on where the first one stopped.
    let branch = "refs/heads/donagent/issue-7-5";
    let mut commits = Vec::new();
    for _ in 0..2 {
        let (sent, printed, calls) = send(home, &[RUN, "--draft"], "y\n");
        assert!(sent, "{printed}");
        let link = "https://github.com/example/sample/pull/8\n";
        assert!(printed.ends_with(link), "{printed}");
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
    // GitHub signed this commit and these files.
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
    let (sent, printed, calls) = send(home, &[RUN], "yes\n");
    assert!(sent && calls.is_empty(), "{printed} {calls}");
    assert!(printed.ends_with("/example/sample/pull/9\n"), "{printed}");
    let commit = git(&fork, &["log", "-1", "--format=%P %s", "fix"]);
    let base = git(&fork, &["rev-parse", "main"]);
    assert_eq!(
        commit,
        format!("{base} Answer the feedback on pull request 9")
    );

    // Someone has pushed to it since.
    let other = git(
        &fork,
        &["commit-tree", "main^{tree}", "-p", "main", "-m", "x"],
    );
    git(&fork, &["update-ref", "refs/heads/fix", &other]);
    let (sent, printed, _) = send(home, &[RUN], "y\n");
    assert!(!sent && printed.contains("start a new run"), "{printed}");
    assert_eq!(git(&fork, &["rev-parse", "fix"]), other);
    write(&home.join("gone"), "");
    let (sent, printed, _) = send(home, &[RUN], "y\n");
    assert!(
        !sent && printed.ends_with("request 9 is gone.\n"),
        "{printed}"
    );
}

#[test]
fn only_the_signed_change_of_an_own_run_is_sent() {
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
    ] {
        let (sent, printed, calls) = send(home, &[run], "y\n");
        assert!(
            !sent && calls.is_empty() && printed.contains(reason),
            "{printed}"
        );
    }
    let patch = home.join("run/send/change.patch");
    let text = std::fs::read_to_string(&patch).unwrap();
    write(&patch, &text.replace("+two", "+three"));
    let (sent, printed, calls) = send(home, &[RUN], "y\n");
    assert!(!sent && calls.is_empty(), "{printed}");
    assert!(
        printed.contains("not the one that the run signed"),
        "{printed}"
    );
    let output = script(home, "send", &[], CASES, &[]);
    assert_eq!(output.status.code(), Some(2));
    // Without a login, the advice of GitHub CLI is all that anyone needs.
    let strange = "'api user'*) echo 'log in first' >&2; exit 4 ;;\n";
    let output = script(home, "send", &[RUN], strange, &[]);
    assert!(!output.status.success());
    assert_eq!(output.stderr, b"log in first\n");
}
