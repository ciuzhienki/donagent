use serde_json::{Value, json};

use super::*;
use crate::policy::tests::policy;

fn pull(number: u64, day: u32, files: &[&str]) -> Value {
    let nodes: Vec<_> = files.iter().map(|path| json!({"path": path})).collect();
    json!({"number": number, "title": "Fix `it`", "updatedAt": format!("2026-01-{day:02}T10:00:00Z"), "files": {"totalCount": files.len(), "nodes": nodes}})
}

fn open(pulls: &[Value], total: usize) -> Open {
    let issue = |number, day, assigned| json!({"number": number, "title": "Work", "updatedAt": format!("2026-01-{day:02}T10:00:00Z"), "assignees": {"totalCount": assigned}});
    serde_json::from_value(json!({
        "pullRequests": {"totalCount": total, "nodes": pulls},
        "issues": {"totalCount": 3, "nodes": [issue(7, 1, 1), issue(8, 1, 0), issue(9, 20, 1)]},
    }))
    .unwrap()
}

#[test]
fn facts_show_shared_files_and_work_left_alone() {
    let pulls = [
        pull(3, 1, &["src/a.rs", "src/b.rs"]),
        pull(2, 20, &["src/b.rs", "src/c.rs"]),
        pull(4, 20, &["src/d.rs"]),
    ];
    let text = report(&open(&pulls, 3), "2026-01-10T00:00:00Z").unwrap();
    assert!(text.contains("- #2, #3: `src/b.rs`\n"), "{text}");
    assert!(
        text.contains("- #3 `Fix  it `, last changed on 2026-01-01"),
        "{text}"
    );
    assert!(text.contains("- #7 `Work`"), "{text}");
    for other in ["src/a.rs", "- #2 ", "- #4", "- #8", "- #9", "more than"] {
        assert!(!text.contains(other), "{other}: {text}");
    }
    let text = report(&open(&[], 200), "2026-01-10T00:00:00Z").unwrap();
    assert!(text.contains("same files\n\nNone.\n") && text.contains("There is more than"));
}

#[test]
fn advice_waits_for_the_policy() {
    let home = tempfile::tempdir().unwrap();
    let path = |name: &str| home.path().join(name);
    let plan = |policy: &Policy, task: Task, rehearse: bool| {
        std::fs::write(path("donagent.toml"), toml::to_string(policy).unwrap()).unwrap();
        let item = json!({"number": 7, "title": "Fix\u{200b} it", "body": null});
        std::fs::write(path("item.json"), item.to_string()).unwrap();
        advise(&Advise {
            policy: path("donagent.toml"),
            task,
            repository: "example/sample".into(),
            repository_id: 1,
            item: path("item.json"),
            base: "b".repeat(40),
            agent: Agent::Agy,
            provider: None,
            model: "gemini-4-neon".into(),
            effort: Effort::High,
            keep: 50,
            rehearse,
            output: path("plan.json"),
        })
        .map_err(|error| error.to_string())?;
        Ok::<Value, String>(read(&path("plan.json")).unwrap())
    };
    let mut policy = policy();
    for task in [Task::Review, Task::Split] {
        let error = plan(&policy, task, false).unwrap_err();
        assert!(error.contains("under `[duty]`"), "{error}");
    }
    // One ability does not bring another.
    policy.duty.review = true;
    assert!(plan(&policy, Task::Split, false).is_err());
    let found = plan(&policy, Task::Review, false).unwrap();
    assert!(found["comment"] == false && found["limits"]["tokens"] == 200_000);
    let prompt = found["prompt"].as_str().unwrap();
    assert!(prompt.contains("pull request 7 of") && prompt.contains("# Fix it\n"));
    assert!(
        prompt.contains(&"b".repeat(40)) && !prompt.contains('{'),
        "{prompt}"
    );
    policy.duty.review_models = vec!["claude-opus-5-6+".into()];
    assert!(
        plan(&policy, Task::Review, false)
            .unwrap_err()
            .contains("review_models")
    );
    policy.duty.review_models = vec!["gemini-4-neon+".into()];
    policy.duty.comment = true;
    assert_eq!(plan(&policy, Task::Review, false).unwrap()["comment"], true);
    assert_eq!(plan(&policy, Task::Split, true).unwrap()["comment"], false);
    policy.efforts = vec![Effort::Medium];
    assert!(
        plan(&policy, Task::Review, false)
            .unwrap_err()
            .contains("does not accept high effort")
    );
    policy.efforts.push(Effort::High);
    policy.duty.review_only = vec!["gemini-4-neon+".into()];
    assert!(plan(&policy, Task::Review, false).is_err());
    policy.models = vec!["claude-*".into()];
    let review = plan(&policy, Task::Review, false).unwrap();
    assert_eq!(review["policy"]["environment"]["setup"], "");
    policy.duty.review_only.clear();
    assert!(plan(&policy, Task::Review, false).is_err());
}
