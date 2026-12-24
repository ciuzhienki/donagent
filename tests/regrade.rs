//! Checks the scripts that judge open pull requests again after the policy has changed.
mod scripts;

use scripts::{HEAD, ready, script};

#[test]
fn every_open_pull_request_gets_a_new_grade() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let list = "*pulls?state=open*) printf '7 a\\n8 b\\n' ;;\n";
    let held = script(home, "regrade", &["--hold"], list, &[]);
    assert!(held.status.success(), "{held:?}");
    let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
    for commit in ["a", "b"] {
        let call = format!("statuses/{commit} -f state=pending -f context=donagent/evidence");
        assert!(calls.contains(&call), "{calls}");
    }

    // One without a new grade does not keep the others from theirs, and the run fails.
    std::fs::create_dir_all(home.join("run/bin")).unwrap();
    let graded = script(home, "regrade", &["run"], list, &[]);
    assert!(!graded.status.success());
    let error = String::from_utf8(graded.stderr).unwrap();
    assert!(error.contains("no new grade for 7 8"), "{error}");

    let none = "*pulls?state=open*) ;;\n";
    assert!(
        script(home, "regrade", &["run"], none, &[])
            .status
            .success()
    );
}

#[test]
fn a_grade_under_an_older_policy_is_replaced() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    std::fs::create_dir_all(home.join("run/bin")).unwrap();
    std::os::unix::fs::symlink(
        env!("CARGO_BIN_EXE_donagent"),
        home.join("run/bin/donagent"),
    )
    .unwrap();
    let image = format!("a@sha256:{}", "a".repeat(64));
    let policy =
        |more: &str| format!("{more}\n[environment]\nimage = \"{image}\"\ntest = \"true\"\n");
    // Someone changes the policy while Intake works: the second reader gets another file.
    std::fs::write(home.join("now.toml"), policy("")).unwrap();
    std::fs::write(home.join("next.toml"), policy("ordinary = false")).unwrap();
    let pull = serde_json::json!({"data": {"repository": {"databaseId": 1, "visibility": "PUBLIC", "defaultBranchRef": {"name": "main"}, "pullRequest": {
        "headRefOid": HEAD, "headRefName": "topic", "labels": {"nodes": []}, "author": {"databaseId": 3},
        "commits": {"totalCount": 1, "nodes": [{"commit": {"oid": HEAD, "tree": {"oid": "t"}, "parents": {"nodes": [{"oid": "b", "tree": {"oid": "s"}}]}}}]},
    }}}});
    std::fs::write(home.join("pull.json"), pull.to_string()).unwrap();
    let cases = "*graphql*) cat pull.json ;;\n*commits/main*) echo m ;;\n*donagent.toml*--jq*) cksum <now.toml ;;\n*donagent.toml*) cat now.toml; cp next.toml now.toml ;;\n*comments*) cat comments.json ;;\n*--input*) cat >>calls.txt ;;\n*/statuses?*) ;;\n";
    let facts = [("WORKFLOW_SHA", HEAD)];
    let old = "<!-- donagent evidence -->\nrecorded: m, 5 tokens, tests passed\n<!-- donagent runs [{\"run\":1}] -->\n\n| Commit |\n| --- |\n| old |\n\n- more\n\n## Changes to tests\n\n| more |\n";
    let comments =
        serde_json::json!([[{"id": 1, "user": {"login": "github-actions[bot]"}, "body": old}]]);
    std::fs::write(home.join("comments.json"), comments.to_string()).unwrap();
    let output = script(home, "intake", &["run", "7"], cases, &facts);
    assert!(output.status.success(), "{output:?}");
    let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
    let last = calls.rfind("\"failure\"").unwrap();
    assert!(calls.find("\"success\"").unwrap() < last, "{calls}");

    // A version of Intake that is out of date writes nothing.
    let other = format!(
        "*intake.yml*) echo 'uses: a/donagent/.github/workflows/intake.yml@{}' ;;\n{cases}",
        "d".repeat(40)
    );
    let output = script(home, "intake", &["run", "7"], &other, &facts);
    assert!(!output.status.success());
    let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
    assert!(!calls.contains("state"), "{calls}");
    // If the new version comes in the middle, the grade does not stay.
    let later = format!(
        "*intake.yml*) [ ! -s calls.txt ] || echo 'uses: a/donagent/.github/workflows/intake.yml@{}' ;;\n{cases}",
        "d".repeat(40)
    );
    let output = script(home, "intake", &["run", "7"], &later, &facts);
    assert!(!output.status.success());
    let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
    assert!(
        calls.rfind("\"pending\"") > calls.rfind("\"failure\""),
        "{calls}"
    );
    assert!(
        script(home, "intake", &["run", "7"], cases, &facts)
            .status
            .success()
    );

    // What an earlier grade found stays, however often the next ones find nothing.
    for _ in 0..2 {
        let comment = std::fs::read_to_string(home.join("run/comment.md")).unwrap();
        assert!(comment.contains("nothing proves it"), "{comment}");
        let (_, earlier) = comment.split_once("## Earlier evidence\n").unwrap();
        assert!(
            earlier.contains("| old |") && !earlier.contains("more"),
            "{earlier}"
        );
        let comments = serde_json::json!([[{"id": 1, "user": {"login": "github-actions[bot]"}, "body": comment}]]);
        std::fs::write(home.join("comments.json"), comments.to_string()).unwrap();
        assert!(
            script(home, "intake", &["run", "7"], cases, &facts)
                .status
                .success()
        );
    }
}

#[test]
fn a_push_without_new_rules_only_concerns_repeated_tests() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let cases = |rules: &str| {
        format!(
            "*pulls?state=open*) printf '7 a\\n8 b\\n9 c\\n' ;;\n{rules}*donagent.toml*) echo p ;;\n*commits/a/statuses*) echo 'donagent/tests success' ;;\n*commits/b/statuses*) echo 'donagent/evidence success'; echo 'donagent/evidence pending' ;;\n*commits/c/statuses*) echo 'donagent/evidence pending' ;;\n"
        )
    };
    let before = "d".repeat(40);
    let new = format!("*donagent.toml?ref={before}*) echo q ;;\n");
    let zero = "0".repeat(40);
    for (rules, before, expected) in [
        ("", before.as_str(), "ac"),
        (&new, &before, "abc"),
        ("", "", "abc"),
        ("", &zero, "abc"),
    ] {
        let facts = [("BEFORE", before)];
        let output = script(home, "regrade", &["--hold"], &cases(rules), &facts);
        assert!(output.status.success(), "{output:?}");
        let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
        for commit in ["a", "b", "c"] {
            let held = calls.contains(&format!("statuses/{commit} -f state=pending"));
            assert_eq!(held, expected.contains(commit), "{before} {commit} {calls}");
        }
    }
}

#[test]
fn only_the_version_of_today_may_grade() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let other = "d".repeat(40);
    let pin = |pin: &str| {
        format!(
            "*intake.yml*) echo '  uses: a/donagent/.github/workflows/intake.yml@{pin} # x' ;;\n"
        )
    };
    // The project itself, whose files change from one commit to the next.
    let own = |now: &str| {
        format!(
            "*intake.yml*) echo own ;;\n*trees/main*) echo {now} ;;\n*trees/{HEAD}*) echo {other} ;;\n"
        )
    };
    for (cases, passes) in [
        (pin(HEAD), true),
        (pin(&other), false),
        (pin("main"), true),
        (String::new(), true),
        (own(&other), true),
        (own(&"e".repeat(40)), false),
        (
            "*intake.yml*) echo 'HTTP 500' >&2; exit 1 ;;\n".into(),
            false,
        ),
    ] {
        let output = script(home, "rules", &["main", HEAD], &cases, &[]);
        assert_eq!(output.status.success(), passes, "{cases}: {output:?}");
    }
}

#[test]
fn only_an_approved_version_passes() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let other = "d".repeat(40);
    let intake = |pin: &str| {
        format!(
            "*intake.yml*) echo '    uses: ciuzhienki/donagent/.github/workflows/intake.yml@{pin} # x' ;;\n"
        )
    };
    for (cases, listed, passes) in [
        (intake(HEAD), "", true),
        (intake(&other), "", false),
        (intake(&other), HEAD, true),
        // A branch could mean any commit, and without Intake nobody asks.
        (intake("main"), "", true),
        (String::new(), "", true),
        (
            "*intake.yml*) echo 'HTTP 500' >&2; exit 1 ;;\n".into(),
            "",
            false,
        ),
    ] {
        let listed: Vec<_> = [listed]
            .into_iter()
            .filter(|name| !name.is_empty())
            .collect();
        let policy = serde_json::json!({"workflows": listed}).to_string();
        std::fs::write(home.join("policy.json"), policy).unwrap();
        let arguments = ["example/sample", "main", HEAD, "policy.json"];
        let output = script(home, "approved", &arguments, &cases, &[]);
        assert_eq!(output.status.success(), passes, "{cases}: {output:?}");
    }
}
