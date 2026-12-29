//! GitHub CLI verifies the signature. The script still needs a record for this run and this change.
use super::*;

#[test]
fn help_is_offline_and_a_preview_can_start_with_the_option() {
    let directory = tempfile::tempdir().unwrap();
    let home = directory.path();
    let (ok, text, calls) = send(home, &["--help"], "");
    assert!(
        ok && calls.is_empty() && text.contains("send --dry-run RUN"),
        "{text}"
    );
    if !ready() {
        return;
    }
    finish(home, &json!({"kind":"issue","number":7}));
    let (ok, text, calls) = send(home, &["--dry-run", RUN], "yes\n");
    assert!(
        ok && calls.is_empty() && text.contains("Preview only"),
        "{text} {calls}"
    );
    assert!(!home.join("github/you/sample.git").exists());
}

pub(super) fn signed(home: &Path, task: &Value, guest: bool) {
    let read = |file| -> Value {
        serde_json::from_slice(&std::fs::read(home.join(file)).unwrap()).unwrap()
    };
    let plan = read("run/plan.json");
    let change = read("run/change.json");
    let (base, tree) = (
        plan["base"].as_str().unwrap(),
        change["tree"].as_str().unwrap(),
    );
    let subject = format!("donagent change v1\nrepository 10\nbase {base}\ntree {tree}\n");
    write(&home.join("subject.txt"), &subject);
    // The contributor retried only publication. The first attempt has the signature.
    let record = json!({
        "repository":{"id":10}, "change":change, "base":base, "task":task, "guest":guest,
        "run":{"actor_id":3, "run_id":5, "attempt":1, "workflow":HEAD, "repository_id":8},
        "tests":{"passed":true}, "use":{"simulated":false}
    });
    from_record(home, &record);
}

/// The same reply for a real record from the workflow and a sample record from a test.
pub fn from_record(home: &Path, record: &Value) {
    let workflow = format!("ciuzhienki/donagent/.github/workflows/contribute.yml@{HEAD}");
    let result = json!({
        "actor": {"id": 3}, "repository":{"id": 8, "private": false},
        "event": "workflow_dispatch", "run_attempt": 2, "conclusion": "success",
        "referenced_workflows": [{"path": workflow, "sha": HEAD}]
    });
    write(&home.join("result.json"), &result.to_string());
    let jobs = json!({"total_count":3,"jobs":[
        {"runner_group_id":0,"runner_id":11,"conclusion":"success"},
        {"runner_id":11,"conclusion":"success"},
        {"conclusion":"skipped"}
    ]});
    write(&home.join("jobs.json"), &jobs.to_string());
    let signature = json!([{"verificationResult":{
        "signature":{"certificate":{
            "buildSignerDigest": HEAD, "sourceRepositoryIdentifier":"8",
            "runInvocationURI":format!("{RUN}/attempts/1")
        }}, "statement":{"predicate":record}
    }}]);
    write(&home.join("signature.json"), &signature.to_string());
}

#[test]
fn a_contributor_needs_the_signature_for_the_task_and_files_they_review() {
    if !ready() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    finish(home, &json!({"kind":"issue","number":7}));
    let file = home.join("signature.json");
    let original: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let verify = |expected, reason: &str| {
        let (ok, text, calls) = send(home, &[RUN, "--dry-run"], "");
        assert_eq!(ok, expected, "{text}");
        assert!(calls.is_empty() && text.contains(reason), "{text} {calls}");
        assert!(!home.join("github/you/sample.git").exists());
    };
    let machines = home.join("jobs.json");
    let jobs: Value = serde_json::from_slice(&std::fs::read(&machines).unwrap()).unwrap();
    for (job, key, value) in [
        (0, "runner_group_id", json!(1)),
        (1, "runner_id", json!(12)),
        (2, "conclusion", json!("success")),
    ] {
        let mut changed = jobs.clone();
        changed["jobs"][job][key] = value;
        write(&machines, &changed.to_string());
        verify(false, "runner for every job");
    }
    let mut partial = jobs.clone();
    partial["total_count"] = json!(101);
    write(&machines, &partial.to_string());
    verify(false, "runner for every job");
    write(&machines, &jobs.to_string());
    for (field, other) in [
        ("/run/actor_id", json!(4)),
        ("/run/repository_id", json!(7)),
        ("/run/run_id", json!(6)),
        ("/run/workflow", json!("another")),
        ("/run/attempt", json!(3)),
        ("/task/number", json!(8)),
        ("/task/kind", json!("pull")),
        ("/repository/id", json!(11)),
        ("/base", json!("unrelated")),
        ("/change/tree", json!("unrelated")),
        ("/tests/passed", json!(false)),
        ("/use/simulated", json!(true)),
        ("/guest", json!(true)),
    ] {
        let mut bad = original.clone();
        let record = &mut bad[0]["verificationResult"]["statement"]["predicate"];
        *record.pointer_mut(field).unwrap() = other;
        write(&file, &bad.to_string());
        verify(false, "verify the GitHub signature");
    }
    let mut job = original[0].clone();
    let record = &mut job["verificationResult"]["statement"]["predicate"];
    record.as_object_mut().unwrap().remove("use");
    record["job"] = json!("count");
    record["rehearsal"] = json!(true);
    write(&file, &json!([job]).to_string());
    verify(false, "verify the GitHub signature");
    job["verificationResult"]["statement"]["predicate"]["rehearsal"] = json!(false);
    let mut wrong = job.clone();
    wrong["verificationResult"]["signature"]["certificate"]["runInvocationURI"] = json!(RUN);
    write(&file, &json!([wrong]).to_string());
    verify(false, "verify the GitHub signature");
    write(&file, &json!([wrong, job]).to_string());
    verify(true, "GitHub signed");
    write(&home.join("withdrawn"), &format!("{HEAD} withdrawn\n"));
    verify(false, "withdrawn");
}
