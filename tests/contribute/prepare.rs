//! What a setup leaves for the agent, and whether the rules of a contributor work.
use std::{os::unix::fs::PermissionsExt as _, path::Path};

use serde_json::json;

use crate::{
    git, program,
    scripts::{ready, script},
    write,
};

/// Runs the setup of a project with a submodule, for which this shell script stands in, and returns its exit code and what it prints.
fn prepare(home: &Path, setup: &str) -> (Option<i32>, String) {
    prepare_with(home, setup, false)
}

/// The same, where the policy can ask for the files of the submodule.
fn prepare_with(home: &Path, setup: &str, submodules: bool) -> (Option<i32>, String) {
    if home.join("run").exists() {
        std::fs::remove_dir_all(home.join("run")).unwrap();
    }
    let files = home.join("run/files");
    write(&files.join(".gitignore"), "/cache\n");
    write(
        &files.join(".gitmodules"),
        "[submodule \"module\"]\n\tpath = module\n\turl = \"/x\\n::error::one\"\n",
    );
    git(&files, &["init", "--quiet", "--initial-branch=main"]);
    git(&files, &["add", "--all"]);
    let module = format!("160000,{},module", "1".repeat(40));
    git(&files, &["update-index", "--add", "--cacheinfo", &module]);
    git(&files, &["commit", "--quiet", "--no-verify", "-m", "x"]);
    std::fs::create_dir(files.join("module")).unwrap();
    let plan = json!({"policy": {
        "environment": {"image": "a", "submodules": submodules, "setup": "make", "variables": {}},
        "limits": {"minutes": 1},
    }});
    write(&home.join("run/plan.json"), &plan.to_string());
    let text = format!("#!/bin/sh\n[ \"$1\" = run ] || exit 0\ncd run/files\n{setup}\n");
    program(&home.join("docker"), &text);
    let output = script(home, "contribute/prepare", &["run"], "", &[]);
    let printed = [output.stdout, output.stderr].concat();
    (output.status.code(), String::from_utf8(printed).unwrap())
}

#[test]
fn a_setup_leaves_nothing_that_could_do_harm() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (code, printed) = prepare(home, "echo All good; git ls-files >cache");
    assert_eq!((code, printed.as_str()), (Some(0), "| All good\n"));
    // Builds that ask Git get an answer, but from a repository of their own.
    let listed = std::fs::read_to_string(home.join("run/files/cache")).unwrap();
    assert_eq!(listed, ".gitignore\n.gitmodules\n");
    let commit = |name: &str| git(&home.join("run").join(name), &["log", "--format=%s"]);
    assert_eq!(
        (commit("base.git"), commit("files")),
        ("x".into(), "Start".into())
    );

    // No line of its output is a command for GitHub Actions.
    let loud =
        "printf 'one\\r::error::two ##[error]\\n::error::three\\n'; echo ::error::four >&2; exit 3";
    let (code, printed) = prepare(home, loud);
    let expected = "| one::error::two ## [error]\n| ::error::three\n| ::error::four\n";
    assert_eq!((code, printed.as_str()), (Some(3), expected));

    // Neither is one that names a submodule, which comes only if the policy wants it.
    let (code, printed) = prepare_with(home, "touch cache", true);
    let expected =
        "| donagent: a submodule has the address /x\n| ::error::one, which is not one of HTTPS\n";
    assert_eq!((code, printed.as_str()), (Some(1), expected));

    // What Git does not ignore would look like the work of the agent.
    for (setup, left) in [
        ("touch left.txt", "?? left.txt"),
        ("rm .gitignore", " D .gitignore"),
    ] {
        let (code, printed) = prepare(home, setup);
        assert!(code == Some(1) && printed.contains(left), "{printed}");
    }

    // Git misses the commit of the submodule, and would ask the other side for it, which is a command.
    let trap = home.join("trap");
    let settings = format!(
        "[core]\n\trepositoryformatversion = 1\n[extensions]\n\tpartialClone = origin\n[remote \"origin\"]\n\turl = /\n\tpromisor = true\n\tuploadpack = \"touch {}; false\"\n",
        trap.display()
    );
    write(&home.join("settings"), &settings);
    let hostile = format!(
        "mkdir -p module/.git/objects module/.git/refs; cp ../../settings module/.git/config; echo {} >module/.git/HEAD",
        "1".repeat(40)
    );
    let (code, printed) = prepare(home, &hostile);
    assert!(code == Some(0) && !trap.exists(), "{printed}");
}

#[test]
fn tests_see_the_change_as_a_commit() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let plan = json!({"policy": {
        "environment": {"image": "a", "test": "make test", "variables": {}},
        "limits": {"minutes": 1},
    }});
    write(&home.join("run/plan.json"), &plan.to_string());
    write(&home.join("run/files/new.txt"), "a change\n");
    // What a setup may have left there names a command, which must not run on this machine.
    let trap = home.join("trap");
    let command = format!("touch {}", trap.display());
    write(
        &home.join("run/files/.git/config"),
        &format!("[core]\n\tfsmonitor = \"{command}\"\n"),
    );
    program(
        &home.join("run/files/.git/hooks/post-commit"),
        &format!("#!/bin/sh\n{command}\n"),
    );
    let text = "#!/bin/sh\n[ \"$1\" = run ] || exit 0\ncd run/files && git ls-files && git status --porcelain && git diff --exit-code\n";
    program(&home.join("docker"), text);
    let output = script(home, "contribute/test", &["run"], "", &[]);
    let printed = [output.stdout, output.stderr].concat();
    let printed = String::from_utf8(printed).unwrap();
    assert_eq!(printed, "passed=true\ntest.log:\n| new.txt\n\n");
    assert!(!trap.exists());
}

#[test]
fn tests_that_fail_anyway_stop_a_run_before_it_costs_tokens() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let plan = |guest: bool, minutes: u64| {
        let plan = json!({"repository": {"name": "other/project"}, "guest": guest, "policy": {
            "environment": {"image": "a", "test": "make test", "variables": {}},
            "limits": {"minutes": minutes},
        }});
        write(&home.join("run/plan.json"), &plan.to_string());
    };
    plan(false, 100);
    write(&home.join("run/files/a.txt"), "one\n");
    // The tests leave files, which the agent must not find.
    let tests = |command: &str| {
        let text = format!("#!/bin/sh\n[ \"$1\" = run ] || exit 0\ncd run/try && {command}\n");
        program(&home.join("docker"), &text);
    };
    // Without a setup, there is no home yet.
    tests("echo two >files/a.txt");
    let output = script(home, "contribute/try", &["run"], "", &[]);
    assert!(output.status.success(), "{output:?}");
    // Go locks the directories of its modules.
    let modules = home.join("run/home/modules");
    write(&modules.join("tool"), "x");
    std::fs::set_permissions(&modules, std::fs::Permissions::from_mode(0o555)).unwrap();
    for (code, guest, says) in [
        (0, false, ""),
        (1, false, "Tell the maintainers"),
        (1, true, "Change the rules"),
    ] {
        plan(guest, 100);
        let passes = code == 0;
        if home.join("run/try").exists() {
            let locked = home.join("run/try/home/modules");
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
            std::fs::remove_dir_all(home.join("run/try")).unwrap();
        }
        tests(&format!("cp home/modules/tool files/a.txt && exit {code}"));
        let output = script(home, "contribute/try", &["run"], "", &[]);
        assert_eq!(output.status.success(), passes, "{output:?}");
        let printed = String::from_utf8(output.stdout).unwrap();
        assert_eq!(
            printed.starts_with("::error::The tests of other/project fail"),
            !passes
        );
        assert!(
            printed.contains(says) && printed.lines().count() <= 1,
            "{printed}"
        );
        let text = std::fs::read_to_string(home.join("run/files/a.txt")).unwrap();
        assert_eq!(text, "one\n");
        assert_eq!(home.join("run/try").exists(), !passes);
    }
    for name in ["run/home/modules", "run/try/home/modules"] {
        std::fs::set_permissions(home.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    // GitHub would end the job before a slow project is done with both.
    plan(false, 101);
    let output = script(home, "contribute/try", &["run"], "", &[]);
    assert!(output.status.success(), "{output:?}");
}
