//! Makes the commit and the pull request from what the check found.
use super::*;

#[test]
fn a_change_becomes_one_commit_on_a_new_branch() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let project = home.join("example/sample.git");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("a.txt"), "one\n").unwrap();
    git(&project, &["init", "--quiet", "--initial-branch=main"]);
    git(&project, &["add", "--all"]);
    git(&project, &["commit", "--quiet", "--no-verify", "-m", "x"]);
    let base = git(&project, &["rev-parse", "HEAD"]);
    std::fs::write(project.join("a.txt"), "two\n").unwrap();
    let patch = git(&project, &["diff", "--full-index"]) + "\n";
    git(&project, &["add", "--all"]);
    let tree = git(&project, &["write-tree"]);

    let publish = |name: &str,
                   kind: &str,
                   tree: &str,
                   pulls: &str,
                   single: bool,
                   visibility: &str| {
        let directory = home.join(name);
        std::fs::create_dir(&directory).unwrap();
        let facts = json!({
            "kind": kind, "number": 7, "base": base, "tree": tree, "patch": "p",
            "branch": format!("donagent/3/issue-7-{name}"), "title": "Fix `$(id)`", "message": "Words", "pulls": 2, "single": single,
        });
        for (file, text) in [
            ("submission.json", facts.to_string()),
            ("body.md", "Text".into()),
            ("change.patch", patch.clone()),
        ] {
            std::fs::write(directory.join(file), text).unwrap();
        }
        std::fs::write(home.join("pulls.txt"), pulls).unwrap();
        let others = home.join("others.json");
        if !others.exists() {
            std::fs::write(others, "[]").unwrap();
        }
        std::fs::write(home.join("calls.txt"), "").unwrap();
        let mut request = event("");
        request["repository"]["visibility"] = json!(visibility);
        let output = script(home, "open", &[directory.to_str().unwrap()], &request);
        let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
        let printed = String::from_utf8(output.stdout.clone()).unwrap();
        // Whoever got no answer yet gets one from another step.
        assert_eq!(
            printed.contains("answered=true"),
            calls.contains("/comments")
        );
        assert_eq!(printed.contains("number="), output.status.success());
        (output.status.success(), printed, calls)
    };
    let open = |name: &str, kind: &str, tree: &str, pulls: &str| {
        publish(name, kind, tree, pulls, true, "public")
    };
    let (good, printed, calls) = open("1", "issue", &tree, "12\n");
    assert!(good && printed == "answered=true\nnumber=12\n", "{printed}");
    assert!(calls.contains("head=donagent/3/issue-7-1") && calls.contains("base=main"));
    let answer = |name| std::fs::read_to_string(home.join(name).join("comment.md")).unwrap();
    assert!(answer("1").contains("bash join --review https://github.com/example/sample/pull/12\n"));
    assert!(answer("1").contains("bash join --revise https://github.com/example/sample/pull/12\n"));
    assert!(publish("11", "issue", &tree, "13\n", false, "public").0);
    assert!(answer("11").contains("more answers") && !answer("11").contains("bash join"));
    assert!(publish("12", "issue", &tree, "14\n", true, "private").0);
    assert!(answer("12").contains("in Actions") && !answer("12").contains("bash join"));
    let format = "--format=%P|%T|%an|%ae|%cn|%s";
    let commit = git(&project, &["log", "-1", format, "donagent/3/issue-7-1"]);
    let person = "someone|3+someone@users.noreply.github.com|github-actions[bot]";
    assert_eq!(commit, format!("{base}|{tree}|{person}|Fix `$(id)`"));

    // Another submission at the same time was faster, so this one gives way. Its own number is 12.
    let other = |number: u64, login: &str, id: u64, branch: &str, fork: u64| json!({"number": number, "user": {"login": login, "id": id}, "head": {"ref": branch, "repo": {"id": fork}}, "base": {"repo": {"id": 1}}});
    let robot = "github-actions[bot]";
    for (index, (others, reason)) in [
        (
            vec![other(11, robot, 9, "donagent/3/issue-7-8", 1)],
            "#11 is open for this issue",
        ),
        (
            vec![
                other(10, robot, 9, "donagent/3/issue-5-8", 1),
                other(11, "someone", 3, "donagent/issue-6-8", 2),
            ],
            "the limit is 2",
        ),
        // Later ones, those of others, and what only looks like a submission do not count.
        (
            vec![
                other(13, robot, 9, "donagent/3/issue-7-8", 1),
                other(10, robot, 9, "donagent/33/issue-7-8", 1),
                other(9, robot, 9, "donagent/3/issue-7-8", 2),
                other(8, "other", 4, "donagent/issue-7-8", 2),
                other(7, robot, 9, "donagent/3/issue-77-8", 1),
            ],
            "",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        std::fs::write(home.join("others.json"), json!(others).to_string()).unwrap();
        let name = format!("4{index}");
        let (good, _, calls) = open(&name, "issue", &tree, "12\n");
        let branch = git(
            &project,
            &["branch", "--list", &format!("donagent/3/issue-7-{name}")],
        );
        assert_eq!(good, reason.is_empty(), "{calls}");
        assert_eq!(branch.is_empty(), !good);
        assert_eq!(calls.contains("PATCH repos/example/sample/pulls/12"), !good);
        let answer = home.join(&name).join("comment.md");
        assert!(std::fs::read_to_string(answer).unwrap().contains(reason));
    }
    std::fs::remove_file(home.join("others.json")).unwrap();

    // A patch that gives other files than the record says goes nowhere.
    let (good, _, calls) = open("2", "issue", &base, "13\n");
    assert!(!good && calls.is_empty(), "{calls}");
    assert!(git(&project, &["branch", "--list", "donagent/3/issue-7-2"]).is_empty());

    // The change of a run on a pull request joins its branch, but only while nothing else has.
    git(&project, &["branch", "donagent/3/issue-7-3", &base]);
    let (good, printed, calls) = open("3", "pull", &tree, "");
    assert!(good && printed == "answered=true\nnumber=7\n", "{printed}");
    assert!(calls.contains("issues/7/comments") && !calls.contains("/pulls"));
    let newer = git(&project, &["rev-parse", "donagent/3/issue-7-3"]);
    assert_eq!(git(&project, &["rev-parse", &format!("{newer}^")]), base);
    std::fs::remove_dir_all(home.join("3")).unwrap();
    std::fs::write(project.join("a.txt"), "three\n").unwrap();
    git(
        &project,
        &["checkout", "--quiet", "--force", "donagent/3/issue-7-3"],
    );
    git(
        &project,
        &[
            "commit",
            "--quiet",
            "--no-verify",
            "--allow-empty",
            "-m",
            "y",
        ],
    );
    let newest = git(&project, &["rev-parse", "HEAD"]);
    let (good, _, calls) = open("3", "pull", &tree, "");
    assert!(!good && calls.contains("issues/7/comments"), "{calls}");
    assert_eq!(
        git(&project, &["rev-parse", "donagent/3/issue-7-3"]),
        newest
    );
}
