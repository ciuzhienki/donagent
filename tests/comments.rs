//! Checks what the workflows write to people in comments.
mod scripts;

use scripts::{ready, script};
use serde_json::json;

#[test]
fn an_author_hears_of_a_problem_and_of_its_end() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    std::fs::create_dir_all(home.join("run/bin")).unwrap();
    std::os::unix::fs::symlink(
        env!("CARGO_BIN_EXE_donagent"),
        home.join("run/bin/donagent"),
    )
    .unwrap();
    let policy = format!(
        "text = true\n[environment]\nimage = \"a@sha256:{}\"\ntest = \"true\"\n",
        "a".repeat(64)
    );
    std::fs::write(home.join("run/donagent.toml"), policy).unwrap();
    let mark = "<!-- donagent text -->\n";
    let own =
        json!({"id": 5, "user": {"login": "github-actions[bot]"}, "body": format!("{mark}old")});
    let other = json!({"id": 6, "user": {"login": "someone"}, "body": format!("{mark}old")});
    let cases =
        "*--method*) echo \"$*\" >>calls.txt ;;\n*issues/7/comments*) cat comments.json ;;\n";
    let facts = [("GITHUB_EVENT_PATH", "event.json")];
    let remind = |body: &str, comments: serde_json::Value| {
        let event = json!({"action": "edited", "issue": {"title": "A good title", "body": body, "user": {"type": "User"}}});
        std::fs::write(home.join("event.json"), event.to_string()).unwrap();
        std::fs::write(home.join("comments.json"), json!([comments]).to_string()).unwrap();
        let output = script(home, "remind", &["run", "7"], cases, &facts);
        assert!(output.status.success(), "{output:?}");
        let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
        let text = std::fs::read_to_string(home.join("run/comment.md")).unwrap();
        (calls, text)
    };
    let good = "A description that is long enough.";
    // Nobody hears that all is well from the start, not even under the comment of a stranger.
    for comments in [json!([]), json!([other])] {
        assert_eq!(remind(good, comments).0, "");
    }
    let (calls, text) = remind("short", json!([other]));
    assert!(calls.contains("--method POST repos/example/sample/issues/7/comments"));
    assert_eq!(
        text,
        "<!-- donagent text -->\nA script checks the text of issues here: please use a description of 20 to 4000 characters.\n"
    );
    for (body, words) in [("short", "A script checks"), (good, "The text is fine now")] {
        let (calls, text) = remind(body, json!([other, own]));
        assert!(calls.contains("--method PATCH repos/example/sample/issues/comments/5 "));
        assert_eq!(calls.lines().count(), 1, "{calls}");
        assert!(text.contains(words), "{text}");
    }
}
