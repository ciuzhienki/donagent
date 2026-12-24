//! How the files of submodules get into a run.
use std::path::Path;

use crate::{
    git, program,
    scripts::{ready, script},
    write,
};

/// A stand-in for Git that finds the servers of example.org in this directory, and writes down what they were asked for.
const SERVERS: &str = r#"#!/usr/bin/env bash
home=$(dirname "$(realpath "$0")") arguments=()
for argument in "$@"; do
  [[ $argument != https://* ]] || echo "$argument" >>"$home/asked.txt"
  arguments+=("${argument/#https:\/\/example.org/file://$home}")
done
PATH=${PATH#*:} GIT_ALLOW_PROTOCOL=file exec git "${arguments[@]}"
"#;

/// Makes a repository with files and submodules, and returns its commit.
fn serve(place: &Path, files: &[(&str, &str)], modules: &[(&str, &str)]) -> String {
    if !place.exists() {
        std::fs::create_dir_all(place).unwrap();
        git(place, &["init", "--quiet", "--initial-branch=main"]);
    }
    for (name, text) in files {
        write(&place.join(name), text);
    }
    git(place, &["add", "--all"]);
    for (path, commit) in modules {
        let module = format!("160000,{commit},{path}");
        git(place, &["update-index", "--add", "--cacheinfo", &module]);
    }
    git(place, &["commit", "--quiet", "--no-verify", "-m", "x"]);
    git(place, &["rev-parse", "HEAD"])
}

fn module(name: &str, path: &str, address: &str) -> String {
    format!("[submodule \"{name}\"]\n\tpath = {path}\n\turl = {address}\n")
}

/// Gets the submodules of a project from example.org, and returns the reason against it, if any.
fn get(home: &Path, modules: &str, places: &[(&str, &str)]) -> Result<(), String> {
    for name in ["run", "asked.txt"] {
        let path = home.join(name);
        if path.is_dir() {
            std::fs::remove_dir_all(path).unwrap();
        } else if path.exists() {
            std::fs::remove_file(path).unwrap();
        }
    }
    let files = home.join("run/files");
    serve(
        &files,
        &[("a.txt", "a\n"), (".gitmodules", modules)],
        places,
    );
    let origin = "https://example.org/group/sample";
    git(&files, &["config", "remote.origin.url", origin]);
    std::fs::rename(files.join(".git"), home.join("run/base.git")).unwrap();
    write(&home.join("run/plan.json"), "{}");
    let output = script(home, "contribute/submodules", &["run"], "", &[]);
    let error = String::from_utf8(output.stderr).unwrap();
    output.status.success().then_some(()).ok_or(error)
}

#[test]
fn submodules_come_at_their_commit_and_stay_out_of_the_change() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = &home.path().canonicalize().unwrap();
    program(&home.join("git"), SERVERS);
    let three = serve(&home.join("three.git"), &[("c.txt", "three\n")], &[]);
    // A submodule in a submodule, with an address that would need an account.
    let inner = module("inner", "in/side", "git@example.org:three.git");
    let one = home.join("one.git");
    let files = [("b.txt", "old\n"), (".gitmodules", inner.as_str())];
    let first = serve(&one, &files, &[("in/side", &three)]);
    serve(&one, &[("b.txt", "new\n")], &[]);
    let two = serve(&home.join("group/two"), &[("d.txt", "two\n")], &[]);

    let both = module("a name.path", "libs/one", "http://example.org/one.git")
        + &module("two", "two", "../two/");
    get(home, &both, &[("libs/one", &first), ("two", &two)]).unwrap();
    let read = |name: &str| std::fs::read_to_string(home.join("run/files").join(name)).unwrap();
    assert_eq!(read("libs/one/b.txt"), "old\n");
    assert_eq!(read("libs/one/in/side/c.txt"), "three\n");
    assert_eq!(read("two/d.txt"), "two\n");
    let asked = std::fs::read_to_string(home.join("asked.txt")).unwrap();
    let expected = "https://example.org/one.git\nhttps://example.org/three.git\nhttps://example.org/group/two/\n";
    assert_eq!(asked, expected);
    // Whatever happens to these files, Git only sees the commit.
    write(&home.join("run/files/two/d.txt"), "changed\n");
    write(&home.join("run/files/two/e.txt"), "more\n");
    write(&home.join("run/files/f.txt"), "own\n");
    let status = git(
        home,
        &[
            "--git-dir=run/base.git",
            "--work-tree=run/files",
            "status",
            "--porcelain",
        ],
    );
    assert_eq!(status, "?? f.txt");
}

#[test]
fn a_submodule_comes_from_a_public_server_or_not_at_all() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = &home.path().canonicalize().unwrap();
    program(&home.join("git"), SERVERS);
    let commit = "1".repeat(40);
    let places = [("one", commit.as_str())];
    for address in [
        "file:///etc",
        "/etc",
        "../../../../one",
        "ext::sh -c id",
        "--upload-pack=id",
        "https://me:secret@example.org/one",
    ] {
        let found = get(home, &module("one", "one", address), &places).unwrap_err();
        assert!(found.contains("is not one of HTTPS"), "{found}");
        assert!(!home.join("asked.txt").exists());
    }
    // The shell takes no name for a command, wherever it is.
    let one = serve(&home.join("one"), &[("a.txt", "one\n")], &[]);
    let path = "$(touch trap)]a`touch trap`";
    let odd = module("$(touch trap)", path, "https://example.org/one");
    get(home, &odd, &[(path, &one)]).unwrap();
    let text = std::fs::read_to_string(home.join("run/files").join(path).join("a.txt"));
    assert_eq!(text.unwrap(), "one\n");
    let traps = [home.join("trap"), home.join("run/files/trap")];
    assert!(!traps.iter().any(|trap| trap.exists()));
    std::fs::remove_dir_all(home.join("one")).unwrap();

    let other = module("one", "two", "https://example.org/one");
    let found = get(home, &other, &places).unwrap_err();
    assert!(found.contains("one has no address"), "{found}");
    let gone = module("one", "one", "https://example.org/one");
    let found = get(home, &gone, &places).unwrap_err();
    assert!(found.contains("cannot get the submodule one"), "{found}");
}
