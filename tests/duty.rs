//! Checks the scripts that help maintainers with open work.
mod scripts;

use std::{path::Path, process::Output};

use scripts::{ready, script};
use serde_json::{Value, json};

const BASE: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

/// Puts the program and a policy into the directory of a run.
fn program(home: &Path, duty: &str) {
    std::fs::create_dir_all(home.join("run/bin")).unwrap();
    let link = home.join("run/bin/donagent");
    if !link.exists() {
        std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_donagent"), link).unwrap();
    }
    let policy = format!(
        "label = \"help\"\n[duty]\n{duty}\n[environment]\nimage = \"a@sha256:{}\"\ntest = \"true\"\n",
        "a".repeat(64)
    );
    std::fs::write(home.join("policy.toml"), policy).unwrap();
}

fn says(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

#[test]
fn a_look_lists_what_the_label_of_the_policy_finds() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    program(home, "");
    let pull = |number: u64, time: &str| json!({"number": number, "title": "a", "updatedAt": time, "files": {"totalCount": 1, "nodes": [{"path": "a.rs"}]}});
    let open = json!({"data": {"repository": {
        "pullRequests": {"totalCount": 2, "nodes": [pull(1, "2020-01-01T00:00:00Z"), pull(2, "2999-01-01T00:00:00Z")]},
        "issues": {"totalCount": 0, "nodes": []},
    }}});
    std::fs::write(home.join("open.json"), open.to_string()).unwrap();
    let cases =
        "*donagent.toml*) cat policy.toml ;;\n'api graphql'*'labels[]=help') cat open.json ;;\n";
    let output = script(home, "duty/look", &["run"], cases, &[]);
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("- #1, #2: `a.rs`\n"), "{text}");
    assert!(text.contains("- #1 `a`, last changed on 2020-01-01") && !text.contains("- #2 `a`"));
    std::fs::write(
        home.join("policy.toml"),
        include_str!("../.github/donagent.toml"),
    )
    .unwrap();
    let cases = cases.replace("labels[]=help", "name=sample");
    let output = script(home, "duty/look", &["run"], &cases, &[]);
    assert!(output.status.success(), "{output:?}");
}

#[test]
fn advice_needs_open_work_and_a_policy_that_allows_it() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    program(home, "review = true");
    let write = |name: &str, value: &Value| {
        std::fs::write(home.join(name), value.to_string()).unwrap();
    };
    let pull = |state: &str, branch: &str| {
        write(
            "pull.json",
            &json!({"number": 7, "title": "A title", "body": "words", "state": state, "base": {"ref": branch, "sha": "b"}, "head": {"sha": "h"}}),
        );
    };
    let plan = |task: &str, number: &str, base: &str, rehearse: &str| {
        let cases = format!(
            "*donagent.toml*) cat policy.toml ;;\n'api repos/example/sample --jq'*) echo 1 main ;;\n*compare/b...h*) echo {BASE} ;;\n*compare/{BASE}...main*) echo {base} ;;\n*.diff*pulls/7) cat change.patch ;;\n*pulls/7*--jq*) echo h ;;\n*pulls/7) cat pull.json ;;\n*issues/7) cat issue.json ;;\n*commits/main*) echo {BASE} ;;\n"
        );
        let facts = [
            ("TASK", task),
            ("NUMBER", number),
            ("AGENT", "claude"),
            ("PROVIDER", ""),
            ("MODEL", "claude-opus-5-6"),
            ("EFFORT", "high"),
            ("REHEARSE", rehearse),
        ];
        script(home, "duty/plan", &["run"], &cases, &facts)
    };
    std::fs::write(home.join("change.patch"), "+a\n").unwrap();
    pull("open", "main");
    let output = plan("review", "7", BASE, "false");
    assert!(output.status.success(), "{output:?}");
    let text = std::fs::read(home.join("run/plan.json")).unwrap();
    let made: Value = serde_json::from_slice(&text).unwrap();
    assert_eq!(
        (&made["base"], &made["task"], &made["provider"]),
        (&json!(BASE), &json!("review"), &json!("anthropic"))
    );
    assert_eq!(made["keep"], 50);
    let change = std::fs::read_to_string(home.join("run/change.patch")).unwrap();
    assert_eq!(change, "+a\n");

    // The files that the setup runs on are those of the project.
    let output = plan("review", "7", "other", "false");
    assert!(says(&output).contains("does not start from the branch main"));
    for (task, number, part) in [
        ("look", "7", "choose review or split"),
        ("review", "7/files", "by its number"),
        ("review", "", "by its number"),
    ] {
        let output = plan(task, number, BASE, "false");
        assert!(!output.status.success() && says(&output).contains(part));
    }
    for (state, branch) in [("closed", "main"), ("open", "next")] {
        pull(state, branch);
        let output = plan("review", "7", BASE, "false");
        assert!(says(&output).contains("7 is no open pull request for the branch main"));
    }
    pull("open", "main");
    std::fs::write(home.join("change.patch"), "+".repeat(1_000_001)).unwrap();
    assert!(says(&plan("review", "7", BASE, "false")).contains("too large"));

    // The policy says nothing about this task, but a rehearsal costs nobody anything.
    let mut issue = json!({"number": 7, "title": "A title", "body": null, "state": "open"});
    write("issue.json", &issue);
    let output = plan("split", "7", BASE, "false");
    assert!(says(&output).contains("set `split = true` under `[duty]` first"));
    assert!(plan("split", "7", BASE, "true").status.success());
    issue["pull_request"] = json!({});
    write("issue.json", &issue);
    let output = plan("split", "7", BASE, "true");
    assert!(says(&output).contains("7 is no open issue"));
}

#[test]
fn a_personal_review_checks_the_actor_budget_and_revision() {
    if !ready() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    program(home, "review = true\ncomment = true");
    let write =
        |path: &str, value: Value| std::fs::write(home.join(path), value.to_string()).unwrap();
    write(
        "pull.json",
        json!({"number":7,"title":"A title","body":"body","state":"open","base":{"ref":"main","sha":"b"},"head":{"sha":"h"}}),
    );
    let plan = |owner: u64, head: &str| {
        write(
            "event.json",
            json!({"repository":{"visibility":"public","fork":false,"owner":{"id":owner}}}),
        );
        let cases = format!(
            r#"
*collaborators/you/permission*) exit 1 ;;
'api repos/other/project --jq .owner.id') echo 9 ;;
*donagent-moderation.json*) echo '{{}}' ;;
*labels=donagent-*|'pr list'*) echo '[]' ;;
*donagent.toml*) cat policy.toml ;;
'api repos/other/project --jq '*) if [[ $4 == *visibility* ]]; then echo other/project; else echo 1 main; fi ;;
*compare/b...h*|*compare/{BASE}...main*) echo {BASE} ;;
*.diff*pulls/7) echo +change ;;
*pulls/7*--jq*) echo {head} ;;
*pulls/7) cat pull.json ;;
"#
        );
        script(
            home,
            "duty/plan",
            &["run"],
            &cases,
            &[
                ("PROJECT", "other/project"),
                ("GITHUB_ACTOR", "you"),
                ("GITHUB_ACTOR_ID", "3"),
                ("GITHUB_EVENT_PATH", "event.json"),
                ("TASK", "review"),
                ("NUMBER", "7"),
                ("AGENT", "claude"),
                ("MODEL", "claude-opus-5-6"),
                ("PROVIDER", ""),
                ("EFFORT", "high"),
                ("REHEARSE", "false"),
            ],
        )
    };
    assert!(says(&plan(4, "h")).contains("your own public"));
    assert!(says(&plan(3, "moved")).contains("changed"));
    let output = plan(3, "h");
    assert!(output.status.success(), "{output:?}");
    let made: Value =
        serde_json::from_slice(&std::fs::read(home.join("run/plan.json")).unwrap()).unwrap();
    assert_eq!(made["comment"], false);
    assert_eq!(made["effort"], "high");
    std::fs::write(home.join("answer.txt"), "Review").unwrap();
    let advice = |model: &str| {
        write(
            "ledger.json",
            json!({"provider":"anthropic","host":"example","sent_effort":"high","simulated":false,"limits":{"tokens":200000,"requests":100},"tokens":2,"requests":1,"failed":0,"unmetered":0,"refused":0,"models":[{"requested":"claude-opus-5-6","served":model,"requests":1,"input":1,"output":1,"cached":0,"reasoning":0}]}),
        );
        std::process::Command::new(env!("CARGO_BIN_EXE_donagent"))
            .current_dir(home)
            .args([
                "advice",
                "--plan",
                "run/plan.json",
                "--ledger",
                "ledger.json",
                "--answer",
                "answer.txt",
            ])
            .output()
            .unwrap()
    };
    assert!(advice("claude-opus-5-6").status.success());
    assert!(says(&advice("claude-sonnet-5-6")).contains("cannot confirm"));
    program(home, "review = true\ntokens = 200001");
    assert!(says(&plan(3, "h")).contains("at most"));
}
