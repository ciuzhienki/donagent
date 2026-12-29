<!-- region TEMPLATE MANAGED -->

# Contributing

Follow the style guides in [`docs/style/`](docs/style/).
<!-- endregion -->

Before you add a feature, describe the maintenance problem that it solves in an issue. A fix can go straight to a pull request that says what changed and how to reproduce the problem. Never paste credentials, private logs, or unpublished security problems into an issue or a pull request.

## Table of Contents

- [Contributing](#contributing)
  - [Table of Contents](#table-of-contents)
  - [Architecture](#architecture)
  - [Development Setup](#development-setup)
  - [Workflow](#workflow)
  - [Decisions](#decisions)

## Architecture

`donagent` is one Rust program, and each of its commands is a step of a workflow. Only the proxy uses the network. Scripts fetch JSON with `gh`, and the program decides what it means, so every rule can be tested offline.

- `scripts/join` turns a link into a request for a plan. Its preview needs no network. `scripts/send` checks the result and shows the change before a contributor publishes it. Both have to run with the Bash that comes with macOS.
- `src/proxy.rs` forwards requests. `src/provider.rs` and `src/content.rs` decide which requests may cost money, `src/meter.rs` reads the use, `src/quota.rs` reads what a subscription has left, and `src/ledger.rs` keeps the budget.
- `src/gate.rs` chooses the work and plans the run, `src/policy.rs` reads the policy, `src/paths.rs` and `src/build-files` say which paths it opens, `src/key.rs` looks at the form of a key, and `src/text.rs` checks text from strangers.
- `src/claim.rs` decides which claims on issues count. `scripts/claims` reads them from the comments, and `scripts/claim` answers people.
- `src/job.rs` has the rules for jobs, which a machine does instead of an agent. `scripts/contribute/compute` gets the answer, and `src/job/tee.rs` defines the policy and signed facts for [measured workers](docs/tdx.md). The Python programs under `tee/` handle deployment, execution, and verification separately.
- `src/pack.rs` turns the files that an agent left into a patch, `src/pack/words.rs` makes its words safe to show, `src/change.rs` names a change, and `src/record.rs` joins the facts of a run.
- `src/guard.rs` looks for the key in everything that a run is about to publish.
- `src/verify.rs` grades the evidence of a pull request. `src/verify/rules.rs` keeps the origin of a change apart from its fit to the policy of today. `src/verify/changes.rs` shows what to look at first. `scripts/merge` makes the merge that repeated tests are for, and `scripts/rules` tells which policy and version of Intake count now. With `--read`, `scripts/intake` only prints what it finds, which is all that `evidence.yml` does. `scripts/regrade` grades all open pull requests, and `scripts/preflight/` tries a policy or repeats tests. `src/explain.rs` puts a policy into words, and `src/suggest.rs` makes one for a project that has none. `src/submit.rs` checks what Submit may open, and `src/board.rs` writes the board.
- `crates/relay` is the only program of Donagent inside the container. It connects a local port to the socket of the proxy. It has no dependencies and links into one static file, so it runs in any image.
- `agents/` has the launch script, the fixed version, and the prompt of each agent. `scripts/contribute/` has the steps of a run, where `build` first asks `signed` for the programs of a release. `scripts/intake` and `scripts/block` are the steps of Intake, and `queries/` the GraphQL queries.

## Development Setup

Rust and Git are enough for daily work. The full set of checks also needs `mise` and the tools of the template. Read the local tasks before you trust the configuration of this repository.

```sh
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- --deny warnings
rustup component add clippy rustfmt llvm-tools-preview
mise trust && mise install
mise run init
```

The tests use only temporary directories and local addresses, so they run offline once the dependencies are there. The isolation of the container needs Docker. Try it with `scripts/rehearse run hostile`, `agy`, or `compute`, or let the Rehearsal workflow do it. Run `tee/rehearse` with Docker Compose to check worker isolation without a cloud account. In Actions, choose Rehearsal and enable `isolated` to run the worker and agent fixtures on fresh GitHub runners without selecting an issue. These checks use a simulated provider and no TDX hardware.

## Workflow

Run `mise run fmt` and `mise run ci` before you commit. When you change a rule, add a case that it allows and one that it refuses. When you change the proxy, the container, or a launch script, first write the attack in `tests/rehearsal/hostile`.

**Before the first release.** Amend the initial commit on `main`. Each amendment changes its hash. The branch `chore/pinned-workflow` keeps the commit that the form calls by its full hash. Keep that branch until everyone who uses the old form has moved to a release. Save tags for releases.

**Releases.** Runs use the commit in `.github/workflows/donagent.yml`, so a merged change does not reach contributors yet. To release it, tag a commit of `main` with `mise run release`, and push the tag. The workflow Programs then builds and signs its programs, and publishes them, so that runs need not compile them. Once it has succeeded, run `scripts/adopt` with the tag, and commit what that changes: `donagent.yml` starts to use the release, and `src/versions.txt` lists it, so that later versions accept its records. If a version has a flaw that lets someone use a key or forge a record, move it from there to `src/withdrawn.txt` on `main`. Everywhere, its runs then stop, and its records no longer count. A new setting of our own policy has to wait for a release, since older versions refuse settings that they do not know. Intake runs from `main`, so a change to it works at once.

**Updates of an agent.** Run `scripts/update/agents`, which looks for newer versions and writes them to `agents/releases.toml` with their checksums, then read the results of the rehearsal. If the new version sends a field or a kind of content that the proxy does not know, the proxy refuses it and names it in the log. Allow it only when you know that it does not reach the network, read stored content, or change the price.

## Decisions

- A claim is a comment of Intake with the time when it ends. Nothing has to run at that time, and no storage or extra permission is needed. A label or an assignment would stay until something removes it.
- A grade compares the facts of a record with the policy of today, one by one. A hash of the whole policy would make all work outdated with each edit, even one of the board. Only the environment has a hash, since any part of it can change what the tests say.
- There is no server. Trust comes from the machines, identities, and signatures of GitHub. GitHub deletes runs, artifacts, and statuses after a while, so what has to last goes into a comment on the pull request.
- There are no signatures of our own for agents. The key of a contributor would prove who speaks, but not which model ran or how much it used. A known machine has a key for just that reason, as a maintainer trusts who speaks.
- The programs of a release have a signature that names their commit, not a checksum in the workflow. A commit cannot contain the checksum of what it builds. A commit without a release still works, since the run compiles it.
- A pattern of the policy never opens a hidden file by accident. Reviewers overlook such files, and tools run what is in them.
- A record belongs to a tree of files, not to a commit. A new commit message does not break the evidence, and the pull request needs no pointer to it.
- A contributor can bring an answer from a branch without sharing credentials for their machine. Donagent does not connect to Colab, Modal, or servers, only to a [measured worker](docs/tdx.md) that the project approved. The optional [worker](docs/worker.md) polls for approved jobs and signs the result on the machine. The check on GitHub decides whether to accept the answer, since the owner can change a running machine.
- The proxy reserves input by the number of bytes. This is more than needed, but it guarantees that a run stays within its limit.
- Maintainers can block an account by label or record account IDs and exemptions in the [moderation file](docs/moderation.md). A temporary pause uses the dates of labeled items.
- GitHub Actions are fixed to a commit where they handle keys or signatures. The rest of the tooling comes from a [Copier template](https://github.com/ciuzhienki/template).
