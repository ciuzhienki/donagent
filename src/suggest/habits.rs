//! How projects of each language usually get what they need and run their tests.
use serde_json::Value;

use super::{CODE, Habit, Project, TESTS, numbers};

/// Programs that a setup of JavaScript installs are here.
const PLACE: &str = "PATH=\"$HOME/bin:$PATH\"";

impl Project {
    /// The habit of the first language that fits. A project with more than one mostly has its tests in the first of these.
    pub(super) fn habit(&self) -> Option<Habit> {
        self.rust()
            .or_else(|| self.go())
            .or_else(|| self.maven())
            .or_else(|| self.gradle())
            .or_else(|| self.dotnet())
            .or_else(|| self.php())
            .or_else(|| self.ruby())
            .or_else(|| self.python())
            .or_else(|| self.javascript())
            .or_else(|| self.cmake())
    }

    fn rust(&self) -> Option<Habit> {
        let locked = if self.has("Cargo.lock") {
            " --locked"
        } else {
            ""
        };
        let mut habit = Habit {
            image: "rust:1".into(),
            setup: format!("cargo fetch{locked}"),
            test: format!("cargo test --workspace{locked} --offline"),
            variables: vec![("CARGO_HOME", "/home/agent/.cargo")],
            code: &["*.rs"],
            ..Habit::default()
        };
        // The image has one toolchain, and only the home directory has room for another.
        if self.has("rust-toolchain.toml") || self.has("rust-toolchain") {
            habit.setup.insert_str(0, "rustup toolchain install && ");
            habit.variables.push(("RUSTUP_HOME", "/home/agent/.rustup"));
        }
        self.has("Cargo.toml").then_some(habit)
    }

    fn go(&self) -> Option<Habit> {
        self.has("go.mod").then(|| Habit {
            image: "golang:1".into(),
            setup: "go mod download".into(),
            test: "go test ./...".into(),
            variables: vec![("GOPATH", "/home/agent/go")],
            code: &["*.go"],
            tests: &["*_test.go"],
            ..Habit::default()
        })
    }

    /// Maven only knows what the tests need once it runs them, so the setup does that too. The tests of a project with modules often need the packages of the others.
    fn maven(&self) -> Option<Habit> {
        let version = java(&self.read("pom.xml")?).unwrap_or(21);
        Some(Habit {
            image: format!("maven:3-eclipse-temurin-{version}"),
            setup:
                "mvn --batch-mode --no-transfer-progress -Dmaven.test.failure.ignore=true package"
                    .into(),
            test: "mvn --batch-mode --offline package".into(),
            code: &["*.java", "*.kt"],
            tests: &["test/"],
            ..Habit::default()
        })
    }

    /// The same for Gradle, which takes the results of the setup for those of the test unless it cleans them and stays away from its cache, also where tests have failed.
    fn gradle(&self) -> Option<Habit> {
        let files = self.among(&[
            "build.gradle.kts",
            "build.gradle",
            "settings.gradle.kts",
            "settings.gradle",
        ]);
        let version = files
            .iter()
            .filter_map(|name| java(&self.read(name)?))
            .max();
        let version = version.unwrap_or(17);
        let (image, program) = if self.has("gradlew") {
            (format!("eclipse-temurin:{version}"), "./gradlew")
        } else {
            (format!("gradle:jdk{version}"), "gradle")
        };
        (!files.is_empty()).then(|| Habit {
            image,
            setup: format!("echo 'allprojects {{ tasks.withType(Test).configureEach {{ ignoreFailures = true }} }}' >\"$HOME/setup.gradle\" && {program} --no-daemon --no-build-cache --init-script \"$HOME/setup.gradle\" test"),
            test: format!("{program} --no-daemon --no-build-cache --offline cleanTest test"),
            code: &["*.java", "*.kt"],
            tests: &["test/"],
            ..Habit::default()
        })
    }

    fn dotnet(&self) -> Option<Habit> {
        let known = [".sln", ".slnx", ".csproj", ".fsproj", ".vbproj"];
        let mut names = self.names().into_iter();
        if !names.any(|name| known.iter().any(|end| name.ends_with(end))) {
            return None;
        }
        let settings = self.read("global.json").unwrap_or_default();
        let settings: Value = serde_json::from_str(&settings).unwrap_or_default();
        let version = settings.pointer("/sdk/version").and_then(Value::as_str);
        let version = version.and_then(|text| numbers(text, 2));
        Some(Habit {
            image: format!(
                "mcr.microsoft.com/dotnet/sdk:{}",
                version.as_deref().unwrap_or("latest")
            ),
            setup: "dotnet restore".into(),
            test: "dotnet test --no-restore".into(),
            // The image has one version, and tests for an older one can run with it.
            variables: vec![
                ("DOTNET_CLI_TELEMETRY_OPTOUT", "1"),
                ("DOTNET_NOLOGO", "1"),
                ("DOTNET_ROLL_FORWARD", "Major"),
            ],
            code: &["*.cs", "*.fs", "*.vb"],
            tests: &["*.Tests/", "*Tests.cs"],
            ..Habit::default()
        })
    }

    fn php(&self) -> Option<Habit> {
        let package: Value = serde_json::from_str(&self.read("composer.json")?).ok()?;
        let configured = !self
            .among(&["phpunit.xml", "phpunit.xml.dist", "phpunit.dist.xml"])
            .is_empty();
        let test = if package.pointer("/require-dev/pestphp~1pest").is_some() {
            "vendor/bin/pest"
        } else if configured {
            "vendor/bin/phpunit"
        } else {
            package.pointer("/scripts/test")?;
            "composer test"
        };
        // Its own version comes from Git, which the setup cannot ask, and dependencies of the tests may need it.
        let versions = package.pointer("/extra/branch-alias");
        let versions = versions.and_then(Value::as_object);
        let version = ["dev-main", "dev-master"]
            .into_iter()
            .find(|name| versions.is_some_and(|versions| versions.contains_key(*name)))
            .map_or(String::new(), |name| {
                format!("COMPOSER_ROOT_VERSION={name} ")
            });
        Some(Habit {
            image: "composer:2".into(),
            // Most tests that need an extension that the image lacks leave themselves out.
            setup: format!(
                "{version}composer install --no-interaction --no-progress --ignore-platform-req='ext-*'"
            ),
            test: test.into(),
            code: &["*.php"],
            tests: &["*Test.php"],
            ..Habit::default()
        })
    }

    /// A project in another language can have a `Gemfile` for its documents, but then it has no such tests.
    fn ruby(&self) -> Option<Habit> {
        let test = if self.has(".rspec") || self.has_directory("spec") {
            "bundle exec rspec"
        } else if self.has("Rakefile") && self.has_directory("test") {
            "bundle exec rake test"
        } else {
            return None;
        };
        let version = self.version(".ruby-version", 2);
        self.has("Gemfile").then(|| Habit {
            image: format!("ruby:{}", version.as_deref().unwrap_or("3")),
            setup: "bundle install".into(),
            test: test.into(),
            variables: vec![("BUNDLE_PATH", "/home/agent/bundle")],
            code: &["*.rb"],
            tests: &["*_spec.rb", "*_test.rb"],
            ..Habit::default()
        })
    }

    /// The image of Python has compilers too, and can get CMake without the rights of an administrator.
    fn cmake(&self) -> Option<Habit> {
        let mut options = String::new();
        for name in unasked(&self.read("CMakeLists.txt")?).iter().take(3) {
            options.push_str(" -D ");
            options.push_str(name);
            options.push_str("=ON");
        }
        let path = "PATH=\"$HOME/venv/bin:$PATH\"";
        let build = format!("{path} cmake --build \"$HOME/build\"");
        Some(Habit {
            image: "python:3".into(),
            setup: format!(
                "python -m venv \"$HOME/venv\" && \"$HOME/venv/bin/pip\" install 'cmake<4' ninja && {path} cmake -G Ninja -S . -B \"$HOME/build\"{options} && {build}"
            ),
            test: format!(
                "{build} && {path} ctest --test-dir \"$HOME/build\" --no-tests=error --output-on-failure"
            ),
            code: &["*.c", "*.cc", "*.cpp", "*.cxx", "*.h", "*.hh", "*.hpp"],
            ..Habit::default()
        })
    }

    fn python(&self) -> Option<Habit> {
        let facts: toml::Table = self
            .read("pyproject.toml")
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default();
        let package = self.has("setup.py")
            || facts.contains_key("project")
            || facts.contains_key("build-system");
        let lists = self.among(&[
            "requirements.txt",
            "requirements-dev.txt",
            "requirements-test.txt",
            "dev-requirements.txt",
            "test-requirements.txt",
        ]);
        if lists.is_empty() && !package {
            return None;
        }
        let manager = |name: &str, install: &str, run: &str| {
            let place = format!("\"$HOME/{name}/bin");
            (
                format!(
                    "python -m venv \"$HOME/{name}\" && {place}/pip\" install {name} && {place}/{name}\" {install}"
                ),
                format!("{place}/{name}\" {run} pytest"),
            )
        };
        let (setup, test) = if self.has("uv.lock") {
            manager("uv", "sync --locked", "run --no-sync")
        } else if self.has("poetry.lock") {
            manager("poetry", "install", "run")
        } else {
            let mut wanted = vec!["pytest".to_owned()];
            wanted.extend(lists.iter().map(|list| format!("-r {list}")));
            if package {
                wanted.extend(own(&facts));
            }
            (
                format!(
                    "python -m venv \"$HOME/venv\" && \"$HOME/venv/bin/pip\" install {}",
                    wanted.join(" ")
                ),
                "\"$HOME/venv/bin/python\" -m pytest".into(),
            )
        };
        let version = self
            .version(".python-version", 2)
            .or_else(|| newest(&facts));
        Some(Habit {
            image: format!("python:{}", version.as_deref().unwrap_or("3")),
            setup,
            test,
            packages: self.packages(),
            code: &["*.py"],
            tests: &["test_*.py", "*_test.py"],
            ..Habit::default()
        })
    }

    /// The directories with packages of Python that have a name of their own.
    fn packages(&self) -> Vec<String> {
        let names = self.names().into_iter();
        names
            .filter(|name| {
                name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    && !CODE.iter().chain(&TESTS).any(|known| known == name)
                    && self.has_directory(name)
                    && self.has(&format!("{name}/__init__.py"))
            })
            .map(|name| format!("{name}/"))
            .collect()
    }

    fn javascript(&self) -> Option<Habit> {
        let package: Value = serde_json::from_str(&self.read("package.json")?).ok()?;
        // What `npm init` writes only fails.
        let script = package.pointer("/scripts/test")?.as_str()?.trim();
        if script.is_empty() || script.contains("no test specified") {
            return None;
        }
        let version = self
            .version(".nvmrc", 1)
            .or_else(|| self.version(".node-version", 1));
        let mut habit = Habit {
            image: format!("node:{}", version.as_deref().unwrap_or("lts")),
            code: &["*.js", "*.mjs", "*.cjs", "*.ts", "*.tsx", "*.jsx"],
            tests: &["*.test.*", "*.spec.*"],
            ..Habit::default()
        };
        // A project that names its package manager also names the version, which `corepack` gets.
        let named = package.get("packageManager").and_then(Value::as_str);
        let named = named.and_then(|text| text.split_once('@'));
        let known = [
            ("bun.lock", "bun"),
            ("bun.lockb", "bun"),
            ("pnpm-lock.yaml", "pnpm"),
            ("yarn.lock", "yarn"),
        ];
        let manager = named.map(|(name, _)| name).or_else(|| {
            let mut known = known.into_iter();
            known.find_map(|(file, name)| self.has(file).then_some(name))
        });
        let with = |name: &str, options: &str| {
            let global = "npm install --global --prefix \"$HOME\"";
            let get = match named {
                // It does not know bun.
                Some(_) if name != "bun" => format!(
                    "{global} corepack && \"$HOME/bin/corepack\" enable --install-directory \"$HOME/bin\""
                ),
                _ => format!("{global} {name}"),
            };
            (
                format!("{get} && {PLACE} {name} install {options}"),
                format!("{PLACE} {name} run test"),
            )
        };
        let old = named.map_or(!self.has(".yarnrc.yml"), |(_, version)| {
            version.starts_with("1.")
        });
        (habit.setup, habit.test) = match manager {
            Some("bun") => with("bun", "--frozen-lockfile"),
            // The store has to be on the disk of the home directory, or it becomes part of the project.
            Some("pnpm") => with("pnpm", "--frozen-lockfile --store-dir \"$HOME/store\""),
            Some("yarn") if old => with("yarn", "--frozen-lockfile"),
            Some("yarn") => with("yarn", "--immutable"),
            _ if self.has("package-lock.json") || self.has("npm-shrinkwrap.json") => {
                ("npm ci".into(), "npm test".into())
            }
            _ => ("npm install --no-package-lock".into(), "npm test".into()),
        };
        Some(habit)
    }
}

/// The newest Python that a package says it works with. Old dependencies often do not build with a later one.
fn newest(facts: &toml::Table) -> Option<String> {
    let project = facts.get("project");
    let poetry = facts.get("tool").and_then(|tool| tool.get("poetry"));
    let lists = [project, poetry].into_iter().flatten();
    let lists = lists.filter_map(|table| table.get("classifiers")?.as_array());
    lists
        .flatten()
        .filter_map(|text| {
            let minor = text
                .as_str()?
                .strip_prefix("Programming Language :: Python :: 3.")?;
            minor.parse::<u8>().ok()
        })
        .max()
        .map(|minor| format!("3.{minor}"))
}

/// What pip needs to install a package together with all that its tests need, as far as it says so.
fn own(facts: &toml::Table) -> Vec<String> {
    let named = |table: Option<&toml::Value>| -> Vec<&str> {
        let table = table.and_then(toml::Value::as_table);
        let known = ["dev", "test", "tests", "testing"].into_iter();
        known
            .filter(|name| table.is_some_and(|table| table.contains_key(*name)))
            .collect()
    };
    let groups = named(facts.get("dependency-groups"));
    let mut wanted: Vec<_> = groups
        .iter()
        .map(|group| format!("--group {group}"))
        .collect();
    let project = facts.get("project");
    let extras = named(project.and_then(|project| project.get("optional-dependencies")));
    wanted.push(if extras.is_empty() {
        "-e .".into()
    } else {
        format!("-e \".[{}]\"", extras.join(","))
    });
    wanted
}

/// The options of CMake with which a project only builds its tests if someone asks for them.
fn unasked(text: &str) -> Vec<&str> {
    let calls = text.split("option(").skip(1);
    calls
        .filter_map(|call| {
            let (name, rest) = call.trim_start().split_once(char::is_whitespace)?;
            let (_, value) = rest.split_once('"')?.1.split_once('"')?;
            let value = value.trim_start();
            // The last word counts, as in `BUILD_TESTS` or `BuildTests`, but not in `SYSTEM_GTEST`.
            let word = name.rsplit('_').next()?;
            let part = word.rfind("Test").and_then(|start| word.get(start..));
            let word = part.unwrap_or(word).to_lowercase();
            let fits = name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                && ["test", "tests", "testing"].contains(&word.as_str())
                && (value.starts_with("OFF") || value.starts_with(')'));
            fits.then_some(name)
        })
        .collect()
}

/// The Java with long support that a build needs, by the versions that its files name.
fn java(text: &str) -> Option<u8> {
    const SIGNS: [&str; 10] = [
        "<java.version>",
        "<jdk.version>",
        "<maven.compiler.release>",
        "<maven.compiler.source>",
        "<release>",
        "<source>",
        "JavaLanguageVersion.of(",
        "jvmToolchain(",
        "JavaVersion.VERSION_",
        "sourceCompatibility = ",
    ];
    let named = SIGNS.iter().flat_map(|sign| text.split(sign).skip(1));
    let named = named.filter_map(|rest| {
        let rest = rest.trim_start_matches(['"', '\'']);
        let rest = rest
            .strip_prefix("1.")
            .or_else(|| rest.strip_prefix("1_"))
            .unwrap_or(rest);
        let end = rest.find(|c: char| !c.is_ascii_digit())?;
        rest.get(..end)?.parse::<u8>().ok()
    });
    let newest = named.max()?;
    // An older one can be too old for the tools of the build.
    Some(
        [17, 21]
            .into_iter()
            .find(|known| newest <= *known)
            .unwrap_or(25),
    )
}
