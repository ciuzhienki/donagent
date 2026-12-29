//! Runs a volunteer's agent behind a key proxy, and checks the evidence that the run leaves.
#![forbid(unsafe_code)]

mod board;
mod change;
mod claim;
mod content;
mod duty;
mod explain;
mod gate;
mod guard;
mod guides;
mod input;
mod job;
mod key;
mod ledger;
mod meter;
mod pack;
mod paths;
mod policy;
mod provider;
mod proxy;
mod quota;
mod record;
mod submit;
mod suggest;
mod text;
mod verify;
mod versions;

use std::{path::PathBuf, process::ExitCode};

use clap::Parser;

#[derive(Parser)]
#[command(version, about)]
enum Command {
    /// Check the text of the issue or pull request in a GitHub event, if the policy asks for that
    Check {
        #[arg(long)]
        policy: PathBuf,
        event: PathBuf,
    },
    /// Check the policy of a repository, and print it as JSON
    Policy { file: PathBuf },
    /// Say in plain words what a policy accepts, and name mistakes that the file alone does not show
    Explain(explain::Options),
    /// Print first rules for a project that has none, from its files. The image still needs its digest
    Suggest(suggest::Options),
    /// Print what the guides of a project say about AI, from the answer of GitHub to queries/guides.graphql
    Guides(guides::Options),
    /// Print the policy and the hash of its environment, to test a change without an agent
    Environment(policy::Tested),
    /// Print those paths of standard input that are tests, each with a zero byte at its end
    Tests(paths::Tests),
    /// Print the hash of a merge, as scripts/merge prints it, of an environment, and of the workflow
    Snapshot {
        merge: PathBuf,
        environment: String,
        workflow: String,
    },
    /// Choose the work for an agent or a job, and plan the run
    Plan(Box<gate::Options>),
    /// Decide whether a person can claim an issue, and print when the claim ends
    Take(gate::Take),
    /// Print the comment and the person whose claim on an issue counts now
    Holder(claim::Options),
    /// List what maintainers may want to look at, from the answer of GitHub to queries/duty.graphql
    Look(duty::Look),
    /// Plan advice from an agent, if the policy allows that
    Advise(duty::Advise),
    /// Make the last message of an agent fit to be read on GitHub
    Advice(duty::Advice),
    /// Fail if standard input holds no key for a provider
    Key { provider: provider::Provider },
    /// Hold an API key, read from standard input, and forward the requests of an agent within a budget
    Proxy(proxy::Options),
    /// Name the artifact that tells what a run may use or has used
    Marker(ledger::Marker),
    /// Check the files that an agent left, and save them as a patch
    Pack(pack::Options),
    /// Fail if a file holds the API key, read from standard input, or a part of it, also if encoded
    Guard(guard::Options),
    /// Join the facts of a run in one record
    Record(record::Options),
    /// List the commits of a pull request with the hashes that a record would have
    Subjects(verify::Subjects),
    /// Print the text that GitHub signs for the change of a record
    Subject(verify::Subject),
    /// Decide whether the project opens a pull request for the run of a contributor, or adds the change to one
    Submit(submit::Options),
    /// Grade the evidence behind a pull request
    Verify(verify::Options),
    /// Print who helped with which agents, from the answers of GitHub to queries/board.graphql
    Board(board::Options),
}

#[tokio::main]
async fn main() -> ExitCode {
    let result = match Command::parse() {
        Command::Check { policy, event } => policy::Policy::read(&policy).and_then(|policy| {
            if policy.text {
                text::check(&event)
            } else {
                Ok(())
            }
        }),
        Command::Policy { file } => {
            policy::Policy::read(&file).map(|policy| println!("{}", serde_json::json!(policy)))
        }
        Command::Explain(options) => explain::run(&options),
        Command::Suggest(options) => suggest::run(&options),
        Command::Guides(options) => guides::run(&options),
        Command::Environment(options) => policy::tested(&options),
        Command::Tests(options) => paths::tests(&options),
        Command::Snapshot {
            merge,
            environment,
            workflow,
        } => record::read::<change::Merge>(&merge)
            .map(|merge| println!("{}", merge.snapshot(&environment, &workflow))),
        Command::Plan(options) => gate::run(&options),
        Command::Take(options) => gate::take(&options),
        Command::Holder(options) => claim::run(&options),
        Command::Look(options) => duty::look(&options),
        Command::Advise(options) => duty::advise(&options),
        Command::Advice(options) => duty::advice(&options),
        Command::Key { provider } => key::check(provider),
        Command::Proxy(options) => proxy::run(options).await,
        Command::Marker(marker) => {
            println!("{marker}");
            Ok(())
        }
        Command::Pack(options) => pack::run(&options),
        Command::Guard(options) => guard::run(&options),
        Command::Record(options) => record::run(options),
        Command::Subjects(options) => verify::subjects(&options),
        Command::Subject(options) => verify::subject_of(&options),
        Command::Submit(options) => submit::run(&options),
        Command::Verify(options) => verify::run(&options),
        Command::Board(options) => board::run(&options),
    };
    if let Err(error) = result {
        eprintln!("donagent: {error:#}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
