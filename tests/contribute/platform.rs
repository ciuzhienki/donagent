//! The ARM worker and the verifier have different commits for the same files.
use super::{Command, Path, git, program, write};

fn platform(root: &Path, tools: &Path, args: &[&str]) -> std::process::Output {
    Command::new("bash")
        .current_dir(root)
        .env(
            "PATH",
            format!("{}:{}", tools.display(), std::env::var("PATH").unwrap()),
        )
        .arg("scripts/platform")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn an_arm_report_must_cover_the_sources_under_review() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("project");
    let tools = temporary.path().join("tools");
    program(
        &root.join("scripts/platform"),
        include_str!("../../scripts/platform"),
    );
    program(
        &tools.join("cargo"),
        "#!/bin/sh\necho 'test result: ok. 4 passed; 0 failed;'\n",
    );
    program(
        &tools.join("rustc"),
        "#!/bin/sh\necho 'rustc 1.99.0 (abcde 2026-01-01)'\n",
    );
    program(
        &tools.join("uname"),
        "#!/bin/sh\nif [ \"$1\" = -m ]; then echo aarch64; else echo 'Linux 6.1.0'; fi\n",
    );
    let queue = root.join(".github/donagent-queue.json");
    let code = root.join("src/main.rs");
    let report = root.join("docs/platforms/aarch64.txt");
    write(&queue, "{}");
    write(&code, "fn main() {}");
    git(&root, &["init", "-q", "--object-format=sha1"]);
    git(&root, &["add", "--all"]);
    let source = platform(&root, &tools, &["--source", "aarch64"]);
    assert!(source.status.success(), "{source:?}");
    git(&root, &["commit", "-qm", "Files"]);
    let check = || platform(&root, &tools, &["--check-source", "aarch64"]);
    assert!(!check().status.success());
    let made = platform(&root, &tools, &[]);
    assert!(made.status.success(), "{made:?}");
    let good = std::fs::read_to_string(&report).unwrap();
    let id = String::from_utf8(source.stdout).unwrap();
    assert!(good.contains(&format!("source: {id}")));
    // The automatic worker starts with a tar archive and has no history.
    let tar = temporary.path().join("files.tar");
    git(
        &root,
        &[
            "archive",
            "--format=tar",
            "--output",
            tar.to_str().unwrap(),
            "HEAD",
        ],
    );
    let worker = Command::new("bash")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/worker/arm"))
        .arg(git(&root, &["rev-parse", "HEAD"]))
        .env("TMPDIR", temporary.path())
        .env(
            "PATH",
            format!("{}:{}", tools.display(), std::env::var("PATH").unwrap()),
        )
        .stdin(std::fs::File::open(tar).unwrap())
        .output()
        .unwrap();
    assert!(worker.status.success(), "{worker:?}");
    assert_eq!(worker.stdout, good.as_bytes());
    write(&queue, r#"{"arm":{}}"#);
    git(&root, &["add", "--all"]);
    git(&root, &["commit", "-qm", "Publish the answer"]);
    assert!(check().status.success(), "{:?}", check());
    for bad in [
        good.replace("4 passed", "0 passed"),
        good.replace("0 failed", "1 failed"),
        good.replace("aarch64", "x86_64"),
        good.replace(&format!("source: {id}"), ""),
    ] {
        write(&report, &bad);
        assert!(!check().status.success());
    }
    write(&report, &good);
    write(&code, "fn main() { println!(\"new\"); }");
    assert!(!check().status.success());
    git(&root, &["add", "--all"]);
    assert!(!check().status.success());
    git(&root, &["commit", "-qm", "Updated source"]);
    assert!(!check().status.success());
}
