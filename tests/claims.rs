//! Checks the script that answers the claims on issues, with the real program and a stand-in for GitHub.
use std::path::Path;

use scripts::{ready, script};
use serde_json::{Value, json};

mod scripts;

/// Keeps the comments of the workflow, and gives each new one the number 50. The claim of another person may come first.
const CASES: &str = r#"
*'issues/7/comments --jq .id'*)
  echo "$*" >>calls.txt
  until=$(echo "$*" | sed -n 's/.*<!-- donagent claim 3 \([0-9]*\) -->.*/\1/p')
  claim() { printf '{"id": %s, "created_at": "%s", "issue_url": "https://x/issues/7", "user": {"login": "github-actions[bot]"}, "body": "<!-- donagent claim %s %s -->\\nWords"}' "$1" "$(date --utc +%Y-%m-%dT%H:%M:%SZ)" "$2" "$until"; }
  if [ -e race ]; then printf '[[%s, %s]]' "$(claim 49 4)" "$(claim 50 3)"; else printf '[[%s]]' "$(claim 50 3)"; fi >comments.json
  echo 50 ;;
*'issues/comments?since='*) cat comments.json ;;
*'issues/7/comments?per_page'*) echo '[[]]' ;;
*'operationName=Named'*) cat named.json ;;
*'operationName=Waiting'*) ;;
*collaborators/*/permission*) echo '{"permission":"none"}' ;;
*donagent-moderation.json*) echo '{}' ;;
*labels=donagent-quality*) echo '[]' ;;
*labels=donagent-blocked*|'pr list'*) echo '[]' ;;
"#;

/// Writes a comment on issue 7, and returns what the script changes on GitHub.
fn comment(home: &Path, text: &str, person: u64, role: &str) -> String {
    reply(home, text, person, role, "public")
}

fn reply(home: &Path, text: &str, person: u64, role: &str, visibility: &str) -> String {
    let event = json!({"repository":{"visibility":visibility},"issue": {"number": 7}, "comment": {
        "body": text, "user": {"login": "someone", "id": person, "type": "User"}, "author_association": role,
    }});
    std::fs::write(home.join("event.json"), event.to_string()).unwrap();
    let facts = [("GITHUB_EVENT_PATH", "event.json")];
    let output = script(home, "claim", &["run"], CASES, &facts);
    assert!(output.status.success(), "{output:?}");
    let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
    // The text of an answer is in a file.
    if calls.contains("-F body=@") {
        return calls + &std::fs::read_to_string(home.join("run/comment.md")).unwrap();
    }
    calls
}

#[test]
fn an_issue_has_one_holder_who_can_give_it_back() {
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
        "claim = 3\n[environment]\nimage = \"a@sha256:{}\"\ntest = \"true\"\n",
        "a".repeat(64)
    );
    std::fs::write(home.join("run/donagent.toml"), policy).unwrap();
    let mut work: Value = serde_json::from_str(include_str!("rehearsal/work.json")).unwrap();
    let named = json!({"data": {"repository": {"issueOrPullRequest": work[1].take()}}});
    std::fs::write(home.join("named.json"), named.to_string()).unwrap();
    std::fs::write(home.join("comments.json"), "[[]]").unwrap();

    let private = reply(home, "/donagent take", 3, "NONE", "private");
    assert!(private.contains("#start-a-run") && !private.contains("bash join"));
    std::fs::write(home.join("comments.json"), "[[]]").unwrap();
    // A project can also let people claim ordinary issues without a label.
    let mut direct = named;
    let issue = &mut direct["data"]["repository"]["issueOrPullRequest"];
    issue["labels"]["nodes"] = json!([]);
    issue["timelineItems"]["nodes"] = json!([]);
    std::fs::write(home.join("named.json"), direct.to_string()).unwrap();
    std::fs::write(
        home.join("run/donagent.toml"),
        include_str!("../.github/donagent.toml"),
    )
    .unwrap();
    let calls = comment(home, "/donagent take", 3, "NONE");
    assert!(calls.contains("@someone has this issue until"), "{calls}");
    assert!(calls.contains("bash join --dry-run https://github.com/example/sample/issues/7\n"));
    assert!(calls.contains("#setup") && calls.contains("/donagent drop"));
    assert!(!calls.contains("PATCH"), "{calls}");
    // Only the whole comment is a wish.
    for words in ["/donagent taken", "/donagent take\nplease", "take"] {
        assert_eq!(comment(home, words, 4, "NONE"), "");
    }
    let calls = comment(home, "/donagent take", 4, "NONE");
    assert!(calls.contains("someone else has claimed it for"), "{calls}");
    let calls = comment(home, "/donagent drop", 4, "NONE");
    assert!(calls.contains("only the person who has this issue"));
    for (person, role) in [(3, "NONE"), (4, "MEMBER")] {
        let calls = comment(home, "/donagent drop", person, role);
        let end =
            "PATCH repos/example/sample/issues/comments/50 --silent -f body=<!-- donagent claim 3 ";
        assert!(calls.contains(end), "{calls}");
    }

    // Someone else was a little faster.
    std::fs::write(home.join("comments.json"), "[[]]").unwrap();
    std::fs::write(home.join("race"), "").unwrap();
    let calls = comment(home, "/donagent take", 3, "NONE");
    let (_, after) = calls.split_once("@someone has this issue until").unwrap();
    assert!(after.contains("PATCH repos/example/sample/issues/comments/50 "));
    assert!(after.contains("another claim came first"), "{calls}");
}
