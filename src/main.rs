//! Runs a volunteer's agent behind a key proxy, and checks the evidence that the run leaves.
#![forbid(unsafe_code)]

mod board;
mod change;
mod content;
mod gate;
mod key;
mod ledger;
mod meter;
mod pack;
mod policy;
mod provider;
mod proxy;
mod quota;
mod record;
mod text;
mod verify;

use std::{path::PathBuf, process::ExitCode};

use clap::Parser;

#[derive(Parser)]
#[command(version, about)]
enum Command {
    /// Check the text of the issue or pull request in a GitHub event
    Check { event: PathBuf },
    /// Print the label with which a maintainer offers an issue to agents
    Label { policy: PathBuf },
    /// Choose the work for an agent, and plan the run
    Plan(Box<gate::Options>),
    /// Hold an API key, read from standard input, and forward the requests of an agent within a budget
    Proxy(proxy::Options),
    /// Name the artifact that tells what a run may use or has used
    Marker(ledger::Marker),
    /// Check the files that an agent left, and save them as a patch
    Pack(pack::Options),
    /// Join the facts of a run in one record
    Record(record::Options),
    /// List the commits of a pull request with the hashes that a record would have
    Subjects(verify::Subjects),
    /// Grade the evidence behind a pull request
    Verify(verify::Options),
    /// Print the people whose agents helped, from the answers of GitHub to queries/board.graphql
    Board { pages: PathBuf },
}

#[tokio::main]
async fn main() -> ExitCode {
    let result = match Command::parse() {
        Command::Check { event } => text::check(&event),
        Command::Label { policy } => {
            policy::Policy::read(&policy).map(|policy| println!("{}", policy.label))
        }
        Command::Plan(options) => gate::run(&options),
        Command::Proxy(options) => proxy::run(options).await,
        Command::Marker(marker) => {
            println!("{marker}");
            Ok(())
        }
        Command::Pack(options) => pack::run(&options),
        Command::Record(options) => record::run(options),
        Command::Subjects(options) => verify::subjects(&options),
        Command::Verify(options) => verify::run(&options),
        Command::Board { pages } => board::board(&pages).map(|text| print!("{text}")),
    };
    if let Err(error) = result {
        eprintln!("syndic: {error:#}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
