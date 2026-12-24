use super::*;
use crate::policy::tests::simple;
use crate::verify::rules::{judge, same};

#[test]
fn a_weaker_model_needs_a_record_of_simple_work() {
    let mut policy = policy();
    policy.simple = Some(simple("easy"));
    let mut record = record();
    record["use"]["models"][0]["requested"] = json!("z-ai/glm-5.3");
    record["use"]["models"][0]["served"] = json!("z-ai/glm-5.3-20260818");
    for (easy, count) in [(false, 1), (true, 0)] {
        record["task"]["simple"] = json!(easy);
        let record = serde_json::from_value(record.clone()).unwrap();
        let paths = ["src/a.rs".to_owned()];
        assert_eq!(
            judge(&policy, Some(3), &record, Some(&paths)).count(),
            count
        );
    }
}

#[test]
fn a_smaller_model_is_not_the_same() {
    for served in [
        "gpt-5.5",
        "gpt-5.5-2026-04-23",
        "gpt-5.5-20260423",
        "gpt-5.5-001",
        "gpt-5.5-preview",
        "gpt-5.5-preview-09-2026",
    ] {
        assert!(same("gpt-5.5", served), "{served}");
    }
    assert!(same("z-ai/glm-5.3:free", "z-ai/glm-5.3-20260818"));
    for served in [
        "gpt-5.5-mini",
        "gpt-5.5-2026-04-23-mini",
        "gpt-5.5-preview-mini",
        "gpt-5.5-5",
        "gpt-5.50",
        "gpt-5.5-",
        "gpt-5",
        "",
    ] {
        assert!(!same("gpt-5.5", served), "{served}");
    }
}

#[test]
fn effort_must_match_the_plan_and_current_rules() {
    let rules = policy();
    let mut facts = record();
    let check = |data: &Value| {
        let record = serde_json::from_value(data.clone()).unwrap();
        judge(&rules, Some(3), &record, Some(&["src/a.rs".to_owned()]))
    };
    assert_eq!(check(&facts).count(), 0);
    facts["effort"] = json!("low");
    assert_eq!(check(&facts).policy.len(), 1);
    facts["effort"] = json!("high");
    facts["use"]["sent_effort"] = json!("medium");
    assert_eq!(check(&facts).origin.len(), 1);
    facts["use"]["sent_effort"] = json!("high");
    assert_eq!(check(&facts).count(), 0);
}
