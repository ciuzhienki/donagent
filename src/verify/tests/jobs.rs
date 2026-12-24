use super::*;
use crate::{job::tests::offering, provider::Provider};

/// The record of a job, which a machine of GitHub computed unless the machine says otherwise.
pub fn answer(machine: &str, seconds: Option<u64>) -> Value {
    let mut record = record();
    let fields = record.as_object_mut().unwrap();
    for field in ["agent", "version", "effort", "use"] {
        fields.remove(field);
    }
    record["job"] = json!("search");
    record["machine"] = json!(machine);
    record["seconds"] = json!(seconds);
    record["rehearsal"] = json!(false);
    let environment = offering().environment(Some("search")).unwrap();
    record["tests"]["command"] = json!(environment.test);
    record["tests"]["environment"] = json!(environment.digest().unwrap());
    record
}

/// Requires a measured worker for the job, and returns the record of one.
fn measured(case: &mut Case) -> Value {
    let job = case.policy.jobs.get_mut("search").unwrap();
    job.elsewhere = false;
    job.run.clear();
    job.machines.clear();
    job.paths = vec!["best.txt".into()];
    let pins = json!({"kms": "e".repeat(64), "os": "a".repeat(64), "compose": "b".repeat(64), "measurement": "c".repeat(64)});
    job.tee = Some(serde_json::from_value(json!({"command": "solve", "gcp": pins})).unwrap());
    let mut record = answer("tdx", None);
    record["cloud"] = json!({"requested_sha256": sha256("solve"), "base_exit": 1});
    record["tee"] = json!({
        "platform": "gcp", "pins": pins, "output": "best.txt", "run_id": 9, "attempt": 1,
        "device": sha256("device"), "aggregate": sha256("aggregate"),
        "instance": "1".repeat(40), "challenge": "2".repeat(64), "request_sha256": sha256("request"),
        "answer_sha256": sha256("answer"), "evidence_sha256": sha256("evidence")
    });
    record
}

#[test]
fn an_answer_to_a_job_is_graded() {
    let mut case = Case::new();
    case.policy = offering();
    case.changes(COMMIT, "best.txt\n");
    case.policy.workflows = vec![WORKFLOW_COMMIT.into()];
    for (machine, seconds, shown) in [
        ("github", Some(90), "a machine of GitHub, 90 s"),
        ("github", None, "a machine of GitHub"),
        ("elsewhere", None, "a machine of the contributor"),
    ] {
        let signed = attested(&answer(machine, seconds));
        case.write(&format!("{COMMIT}.attested.json"), &signed);
        let (state, description, summary) = case.grade();
        assert_eq!(
            (state.as_str(), description.as_str()),
            ("success", "attested: job search, 0 tokens, tests passed")
        );
        let row = format!("| {shown} | job `search` | | | | passed |");
        assert!(summary.contains(&row), "{summary}");
        let source = sources(&summary).pop().unwrap();
        assert_eq!(source.job.as_deref(), Some("search"));
        assert_eq!((source.seconds, source.tokens), (seconds, 0));
    }

    // Removing the command changes which answers count, but not what GitHub signed.
    case.policy.jobs.get_mut("search").unwrap().run.clear();
    let signed = attested(&answer("github", Some(90)));
    case.write(&format!("{COMMIT}.attested.json"), &signed);
    let (state, description, summary) = case.grade();
    assert_eq!(state, "failure");
    assert_eq!(
        description,
        "Not accepted: the job search takes no answers from machines of GitHub"
    );
    assert!(summary.starts_with(&format!("{MARK}attested: job search")));
    assert_eq!(sources(&summary)[0].seconds, Some(90));

    let mut rehearsal = answer("elsewhere", None);
    rehearsal["rehearsal"] = json!(true);
    case.write(&format!("{COMMIT}.attested.json"), &attested(&rehearsal));
    assert_eq!(case.grade().1, "Not accepted: the run was a rehearsal");
    let signed = attested(&answer("elsewhere", None));
    case.write(&format!("{COMMIT}.attested.json"), &signed);
    assert_eq!(case.grade().0, "success");

    // The last answer came from another machine, which a project has to allow.
    case.policy.jobs.get_mut("search").unwrap().elsewhere = false;
    assert_eq!(
        case.grade().1,
        "Not accepted: the job search takes no answers from unknown machines"
    );

    // The project no longer offers the job.
    case.policy.jobs.clear();
    assert_eq!(
        case.grade().1,
        "Not accepted: this repository has no job search"
    );
}

#[test]
fn a_kept_answer_must_name_the_workflow_commit_that_ran() {
    let mut case = Case::new();
    case.policy = offering();
    case.changes(COMMIT, "best.txt\n");
    case.policy.workflows = vec![WORKFLOW_COMMIT.into(), COMMIT.into()];
    let mut own = answer("github", None);
    own["run"]["repository_id"] = json!(1);
    // An older run did not keep its computing time.
    own.as_object_mut().unwrap().remove("seconds");
    case.write(&artifact(1), &own);
    assert_eq!(case.grade().0, "success");
    own["run"]["workflow"] = json!(COMMIT);
    case.write(&artifact(1), &own);
    let (state, description, _) = case.grade();
    assert_eq!(state, "failure");
    assert!(
        description.contains("different workflow commit"),
        "{description}"
    );
}

#[test]
fn a_tdx_answer_needs_its_own_permission_and_an_independent_check() {
    let mut case = Case::new();
    case.policy = offering();
    case.changes(COMMIT, "best.txt\n");
    case.policy.workflows = vec![WORKFLOW_COMMIT.into()];
    let offered = case.policy.clone();
    let mut record = measured(&mut case);
    let file = format!("{COMMIT}.attested.json");
    case.write(&file, &attested(&record));
    let (state, _, summary) = case.grade();
    assert_eq!(state, "success");
    assert!(summary.contains("GCP TDX"));
    assert_eq!(sources(&summary)[0].seconds, None);
    let measured = std::mem::replace(&mut case.policy, offered);
    assert!(case.grade().1.contains("takes no TDX answers"));
    case.policy = measured;
    let tee = |case: &mut Case, command: &str| {
        let job = case.policy.jobs.get_mut("search").unwrap();
        job.tee.as_mut().unwrap().command = command.into();
    };
    tee(&mut case, "other");
    assert!(case.grade().1.contains("command, or output differ"));
    tee(&mut case, "solve");
    for (field, value, reason) in [
        ("/task/kind", json!("pull"), "a job must answer an issue"),
        ("/cloud", Value::Null, "did not reject the base"),
        ("/cloud/base_exit", json!(0), "did not reject the base"),
        ("/cloud/base_exit", json!(125), "did not reject the base"),
        ("/cloud/requested_sha256", json!(""), "valid command digest"),
        ("/tee/pins/kms", json!("unknown"), "incomplete"),
        ("/change/files", json!(2), "only the verified TDX answer"),
        ("/tests/environment", Value::Null, "both checks"),
        ("/tests/command", json!("true"), "both checks"),
        ("/tests/image", json!("another"), "both checks"),
        ("/run/workflow", json!(COMMIT), "different workflow commit"),
    ] {
        let mut other = record.clone();
        *other.pointer_mut(field).unwrap() = value;
        case.write(&file, &attested(&other));
        let (state, description, _) = case.grade();
        assert_eq!(state, "failure", "{field}");
        assert!(description.contains(reason), "{description}");
    }
    // Preflight only tested the merge. It cannot supply the missing result on the base.
    case.workflow = Some(WORKFLOW_COMMIT.into());
    case.policy.jobs.get_mut("search").unwrap().check = "sh revised.sh".into();
    let environment = case
        .policy
        .environment(Some("search"))
        .unwrap()
        .digest()
        .unwrap();
    let merge = json!({"base":"b", "head":COMMIT, "tree":"merged"});
    case.write("merge.json", &merge);
    case.write(
        "tests.json",
        &stale::retest("success", "unknown", &merge, &environment),
    );
    case.write(&file, &attested(&record));
    assert!(case.grade().1.contains("both checks"));
    case.policy.jobs.get_mut("search").unwrap().check = "sh check.sh".into();
    record["tests"]["passed"] = json!(false);
    case.write(&file, &attested(&record));
    assert!(case.grade().1.contains("tests failed"));
}

#[test]
fn only_a_signature_from_an_approved_workflow_counts_for_tdx() {
    let mut case = Case::new();
    case.policy = offering();
    let mut own = measured(&mut case);
    let signed = attested(&own);
    case.policy.evidence = Evidence::Reported;
    case.policy.workflows.clear();
    case.changes(COMMIT, "best.txt\n");
    own["run"]["repository_id"] = json!(1);
    case.write(&artifact(1), &own);
    let file = format!("{COMMIT}.attested.json");
    let refused = |case: &Case| {
        let (state, description, _) = case.grade();
        assert_eq!(state, "failure");
        assert!(
            description.contains("needs a GitHub signature"),
            "{description}"
        );
    };
    // An artifact alone, even from an approved workflow.
    case.policy.workflows.push(WORKFLOW_COMMIT.into());
    refused(&case);
    // A signature with no list of approved workflows.
    case.policy.workflows.clear();
    case.write(&file, &signed);
    refused(&case);
    case.policy.workflows.push(WORKFLOW_COMMIT.into());
    assert_eq!(case.grade().0, "success");
    case.write("9.jobs.json", &json!({"total_count": 0, "jobs": []}));
    assert_eq!(case.grade().0, "failure");
}

#[test]
fn conflicting_facts_about_the_machine_discredit_the_record() {
    let mut case = Case::new();
    case.policy = offering();
    case.changes(COMMIT, "best.txt\n");
    case.policy.workflows = vec![WORKFLOW_COMMIT.into()];
    let mut both = answer("github", Some(90));
    both["signer"] = json!({"name": "lab", "key": case.policy.machines["lab"].key});
    let tdx = measured(&mut case);
    let mut timed = tdx.clone();
    timed["seconds"] = json!(90);
    let mut named = tdx;
    named["signer"] = both["signer"].clone();
    for (record, reason) in [
        (named, "cannot name a known machine"),
        (timed, "counts time on a machine outside GitHub"),
        (both, "names both GitHub and another machine"),
        (
            answer("elsewhere", Some(90)),
            "counts time on a machine outside GitHub",
        ),
    ] {
        case.write(&format!("{COMMIT}.attested.json"), &attested(&record));
        let (state, description, summary) = case.grade();
        assert_eq!(state, "failure");
        assert!(description.contains(reason), "{description}");
        assert!(summary.contains("- **Origin:** not to be trusted"));
        assert!(!summary.contains("90 s"));
        assert_eq!(sources(&summary)[0].seconds, None);
    }
}

#[test]
fn a_record_describes_one_kind_of_work() {
    let agent = record();
    let job = answer("github", Some(0));
    for work in [&agent, &job] {
        serde_json::from_value::<Record>(work.clone()).unwrap();
    }
    for (target, source, fields) in [
        (&agent, &job, ["job", "machine", "seconds", "rehearsal"]),
        (&job, &agent, ["agent", "version", "effort", "use"]),
    ] {
        for field in fields {
            let mut mixed = target.clone();
            mixed[field] = source[field].clone();
            assert!(
                serde_json::from_value::<Record>(mixed.clone()).is_err(),
                "{field}"
            );
        }
    }
}

#[test]
fn each_signature_for_the_same_change_is_checked_on_its_own() {
    let mut case = Case::new();
    case.policy = offering();
    case.policy.workflows = vec![WORKFLOW_COMMIT.into()];
    case.changes(COMMIT, "best.txt\n");
    let name = format!("{COMMIT}.attested.json");
    let good = attested(&answer("github", Some(0)));
    let other = attested(&answer("another", None));
    for proofs in [json!([]), other.clone()] {
        case.write(&name, &proofs);
        assert_eq!(case.grade().0, "failure");
    }
    for proofs in [json!([good[0], other[0]]), json!([other[0], good[0]])] {
        case.write(&name, &proofs);
        let (state, description, summary) = case.grade();
        assert_eq!(state, "success", "{description}");
        let runs = sources(&summary);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].run, 9);
    }
}

#[test]
fn a_known_machine_counts_until_the_policy_drops_it() {
    let mut case = Case::new();
    case.policy = offering();
    case.changes(COMMIT, "best.txt\n");
    case.policy.workflows = vec![WORKFLOW_COMMIT.into()];
    case.policy.jobs.get_mut("search").unwrap().elsewhere = false;
    let mut record = answer("elsewhere", None);
    record["signer"] = json!({"name": "lab", "key": case.policy.machines["lab"].key});
    case.write(&format!("{COMMIT}.attested.json"), &attested(&record));
    let (state, _, summary) = case.grade();
    assert_eq!(state, "success");
    assert!(summary.contains("| signed by the key of `lab` | job `search` |"));

    let refused = "Not accepted: the job search takes no answers from the machine lab";
    let changes: [fn(&mut Policy); 4] = [
        |policy| policy.machines.get_mut("lab").unwrap().id = 4,
        |policy| {
            let key = &mut policy.machines.get_mut("lab").unwrap().key;
            *key = key.replace("AAA", "BBB");
        },
        // Not even a job that takes any answer keeps the name of a machine that is gone.
        |policy| {
            policy.jobs.get_mut("search").unwrap().machines.clear();
            policy.jobs.get_mut("search").unwrap().elsewhere = true;
            policy.machines.clear();
        },
        |policy| {
            policy.jobs.get_mut("search").unwrap().machines.clear();
        },
    ];
    let good = case.policy.clone();
    for change in changes {
        case.policy = good.clone();
        change(&mut case.policy);
        assert_eq!(case.grade().1, refused);
    }
}

#[test]
fn a_provider_can_be_refused() {
    let mut case = Case::new();
    case.policy.workflows = vec![WORKFLOW_COMMIT.into()];
    case.policy.providers = vec![Provider::OpenRouter];
    case.write(&format!("{COMMIT}.attested.json"), &attested(&record()));
    assert_eq!(
        case.grade().1,
        "Not accepted: the provider gemini is not accepted here"
    );
    case.policy.providers.push(Provider::Gemini);
    assert_eq!(case.grade().0, "success");
}

#[test]
fn tdx_requires_the_original_run_and_current_measurements() {
    let mut case = Case::new();
    case.policy = offering();
    case.changes(COMMIT, "best.txt\n");
    case.policy.workflows = vec![WORKFLOW_COMMIT.into()];
    let record = measured(&mut case);
    let file = format!("{COMMIT}.attested.json");
    for (field, value) in [
        ("/tee", Value::Null),
        ("/tee/attempt", json!(2)),
        ("/tee/run_id", json!(8)),
        ("/tee/device", json!(sha256(""))),
        ("/tee/output", json!("other.txt")),
        ("/tee/instance", json!("0".repeat(40))),
        ("/tee/platform", json!("phala")),
        ("/tee/challenge", json!("")),
        ("/machine", json!("elsewhere")),
        ("/cloud/base_exit", json!(0)),
    ] {
        let mut other = record.clone();
        *other.pointer_mut(field).unwrap() = value;
        case.write(&file, &attested(&other));
        assert_eq!(case.grade().0, "failure", "{field}");
    }
    case.write(&file, &attested(&record));
    // Other jobs can accept a directory. A measured result is exactly one file.
    for paths in ["best.txt/data\n", "best.txt\nother.txt\n"] {
        case.changes(COMMIT, paths);
        let (state, description, summary) = case.grade();
        assert_eq!(state, "failure");
        assert!(description.contains("only the verified TDX answer"));
        assert!(summary.contains("- **Origin:** not to be trusted"));
    }
    case.changes(COMMIT, "best.txt\n");
    let (state, description, _) = case.grade();
    assert_eq!(state, "success", "{description}");
    let policy = case
        .policy
        .jobs
        .get_mut("search")
        .unwrap()
        .tee
        .as_mut()
        .unwrap();
    policy.gcp.as_mut().unwrap().measurement = "d".repeat(64);
    assert!(case.grade().1.contains("measurements"));
}
