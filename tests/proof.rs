//! Asks for the proofs of changes, with a stand-in for GitHub.
use std::{collections::BTreeSet, path::Path};

use serde_json::{Value, json};

mod scripts;

const ABSENT: &str = "echo 'gh: Not Found (HTTP 404)' >&2; exit 1";
const BROKEN: &str = "echo 'gh: Bad Gateway (HTTP 502)' >&2; exit 1";
/// Only the change `a` has a signature, or nobody knows, since there are more pages.
const LIST: &str = "cat signed.json";
const MORE: &str = "cat more.json";
const GOOD: &str = "cat verified.json";
/// A download that works the second time only.
const LATE: &str = "[ -e sleep.txt ] && cat verified.json";

/// Asks for the proofs of the changes `a` and `b`. Returns whether that worked, the files that it left, and what GitHub heard.
fn ask(visibility: &str, answers: &[(&str, &str)]) -> (bool, String, String) {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let write = |name: &str, text: &str| std::fs::write(home.join(name), text).unwrap();
    std::fs::create_dir_all(home.join("run/proofs")).unwrap();
    let subjects = ["a", "b"].map(|name| format!("{name} {}\n", name.repeat(64)));
    write("run/subjects.txt", &subjects.concat());
    let list = |found: Value, more: bool| {
        json!({"attestations_subject_digests": found, "page_info": {"has_next": more}}).to_string()
    };
    let found = json!({format!("sha256:{}", "a".repeat(64)): [{}]});
    write("signed.json", &list(found, false));
    write("more.json", &list(json!({}), true));
    let link = "https://github.com/someone/runs/actions/runs/9/attempts/1";
    let certificate = json!({"certificate": {"runInvocationURI": link}});
    let verified = json!([{"verificationResult": {"signature": certificate}}]);
    write("verified.json", &verified.to_string());
    // Nobody has to wait here.
    scripts::program(home, "sleep", "echo \"$1\" >sleep.txt");

    // The first pattern fits nothing, but Bash writes down each question for it.
    let mut cases = String::from("$(echo \"$*\" >>heard.txt)) ;;\n");
    for (question, answer) in answers {
        cases += &format!("*'{question}'*) {answer} ;;\n");
    }
    let arguments = ["run", visibility, "someone", "example"];
    let output = scripts::script(home, "proof", &arguments, &cases, &[]);
    let names = |place: &Path| -> BTreeSet<_> {
        let entries = std::fs::read_dir(place).unwrap();
        let name = |entry: std::io::Result<std::fs::DirEntry>| entry.unwrap().file_name();
        entries
            .map(|entry| name(entry).into_string().unwrap())
            .collect()
    };
    let files: Vec<_> = names(&home.join("run/proofs")).into_iter().collect();
    let heard = std::fs::read_to_string(home.join("heard.txt")).unwrap();
    (output.status.success(), files.join(" "), heard)
}

#[test]
fn only_a_clear_answer_of_github_counts() {
    if !scripts::ready() {
        return;
    }
    let list = "orgs/someone/attestations/bulk-list";
    let other = "orgs/example/attestations/bulk-list";
    let first = "attestation verify run/proofs/a.txt --owner someone ";
    let second = "attestation verify run/proofs/a.txt --owner example ";
    let jobs = "repos/someone/runs/actions/runs/9/jobs";
    let proof = "9.jobs.json a.attested.json";
    let fine = "echo '{}'";
    for (answers, works, files) in [
        (vec![(list, LIST), (first, GOOD), (jobs, fine)], true, proof),
        (vec![(list, LIST), (first, LATE), (jobs, fine)], true, proof),
        // The run can be in a repository of the other one just as well.
        (
            vec![(list, ABSENT), (other, LIST), (second, GOOD), (jobs, fine)],
            true,
            proof,
        ),
        // One page of answers was not enough.
        (vec![(list, MORE), (first, GOOD), (jobs, fine)], true, proof),
        // GitHub deletes runs after some months.
        (
            vec![(list, LIST), (first, GOOD), (jobs, ABSENT)],
            true,
            "a.attested.json",
        ),
        (
            vec![(list, LIST), (first, GOOD), (jobs, BROKEN)],
            false,
            "a.attested.json",
        ),
        (vec![(list, LIST), (first, "exit 1")], true, "a.refused"),
        (vec![(list, ABSENT)], true, ""),
        (vec![(list, BROKEN)], false, ""),
        (vec![(list, "true")], false, ""),
        (vec![(list, fine)], false, ""),
    ] {
        let (worked, left, heard) = ask("PUBLIC", &answers);
        assert_eq!(
            (worked, left.as_str()),
            (works, files),
            "{answers:?}\n{heard}"
        );
        assert!(!heard.contains("artifacts"), "{heard}");
        // The change without a signature costs no question of its own.
        let useless = heard.contains("proofs/b.txt");
        assert_eq!(useless, answers.contains(&(list, MORE)), "{heard}");
    }
}

#[test]
fn a_private_project_only_has_what_its_runs_left() {
    if !scripts::ready() {
        return;
    }
    let name = |letter: &str| format!("name=donagent-record-{}&", letter.repeat(64));
    let (mine, other) = (name("a"), name("b"));
    let (list, zip) = ((mine.as_str(), "echo '5 9'"), "actions/artifacts/5/zip");
    let none = (other.as_str(), "true");
    let (jobs, run) = ("runs/9/jobs", "api repos/example/sample/actions/runs/9");
    let fine = "echo '{}'";
    let all = "9.jobs.json 9.run.json a.9.5.record.json";
    for (answers, works, files) in [
        // Whatever is in the artifact, the program has to judge it.
        (
            vec![list, none, (zip, "echo x"), (jobs, fine), (run, fine)],
            true,
            all,
        ),
        (vec![list, none, (zip, ABSENT)], true, ""),
        (
            vec![list, none, (zip, "echo x"), (jobs, fine), (run, ABSENT)],
            true,
            "9.jobs.json a.9.5.record.json",
        ),
        (
            vec![list, none, (zip, "echo x"), (run, BROKEN)],
            false,
            "a.9.5.record.json",
        ),
        (vec![(mine.as_str(), BROKEN), none], false, ""),
    ] {
        let (worked, left, heard) = ask("PRIVATE", &answers);
        assert_eq!(
            (worked, left.as_str()),
            (works, files),
            "{answers:?}\n{heard}"
        );
        assert!(!heard.contains("attestation"), "{heard}");
    }
}
