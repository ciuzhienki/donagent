//! Checks that runs only use programs that GitHub signed for their own commit, and build them otherwise.
use std::{
    os::unix::fs::PermissionsExt as _,
    path::Path,
    process::{Command, Output},
};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

/// Knows the files of one release.
const CURL: &str = r#"
while [ $# -gt 0 ]; do
  case $1 in
  --output) file=$2 && shift ;;
  https://github.com/ciuzhienki/donagent/releases/download/v0.1.0/*) url=$1 ;;
  esac
  shift
done
[ "$url" ] && cp "$PLACE/release/${url##*/}" "$file"
"#;
/// Takes the hash of a file for its signature, and only if it hears all the questions that matter.
const GH: &str = r#"
commit=$(cat "$PLACE/commit.txt")
if [ "$(sha256sum <"$3" | cut -d ' ' -f 1)" = "$(cat "$5")" ]; then
  case "$*" in *" --repo ciuzhienki/donagent --signer-workflow ciuzhienki/donagent/.github/workflows/programs.yml --signer-digest $commit --source-digest $commit --deny-self-hosted-runners") exit 0 ;; esac
fi
echo 'no such signature' >&2
exit 1
"#;
const CARGO: &str = r#"
echo "$*" >>"$PLACE/cargo.txt"
mkdir -p target/debug/examples target/x86_64-unknown-linux-musl/debug
for file in debug/donagent debug/examples/upstream x86_64-unknown-linux-musl/debug/donagent-relay; do
  echo 'echo built' >"target/$file"
done
"#;

fn program(path: &Path, text: &str) {
    std::fs::write(path, format!("#!/bin/sh\n{text}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn command(home: &Path, name: &str) -> Command {
    let path = std::env::var("PATH").unwrap();
    let mut command = Command::new(name);
    command
        .env("PATH", format!("{}:{path}", home.join("path").display()))
        .env("PLACE", home)
        .current_dir(home);
    command
}

/// Makes a checkout of Donagent with one commit, a release for it, and stand-ins for all that reaches GitHub or builds.
fn prepare(home: &Path) {
    for name in ["tool/scripts/contribute", "path", "release", "built"] {
        std::fs::create_dir_all(home.join(name)).unwrap();
    }
    for name in ["build", "signed"] {
        let name = format!("scripts/contribute/{name}");
        std::fs::copy(format!("{ROOT}/{name}"), home.join("tool").join(name)).unwrap();
    }
    std::fs::write(home.join("tool/.gitignore"), "/target/\n").unwrap();
    for name in ["donagent", "donagent-relay"] {
        program(&home.join("built").join(name), "echo released");
    }
    let git = "git -C tool -c user.name=x -c user.email=x@localhost";
    let steps = format!(
        "{git} -c init.defaultBranch=main init --quiet
        {git} add --all
        {git} commit --quiet --no-verify --message x
        {git} rev-parse HEAD >commit.txt
        echo \"$(cat commit.txt) refs/tags/v0.1.0\" >tags.txt
        tar --create --gzip --file release/programs.tar.gz --directory built donagent donagent-relay
        sha256sum <release/programs.tar.gz | cut -d ' ' -f 1 >release/programs.sigstore.json
        command -v git"
    );
    let output = command(home, "sh").args(["-euc", &steps]).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let git = String::from_utf8(output.stdout).unwrap();
    let git = git.trim();
    for (name, text) in [
        ("curl", CURL),
        ("gh", GH),
        ("cargo", CARGO),
        ("rustup", ""),
        ("uname", "[ \"$1\" = -m ] || printf 'Linux '; echo x86_64"),
        (
            "git",
            &format!("[ \"$1\" != ls-remote ] || exec cat \"$PLACE/tags.txt\"\nexec {git} \"$@\""),
        ),
    ] {
        program(&home.join("path").join(name), text);
    }
}

/// Runs a script of the checkout, and returns what it printed and what the program says that it left.
fn get(home: &Path, name: &str, arguments: &[&str]) -> (Output, String) {
    std::fs::write(home.join("cargo.txt"), "").unwrap();
    std::fs::create_dir_all(home.join("bin")).unwrap();
    let script = home.join("tool/scripts/contribute").join(name);
    let output = command(home, script.to_str().unwrap())
        .args(arguments)
        .output()
        .unwrap();
    let made = home.join("bin/donagent");
    let says = if made.exists() {
        let output = command(home, "sh").arg(&made).output().unwrap();
        std::fs::remove_dir_all(home.join("bin")).unwrap();
        String::from_utf8(output.stdout).unwrap()
    } else {
        String::new()
    };
    (output, says)
}

#[test]
fn a_run_uses_signed_programs_of_its_commit_or_builds_them() {
    type Change = fn(&Path);
    let write = |home: &Path, name: &str, text: &str| std::fs::write(home.join(name), text);
    let cases: [(Change, &str); 6] = [
        (|_| (), ""),
        // A tag with a message has a number of its own, and that of the commit follows.
        (
            |home| {
                let commit = std::fs::read_to_string(home.join("commit.txt")).unwrap();
                let (commit, other) = (commit.trim(), "d".repeat(40));
                let tags = format!("{other} refs/tags/v0.1.0\n{commit} refs/tags/v0.1.0^{{}}\n");
                std::fs::write(home.join("tags.txt"), tags).unwrap();
            },
            "",
        ),
        (
            |home| std::fs::write(home.join("tags.txt"), "").unwrap(),
            "no release has commit",
        ),
        (
            |home| std::fs::write(home.join("release/programs.sigstore.json"), "x").unwrap(),
            "GitHub did not sign these programs",
        ),
        (
            |home| std::fs::write(home.join("tool/more.txt"), "x").unwrap(),
            "the files here are not those of commit",
        ),
        (
            |home| program(&home.join("path/uname"), "echo Linux aarch64"),
            "for Linux on x86_64 only",
        ),
    ];
    for (change, reason) in cases {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        prepare(home);
        change(home);
        let (output, says) = get(home, "signed", &["bin"]);
        let error = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.success(), reason.is_empty(), "{error}");
        assert!(error.contains(reason), "{error}");
        assert_eq!(says.is_empty(), !reason.is_empty(), "{error}");
        if reason.contains("x86_64 only") {
            continue;
        }

        let (output, says) = get(home, "build", &["bin"]);
        assert!(output.status.success(), "{output:?}");
        let expected = if reason.is_empty() {
            "released\n"
        } else {
            "built\n"
        };
        assert_eq!(says, expected, "{reason}");
        let built = std::fs::read_to_string(home.join("cargo.txt")).unwrap();
        assert_eq!(built.is_empty(), reason.is_empty(), "{built}");
    }

    // Two files can stand for the release, and get the same questions.
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    prepare(home);
    write(home, "tags.txt", "").unwrap();
    let files = [
        "bin",
        "release/programs.tar.gz",
        "release/programs.sigstore.json",
    ];
    let (output, says) = get(home, "signed", &files);
    assert!(
        output.status.success() && says == "released\n",
        "{output:?}"
    );
    write(home, "release/programs.tar.gz", "x").unwrap();
    let (output, says) = get(home, "signed", &files);
    assert!(!output.status.success() && says.is_empty(), "{output:?}");

    // Only the rehearsal gets the stand-in for a provider, and it never uses a release.
    let (output, says) = get(home, "build", &["bin", "--stand-in"]);
    assert!(output.status.success() && says == "built\n", "{output:?}");
    let built = std::fs::read_to_string(home.join("cargo.txt")).unwrap();
    assert!(built.contains("--example upstream"), "{built}");
}

#[test]
fn a_release_is_known_by_its_commit() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (form, versions) = (".github/workflows/donagent.yml", "src/versions.txt");
    let workflow = ".github/workflows/contribute.yml";
    for name in ["scripts/adopt", form, versions, workflow] {
        std::fs::create_dir_all(home.join(name).parent().unwrap()).unwrap();
        std::fs::copy(format!("{ROOT}/{name}"), home.join(name)).unwrap();
    }
    let shell = |text: &str| {
        let git = "git() { command git -c user.name=x -c user.email=x@localhost \"$@\"; }";
        let output = Command::new("bash")
            .args(["-euc", &format!("{git}\n{text}")])
            .current_dir(home)
            .output()
            .unwrap();
        let printed = String::from_utf8(output.stdout).unwrap();
        (output.status.success(), printed.trim().to_owned())
    };
    let save = "git add --all && git commit --quiet --no-verify --allow-empty -m x";
    let (made, commit) = shell(&format!(
        "git init --quiet && {save} && git tag -a v0.2.0 -m x && git tag next && git rev-parse HEAD && {save} && git tag v0.3.0 && git reset --quiet --hard HEAD~"
    ));
    assert!(made && commit.len() == 40, "{commit}");
    // A tag that is no release, one that is not there, and one that is not among the commits here.
    for tag in ["next", "v0.4.0", "v0.3.0", "v0.2.0 more"] {
        assert!(!shell(&format!("scripts/adopt {tag}")).0, "{tag}");
    }
    let read = |name: &str| std::fs::read_to_string(home.join(name)).unwrap();
    // An older workflow asked for more.
    let wide = read(form).replace("      contents: read\n", "      contents: write\n");
    std::fs::write(home.join(form), wide + "\n# The end.\n").unwrap();
    for _ in 0..2 {
        assert!(shell("scripts/adopt v0.2.0").0);
        let line = format!(
            "    uses: ciuzhienki/donagent/.github/workflows/contribute.yml@{commit} # v0.2.0\n"
        );
        assert!(read(form).contains(&line), "{}", read(form));
        assert!(
            read(form).contains("options: [usual, openrouter, claude-subscription, phala, gcp]")
        );
        assert!(read(form).contains("Issue or pull request numbers or links,"));
        let key = "      DONAGENT_TEE_KEY: ${{ secrets.DONAGENT_TEE_KEY }}\n";
        assert_eq!(read(form).matches(key).count(), 1);
        // Nothing here can write to a repository.
        let grants = "    permissions:\n      contents: read\n      issues: read\n      pull-requests: read\n      actions: read\n      id-token: write\n      attestations: write\n    # With a path instead";
        assert!(read(form).contains(grants) && !read(form).contains("contents: write"));
        assert!(read(form).ends_with("DONAGENT_FORK_TOKEN }}\n\n# The end.\n"));
        assert!(read(versions).ends_with(&format!("\n{commit} v0.2.0\n")));
        assert_eq!(read(versions).matches(&commit).count(), 1);
    }
    // Another release can take neither links nor a worker. The caller must drop even the optional secret.
    std::fs::write(
        home.join(workflow),
        read(workflow)
            .replace("tool/tee/client.py", "unused")
            .replace("numbers or links", "numbers"),
    )
    .unwrap();
    assert!(shell(&format!("{save} && git tag v0.3.1 && scripts/adopt v0.3.1")).0);
    assert!(read(form).contains("Issue or pull request numbers,"));
    assert!(read(form).contains("options: [usual, openrouter, claude-subscription]"));
    assert!(!read(form).contains("DONAGENT_TEE_KEY"));
    assert!(shell("scripts/adopt v0.2.0").0);
    assert_eq!(read(form).matches("secrets.DONAGENT_TEE_KEY").count(), 1);
}
