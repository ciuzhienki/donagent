//! The comment shows what a change does to tests, and never judges it.
use super::*;

fn file(name: &str, status: &str, patch: &str) -> Value {
    let count = |sign: char| patch.lines().filter(|line| line.starts_with(sign)).count();
    json!({"filename": name, "status": status, "additions": count('+'), "deletions": count('-'), "patch": patch})
}

fn shown(files: &Value) -> String {
    let mut case = Case::new();
    case.policy.tests = vec!["tests/".into(), "*_test.go".into()];
    case.write("files.json", files);
    case.write("folded.json", &json!([]));
    let (state, _, comment) = case.grade();
    assert_eq!(state, "success");
    comment
}

#[test]
fn weaker_tests_are_shown() {
    let comment = shown(&json!([
        file(
            "tests/a.rs",
            "modified",
            "@@ -1,4 +1,4 @@\n-assert_eq!(sum(1, 2), 3);\n-moved();\n-}\n+#[ignore]\n+  moved();\n+ignore_case();",
        ),
        file("src/a.rs", "modified", "@@ -1 +1 @@\n-secret\n+skip"),
        file(
            "b_test.go",
            "removed",
            "@@ -1 +0,0 @@\n-t.Fatal(`x`) @someone"
        ),
    ]));
    for part in [
        "\n<summary>Files with tests: 2, with 3 new lines and 4 removed</summary>\n\n| File |",
        "| `tests/a.rs` | modified | 3 | 3 |",
        "| `b_test.go` | removed | 0 | 1 |",
        "gone from tests:\n\n- `tests/a.rs`: `assert_eq!(sum(1, 2), 3);`\n- `b_test.go`: `t.Fatal( x ) @someone`\n\n",
        "switch a test off:\n\n- `tests/a.rs`: `#[ignore]`\n\n",
        "Preflight can tell",
    ] {
        assert!(comment.contains(part), "{part}\n{comment}");
    }
    assert!(!comment.contains("secret") && !comment.contains("does not show all"));
}

#[test]
fn files_with_power_come_first() {
    let mut renamed = file("old.txt", "renamed", "");
    renamed["previous_filename"] = json!(".npmrc");
    let comment = shown(&json!([
        file("src/a.rs", "modified", "+a"),
        file("app/Package.json", "modified", "+a"),
        renamed,
    ]));
    let (_, list) = comment.split_once("### Look at these files first").unwrap();
    assert!(list.contains("do:\n\n- `app/Package.json`\n- `old.txt`\n\nThe change has no tests."));
    let plain = shown(&json!([file("src/a.rs", "modified", "+a")]));
    assert!(!plain.contains("first"), "{plain}");
    let many: Vec<_> = (0..25)
        .map(|n| file(&format!("{n}/Dockerfile"), "added", "+a"))
        .collect();
    assert!(shown(&json!(many)).contains("- and 5 more\n"));
    assert!(Case::new().grade().2.contains("did not list"));
}

#[test]
fn words_that_look_like_others_are_named() {
    let comment = shown(&json!([
        file(
            "src/a.rs",
            "modified",
            "@@ -1,3 +7,4 @@ fn a()\n one\n-p\u{430}ss\n+two\n+p\u{430}ss\n+p\u{430}ss\n\\ No newline at end of file\n@@ -30 +31 @@\n+is\u{410}dmin",
        ),
        file("src/\u{430}uth.rs", "added", "@@ -0,0 +1 @@\n+a"),
        file("src/\u{43e}ld.rs", "modified", "@@ -1 +1 @@\n+a"),
    ]));
    let (_, words) = comment.split_once("### Look at these files first").unwrap();
    let expected = "- `src/a.rs`, line 9: `p[U+0430]ss` looks like `pass`\n- `src/a.rs`, line 31: `is[U+0410]dmin` looks like `isAdmin`\n- The name `src/\u{430}uth.rs`: `[U+0430]uth` looks like `auth`\n\n";
    assert!(words.contains(expected), "{words}");
    let many: Vec<_> = (0..25)
        .map(|n| file(&format!("{n}"), "modified", "@@ -1 +1 @@\n+p\u{430}ss"))
        .collect();
    assert!(shown(&json!(many)).contains("- and 5 more\n"));
}

#[test]
fn what_github_leaves_out_is_named() {
    let mut large = file("tests/large.txt", "modified", "-one");
    large["deletions"] = json!(9);
    let mut binary = file("tests/binary", "modified", "");
    binary.as_object_mut().unwrap().remove("patch");
    let mut moved = file("src/moved.rs", "renamed", "");
    moved.as_object_mut().unwrap().remove("patch");
    moved["previous_filename"] = json!("tests/moved.rs");
    let comment = shown(&json!([large, binary, moved]));
    let (_, hidden) = comment.split_once("does not show all lines").unwrap();
    assert!(hidden.contains("large.txt") && hidden.contains("binary"));
    assert!(!hidden.contains("moved.rs"), "{comment}");
    assert!(comment.contains("| `src/moved.rs` | renamed from `tests/moved.rs` |"));
    // Without anything else in the change, there is nothing to leave out.
    assert!(!comment.contains("Preflight can tell"));

    let many: Vec<_> = (0..40)
        .map(|n| file(&format!("tests/{n}"), "removed", "-old"))
        .collect();
    let comment = shown(&json!(many));
    assert!(comment.contains("And 10 more files.") && comment.contains("- and 20 more\n"));
    assert!(shown(&json!([file("src/a.rs", "added", "+a")])).contains("The change has no tests."));
}

#[test]
fn the_tests_alone_only_inform() {
    let mut case = Case::new();
    case.policy.tests = vec!["tests/".into()];
    let files = [
        file("tests/a.rs", "added", "+a"),
        file("src/a.rs", "added", "+a"),
    ];
    case.write("files.json", &json!(files));
    let tests = std::mem::take(&mut case.policy.tests);
    assert!(!case.grade().2.contains("### Changes to tests"));
    case.policy.tests = tests;
    case.workflow = Some(WORKFLOW_COMMIT.into());
    let merge = json!({"base": "b", "head": COMMIT, "tree": "merged"});
    case.write("merge.json", &merge);
    let digest = case.policy.environment.digest().unwrap();
    for (result, part) in [
        ("failed", "the changed tests fail, while"),
        ("passed", "the changed tests pass too"),
        ("broken", "fail even without this change"),
        ("unknown", "Not checked"),
    ] {
        case.write(
            "tests.json",
            &stale::retest("success", result, &merge, &digest),
        );
        let (state, _, comment) = case.grade();
        assert_eq!(state, "success");
        assert!(comment.contains(part), "{comment}");
    }
    // An answer for another merge is no answer.
    let answer = stale::retest("success", "failed", &merge, &digest);
    case.write("tests.json", &answer);
    case.write(
        "merge.json",
        &json!({"base": "c", "head": COMMIT, "tree": "merged"}),
    );
    assert!(case.grade().2.contains("Not checked"));
}
