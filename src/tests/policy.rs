use super::*;
use crate::{config::document, intake::parse, protocol::Answer};
use syndic_check::check_text;

#[test]
fn trust_and_role_validation() {
    for (from, to) in [
        ("level = 3", "level = 1"),
        ("owner_id = 11", "owner_id = 0"),
        ("repository_id = 1002", "repository_id = 1001"),
        ("managers = [\"atlas\"]", "managers = [\"guest\"]"),
        ("lease_seconds = 900", "lease_seconds = 0"),
        ("invitation_seconds = 90", "invitation_seconds = 0"),
        ("max_attempts = 3", "max_attempts = 0"),
        ("provider = \"agent\"", "provider = \"osaka\""),
        ("SAGE_TOKEN", "ATLAS_TOKEN"),
        ("SAGE_TOKEN", "SAGE-TOKEN"),
        ("SAGE_TOKEN", "9_TOKEN"),
        ("example/docs", "example/../docs"),
        ("daily_claims = 40", "trusted_by_model = true"),
        (
            "daily_claims = 40",
            "merge_files = [\"README.md\"]\ndaily_claims = 40",
        ),
    ] {
        assert!(
            Config::parse(&demo::SETTINGS.replace(from, to)).is_err(),
            "{to}"
        );
    }
    config().validate().unwrap();
}

#[test]
fn paths_fail_closed() {
    for s in ["README.md", "docs/guide.md", "docs/en/get-started.txt"] {
        assert!(document(s));
    }
    for s in [
        "../README.md",
        "docs/../README.md",
        "docs//test.txt",
        "docs/.github/test.md",
        "docs/a.py",
        "docs/test.mdx",
        "docs/links\\a.md",
        ".github/workflows/a.yml",
        "docs/*",
    ] {
        assert!(!document(s), "{s}");
    }
}

#[test]
fn secrets_are_distinct_and_not_echoed() {
    let cfg = config();
    assert!(Credentials::load(&cfg, true, |_| None).is_err());
    let sample = auth::secret().unwrap();
    let result = Credentials::load(&cfg, true, |_| Some(sample.clone()));
    assert!(!result.err().unwrap().to_string().contains(&sample));
    let h = hub();
    assert_eq!(
        h.credentials
            .identify(&format!("Bearer {}", key("ATLAS_TOKEN")))
            .as_deref(),
        Some("atlas")
    );
    assert!(
        h.credentials
            .identify(&format!("Bearer {}", key("DOCS_MERGE")))
            .is_none()
    );
    assert!(h.credentials.identify("token x").is_none());
    let me = h.me("guest", NOW).unwrap();
    assert_eq!(me["level"], 1);
    assert_eq!(me["model_hint"], "self-reported");
    assert!(!me.to_string().contains(&key("GUEST_TOKEN")));
}

#[test]
fn reject_spoofed_levels_and_wrong_types() {
    for v in [
        json!({"level":3}),
        json!({"trusted":true}),
        json!({"worker":"atlas"}),
        json!({"kinds":["merge"]}),
    ] {
        assert!(serde_json::from_value::<Claim>(v).is_err());
    }
    for v in [
        json!({"type":"test","suite":"docs","passed":"true"}),
        json!({"type":"review","approved":true,"extra":true}),
        json!({"type":"proposal","pull_number":-9}),
        json!({"type":"plan_issue","min_level":4,"trusted_only":true}),
        json!({"type":"proposal","patch":"a".repeat(32001)}),
    ] {
        let parsed =
            serde_json::from_value::<Answer>(json!({"summary":"Detailed answer","output":v}));
        assert!(parsed.is_err() || parsed.unwrap().validate().is_err());
    }
}

#[test]
fn answer_limit_counts_all_padding_and_rejects_blank_content() {
    for (summary, valid) in [
        ("x".repeat(2000), true),
        (format!("{}abcd", " ".repeat(1997)), false),
        (format!("abc{}", " ".repeat(50)), false),
    ] {
        let answer = Answer {
            summary,
            output: Output::Review { approved: false },
        };
        assert_eq!(answer.validate().is_ok(), valid);
    }
}

#[test]
fn bilingual_limits_and_content() {
    let title = "更新安装文档";
    let valid = "## 变更\n补充离线安装步骤和检查方法。\n## 测试\n已验证安装命令。";
    assert_eq!(check_text(title, valid, true), Vec::<&str>::new());
    assert!(check_text(title, &"文".repeat(4000), false).is_empty());
    assert!(!check_text(&"文".repeat(101), valid, false).is_empty());
    for text in [
        "tiny",
        "## Summary\nNo test notes for these changes",
        "## Summary\nTODO\n## Tests\nRun all tests",
        "## 变更\n概述如下\n## 测试\n<!-- placeholder -->",
        &"文".repeat(4001),
        &format!("{valid}\u{202e}"),
        &format!("{valid}{}", "https://x ".repeat(11)),
        &format!("{valid}\n-----BEGIN PRIVATE KEY-----"),
    ] {
        assert!(!check_text(title, text, true).is_empty());
    }
}

#[test]
fn malformed_and_unrelated_events_never_enqueue() {
    let h = hub();
    assert!(parse("push", b"{}").unwrap().is_none());
    let change = changed(demo::ISSUE, |v| v["action"] = json!("labeled"));
    assert_eq!(deliver(&h, &change).unwrap()["status"], "ignored");
    for data in [
        changed(demo::PULL, |v| v["repository"]["private"] = json!(true)),
        changed(demo::PULL, |v| {
            v["repository"]["visibility"] = json!("internal")
        }),
        changed(demo::PULL, |v| v["repository"]["id"] = json!(1002)),
        changed(demo::PULL, |v| {
            v["pull_request"]["head"]["sha"] = json!("fake")
        }),
        changed(demo::PULL, |v| {
            v["pull_request"]["updated_at"] = json!("junk")
        }),
        changed(demo::ISSUE, |v| v["issue"]["pull_request"] = json!({})),
    ] {
        assert!(deliver(&h, &data).is_err());
    }
    assert!(h.claim("atlas", &Claim::default(), NOW).unwrap().is_none());
}

#[test]
fn drafts_and_rejected_items_do_not_expose_text() {
    for (data, expected) in [
        (
            changed(demo::PULL, |v| v["pull_request"]["draft"] = json!(true)),
            "draft",
        ),
        (
            changed(demo::ISSUE, |v| v["issue"]["body"] = Value::Null),
            "rejected",
        ),
        (
            changed(demo::ISSUE, |v| v["action"] = json!("closed")),
            "closed",
        ),
        (
            changed(demo::PULL, |v| {
                v["action"] = json!("closed");
                v["pull_request"]["merged"] = json!(true);
            }),
            "merged",
        ),
    ] {
        let h = hub();
        assert_eq!(deliver(&h, &data).unwrap()["status"], expected);
        assert!(h.claim("atlas", &Claim::default(), NOW).unwrap().is_none());
        assert!(
            h.status("atlas", 1).unwrap()["tasks"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn per_repository_webhook_secrets_cannot_impersonate_other_projects() {
    let mut cfg = config();
    cfg.projects.get_mut(DOCS).unwrap().webhook_secret_env = Some("DOCS_HOOK".into());
    let h = open(Path::new(":memory:"), cfg, false);
    let hook = |name: &str, event: &str, data: &[u8]| {
        h.webhook("one", event, &demo::sign(&key(name), data), data, NOW)
    };
    assert!(hook("SYNDIC_WEBHOOK_SECRET", "pull_request", demo::PULL).is_err());
    assert!(hook("DOCS_HOOK", "issues", demo::ISSUE).is_err());
    assert!(hook("DOCS_HOOK", "issues", b"malformed").is_err());
    assert_eq!(
        hook("DOCS_HOOK", "pull_request", demo::PULL).unwrap()["case_id"],
        1
    );
    assert_eq!(
        hook("SYNDIC_WEBHOOK_SECRET", "issues", demo::ISSUE).unwrap()["case_id"],
        2
    );
    let duplicate = String::from_utf8(demo::PULL.to_vec()).unwrap().replacen(
        '{',
        r#"{"repository":{"full_name":"example/tools"},"#,
        1,
    );
    assert!(
        hook(
            "SYNDIC_WEBHOOK_SECRET",
            "pull_request",
            duplicate.as_bytes()
        )
        .is_err()
    );
}
