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
    // The last one has no grade, as nothing shows an agent and nobody asks for the status.
    let list = "*pulls?state=open*) printf '7 a\\n8 b\\n9 c\\n' ;;\n*commits/c/statuses*) echo 'ci/other success' ;;\n*commits/*/statuses*) echo 'donagent/evidence success' ;;\n";
    let held = script(home, "regrade", &["--hold"], list, &[]);
    assert!(held.status.success(), "{held:?}");
    let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
    for (commit, expected) in [("a", true), ("b", true), ("c", false)] {
        let call = format!("statuses/{commit} -f state=pending -f context=donagent/evidence");
        assert_eq!(calls.contains(&call), expected, "{calls}");
    }

    // One without a new grade does not keep the others from theirs, and the run fails.
    std::fs::create_dir_all(home.join("run/bin")).unwrap();
    let graded = script(home, "regrade", &["run"], list, &[]);
    assert!(!graded.status.success());
    let error = String::from_utf8(graded.stderr).unwrap();
    assert!(error.contains("no new grade for 7 8 9"), "{error}");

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
fn an_ordinary_pull_request_gets_a_status_only_if_someone_waits_for_it() {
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
    let policy = format!(
        "[environment]\nimage = \"a@sha256:{}\"\ntest = \"true\"\n",
        "a".repeat(64)
    );
    std::fs::write(home.join("policy.toml"), &policy).unwrap();
    let grade = |branch: &str, rules: &str, classic: &str, statuses: &str| {
        let pull = serde_json::json!({"data": {"repository": {"databaseId": 1, "visibility": "PUBLIC", "defaultBranchRef": {"name": "main"}, "pullRequest": {
            "headRefOid": HEAD, "headRefName": branch, "baseRefName": "next/one", "labels": {"nodes": []}, "author": {"databaseId": 3},
            "commits": {"totalCount": 1, "nodes": [{"commit": {"oid": HEAD, "tree": {"oid": "t"}, "parents": {"nodes": [{"oid": "b", "tree": {"oid": "s"}}]}}}]},
        }}}});
        std::fs::write(home.join("pull.json"), pull.to_string()).unwrap();
        std::fs::write(home.join("statuses.json"), statuses).unwrap();
        let cases = format!(
            "*graphql*) cat pull.json ;;\n*commits/main*) echo m ;;\n*donagent.toml*--jq*) cksum <policy.toml ;;\n*donagent.toml*) cat policy.toml ;;\n*comments*) echo '[]' ;;\n*--input*) cat >>calls.txt ;;\n*/statuses?*) cat statuses.json ;;\n*rules/branches/next%2Fone*) {rules} ;;\n*branches/next%2Fone*) {classic} ;;\n"
        );
        let output = script(
            home,
            "intake",
            &["run", "7"],
            &cases,
            &[("WORKFLOW_SHA", HEAD)],
        );
        assert!(output.status.success(), "{output:?}");
        std::fs::read_to_string(home.join("calls.txt")).unwrap()
    };
    let old = r#"[[{"context": "ci/other", "state": "success", "creator": {"login": "x"}}], [{"context": "donagent/evidence", "state": "pending", "creator": {"login": "github-actions[bot]"}}]]"#;
    for (branch, rules, classic, statuses, expected) in [
        ("topic", ":", ":", "[[]]", ""),
        (
            "topic",
            "echo check",
            "echo donagent/evidence-2",
            "[[]]",
            "",
        ),
        ("topic", "echo donagent/evidence", ":", "[[]]", "success"),
        ("topic", ":", "echo donagent/evidence", "[[]]", "success"),
        // Nobody knows, or an older status would be wrong now.
        ("topic", "exit 1", ":", "[[]]", "success"),
        ("topic", ":", "exit 1", "[[]]", "success"),
        ("topic", ":", ":", old, "success"),
        // The name of the branch is a sign of an agent.
        ("donagent/issue-1-2", ":", ":", "[[]]", "failure"),
    ] {
        let calls = grade(branch, rules, classic, statuses);
        assert_eq!(calls.contains("\"state\""), !expected.is_empty(), "{calls}");
        assert!(
            calls.contains(expected),
            "{branch} {rules} {classic} {calls}"
        );
        // It has no record, so there is nothing to say in a comment.
        assert!(!calls.contains("/comments") && !calls.contains("/labels"));
    }
}

#[test]
fn a_check_that_can_only_read_changes_nothing() {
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
    // An old status and a rule that asks for one make no difference.
    let cases = "*graphql*) cat pull.json ;;\n*commits/main*) echo m ;;\n*donagent.toml*--jq*) cksum <policy.toml ;;\n*donagent.toml*) cat policy.toml ;;\n*/statuses?*) echo '[[{\"context\": \"donagent/evidence\", \"state\": \"pending\", \"creator\": {\"login\": \"github-actions[bot]\"}}]]' ;;\n*rules/branches*) echo donagent/evidence ;;\n";
    for (branch, more, passes, says) in [
        ("topic", "", true, "No agent record, so review it"),
        (
            "topic",
            "ordinary = false",
            false,
            "::error::Not accepted: ",
        ),
        (
            "donagent/issue-1-2",
            "evidence = \"reported\"",
            true,
            "**Origin:** nothing proves it",
        ),
        ("donagent/issue-1-2", "", false, "::error::Not accepted: "),
    ] {
        let policy = format!(
            "{more}\n[environment]\nimage = \"a@sha256:{}\"\ntest = \"true\"\n",
            "a".repeat(64)
        );
        std::fs::write(home.join("policy.toml"), policy).unwrap();
        let pull = serde_json::json!({"data": {"repository": {"databaseId": 1, "visibility": "PUBLIC", "defaultBranchRef": {"name": "main"}, "pullRequest": {
            "headRefOid": HEAD, "headRefName": branch, "baseRefName": "main", "labels": {"nodes": []}, "author": {"databaseId": 3},
            "commits": {"totalCount": 1, "nodes": [{"commit": {"oid": HEAD, "tree": {"oid": "t"}, "parents": {"nodes": [{"oid": "b", "tree": {"oid": "s"}}]}}}]},
        }}}});
        std::fs::write(home.join("pull.json"), pull.to_string()).unwrap();
        let facts = [("WORKFLOW_SHA", HEAD)];
        let output = script(home, "intake", &["run", "7", "--read"], cases, &facts);
        assert_eq!(output.status.success(), passes, "{output:?}");
        let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
        assert_eq!(calls, "", "{branch} {more}");
        let printed = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
        assert!(printed.contains(says), "{printed}");
    }
    // Any other word is a mistake, and must not turn into a run that writes.
    let output = script(home, "intake", &["run", "7", "--raed"], cases, &[]);
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn a_merge_queue_gets_the_grade_on_its_own_commit() {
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
    let queued = "e".repeat(40);
    let place = |base: &str| format!("refs/heads/gh-readonly-queue/{base}/pr-7-{HEAD}");
    let environment = format!(
        "\n[environment]\nimage = \"a@sha256:{}\"\ntest = \"true\"\n",
        "a".repeat(64)
    );
    std::fs::write(home.join("policy.toml"), &environment).unwrap();
    let cases = format!(
        "*--input*) echo \"$*\" >>calls.txt; cat >>calls.txt ;;\n*graphql*) cat pull.json ;;\n*commits/main*) echo m ;;\n*donagent.toml?ref={queued}*--jq*) cksum <queue.toml ;;\n*donagent.toml?ref={queued}*) cat queue.toml ;;\n*donagent.toml?ref=m*--jq*) cksum <policy.toml ;;\n*donagent.toml?ref=m*) cat policy.toml ;;\n*/statuses?*) echo '[[]]' ;;\n*rules/branches*) echo donagent/evidence ;;\n*branches/*) ;;\n"
    );
    let grade = |base: &str, more: &str, options: &[&str], event: &str, branch: &str| {
        std::fs::write(home.join("queue.toml"), format!("{more}{environment}")).unwrap();
        let pull = serde_json::json!({"data": {"repository": {"databaseId": 1, "visibility": "PUBLIC", "defaultBranchRef": {"name": "main"}, "pullRequest": {
            "headRefOid": HEAD, "headRefName": "topic", "baseRefName": base, "labels": {"nodes": []}, "author": {"databaseId": 3},
            "commits": {"totalCount": 1, "nodes": [{"commit": {"oid": HEAD, "tree": {"oid": "t"}, "parents": {"nodes": [{"oid": "b", "tree": {"oid": "s"}}]}}}]},
        }}}});
        std::fs::write(home.join("pull.json"), pull.to_string()).unwrap();
        let facts = [
            ("WORKFLOW_SHA", HEAD),
            ("GITHUB_EVENT_NAME", event),
            ("GITHUB_REF", branch),
            ("GITHUB_SHA", queued.as_str()),
        ];
        let output = script(
            home,
            "intake",
            &[&["run", ""], options].concat(),
            &cases,
            &facts,
        );
        let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
        (output, calls)
    };
    let strict = "ordinary = false";
    for (base, more, options, state) in [
        ("main", "", &[][..], "success"),
        // Someone before it in the queue made the policy stricter.
        ("main", strict, &[], "failure"),
        ("main", strict, &["--read"], "failure"),
        // A branch for an old version may have any policy, or none.
        ("old/1.x", strict, &[], "success"),
    ] {
        let (output, calls) = grade(base, more, options, "merge_group", &place(base));
        if !options.is_empty() {
            assert!(!output.status.success() && calls.is_empty(), "{calls}");
            continue;
        }
        assert!(output.status.success(), "{output:?}");
        assert!(calls.contains(&format!("statuses/{queued}")), "{calls}");
        assert!(calls.contains(&format!("\"{state}\"")), "{base} {calls}");
        // The pull request has its own status, comment, and label.
        assert_eq!(calls.matches("--method").count(), 1, "{calls}");
    }
    // Anyone who can push could make up the name of a branch, but only the queue has its event.
    for (event, branch) in [
        ("push", place("main")),
        ("merge_group", format!("refs/heads/main/pr-7-{HEAD}")),
        ("merge_group", place("main") + "0"),
    ] {
        let (output, calls) = grade("main", "", &[], event, &branch);
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains("names no pull request"), "{error}");
        assert!(!output.status.success() && calls.is_empty(), "{calls}");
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
            "*pulls?state=open*) printf '7 a\\n8 b\\n9 c\\n10 d\\n' ;;\n{rules}*donagent.toml*) echo p ;;\n*commits/a/statuses*) echo 'donagent/tests success'; echo 'donagent/evidence success' ;;\n*commits/b/statuses*) echo 'donagent/evidence success'; echo 'donagent/evidence pending' ;;\n*commits/c/statuses*) echo 'donagent/evidence pending' ;;\n*commits/d/statuses*) echo 'donagent/tests success' ;;\n"
        )
    };
    let before = "d".repeat(40);
    let new = format!("*donagent.toml?ref={before}*) echo q ;;\n");
    let zero = "0".repeat(40);
    for (run, rules, before, expected, graded) in [
        ("1", "", before.as_str(), "ac", "7 9 10"),
        ("2", &new, &before, "abc", "7 8 9 10"),
        ("3", "", "", "abc", "7 8 9 10"),
        ("4", "", &zero, "abc", "7 8 9 10"),
    ] {
        let facts = [("BEFORE", before)];
        let output = script(home, "regrade", &["--hold"], &cases(rules), &facts);
        assert!(output.status.success(), "{output:?}");
        let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
        for commit in ["a", "b", "c", "d"] {
            let held = calls.contains(&format!("statuses/{commit} -f state=pending"));
            assert_eq!(held, expected.contains(commit), "{before} {commit} {calls}");
        }
        // One whose tests were repeated needs a new look even without a grade.
        std::fs::create_dir_all(home.join(run).join("bin")).unwrap();
        let output = script(home, "regrade", &[run], &cases(rules), &facts);
        let error = String::from_utf8(output.stderr).unwrap();
        let expected = format!("no new grade for {graded}, so");
        assert!(error.contains(&expected), "{before} {error}");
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
    // A project that only lets Donagent read has another file.
    let reader = |pin: &str| {
        format!(
            "*evidence.yml*) echo '  uses: \"a/donagent/.github/workflows/evidence.yml@{pin}\"' ;;\n"
        )
    };
    let comment = |old: &str| {
        format!(
            "*intake.yml*) echo '# uses: a/donagent/.github/workflows/intake.yml@{old}'; echo ' uses: a/donagent/.github/workflows/intake.yml@{HEAD}' ;;\n"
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
        (reader(HEAD), true),
        (reader(&other), false),
        (comment(&other), true),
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
    let reader = |pin: &str| intake(pin).replace("intake.yml", "evidence.yml");
    // The version of the project knows which ones before it were good.
    let earlier = |place: &str, commit: &str| {
        format!("*repos/{place}*) printf '# {HEAD}\\n{commit} v0.1.0\\n' ;;\n")
    };
    let there = format!("ciuzhienki/donagent/contents/src/versions.txt?ref={other}");
    for (cases, listed, passes) in [
        (intake(HEAD), "", true),
        (intake(&other), "", false),
        (intake(&other), HEAD, true),
        (reader(HEAD), "", true),
        (reader(&other), "", false),
        (earlier(&there, HEAD) + &intake(&other), "", true),
        (earlier(&there, &other) + &intake(&other), "", false),
        // Donagent itself has the list beside its own Intake.
        (
            earlier("example/sample/contents/src/versions.txt?ref=main", HEAD)
                + "*intake.yml*) echo own ;;\n",
            &other,
            true,
        ),
        ("*intake.yml*) echo own ;;\n".into(), &other, false),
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

    // A run in a private project never gets a signature, so none starts where one is needed.
    for (project, private, evidence, passes) in [
        ("example/sample", true, "attested", false),
        ("example/sample", true, "recorded", true),
        ("example/sample", false, "attested", true),
        ("other/project", true, "attested", true),
    ] {
        let event = serde_json::json!({"repository": {"private": private}}).to_string();
        std::fs::write(home.join("event.json"), event).unwrap();
        let policy = serde_json::json!({"workflows": [], "evidence": evidence}).to_string();
        std::fs::write(home.join("policy.json"), policy).unwrap();
        let facts = [("GITHUB_EVENT_PATH", "event.json")];
        let arguments = [project, "main", HEAD, "policy.json"];
        let output = script(home, "approved", &arguments, &intake(HEAD), &facts);
        assert_eq!(output.status.success(), passes, "{project}: {output:?}");
        let error = String::from_utf8(output.stderr).unwrap();
        assert_eq!(
            error.contains("evidence = \"recorded\""),
            !passes,
            "{error}"
        );
    }
}
