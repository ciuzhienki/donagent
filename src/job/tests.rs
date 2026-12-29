use super::*;
use crate::policy::tests::policy;

/// A policy with the job `search` and the machine `lab` of person 3.
pub fn offering() -> Policy {
    let mut policy = policy();
    let lab = Registered {
        owner: "someone".into(),
        id: 3,
        key: format!("ssh-ed25519 {}", "A".repeat(68)),
        about: "aarch64".into(),
    };
    policy.machines.insert("lab".into(), lab);
    let job = Job {
        label: "compute".into(),
        paths: vec!["answers/".into(), "best.txt".into()],
        run: "sh search.sh".into(),
        tee: None,
        elsewhere: true,
        machines: vec!["lab".into()],
        check: "sh check.sh".into(),
    };
    policy.jobs.insert("search".into(), job);
    policy
}

#[test]
fn a_path_holds_itself_and_what_is_below() {
    let paths = ["answers/".to_owned(), "best.txt".to_owned()];
    for (file, expected) in [
        ("answers/1.txt", true),
        ("answers/a/b", true),
        ("best.txt", true),
        ("best.txt.sh", false),
        ("answers-2/1.txt", false),
        ("src/answers/1.txt", false),
        ("Best.txt", false),
    ] {
        assert_eq!(holds(&paths, file), expected, "{file}");
    }
}

#[test]
fn mistakes_in_a_job_are_found() {
    offering().jobs["search"]
        .validate("search", &offering())
        .unwrap();
    type Case = (fn(&mut Job), &'static str);
    let cases: [Case; 17] = [
        (
            |job| {
                job.run.clear();
                job.machines.clear();
                job.elsewhere = false;
            },
            "run",
        ),
        (|job| job.machines.push("other".into()), "names a machine"),
        (|job| job.label = " ".into(), "label"),
        (|job| job.label = "donagent".into(), "label"),
        (|job| job.check = " ".into(), "check"),
        (|job| job.check = "test\0".into(), "check"),
        (|job| job.run = "solve\0".into(), "run"),
        (|job| job.paths.clear(), "paths"),
        (|job| job.paths = vec!["../x".into()], "paths"),
        (|job| job.paths = vec!["/etc".into()], "paths"),
        (|job| job.paths = vec!["--x".into()], "paths"),
        (|job| job.paths = vec!["one\ntwo".into()], "paths"),
        (|job| job.paths = vec!["two\tparts".into()], "paths"),
        (|job| job.paths = vec!["answer\u{200b}".into()], "paths"),
        (|job| job.paths = vec!["answers//".into()], "paths"),
        (|job| job.paths = vec![".git".into()], "paths"),
        (|job| job.paths = vec!["scripts/x".into()], "deny"),
    ];
    for (change, part) in cases {
        let policy = offering();
        let mut job = policy.jobs["search"].clone();
        change(&mut job);
        let error = job.validate("search", &policy).unwrap_err().to_string();
        assert!(error.contains(part), "{error}");
    }
    let policy = offering();
    for name in ["", "-x", "A", "a b"] {
        assert!(policy.jobs["search"].validate(name, &policy).is_err());
    }
}

#[test]
fn a_machine_needs_a_plain_key() {
    let lab = offering().machines["lab"].clone();
    lab.validate("lab").unwrap();
    assert!(lab.validate("Lab 1").is_err());
    let long = "A".repeat(68);
    for key in [
        String::new(),
        format!("ssh-rsa {long}"),
        format!("ssh-ed25519 {long} someone@home"),
        format!("ssh-ed25519 {}\nx", "A".repeat(66)),
    ] {
        let lab = Registered { key, ..lab.clone() };
        assert!(lab.validate("lab").is_err(), "{}", lab.key);
    }
}

#[test]
fn a_job_replaces_the_rules_for_agents() {
    let mut policy = offering();
    policy.require_label = false;
    let made = plan(&mut policy, "search", None, 4, None).unwrap();
    assert!(policy.require_label);
    assert_eq!((made.machine, made.answer), (Machine::Github, None));
    assert_eq!(policy.label, "compute");
    assert_eq!(policy.environment.test, "sh check.sh");

    let made = plan(&mut offering(), "search", Some("found/1"), 4, None).unwrap();
    assert_eq!(made.machine, Machine::Elsewhere);
    assert_eq!(made.answer.as_deref(), Some("found/1"));

    for branch in [
        "",
        "--upload-pack=x",
        "a b",
        "a:b",
        "a..b",
        "a/",
        "a//b",
        "a/.b",
        "a.lock/b",
        "a.",
    ] {
        assert!(plan(&mut offering(), "search", Some(branch), 4, None).is_err());
    }
    assert!(plan(&mut offering(), "other", None, 4, None).is_err());
    let mut policy = offering();
    policy.jobs.get_mut("search").unwrap().elsewhere = false;
    let error = plan(&mut policy, "search", Some("found"), 4, None).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("no answers from machines of yours")
    );
    // The owner of a machine that the job names may still bring its answers.
    let made = plan(&mut policy.clone(), "search", Some("found"), 3, None).unwrap();
    assert!(made.signers.contains_key("lab") && !made.elsewhere);
    assert!(plan(&mut policy, "search", None, 4, None).is_ok());
    // A job for known machines alone has no alternative to suggest to anyone else.
    policy.jobs.get_mut("search").unwrap().run = "  ".into();
    for answer in [None, Some("found")] {
        let error = plan(&mut policy, "search", answer, 4, None).unwrap_err();
        assert!(error.to_string().contains("only owners"), "{error}");
    }
    assert!(plan(&mut policy, "search", Some("found"), 3, None).is_ok());
    let mut policy = offering();
    policy.jobs.get_mut("search").unwrap().run.clear();
    assert!(plan(&mut policy, "search", None, 4, None).is_err());
    assert!(plan(&mut policy, "search", Some("found"), 4, None).is_ok());
}
