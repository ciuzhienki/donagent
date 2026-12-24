//! Checks the run that someone wants to submit.
use super::*;

/// Packs a file as GitHub does with an artifact.
fn artifact(home: &Path, archive: &str, name: &str, text: &str) {
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    std::fs::write(directory.join(name), text).unwrap();
    git(directory, &["init", "--quiet"]);
    git(directory, &["add", "--all"]);
    let tree = git(directory, &["write-tree"]);
    let output = format!("--output={}", home.join(archive).display());
    git(directory, &["archive", "--format=zip", &output, &tree]);
}

fn sha256(home: &Path, text: &str) -> String {
    let path = home.join("hashed");
    std::fs::write(&path, text).unwrap();
    let output = Command::new("sha256sum").arg(path).output().unwrap();
    let printed = String::from_utf8(output.stdout).unwrap();
    printed.split(' ').next().unwrap().to_owned()
}

#[test]
fn a_run_needs_its_own_record_and_its_own_change() {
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
    let write = |name: &str, text: &str| std::fs::write(home.join(name), text).unwrap();
    let base = "b".repeat(40);
    let image = format!("sample@sha256:{}", "a".repeat(64));
    let patch = "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-one\n+two\n";
    let (hash, task) = (
        sha256(home, patch),
        sha256(home, "Fix the parser\n\nIt fails on an empty file."),
    );
    let person =
        |login: &str, id: u64| json!({"__typename": "User", "login": login, "databaseId": id});
    let none = json!({"nodes": []});
    let issue = json!({"data": {"repository": {"issueOrPullRequest": {
        "__typename": "Issue", "number": 7, "title": "Fix the parser", "bodyText": "It fails on an empty file.", "state": "OPEN",
        "author": person("reporter", 4), "authorAssociation": "NONE", "labels": {"nodes": [{"name": "donagent"}]},
        "assignees": none, "closedByPullRequestsReferences": none,
        "timelineItems": {"nodes": [{"createdAt": "2026-01-01T12:00:00Z", "actor": person("maintainer", 5), "label": {"name": "donagent"}}]},
        "comments": {"nodes": []},
    }}}});
    write("named.json", &issue.to_string());
    let jobs = json!({"total_count": 1, "jobs": [{"conclusion": "success", "runner_id": 1, "runner_group_id": 0}]});
    write("jobs.json", &jobs.to_string());
    let kept = |id: u64, name: &str| json!({"id": id, "name": name, "expired": false, "size_in_bytes": 9, "created_at": "2026-01-01T12:00:00Z"});
    let change = format!("donagent-change-{hash}");
    let listed = json!({"artifacts": [kept(1, "donagent-record-x"), kept(2, &change)]});
    write("artifacts.json", &listed.to_string());
    let signer = "ciuzhienki/donagent/.github/workflows/contribute.yml";
    let kind = "https://github.com/ciuzhienki/donagent/contribution/v1";
    let submit = |run: &str, actor: u64, sent: &str, more: &str, below: &str| {
        let policy = format!("{more}\n[environment]\nimage = \"{image}\"\ntest = \"make test\"\n");
        std::fs::write(home.join("run/donagent.toml"), policy).unwrap();
        let record = json!({
            "repository": {"name": "example/sample", "id": 1}, "base": base,
            "change": {"tree": "c".repeat(40), "patch": hash, "files": 1, "lines": 2},
            "task": {"kind": "issue", "number": 7, "sha256": task}, "guest": false,
            "agent": "claude", "version": "2.1.355", "effort": "high", "use": {
                "provider": "anthropic", "host": "api.anthropic.com", "simulated": false, "limits": {"tokens": 9000, "requests": 9},
                "tokens": 1200, "requests": 2, "refused": 0, "failed": 0, "unmetered": 0,
                "models": [{"requested": "claude-opus-5-6", "served": "claude-opus-5-6", "requests": 2, "input": 1000, "cached": 0, "output": 200, "reasoning": 0}],
            },
            "tests": {"command": "make test", "image": image, "passed": true},
            "run": {"repository_id": 5, "run_id": 9, "attempt": 1, "actor": "someone", "actor_id": actor, "workflow": scripts::HEAD},
        });
        artifact(home, "record.zip", "record.json", &record.to_string());
        artifact(home, "change.zip", "change.patch", sent);
        let signed = json!([{"verificationResult": {
            "signature": {"certificate": {
                "buildSignerDigest": scripts::HEAD, "runnerEnvironment": "github-hosted", "sourceRepositoryIdentifier": "5",
                "runInvocationURI": "https://github.com/someone/runs/actions/runs/9/attempts/1",
            }},
            "statement": {"predicateType": kind, "predicate": record},
        }}]);
        write("signed.json", &signed.to_string());
        write("event.json", &event("").to_string());
        let cases = format!(
            "*'repos/someone/runs/actions/runs/9/artifacts'*) cat artifacts.json ;;\n\
             *'artifacts/1/zip'*) cat record.zip ;;\n\
             *'artifacts/2/zip'*) cat change.zip ;;\n\
             *'orgs/someone/attestations/bulk-list'*) jq '{{attestations_subject_digests: (.subject_digests | map({{(.): [{{}}]}}) | add)}}' run/question.json ;;\n\
             'attestation verify run/proofs/change.txt --owner someone --signer-workflow {signer} --predicate-type {kind} --deny-self-hosted-runners '*) cat signed.json ;;\n\
             *'repos/someone/runs/actions/runs/9/jobs'*) cat jobs.json ;;\n\
             *'api repos/example/sample --jq'*) echo 1 main PUBLIC ;;\n\
             *'issues/comments?since='*) echo '[]' ;;\n\
             *'operationName=Named'*) cat named.json ;;\n\
             *'operationName=Waiting'*) ;;\n\
             *'compare/{base}...main'*) echo {below} ;;\n"
        );
        let facts = [
            ("GITHUB_EVENT_PATH", "event.json"),
            ("WORKFLOW_SHA", scripts::HEAD),
        ];
        let output = scripts::script(home, "submit/check", &["run", run], &cases, &facts);
        assert!(output.status.success(), "{output:?}");
        let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
        let printed = String::from_utf8(output.stdout).unwrap();
        // Whoever gets no pull request gets a reason in a comment.
        assert_eq!(printed.is_empty(), calls.contains("issues/7/comments"));
        if printed.is_empty() {
            return Err(std::fs::read_to_string(home.join("run/comment.md")).unwrap());
        }
        assert_eq!(printed, "ready=true\n");
        let text = std::fs::read(home.join("run/submission.json")).unwrap();
        Ok(serde_json::from_slice::<Value>(&text).unwrap())
    };
    let run = "someone/runs/actions/runs/9";
    let allowed = "submit = true";
    let submission = submit(run, 3, patch, allowed, &base).unwrap();
    let expected = json!({"kind": "issue", "number": 7, "base": base, "branch": "donagent/3/issue-7-9", "title": "Fix the parser", "patch": hash});
    for (name, value) in expected.as_object().unwrap() {
        assert_eq!(&submission[name], value, "{name}");
    }

    let other = patch.replace("two", "six");
    for (run, actor, sent, policy, below, reason) in [
        (
            "other/runs/actions/runs/9",
            3,
            patch,
            allowed,
            base.as_str(),
            "in a repository of your account",
        ),
        (
            run,
            4,
            patch,
            allowed,
            &base,
            "only the person who started the run",
        ),
        (
            run,
            3,
            other.as_str(),
            allowed,
            &base,
            "not the one of the record",
        ),
        (
            run,
            3,
            patch,
            "",
            &base,
            "opens no pull requests for others",
        ),
        (
            run,
            3,
            patch,
            "submit = true\ndeny = [\"a.txt\"]",
            &base,
            "a.txt",
        ),
        // GitHub also finds the commits of forks under the name of the project.
        (
            run,
            3,
            patch,
            allowed,
            scripts::HEAD,
            "did not start from a commit of the branch main",
        ),
    ] {
        let found = submit(run, actor, sent, policy, below).unwrap_err();
        assert!(found.contains(reason), "{found}");
    }
}
