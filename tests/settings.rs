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
            false,
            "::error::Workflows on any branch",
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
        let event =
            json!({"repository": {"private": private, "default_branch": "main"}}).to_string();
        std::fs::write(home.join("event.json"), event).unwrap();
        let cases = format!("*environments/donagent*) {answer} ;;\n");
        std::fs::write(home.join("summary"), "").unwrap();
        let facts = [
            ("GITHUB_EVENT_PATH", "event.json"),
            ("GITHUB_STEP_SUMMARY", "summary"),
            ("OPEN", open),
        ];
        let output = script(home, "contribute/settings", &[], &cases, &facts);
        let summary = std::fs::read_to_string(home.join("summary")).unwrap();
        assert_eq!(summary.is_empty(), passes);
        assert!(passes || summary.contains("example/sample/settings/environments"));
        let printed = String::from_utf8(output.stdout.clone()).unwrap();
        assert_eq!(output.status.success(), passes, "{answer} {output:?}");
        assert!(printed.contains(says), "{printed}");
        assert!(!says.is_empty() || printed.is_empty(), "{printed}");
        assert_eq!(printed.contains("::error::"), !passes);
    }
    let event = json!({"repository": {"private": false, "default_branch": "other"}});
    std::fs::write(home.join("event.json"), event.to_string()).unwrap();
    for name in ["refs/tags/other", "refs/heads/main", "refs/heads/other"] {
        let cases = format!("*environments/donagent*) echo '{safe}' ;;\n");
        let facts = [("GITHUB_EVENT_PATH", "event.json"), ("GITHUB_REF", name)];
        let output = script(home, "contribute/settings", &[], &cases, &facts);
        assert_eq!(output.status.success(), name == "refs/heads/other");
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
fn join_explains_the_choices_before_contacting_github() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let every_call = "*) echo \"$*\" >>calls.txt; exit 1 ;;\n";
    for arguments in [
        &[][..],
        &["--help"],
        &["mistral"],
        &["gemini", ""],
        &["gemini", "someone/repo"],
        &["gemini", "."],
        &["compute", ".."],
        &["compute", "my runs"],
        &["compute", "my-runs?ref=other"],
        &["compute", &"a".repeat(101)],
        &["gemini", "runs", "more"],
    ] {
        let output = script(home, "join", arguments, every_call, &[]);
        let help = arguments == ["--help"];
        assert_eq!(
            output.status.code(),
            Some(if help { 0 } else { 2 }),
            "{output:?}"
        );
        let printed = String::from_utf8(if help { output.stdout } else { output.stderr }).unwrap();
        assert!(printed.contains("usage: join") && printed.contains("bash join compute"));
        assert_eq!(std::fs::read_to_string(home.join("calls.txt")).unwrap(), "");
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
'repo create'*) echo "$*" >>calls.txt; echo "$3 3 false false false main" >about.txt ;;
'api repos/me/'*' --jq "'*) cat about.txt 2>/dev/null || { echo 'HTTP 404' >&2; exit 1; } ;;
*'--input -') echo "$* $(cat)" >>calls.txt; cp new.json environment.json ;;
*'environments/donagent --jq'*) [[ -f environment.json ]] || { echo 'HTTP 404' >&2; exit 1; }; jq -r "$4" environment.json ;;
*'deployment-branch-policies --jq'*) jq -r "$4" rules.json ;;
'api --method POST '*'/deployment-branch-policies '*) echo "$*" >>calls.txt; cp main.json rules.json ;;
'api repos/me/'*'/contents/'*' --jq '*) cat form.txt 2>/dev/null || { echo 'HTTP 404' >&2; exit 1; } ;;
'api --method PUT repos/me/'*'/contents/'*) echo "$*" >>calls.txt; echo "$GITHUB_SHA eA==" >form.txt ;;
'api repos/ciuzhienki/donagent/contents/.github/workflows/donagent.yml --jq'*) echo "$GITHUB_SHA eA==" ;;
'secret list --repo '*) jq -r "${!#}" open.json ;;
'secret list --env '*) jq -r "${!#}" secrets.json ;;
'secret set '*) echo "$*" >>calls.txt ;;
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
    let main = json!({"protected_branches": false, "custom_branch_policies": true});
    let safe = environment(1, &main);
    let branch = json!({"type": "branch", "name": "main"});
    let rules = json!({"total_count": 1, "branch_policies": [branch]}).to_string();
    write("new.json", &safe);
    write("main.json", &rules);
    write("rules.json", r#"{"total_count":0,"branch_policies":[]}"#);
    write("open.json", "[]");
    write("secrets.json", "[]");
    let (output, calls) = join(&["gemini"]);
    assert!(output.status.success(), "{output:?}");
    let calls: Vec<_> = calls.lines().collect();
    let place = "repos/me/donagent-runs";
    let protect = format!(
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
            "repo create me/donagent-runs --public --add-readme --description My Donagent runs",
            &protect,
            &rule,
            &form,
            "secret set DONAGENT_GEMINI_KEY --env donagent --repo me/donagent-runs",
        ]
    );
    let printed = String::from_utf8(output.stdout).unwrap();
    assert!(printed.contains("gh workflow run donagent.yml --repo me/donagent-runs"));
    assert!(printed.contains("-f work=NUMBER -f agent=agy -f provider=usual -f model=MODEL"));

    // In an existing environment, keep all the reviewers and leave any repairs to the owner.
    write("form.txt", &format!("{HEAD} eA=="));
    let secret = "secret set DONAGENT_CLAUDE_TOKEN --env donagent --repo me/donagent-runs";
    for (reviewers, branches, works) in [
        (0, &main, false),
        (1, &Value::Null, false),
        (
            2,
            &json!({"custom_branch_policies": false, "protected_branches": true}),
            false,
        ),
        (1, &main, true),
        (2, &main, true),
    ] {
        write("environment.json", &environment(reviewers, branches));
        let (output, calls) = join(&["claude-subscription"]);
        assert_eq!(output.status.success(), works, "{output:?}");
        if works {
            assert_eq!(calls.trim(), secret);
            let printed = String::from_utf8(output.stdout).unwrap();
            assert!(printed.contains("-f agent=claude -f provider=claude-subscription"));
        } else {
            assert!(calls.is_empty(), "{calls}");
            assert!(
                String::from_utf8(output.stderr)
                    .unwrap()
                    .contains("Settings > Environments")
            );
        }
    }
    for (provider, secret, choice) in [
        ("anthropic", "ANTHROPIC", "claude -f provider=usual"),
        ("openai", "OPENAI", "codex -f provider=usual"),
        ("openrouter", "OPENROUTER", "codex -f provider=openrouter"),
    ] {
        let (output, calls) = join(&[provider]);
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            calls.trim(),
            format!("secret set DONAGENT_{secret}_KEY --env donagent --repo me/donagent-runs")
        );
        assert!(String::from_utf8(output.stdout).unwrap().contains(choice));
    }

    // Nothing that is there goes without an answer.
    let old = "a".repeat(64);
    write("secrets.json", r#"[{"name":"DONAGENT_GEMINI_KEY"}]"#);
    let newer = format!("{form} -f sha={old}");
    let key = "secret set DONAGENT_GEMINI_KEY --env donagent --repo me/donagent-runs";
    for (answers, more) in [
        ("", vec![]),
        ("n\nno\n", vec![]),
        ("yet\nyesterday\n", vec![]),
        ("y\n\n", vec![newer.as_str()]),
        ("n\nyes\n", vec![key]),
        ("Y\ny\n", vec![&newer, key]),
    ] {
        write("form.txt", &format!("{old} eQ=="));
        let (output, calls) = answer(&["gemini"], answers);
        assert!(output.status.success(), "{output:?}");
        let calls: Vec<_> = calls.lines().collect();
        assert_eq!(calls, more, "{answers:?}");
    }

    write("form.txt", &format!("{old} eA=="));
    write("open.json", r#"[{"name":"DONAGENT_GEMINI_KEY"}]"#);
    let (output, calls) = answer(&["gemini"], "yes\n");
    assert!(!output.status.success() && calls.is_empty(), "{output:?}");
    write("open.json", "[]");
    for policy in [
        json!({"total_count": 1, "branch_policies": [{"type": "tag", "name": "main"}]}),
        json!({"total_count": 1, "branch_policies": [{"type": "branch", "name": "*"}]}),
        json!({"total_count": 2, "branch_policies": [branch, branch]}),
        json!({"total_count": 2, "branch_policies": [branch]}),
        json!({}),
    ] {
        write("rules.json", &policy.to_string());
        let (output, calls) = answer(&["gemini"], "yes\n");
        assert!(
            !output.status.success() && calls.is_empty(),
            "{policy} {output:?}"
        );
    }
    write("rules.json", &rules);
    for path in [
        "repos/me/donagent-runs --jq",
        "repos/me/donagent-runs/environments/donagent --jq",
        "repos/me/donagent-runs/environments/donagent/deployment-branch-policies",
        "repos/me/donagent-runs/contents/",
    ] {
        let broken = format!("'api {path}'*) echo 'HTTP 503' >&2; exit 1 ;;\n{cases}");
        let output = script(home, "join", &["openai"], &broken, &[]);
        assert!(!output.status.success(), "{path} {output:?}");
        assert_eq!(
            std::fs::read_to_string(home.join("calls.txt")).unwrap(),
            "",
            "{path}"
        );
    }
    // A successful write must have set the rule that we asked for.
    write("rules.json", r#"{"total_count":0,"branch_policies":[]}"#);
    write("main.json", r#"{"total_count":0,"branch_policies":[]}"#);
    let (output, calls) = join(&["openai"]);
    assert!(
        !output.status.success() && calls.trim() == rule,
        "{output:?} {calls}"
    );
    write("rules.json", &rules);
    std::fs::remove_file(home.join("environment.json")).unwrap();
    write("new.json", &environment(0, &main));
    let (output, calls) = join(&["gemini"]);
    assert!(
        !output.status.success() && calls.trim() == protect,
        "{output:?} {calls}"
    );

    // Computing needs the same approval and no access to secrets, even to list them.
    let compute = format!("'secret '*) echo \"$*\" >>calls.txt; exit 1 ;;\n{cases}");
    let args = ["compute", "my-Runs.2"];
    write("about.txt", "me/my-runs.2 3 false false false main");
    let output = script(home, "join", &args, &compute, &[]);
    assert!(!output.status.success(), "{output:?}");
    assert_eq!(std::fs::read_to_string(home.join("calls.txt")).unwrap(), "");
    write("environment.json", &safe);
    for facts in [
        "me/my-runs.2 3 true false false main",
        "me/my-runs.2 42 false false false main",
        "other/my-runs.2 3 false false false main",
        "me/moved 3 false false false main",
    ] {
        write("about.txt", facts);
        let output = script(home, "join", &args, &compute, &[]);
        assert!(!output.status.success(), "{facts} {output:?}");
        assert_eq!(std::fs::read_to_string(home.join("calls.txt")).unwrap(), "");
    }
    write("about.txt", "me/my-runs.2 3 false false false main");
    let output = script(home, "join", &args, &compute, &[]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(std::fs::read_to_string(home.join("calls.txt")).unwrap(), "");
    let printed = String::from_utf8(output.stdout).unwrap();
    assert!(printed.contains("--repo me/my-Runs.2"));
    assert!(printed.contains("-f agent=compute -f provider=usual -f model=JOB"));
    assert!(printed.contains("No model key") && printed.contains("answer"));

    // The first setup for computing installs just the workflow and its protections.
    for file in ["about.txt", "environment.json", "form.txt"] {
        std::fs::remove_file(home.join(file)).unwrap();
    }
    write("new.json", &safe);
    write("rules.json", r#"{"total_count":0,"branch_policies":[]}"#);
    write("main.json", &rules);
    let output = script(home, "join", &["compute"], &compute, &[]);
    assert!(output.status.success(), "{output:?}");
    let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
    assert_eq!(
        calls.lines().collect::<Vec<_>>(),
        [
            "repo create me/donagent-runs --public --add-readme --description My Donagent runs",
            &protect,
            &rule,
            &form
        ]
    );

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
