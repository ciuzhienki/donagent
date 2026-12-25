//! Checks how Preflight helps a project without rules: it suggests some, and links to forms that hold the new files.
mod scripts;

use std::{os::unix::fs::PermissionsExt as _, path::Path, process::Output};

use scripts::{HEAD, ready, script};

/// Puts the program into the directory of a run.
fn program(home: &Path) {
    std::fs::create_dir_all(home.join("run/bin")).unwrap();
    std::os::unix::fs::symlink(
        env!("CARGO_BIN_EXE_donagent"),
        home.join("run/bin/donagent"),
    )
    .unwrap();
}

fn printed(output: Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn a_plan_tells_whose_rules_there_are() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    program(home);
    let policy = format!(
        "[environment]\nimage = \"a@sha256:{}\"\ntest = \"true\"\n",
        "a".repeat(64)
    );
    std::fs::write(home.join("policy.toml"), policy).unwrap();
    let pin = "d".repeat(40);
    let facts = |number, job| {
        [
            ("PROJECT", "other/project"),
            ("NUMBER", number),
            ("JOB", job),
            ("WORKFLOW_SHA", HEAD),
        ]
    };
    let project =
        "*repos/other/project\\ --jq*) echo other/project main ;;\n*commits/main*) echo base ;;\n";
    let own = "*other/project/contents/.github/donagent.toml*) cat policy.toml ;;\n";
    let brought =
        "*example/sample/contents/.github/donagent/other/project.toml*) cat policy.toml ;;\n";
    let form = format!(
        "*donagent.yml*) echo ' uses: ciuzhienki/donagent/.github/workflows/contribute.yml@{pin}' ;;\n"
    );
    let tagged = format!("{pin} # v0.1.0");
    for (cases, rules, version) in [
        (own.to_owned() + brought + &form, "own", pin.as_str()),
        (brought.to_owned() + &form, "brought", &pin),
        (form.clone(), "none", &pin),
        (form.replace(&pin, &tagged), "none", &tagged),
        (form.replace(&pin, &format!("{pin} # x")), "none", &pin),
        (String::new(), "none", HEAD),
    ] {
        let cases = cases + project;
        let text = printed(script(
            home,
            "preflight/plan",
            &["run"],
            &cases,
            &facts("", ""),
        ));
        let expected = format!(
            "project=other/project\nbranch=main\nbase=base\ntrial=\nrules={rules}\npin={version}\n"
        );
        assert_eq!(text, expected);
    }
    // There is nothing to repeat without rules, and an answer that failed is not a file that is not there.
    let failing = format!("*donagent.toml*) echo 'HTTP 500' >&2; exit 1 ;;\n{project}");
    for (cases, number, job, says) in [
        (project, "7", "", "has no .github/donagent.toml"),
        (project, "", "check", "has no .github/donagent.toml"),
        (&failing, "", "", "HTTP 500"),
    ] {
        let output = script(home, "preflight/plan", &["run"], cases, &facts(number, job));
        assert!(!output.status.success());
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains(says), "{error}");
    }
}

#[test]
fn an_image_gets_the_digest_of_today() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    program(home);
    std::fs::create_dir(home.join("run/files")).unwrap();
    std::fs::write(home.join("run/files/go.mod"), "").unwrap();
    let digest = "b".repeat(64);
    let docker = home.join("docker");
    std::fs::write(
        &docker,
        format!(
            "#!/bin/sh\ncase \"$*\" in\n'pull --quiet golang:1') echo pulled ;;\n'image inspect '*' golang:1') echo golang@sha256:{digest} ;;\n*) exit 1 ;;\nesac\n"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
    let text = printed(script(home, "preflight/suggest", &["run"], "", &[]));
    assert_eq!(text, "");
    let plan = std::fs::read_to_string(home.join("run/plan.json")).unwrap();
    let plan: serde_json::Value = serde_json::from_str(&plan).unwrap();
    assert_eq!(
        plan["policy"]["environment"]["image"],
        format!("golang:1@sha256:{digest}")
    );
}

/// The files that the links of a text hold, each with the page of its form and its name.
fn forms(text: &str) -> Vec<(String, String, String)> {
    let decode = |text: &str| {
        let mut parts = text.split('%');
        let mut bytes = parts.next().unwrap().as_bytes().to_vec();
        for part in parts {
            let (byte, rest) = part.split_at(2);
            bytes.push(u8::from_str_radix(byte, 16).unwrap());
            bytes.extend(rest.bytes());
        }
        String::from_utf8(bytes).unwrap()
    };
    text.split("](")
        .skip(1)
        .filter_map(|rest| {
            let (page, query) = rest.split_once(')').unwrap().0.split_once("?filename=")?;
            let (name, value) = query.split_once("&value=").unwrap();
            Some((page.to_owned(), decode(name), decode(value)))
        })
        .collect()
}

#[test]
fn each_link_holds_a_whole_file() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    std::fs::create_dir(home.join("run")).unwrap();
    let rules = "# 100% \"sure\" & [done](now)\ntest = 'a \"$HOME/b\" + c'";
    std::fs::write(home.join("run/donagent.toml"), format!("{rules}\n")).unwrap();
    let offer = |project: &str, branch: &str, passed: &str| {
        let facts = [
            ("GITHUB_SERVER_URL", "https://github.com"),
            ("GITHUB_REF_NAME", "main"),
        ];
        let arguments = ["run", project, branch, HEAD, passed];
        printed(script(home, "preflight/offer", &arguments, "", &facts))
    };
    let text = offer("other/project", "release/1.x", "true");
    assert!(text.starts_with("These rules work for `other/project`"));
    assert!(text.contains(rules), "{text}");
    let found = forms(&text);
    let places: Vec<_> = found
        .iter()
        .map(|(page, name, _)| (page.as_str(), name.as_str()))
        .collect();
    let page = "https://github.com/other/project/new/release/1.x";
    assert_eq!(
        places,
        [
            (page, ".github/donagent.toml"),
            (page, ".github/workflows/evidence.yml"),
            (page, ".github/workflows/intake.yml"),
            (
                "https://github.com/example/sample/new/main",
                ".github/donagent/other/project.toml"
            ),
        ]
    );
    let [first, evidence, intake, kept] = &found[..] else {
        panic!("{places:?}")
    };
    assert_eq!((first.2.as_str(), kept.2.as_str()), (rules, rules));
    for (file, name) in [(evidence, "evidence"), (intake, "intake")] {
        let uses = format!("    uses: ciuzhienki/donagent/.github/workflows/{name}.yml@{HEAD}");
        assert!(file.2.ends_with(&uses), "{}", file.2);
        assert!(file.2.starts_with("name: ") && !file.2.contains("```"));
    }
    assert!(!evidence.2.contains(": write"));
    assert!(intake.2.contains("    branches: [release/1.x]\n"));

    // Rules that fail are kept first where a person can change them.
    let text = offer("other/project", "main", "false");
    assert!(text.starts_with("With these rules, the setup or the tests of"));
    assert_eq!(forms(&text)[0].1, ".github/donagent/other/project.toml");
    // The project itself keeps them only in one place, and a strange name stays one name.
    let text = offer("Example/sample", "1$(id),", "");
    let found = forms(&text);
    assert_eq!(found.len(), 3);
    assert!(
        found[0].0.ends_with("/new/1%24%28id%29%2C"),
        "{}",
        found[0].0
    );
    assert!(found[2].2.contains("    branches: [\"1$(id),\"]\n"));
}
