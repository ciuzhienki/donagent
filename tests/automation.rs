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
*collaborators/ann/permission*) echo '{{"permission":"write","user":{{"id":5}}}}' ;;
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
        ],
    );
    assert!(plan.status.success(), "{plan:?}");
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
    let verify = |value: &Value| {
        put(home, "signed.json", value);
        script(
            home,
            "duty/verify",
            &["."],
            cases,
            &[("GITHUB_EVENT_PATH", "event.json"), ("WORKFLOW_SHA", HEAD)],
        )
    };
    let ok = verify(&signed);
    assert!(ok.status.success(), "{ok:?}");
    assert_eq!(
        String::from_utf8(ok.stdout).unwrap(),
        format!("head={TIP}\n")
    );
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
    assert!(merge(&pull(), "success"));
    assert!(!merge(&pull(), "failure"));
    let mut changed = pull();
    changed["head"]["sha"] = json!(HEAD);
    assert!(!merge(&changed, "success"));
    let mut draft = pull();
    draft["draft"] = json!(true);
    assert!(!merge(&draft, "success"));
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
