use super::*;
use crate::policy::tests::simple;
use crate::verify::rules::same;

#[test]
fn a_weaker_model_needs_a_record_of_simple_work() {
    let mut policy = policy();
    policy.simple = Some(simple("easy"));
    let mut record = record();
    record["use"]["models"][0]["requested"] = json!("z-ai/glm-5.3");
    record["use"]["models"][0]["served"] = json!("z-ai/glm-5.3-20260818");
    let pull: Pull =
        serde_json::from_value(pull()["data"]["repository"]["pullRequest"].take()).unwrap();
    for (easy, count) in [(false, 1), (true, 0)] {
        record["task"]["simple"] = json!(easy);
        let record = serde_json::from_value(record.clone()).unwrap();
        assert_eq!(objections(&policy, &pull, &record).len(), count);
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
