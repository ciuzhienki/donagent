//! Exercise the review handoff with a local substitute for GitHub.
mod scripts;

use scripts::{HEAD, ready, script};
use serde_json::{Value, json};
use std::{fs, path::Path};

const TIP: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn put(home: &Path, name: &str, value: &Value) {
    fs::write(home.join(name), value.to_string()).unwrap();
}

fn setup(home: &Path) {
    fs::create_dir(home.join("bin")).unwrap();
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_donagent"), home.join("bin/donagent")).unwrap();
    fs::write(
        home.join("donagent.toml"),
        include_str!("../.github/donagent.toml"),
    )
    .unwrap();
}

fn pull() -> Value {
    json!({
        "number":7, "title":"Fix the bug", "state":"open","draft":false,"labels":[],
        "base":{"ref":"main","sha":HEAD,"repo":{"id":2}},
        "head":{"sha":TIP,"ref":"donagent/3/issue-8-9","repo":{"id":2}},
        "user":{"login":"github-actions[bot]"}, "mergeable":true, "mergeable_state":"clean"
    })
}

#[test]
fn a_personal_verdict_matches_one_review_run_and_one_revision() {
    if !ready() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    setup(home);
    fs::copy(home.join("donagent.toml"), home.join("policy.toml")).unwrap();
    put(home, "source.json", &pull());
    put(
        home,
        "personal.json",
        &json!({"repository":{"visibility":"public","fork":false,"owner":{"id":5}}}),
    );
    let plan = script(
        home,
        "duty/plan",
        &["."],
        &format!(
            r#"
'api repos/example/sample --jq .owner.id') echo 5 ;;
*donagent.toml*) cat policy.toml ;;
'api repos/example/sample --jq '*) if [[ $4 == *visibility* ]]; then echo example/sample; else echo 2 main; fi ;;
*.diff*compare/{HEAD}...{TIP}) echo +change ;;
*compare/{HEAD}...{TIP}*|*compare/{HEAD}...main*) echo {HEAD} ;;
*pulls/7*--jq*) echo {TIP} ;;
*pulls/7) cat source.json ;;
"#
        ),
        &[
            ("GITHUB_REPOSITORY", "ann/runs"),
            ("PROJECT", "example/sample"),
            ("GITHUB_ACTOR", "ann"),
            ("GITHUB_ACTOR_ID", "5"),
            ("GITHUB_EVENT_PATH", "personal.json"),
            ("TASK", "review"),
            ("NUMBER", "7"),
            ("AGENT", "claude"),
            ("MODEL", "claude-opus-5-6"),
            ("PROVIDER", ""),
            ("EFFORT", "high"),
            ("REHEARSE", "false"),
            ("CERTIFY", "true"),
            ("KEEP", "5"),
        ],
    );
    assert!(plan.status.success(), "{plan:?}");
    let advice: Value = serde_json::from_slice(&fs::read(home.join("plan.json")).unwrap()).unwrap();
    assert_eq!(advice["keep"], 5);
    assert!(
        fs::read_to_string(home.join("plan.json"))
            .unwrap()
            .contains("NO_FINDINGS")
    );
    let mut ledger = json!({"simulated":false, "sent_effort":"high","requests":1,"tokens":17,"unmetered":0,
        "failed":0, "refused":0, "models":[{"output":5}]});
    put(home, "ledger.json", &ledger);
    let result = |text: &str| {
        fs::write(home.join("answer.txt"), text).unwrap();
        let output = script(home, "duty/receipt", &["."], "", &[]);
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8(output.stdout).unwrap();
        Some(serde_json::from_str::<Value>(text.trim().strip_prefix("receipt=").unwrap()).unwrap())
    };
    assert_eq!(result("NO_FINDINGS\nNeeds work").unwrap()["clean"], false);
    let record = result("NO_FINDINGS\n").unwrap();
    assert_eq!(record["clean"], true);
    for field in ["failed", "refused", "unmetered"] {
        ledger[field] = json!(1);
        put(home, "ledger.json", &ledger);
        assert!(result("NO_FINDINGS").is_none(), "{field}");
        ledger[field] = json!(0);
    }
    ledger["simulated"] = json!(true);
    put(home, "ledger.json", &ledger);
    assert!(result("NO_FINDINGS").is_none());

    fs::write(home.join("withdrawn.txt"), "").unwrap();
    put(
        home,
        "event.json",
        &json!({"repository":{"default_branch":"main"},"issue":{"number":7},
        "comment":{"user":{"type":"User","login":"ann","id":5},
        "body":"/donagent reviewed https://github.com/ann/runs/actions/runs/81"}}),
    );
    put(
        home,
        "status.json",
        &json!({"sha":TIP,"eligible":true,"status":{"state":"success"}}),
    );
    let mut signed = json!([{"verificationResult":{"signature":{"certificate":{
        "sourceRepositoryIdentifier":"12","runInvocationURI":"https://github.com/ann/runs/actions/runs/81/attempts/1"
    }},"statement":{"predicate":record}}}]);
    let cases = r#"
*collaborators/ann/permission*) echo '{"permission":"write","user":{"id":5}}' ;;
*collaborators/ben/permission*) echo '{"permission":"write","user":{"id":3}}' ;;
'api user/3 --jq .login') echo ben ;;
'api repos/example/sample/pulls/7') cat item.json ;;
'api repos/ann/runs/actions/runs/81') echo '{"actor":{"id":5},"repository":{"id":12,"owner":{"id":5},"private":false},"event":"workflow_dispatch","run_attempt":1,"conclusion":"success"}' ;;
*'/81/jobs?'*) echo '{"total_count":2,"jobs":[{"runner_group_id":0,"conclusion":"success"},{"runner_group_id":0,"conclusion":"success"}]}' ;;
*compare/*) cat change.patch ;;
'attestation verify '*'/certify.yml --signer-digest '*'/review/v1 --deny-self-hosted-runners --format json') cat signed.json ;;
"#;
    let check = |value: &Value, cases: &str| {
        put(home, "signed.json", value);
        script(
            home,
            "duty/verify",
            &["."],
            cases,
            &[("GITHUB_EVENT_PATH", "event.json"), ("WORKFLOW_SHA", HEAD)],
        )
    };
    let verify = |record: &Value| check(record, cases);
    let ok = verify(&signed);
    assert!(ok.status.success(), "{ok:?}");
    assert_eq!(
        String::from_utf8(ok.stdout).unwrap(),
        format!("head={TIP}\n")
    );
    let external = |owner: &str, commit: &str| {
        script(
            home,
            "duty/verify",
            &["."],
            cases,
            &[
                ("GITHUB_EVENT_PATH", "event.json"),
                ("WORKFLOW_SHA", commit),
                ("WORKFLOW_REPOSITORY", owner),
            ],
        )
        .status
        .success()
    };
    let pin = "6057280840a87c1392d2406025edd3fde2f9671a";
    assert!(external("ciuzhienki/donagent", pin));
    assert!(!external("ciuzhienki/donagent", TIP));
    assert!(!external("other/repo", pin));
    assert!(!external("example/sample", pin));
    for altered in [
        cases.replace(r#""actor":{"id":5}"#, r#""actor":{"id":8}"#),
        cases.replace(r#""runner_group_id":0"#, r#""runner_group_id":5"#),
    ] {
        assert!(!check(&signed, &altered).status.success());
    }
    fs::write(home.join("withdrawn.txt"), format!("{HEAD} withdrawn")).unwrap();
    assert!(!verify(&signed).status.success());
    fs::write(home.join("withdrawn.txt"), "").unwrap();
    let status = home.join("status.json");
    let original = fs::read(&status).unwrap();
    put(
        home,
        "status.json",
        &json!({"sha":TIP,"eligible":false,"status":{"state":"success"}}),
    );
    assert!(!verify(&signed).status.success());
    fs::write(status, original).unwrap();
    for (field, bad) in [
        ("base", json!(TIP)),
        ("head", json!(HEAD)),
        ("effort", json!("low")),
        ("model", json!("claude-sonnet-5-6")),
        ("clean", json!(false)),
        ("patch", json!("stale")),
        ("number", json!(8)),
    ] {
        let mut changed = signed.clone();
        changed[0]["verificationResult"]["statement"]["predicate"][field] = bad;
        assert!(!verify(&changed).status.success(), "{field}");
    }
    signed[0]["verificationResult"]["signature"]["certificate"]["runInvocationURI"] =
        json!("other");
    assert!(!verify(&signed).status.success());
}

#[test]
fn the_last_job_merges_only_the_checked_head_with_green_ci() {
    if !ready() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let cases = r#"
*'workflows/ci.yml/runs?'*) cat ci.json ;;
'api repos/example/sample/pulls/7') cat pr.json ;;
'api --method PUT repos/example/sample/pulls/7/merge '*) echo "$*" >>calls.txt; echo '{"merged":true}' ;;
"#;
    let merge = |pr: &Value, ci: &str| {
        put(home, "pr.json", pr);
        put(
            home,
            "ci.json",
            &json!({"workflow_runs":[{"id":1,"head_sha":TIP,"pull_requests":[{"number":7}],"conclusion":ci}]}),
        );
        let output = script(
            home,
            "duty/merge",
            &[],
            cases,
            &[("NUMBER", "7"), ("DEFAULT", "main"), ("HEAD_SHA", TIP)],
        );
        let called = fs::read_to_string(home.join("calls.txt")).unwrap();
        assert_eq!(
            called.contains(&format!("sha={TIP} -f merge_method=squash")),
            output.status.success(),
            "{output:?}"
        );
        output.status.success()
    };
    scripts::program(home, "sleep", "exit 1");
    assert!(merge(&pull(), "success"));
    assert!(!merge(&pull(), "waiting"));
    let mut pending = pull();
    pending["mergeable_state"] = json!("blocked");
    assert!(!merge(&pending, "success"));
    assert!(!merge(&pull(), "failure"));
    let mut changed = pull();
    changed["head"]["sha"] = json!(HEAD);
    assert!(!merge(&changed, "success"));
    let mut draft = pull();
    draft["draft"] = json!(true);
    assert!(!merge(&draft, "success"));
    let mut stale = pull();
    stale["base"]["sha"] = json!(TIP);
    assert!(!merge(&stale, "success"));
    let mut blocked = pull();
    blocked["labels"] = json!([{"name":"donagent-blocked"}]);
    assert!(!merge(&blocked, "success"));
}

#[test]
fn the_review_request_explains_who_can_merge() {
    if !ready() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    setup(home);
    put(
        home,
        "pull.json",
        &json!({"data":{"repository":{"visibility":"PUBLIC",
        "defaultBranchRef":{"name":"main"},"pullRequest":{"baseRefName":"main"}}}}),
    );
    let request = |eligible: bool, state: &str| {
        put(
            home,
            "status.json",
            &json!({"submitted":eligible,"eligible":eligible,"sha":TIP,"status":{"state":state}}),
        );
        let output = script(
            home,
            "duty/request",
            &[".", "7"],
            "*'issues/7/comments?'*) echo '[[]]' ;;",
            &[],
        );
        assert!(output.status.success(), "{output:?}");
        assert!(
            fs::read_to_string(home.join("calls.txt"))
                .unwrap()
                .contains("POST repos/example/sample/issues/7/comments")
        );
        fs::read_to_string(home.join("request.md")).unwrap()
    };
    assert!(request(true, "success").contains("--certify --effort high"));
    assert!(request(false, "success").contains("--review --effort high"));
    assert!(!request(false, "failure").contains("bash join"));
}

#[test]
fn refresh_uses_the_trusted_base_and_cannot_push() {
    let workflow = include_str!("../.github/workflows/merge.yml");
    let (earlier, refresh) = workflow.split_once("\n  refresh:\n").unwrap();
    assert!(earlier.contains("run: tool/scripts/duty/merge"));
    assert!(refresh.contains("needs: merge"));
    assert!(refresh.contains("contents: read"));
    assert!(!refresh.contains("contents: write"));
    assert!(workflow.contains("  workflow_call:"));
    assert_eq!(
        workflow
            .matches("repository: ${{ job.workflow_repository }}")
            .count(),
        3
    );
    assert_eq!(workflow.matches("ref: ${{ job.workflow_sha }}").count(), 3);
    assert!(earlier.contains("WORKFLOW_REPOSITORY: ${{ job.workflow_repository }}"));
    assert!(refresh.contains("persist-credentials: false"));
    assert!(refresh.contains("tool/scripts/regrade run"));
    assert!(refresh.contains("tool/scripts/board run"));
    assert!(refresh.contains("vars.DONAGENT_BOARD_VISIBILITY"));
}
