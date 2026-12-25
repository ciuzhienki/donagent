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

#[test]
fn an_answer_to_a_job_is_graded() {
    let mut case = Case::new();
    case.policy = offering();
    case.changes(COMMIT, "best.txt\n");
    case.policy.workflows = vec![WORKFLOW_COMMIT.into()];
    for (machine, seconds, shown) in [
        ("github", Some(90), "a machine of GitHub, 90 s"),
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

    let mut rehearsal = answer("elsewhere", None);
    rehearsal["rehearsal"] = json!(true);
    case.write(&format!("{COMMIT}.attested.json"), &attested(&rehearsal));
    assert_eq!(case.grade().1, "Not accepted: the run was a rehearsal");
    let signed = attested(&answer("elsewhere", None));
    case.write(&format!("{COMMIT}.attested.json"), &signed);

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
    assert!(summary.contains("| the known machine `lab` | job `search` |"));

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
