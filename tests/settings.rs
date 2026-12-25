//! Checks what a run asks of the settings of a contributor before it uses anything.
use std::{os::unix::fs::PermissionsExt as _, process::Command};

use scripts::{HEAD, command, ready, script};
use serde_json::{Value, json};

mod scripts;

fn environment(reviewers: usize, branches: &Value) -> String {
    json!({
        "protection_rules": [{"type": "branch_policy"}, {"type": "required_reviewers", "reviewers": vec![json!({"type": "User"}); reviewers]}],
        "deployment_branch_policy": branches,
    })
    .to_string()
}

#[test]
fn a_key_needs_a_person_who_approves_its_use() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let only_main = json!({"protected_branches": false, "custom_branch_policies": true});
    let safe = environment(1, &only_main);
    let bare = json!({"protection_rules": [], "deployment_branch_policy": only_main}).to_string();
    let missing = "echo 'gh: Not Found (HTTP 404)' >&2; exit 1";
    let broken = "echo 'gh: Server Error (HTTP 500)' >&2; exit 1";
    for (answer, open, private, passes, says) in [
        (format!("echo '{safe}'"), "", false, true, ""),
        (
            format!("echo '{}'", environment(1, &Value::Null)),
            "",
            false,
            true,
            "::warning::Workflows on any branch",
        ),
        (
            format!("echo '{bare}'"),
            "",
            false,
            false,
            "no required reviewer",
        ),
        (
            format!("echo '{}'", environment(0, &only_main)),
            "",
            false,
            false,
            "no required reviewer",
        ),
        (
            missing.into(),
            "",
            false,
            false,
            "has no environment donagent",
        ),
        (broken.into(), "", false, false, "does not tell"),
        (
            format!("echo '{safe}'"),
            "gemini fork-token",
            false,
            false,
            "read these secrets: gemini fork-token",
        ),
        // A private repository may have no way to set this.
        (
            missing.into(),
            "",
            true,
            true,
            "::warning::example/sample has no",
        ),
        (
            format!("echo '{bare}'"),
            "openai ",
            true,
            true,
            "::warning::Every",
        ),
    ] {
        let event = json!({"repository": {"private": private}}).to_string();
        std::fs::write(home.join("event.json"), event).unwrap();
        let cases = format!("*environments/donagent*) {answer} ;;\n");
        let facts = [("GITHUB_EVENT_PATH", "event.json"), ("OPEN", open)];
        let output = script(home, "contribute/settings", &[], &cases, &facts);
        let printed = String::from_utf8(output.stdout.clone()).unwrap();
        assert_eq!(output.status.success(), passes, "{answer} {output:?}");
        assert!(printed.contains(says), "{printed}");
        assert!(!says.is_empty() || printed.is_empty(), "{printed}");
        assert_eq!(printed.contains("::error::"), !passes);
    }
}

#[test]
fn nobody_lends_a_key_to_a_version_with_a_flaw() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let list = "*contents/src/withdrawn.txt*) cat list.txt ;;\n";
    let none = "*contents/src/withdrawn.txt*) echo 'gh: Not Found (HTTP 404)' >&2; exit 1 ;;\n";
    let newer = |status: &str| {
        format!("*releases/latest*) echo v9.0.0 ;;\n*compare/{HEAD}...v9.0.0*) echo {status} ;;\n")
    };
    let other = format!("# A word\n{} is not this one\n", "d".repeat(40));
    let flawed = format!("{other}{HEAD} a project can read the key\n");
    for (cases, versions, passes, says) in [
        (
            format!("{list}{}", newer("ahead")),
            &other,
            true,
            "Donagent [v9.0.0](",
        ),
        (format!("{list}{}", newer("identical")), &other, true, ""),
        (format!("{list}{}", newer("behind")), &other, true, ""),
        (list.to_owned(), &other, true, ""),
        (
            list.to_owned(),
            &flawed,
            false,
            "any more: a project can read the key. Get",
        ),
        // Without the list, nobody knows.
        (none.to_owned(), &other, false, "does not tell which"),
    ] {
        std::fs::write(home.join("list.txt"), versions).unwrap();
        let facts = [("WORKFLOW_SHA", HEAD)];
        let output = script(home, "contribute/current", &["a.md#b"], &cases, &facts);
        assert_eq!(output.status.success(), passes, "{cases} {output:?}");
        // The summary gets the first of these, and the page of the run the second.
        let printed = if passes { output.stdout } else { output.stderr };
        let printed = String::from_utf8(printed).unwrap();
        assert!(printed.contains(says), "{printed}");
        assert!(!says.is_empty() || printed.is_empty(), "{printed}");
        assert_eq!(printed.starts_with("::error::"), !passes);
    }
}

#[test]
fn one_command_sets_up_a_repository_for_runs() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let cases = r#"'api user'*) echo me 3 ;;
'repo create'*) echo "$*" >>calls.txt; echo false main >about.txt ;;
'api repos/me/donagent-runs --jq'*) cat about.txt || exit 1 ;;
*'--input -') echo "$* $(cat)" >>calls.txt ;;
'api repos/me/donagent-runs/environments/donagent --jq'*) jq -r "$4" environment.json ;;
'secret list'*) cat secrets.txt ;;
'api repos/me/donagent-runs/environments/donagent/deployment-branch-policies --jq'*) cat rules.txt ;;
'api repos/me/donagent-runs/contents/'*' --jq .sha') cat form.txt || exit 1 ;;
'api repos/ciuzhienki/donagent/contents/.github/workflows/donagent.yml --jq'*) echo hash eA== ;;
'secret set'*) echo "$*" >>calls.txt ;;
"#;
    let write = |name: &str, text: &str| std::fs::write(home.join(name), text).unwrap();
    let answer = |arguments: &[&str], answers: &str| {
        write("answers", answers);
        let output = command(home, "join", arguments, cases, &[])
            .stdin(std::fs::File::open(home.join("answers")).unwrap())
            .output()
            .unwrap();
        let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
        (output, calls)
    };
    let join = |arguments: &[&str]| answer(arguments, "");
    write("rules.txt", "");
    write("secrets.txt", "");
    let (output, calls) = join(&["gemini"]);
    assert!(output.status.success(), "{output:?}");
    let calls: Vec<_> = calls.lines().collect();
    let place = "repos/me/donagent-runs";
    let environment = format!(
        "api --method PUT {place}/environments/donagent --silent --input - {{\"reviewers\": [{{\"type\": \"User\", \"id\": 3}}], \"deployment_branch_policy\": {{\"protected_branches\": false, \"custom_branch_policies\": true}}}}"
    );
    let rule = format!(
        "api --method POST {place}/environments/donagent/deployment-branch-policies --silent -f name=main -f type=branch"
    );
    let form = format!(
        "api --method PUT {place}/contents/.github/workflows/donagent.yml --silent -f message=Get the newest Donagent -f content=eA=="
    );
    // The person comes first, and the key last.
    assert_eq!(
        calls,
        [
            "repo create me/donagent-runs --public --add-readme --description The runs of my agents with Donagent",
            &environment,
            &rule,
            &form,
            "secret set DONAGENT_GEMINI_KEY --env donagent --repo me/donagent-runs",
        ]
    );
    let printed = String::from_utf8(output.stdout).unwrap();
    assert!(printed.contains("gh workflow run donagent.yml --repo me/donagent-runs"));

    // Another key later changes nothing else, but an environment that would not ask gets a person.
    write("rules.txt", "main\n");
    write("form.txt", "hash\n");
    let secret = "secret set DONAGENT_CLAUDE_TOKEN --env donagent --repo me/donagent-runs";
    let main = json!({"protected_branches": false, "custom_branch_policies": true});
    for (reviewers, branches, stays) in [
        (0, &main, false),
        (1, &Value::Null, false),
        (1, &main, true),
        (2, &main, true),
    ] {
        write("environment.json", &self::environment(reviewers, branches));
        let (output, calls) = join(&["claude-subscription"]);
        let calls: Vec<_> = calls.lines().collect();
        let (last, first) = calls.split_last().unwrap();
        assert_eq!(*last, secret);
        let changed = if stays { vec![] } else { vec![&*environment] };
        assert_eq!(first, changed, "{reviewers} {branches}");
        let printed = String::from_utf8(output.stdout).unwrap();
        assert!(printed.contains("-f agent=claude -f provider=claude-subscription"));
    }

    // Nothing that is there goes without an answer.
    write("form.txt", "old\n");
    write("secrets.txt", "DONAGENT_GEMINI_KEY\n");
    let newer = format!("{form} -f sha=old");
    let key = "secret set DONAGENT_GEMINI_KEY --env donagent --repo me/donagent-runs";
    for (answers, more) in [
        ("", vec![]),
        ("n\nno\n", vec![]),
        ("y\n\n", vec![newer.as_str()]),
        ("n\nyes\n", vec![key]),
        ("Y\ny\n", vec![&newer, key]),
    ] {
        let (output, calls) = answer(&["gemini"], answers);
        assert!(output.status.success(), "{output:?}");
        let calls: Vec<_> = calls.lines().collect();
        assert_eq!(calls, more, "{answers:?}");
    }

    // GitHub signs nothing for a private one.
    write("about.txt", "true main\n");
    let (output, calls) = join(&["gemini"]);
    assert!(output.status.code() == Some(1) && calls.is_empty());
    let (output, calls) = join(&["mistral"]);
    assert!(output.status.code() == Some(2) && calls.is_empty());
    // Without a login, nobody knows whose repository it would be.
    let strange = "'api user'*) exit 4 ;;\n*) echo \"$*\" >>calls.txt ;;\n";
    let output = script(home, "join", &["gemini"], strange, &[]);
    assert!(!output.status.success(), "{output:?}");
    let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
    assert!(calls.is_empty(), "{calls}");
}

#[test]
fn a_push_needs_a_token_for_chosen_repositories() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    std::fs::create_dir(home.join("run")).unwrap();
    std::fs::write(home.join("run/plan.json"), r#"{"fork": "me/sample"}"#).unwrap();
    // The stand-in only knows one fork, and writes down what it gets.
    let program = home.join("curl");
    let text = "#!/bin/sh\ncat >config.txt\ncase \"$*\" in *me/sample.git/info/refs?service=git-receive-pack) ;; *) exit 22 ;; esac\n";
    std::fs::write(&program, text).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    for (token, fork, passes, says) in [
        ("github_pat_1", "me/sample", true, ""),
        ("github_pat_1", "me/other", false, "cannot push to me/other"),
        ("ghp_1", "me/sample", false, "no fine-grained token"),
        ("", "me/sample", false, "no fine-grained token"),
    ] {
        let plan = json!({"fork": fork}).to_string();
        std::fs::write(home.join("run/plan.json"), plan).unwrap();
        std::fs::write(home.join("config.txt"), "").unwrap();
        let output = script(home, "contribute/reach", &["run"], "", &[("TOKEN", token)]);
        let printed = String::from_utf8(output.stdout.clone()).unwrap();
        assert_eq!(output.status.success(), passes, "{output:?}");
        assert!(
            printed.contains(says) && !printed.contains("_1"),
            "{printed}"
        );
        // Nothing else goes out.
        let sent = std::fs::read_to_string(home.join("config.txt")).unwrap();
        assert_eq!(sent.is_empty(), !token.starts_with("github_pat_"));
    }
}

#[test]
fn a_missing_key_stops_a_run_early() {
    let check = |provider: &str, key: &str| {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("key");
        std::fs::write(&file, key).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_donagent"))
            .args(["key", provider])
            .stdin(std::fs::File::open(&file).unwrap())
            .output()
            .unwrap();
        let printed = [output.stdout, output.stderr].concat();
        (output.status.success(), String::from_utf8(printed).unwrap())
    };
    for (provider, key, passes, says) in [
        ("anthropic", "sk-ant-api03-x", true, ""),
        ("gemini", "anything", true, ""),
        (
            "claude-subscription",
            "sk-ant-api03-x",
            true,
            "does not start with sk-ant-oat",
        ),
        ("openai", "", false, "has no key for openai"),
        ("openai", "my key", false, "more than a key"),
    ] {
        let (passed, printed) = check(provider, key);
        assert_eq!(passed, passes, "{printed}");
        assert!(
            printed.contains(says) && (key.is_empty() || !printed.contains(key)),
            "{printed}"
        );
        assert!(!says.is_empty() || printed.is_empty(), "{printed}");
    }
}
