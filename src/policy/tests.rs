use super::*;

pub fn policy() -> Policy {
    toml::from_str(&format!(
        "open = true\nlabel = \"donagent\"\nevidence = \"reported\"\ndeny = [\"scripts/\", \"AGENTS.md\", \"src/main.rs\"]\nmodels = [\"gemini-4-*\", \"gpt-5.5-codex\"]\n[limits]\nfiles = 3\nlines = 50\nminutes = 20\n[environment]\nimage = \"rust@sha256:{}\"\nsetup = \"cargo fetch\"\ntest = \"cargo test\"\n",
        "a".repeat(64)
    )).unwrap()
}

pub fn simple(label: &str) -> Simple {
    Simple {
        label: label.into(),
        models: vec!["z-ai/glm-5.3".into()],
    }
}

#[test]
fn a_commit_has_a_name_of_either_hash() {
    for (length, good) in [(40, true), (64, true), (0, false), (41, false)] {
        assert_eq!(object(&"b".repeat(length)), good, "{length}");
    }
    assert!(!object(&"B".repeat(40)));
}

#[test]
fn weaker_models_get_only_simple_work() {
    let mut policy = policy();
    policy.models = vec!["claude-opus-5-6".into(), "gpt-6.3-astra".into()];
    policy.simple = Some(simple("easy"));
    policy.validate().unwrap();
    for (model, any, easy) in [
        ("claude-opus-5-6", true, true),
        ("anthropic/claude-opus-5.6", true, true),
        ("openai/gpt-6.3-astra", true, true),
        ("someone/claude-opus-5.6", false, false),
        ("claude-opus-5", false, false),
        ("anthropic/claude-opus-5.6:batch", false, false),
        ("z-ai/glm-5.3", false, true),
        ("z-ai/glm-5.3:free", false, false),
        ("glm-5.3", false, false),
    ] {
        let found = [false, true].map(|simple| policy.allows_model(model, simple));
        assert_eq!(found, [any, easy], "{model}");
    }
}

#[test]
fn mistakes_in_a_policy_are_found() {
    policy().validate().unwrap();
    let claimed = Policy {
        claim: Some(2),
        ..policy()
    };
    claimed.validate().unwrap();
    type Case = (fn(&mut Policy), &'static str);
    let cases: [Case; 14] = [
        (|p| p.allow.clear(), "allow"),
        (|p| p.label = " ".into(), "label"),
        (|p| p.environment.image = "rust:latest".into(), "digest"),
        (|p| p.environment.test = " ".into(), "test"),
        (|p| p.workflows = vec!["main".into()], "commit"),
        (|p| p.simple = Some(simple("donagent")), "simple"),
        (
            |p| {
                p.models.clear();
                p.simple = Some(simple("easy"));
            },
            "simple",
        ),
        (|p| p.limits.minutes = 301, "limits"),
        (|p| p.limits.files = 0, "limits"),
        (|p| p.limits.pulls = 0, "limits"),
        (|p| p.claim = Some(1), "claim"),
        (|p| p.claim = Some(169), "claim"),
        (
            |p| {
                p.environment.variables = [("a b".to_owned(), String::new())].into();
            },
            "variables",
        ),
        (
            |p| {
                p.environment.variables = [(String::new(), "x".to_owned())].into();
            },
            "variables",
        ),
    ];
    for (change, part) in cases {
        let mut policy = policy();
        change(&mut policy);
        let error = policy.validate().unwrap_err().to_string();
        assert!(error.contains(part), "{error}");
    }
}

#[test]
fn a_policy_needs_only_an_environment() {
    let text = format!(
        "[environment]\nimage = \"rust@sha256:{}\"\ntest = \"cargo test\"\n",
        "a".repeat(64)
    );
    let policy: Policy = toml::from_str(&text).unwrap();
    policy.validate().unwrap();
    let duty = policy.duty;
    assert!(!duty.review && !duty.split && !duty.comment);
    assert!(policy.require_label);
    assert!(policy.open && policy.ordinary && !policy.text && policy.label == "donagent");
    // Whoever wants less protection has to say so.
    assert_eq!(
        (policy.evidence, policy.limits.pulls),
        (Evidence::Attested, 3)
    );
    let part: Policy = toml::from_str(&format!("[limits]\nfiles = 3\n{text}")).unwrap();
    assert_eq!((part.limits.files, part.limits.lines), (3, 400));
    assert!(toml::from_str::<Policy>("open = true").is_err());
}

#[test]
fn unknown_settings_are_errors() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("donagent.toml");
    let text = toml::to_string(&policy()).unwrap();
    std::fs::write(&path, &text).unwrap();
    assert_eq!(Policy::read(&path).unwrap().limits.files, 3);
    std::fs::write(&path, format!("evidense = \"attested\"\n{text}")).unwrap();
    assert!(Policy::read(&path).is_err());
    assert!(Policy::read(home.path()).is_err());
}

#[test]
fn models_match_their_patterns() {
    let policy = policy();
    for (model, expected) in [
        ("gemini-4-neon", true),
        ("gpt-5.5-codex", true),
        ("gpt-5.5-codex-mini", false),
        ("gemini-3.8-flash", false),
    ] {
        assert_eq!(policy.allows_model(model, false), expected, "{model}");
    }
}
