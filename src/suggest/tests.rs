use super::*;
use crate::policy::Policy;

/// The policy for a project with these files, once its image has a digest.
fn suggest(files: &[(&str, &str)]) -> Option<Policy> {
    let home = tempfile::tempdir().unwrap();
    for (name, text) in files {
        let path = home.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let project = Project(home.path().to_owned());
    let text = project.policy(&project.habit()?).unwrap();
    let policy = home.path().join("policy.toml");
    let digest = format!("@sha256:{}\"\n", "a".repeat(64));
    std::fs::write(
        &policy,
        text.replacen("\"\n# With", &(digest + "# With"), 1),
    )
    .unwrap();
    Some(Policy::read(&policy).unwrap())
}

#[test]
fn each_language_gets_its_usual_commands() {
    let npm = r#"{"scripts": {"test": "jest"}}"#;
    let pinned = r#"{"scripts": {"test": "jest"}, "packageManager": "yarn@4.1.0"}"#;
    let bun = r#"{"scripts": {"test": "jest"}, "packageManager": "bun@1.2.0"}"#;
    let package = "[project]\nname = \"a\"\nclassifiers = [\"Programming Language :: Python :: 3.9\", \"Programming Language :: Python :: 3.14\", \"Programming Language :: Python :: 3 :: Only\", \"Programming Language :: Python :: 3.x\"]\n[project.optional-dependencies]\nother = []\ntest = []\n[dependency-groups]\ndev = []\n";
    let maven = "mvn --batch-mode --no-transfer-progress -Dmaven.test.failure.ignore=true package";
    let gradle = "echo 'allprojects { tasks.withType(Test).configureEach { ignoreFailures = true } }' >\"$HOME/setup.gradle\" && gradle --no-daemon --no-build-cache --init-script \"$HOME/setup.gradle\" test".to_owned();
    let composer = "composer install --no-interaction --no-progress --ignore-platform-req='ext-*'";
    type Files<'a> = &'a [(&'a str, &'a str)];
    let cases: [(Files, &str, &str, &str); 28] = [
        (
            &[("Cargo.toml", ""), ("Cargo.lock", "")],
            "rust:1",
            "cargo fetch --locked",
            "cargo test --workspace --locked --offline",
        ),
        (
            &[("Cargo.toml", ""), ("rust-toolchain.toml", "")],
            "rust:1",
            "rustup toolchain install && cargo fetch",
            "cargo test --workspace --offline",
        ),
        (
            &[("go.mod", "")],
            "golang:1",
            "go mod download",
            "go test ./...",
        ),
        (
            &[("package.json", npm), ("package-lock.json", "")],
            "node:lts",
            "npm ci",
            "npm test",
        ),
        (
            &[("package.json", npm), (".nvmrc", "v22.1.0\n")],
            "node:22",
            "npm install --no-package-lock",
            "npm test",
        ),
        (
            &[("package.json", npm), ("bun.lock", "")],
            "node:lts",
            "npm install --global --prefix \"$HOME\" bun && PATH=\"$HOME/bin:$PATH\" bun install --frozen-lockfile",
            "PATH=\"$HOME/bin:$PATH\" bun run test",
        ),
        (
            &[("package.json", bun)],
            "node:lts",
            "npm install --global --prefix \"$HOME\" bun && PATH=\"$HOME/bin:$PATH\" bun install --frozen-lockfile",
            "PATH=\"$HOME/bin:$PATH\" bun run test",
        ),
        (
            &[("package.json", npm), ("pnpm-lock.yaml", "")],
            "node:lts",
            "npm install --global --prefix \"$HOME\" pnpm && PATH=\"$HOME/bin:$PATH\" pnpm install --frozen-lockfile --store-dir \"$HOME/store\"",
            "PATH=\"$HOME/bin:$PATH\" pnpm run test",
        ),
        (
            &[("package.json", npm), ("yarn.lock", "")],
            "node:lts",
            "npm install --global --prefix \"$HOME\" yarn && PATH=\"$HOME/bin:$PATH\" yarn install --frozen-lockfile",
            "PATH=\"$HOME/bin:$PATH\" yarn run test",
        ),
        (
            &[("package.json", pinned), ("yarn.lock", "")],
            "node:lts",
            "npm install --global --prefix \"$HOME\" corepack && \"$HOME/bin/corepack\" enable --install-directory \"$HOME/bin\" && PATH=\"$HOME/bin:$PATH\" yarn install --immutable",
            "PATH=\"$HOME/bin:$PATH\" yarn run test",
        ),
        (
            &[
                ("requirements.txt", ""),
                (".python-version", "3.13.2"),
                ("package.json", npm),
            ],
            "python:3.13",
            "python -m venv \"$HOME/venv\" && \"$HOME/venv/bin/pip\" install pytest -r requirements.txt",
            "\"$HOME/venv/bin/python\" -m pytest",
        ),
        (
            &[("pyproject.toml", package), (".python-version", "pypy")],
            "python:3.14",
            "python -m venv \"$HOME/venv\" && \"$HOME/venv/bin/pip\" install pytest --group dev -e \".[test]\"",
            "\"$HOME/venv/bin/python\" -m pytest",
        ),
        (
            &[("setup.py", "")],
            "python:3",
            "python -m venv \"$HOME/venv\" && \"$HOME/venv/bin/pip\" install pytest -e .",
            "\"$HOME/venv/bin/python\" -m pytest",
        ),
        (
            &[
                ("pyproject.toml", package),
                ("uv.lock", ""),
                (".python-version", "3.12"),
            ],
            "python:3.12",
            "python -m venv \"$HOME/uv\" && \"$HOME/uv/bin/pip\" install uv && \"$HOME/uv/bin/uv\" sync --locked",
            "\"$HOME/uv/bin/uv\" run --no-sync pytest",
        ),
        (
            &[("pyproject.toml", "[build-system]\n"), ("poetry.lock", "")],
            "python:3",
            "python -m venv \"$HOME/poetry\" && \"$HOME/poetry/bin/pip\" install poetry && \"$HOME/poetry/bin/poetry\" install",
            "\"$HOME/poetry/bin/poetry\" run pytest",
        ),
        (
            &[
                (
                    "pom.xml",
                    "<java.version>1.8</java.version><source>src/x</source>",
                ),
                ("package.json", npm),
            ],
            "maven:3-eclipse-temurin-17",
            maven,
            "mvn --batch-mode --offline package",
        ),
        (
            &[
                (
                    "pom.xml",
                    "<release>21</release><java.version>17</java.version>",
                ),
                ("requirements.txt", ""),
            ],
            "maven:3-eclipse-temurin-21",
            maven,
            "mvn --batch-mode --offline package",
        ),
        (
            &[
                ("build.gradle.kts", "JavaLanguageVersion.of(24)"),
                ("settings.gradle.kts", ""),
                ("gradlew", ""),
            ],
            "eclipse-temurin:25",
            &gradle.replace("gradle --", "./gradlew --"),
            "./gradlew --no-daemon --no-build-cache --offline cleanTest test",
        ),
        (
            &[("build.gradle", "sourceCompatibility = '11'")],
            "gradle:jdk17",
            &gradle,
            "gradle --no-daemon --no-build-cache --offline cleanTest test",
        ),
        (
            &[
                ("Sample.sln", ""),
                ("global.json", r#"{"sdk": {"version": "9.0.100-rc.1"}}"#),
            ],
            "mcr.microsoft.com/dotnet/sdk:9.0",
            "dotnet restore",
            "dotnet test --no-restore",
        ),
        (
            &[("Sample.csproj", "")],
            "mcr.microsoft.com/dotnet/sdk:latest",
            "dotnet restore",
            "dotnet test --no-restore",
        ),
        (
            &[("composer.json", "{}"), ("phpunit.xml.dist", "")],
            "composer:2",
            composer,
            "vendor/bin/phpunit",
        ),
        (
            &[
                (
                    "composer.json",
                    r#"{"require-dev": {"pestphp/pest": "^4"}}"#,
                ),
                ("phpunit.xml", ""),
            ],
            "composer:2",
            composer,
            "vendor/bin/pest",
        ),
        (
            &[(
                "composer.json",
                r#"{"scripts": {"test": "x"}, "extra": {"branch-alias": {"dev-main": "3.x-dev"}}}"#,
            )],
            "composer:2",
            &format!("COMPOSER_ROOT_VERSION=dev-main {composer}"),
            "composer test",
        ),
        (
            &[
                ("Gemfile", ""),
                (".rspec", ""),
                (".ruby-version", "ruby-3.3.1\n"),
            ],
            "ruby:3.3",
            "bundle install",
            "bundle exec rspec",
        ),
        (
            &[("Gemfile", ""), ("Rakefile", ""), ("test/a_test.rb", "")],
            "ruby:3",
            "bundle install",
            "bundle exec rake test",
        ),
        // It only has documents in Ruby.
        (
            &[
                ("Gemfile", ""),
                ("package.json", npm),
                ("package-lock.json", ""),
            ],
            "node:lts",
            "npm ci",
            "npm test",
        ),
        (
            &[(
                "CMakeLists.txt",
                "option(BUILD_TESTING \"a\" ON)\noption(A_TEST \"a\" ${TOP})\noption(B_BENCH \"b\" OFF)\noption( C_TESTS \"(c)\" OFF)\noption(DBuildTests\n  \"d\")\noption(USE_GTEST \"g\" OFF)\noption(E;x_TESTS \"e\" OFF)",
            )],
            "python:3",
            "python -m venv \"$HOME/venv\" && \"$HOME/venv/bin/pip\" install 'cmake<4' ninja && PATH=\"$HOME/venv/bin:$PATH\" cmake -G Ninja -S . -B \"$HOME/build\" -D C_TESTS=ON -D DBuildTests=ON && PATH=\"$HOME/venv/bin:$PATH\" cmake --build \"$HOME/build\"",
            "PATH=\"$HOME/venv/bin:$PATH\" cmake --build \"$HOME/build\" && PATH=\"$HOME/venv/bin:$PATH\" ctest --test-dir \"$HOME/build\" --no-tests=error --output-on-failure",
        ),
    ];
    for (files, image, setup, test) in cases {
        let found = suggest(files).unwrap().environment;
        let (name, _) = found.image.split_once('@').unwrap();
        assert_eq!(
            (name, found.setup.as_str(), found.test.as_str()),
            (image, setup, test),
            "{files:?}"
        );
    }
}

#[test]
fn a_project_that_does_not_tell_gets_no_rules() {
    for (name, text) in [
        ("Makefile", "test:\n"),
        ("package.json", "{}"),
        ("package.json", "not JSON"),
        (
            "package.json",
            r#"{"scripts": {"test": "echo \"Error: no test specified\" && exit 1"}}"#,
        ),
        // It only has settings of a formatter.
        ("pyproject.toml", "[tool.black]\n"),
        ("composer.json", "{}"),
        ("Gemfile", ""),
        ("sub/Cargo.toml", ""),
    ] {
        assert!(suggest(&[(name, text)]).is_none(), "{name} {text}");
    }
}

#[test]
fn only_known_places_are_open() {
    let policy = suggest(&[
        ("Cargo.toml", ""),
        ("src/a.rs", ""),
        ("tests/a.rs", ""),
        ("docs/a.md", ""),
        ("scripts/a", ""),
        ("readme.rst", ""),
    ])
    .unwrap();
    assert_eq!(policy.allow, ["src/", "tests/", "docs/", "README.*"]);
    assert_eq!(policy.tests, ["tests/"]);
    let policy = suggest(&[("go.mod", ""), ("a.go", "")]).unwrap();
    assert_eq!(policy.allow, ["*.go"]);
    assert_eq!(policy.tests, ["*_test.go"]);
    let variables: Vec<_> = policy.environment.variables.into_iter().collect();
    assert_eq!(variables, [("GOPATH".into(), "/home/agent/go".into())]);
    // A name with other characters could mean something else in a pattern.
    let policy = suggest(&[
        ("setup.py", ""),
        ("sample/__init__.py", ""),
        ("a*\"b/__init__.py", ""),
        ("tests/__init__.py", ""),
    ])
    .unwrap();
    assert_eq!(policy.allow, ["sample/", "tests/"]);
}

#[test]
fn submodules_come_if_the_project_has_some() {
    let known = ("go.mod", "");
    let more = suggest(&[known, (".gitmodules", "")]).unwrap().environment;
    assert!(more.submodules);
    let mut plain = suggest(&[known]).unwrap().environment;
    assert!(!plain.submodules);
    // Older records have the hash of an environment that did not know this setting.
    let text = serde_json::to_string(&plain).unwrap();
    assert!(!text.contains("submodules"), "{text}");
    plain.submodules = true;
    assert_eq!(more.digest().unwrap(), plain.digest().unwrap());
}

#[test]
fn a_link_is_not_followed() {
    let home = tempfile::tempdir().unwrap();
    let outside = home.path().join("outside");
    std::fs::write(&outside, "22\n").unwrap();
    let files = home.path().join("files");
    std::fs::create_dir(&files).unwrap();
    std::fs::write(
        files.join("package.json"),
        r#"{"scripts": {"test": "jest"}}"#,
    )
    .unwrap();
    std::os::unix::fs::symlink(&outside, files.join(".nvmrc")).unwrap();
    std::os::unix::fs::symlink(home.path(), files.join("src")).unwrap();
    let project = Project(files);
    let habit = project.habit().unwrap();
    assert_eq!(habit.image, "node:lts");
    assert!(!project.policy(&habit).unwrap().contains("src/"));
}
