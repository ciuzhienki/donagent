#![forbid(unsafe_code)]

mod auth;
mod case;
mod config;
mod demo;
mod diff;
mod github;
mod handlers;
mod intake;
mod manager;
mod protocol;
mod server;
mod store;
mod worker;

#[cfg(test)]
mod tests;

use std::{
    fs,
    io::{self, Read},
    net::SocketAddr,
    path::PathBuf,
    sync::Arc,
};

use anyhow::{Result, ensure};
use chrono::{SecondsFormat, Utc};
use clap::{Parser, Subcommand};
use serde::de::DeserializeOwned;
use serde_json::json;
use tokio::net::TcpListener;

use crate::{auth::Credentials, config::Config, store::Hub};

#[derive(Parser)]
#[command(version, about)]
struct Options {
    #[command(subcommand)]
    action: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Exercise both example repositories with temporary data and no network access.
    Demo,
    /// Check a policy file without loading credentials.
    Validate {
        #[arg(long, default_value = "examples/syndic.toml")]
        config: PathBuf,
    },
    /// Generate a new random credential for one identity.
    Token,
    /// Validate an issue or pull request event file.
    Check { event: PathBuf },
    /// Listen for signed GitHub events and volunteer requests.
    Serve {
        #[arg(long)]
        config: PathBuf,
        #[arg(long, default_value = "syndic.sqlite3")]
        db: PathBuf,
        #[arg(long, default_value = "127.0.0.1:8787")]
        listen: SocketAddr,
        /// Allow writes only for projects with a merge credential and explicit file list.
        #[arg(long)]
        enable_merge: bool,
    },
    /// Read the local database. Omit the case number for a summary.
    Inspect {
        #[arg(long, default_value = "syndic.sqlite3")]
        db: PathBuf,
        #[arg(long)]
        case: Option<i64>,
    },
    /// Participate using the SYNDIC_TOKEN environment variable.
    Worker(worker::Options),
    /// Local handler for planning and deciding from structured evidence.
    Manage(manager::Policy),
    /// Local handler for issue proposals via a locally installed Ollama model.
    Suggest {
        #[arg(long)]
        model: String,
    },
    /// Review a small documentation diff with a locally installed Ollama model.
    Review {
        #[arg(long)]
        model: String,
    },
    /// Local handler for public GitHub document patches. Runs no repository code.
    CheckDocs,
}

pub fn log(level: &str, operation: &str, outcome: &str) {
    let setting = std::env::var("LOG_LEVEL").unwrap_or_default();
    if setting == "off" || (level == "I" && matches!(setting.as_str(), "warn" | "error")) {
        return;
    }
    eprintln!(
        "{} {level} {operation}: {outcome}",
        Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
    );
}

fn stdin_json<T: DeserializeOwned>() -> Result<T> {
    let mut data = vec![];
    io::stdin().take(262145).read_to_end(&mut data)?;
    ensure!(data.len() <= 262144, "Input too large");
    Ok(serde_json::from_slice(&data)?)
}

async fn run(command: Command) -> Result<()> {
    let value = match command {
        Command::Demo => demo::run()?,
        Command::Validate { config } => {
            let cfg = Config::parse(&fs::read_to_string(config)?)?;
            json!({"projects":cfg.projects.len(),"workers":cfg.workers.len()})
        }
        Command::Token => {
            println!("{}", auth::secret()?);
            return Ok(());
        }
        Command::Check { event } => {
            syndic_check::check_file(&event)?;
            json!({"status":"passed"})
        }
        Command::Serve {
            config,
            db,
            listen,
            enable_merge,
        } => {
            let cfg = Config::parse(&fs::read_to_string(config)?)?;
            let credentials = Credentials::load(&cfg, enable_merge, |key| std::env::var(key).ok())?;
            let hub = Arc::new(Hub::open(&db, cfg, credentials)?);
            let listener = TcpListener::bind(listen).await?;
            log(
                "I",
                "serve",
                &format!(
                    "listening on {} (merge enabled={enable_merge})",
                    listener.local_addr()?
                ),
            );
            return server::serve(hub, listener).await;
        }
        Command::Inspect { db, case } => store::inspect(&db, case)?,
        Command::Worker(options) => worker::run(options).await?,
        Command::Manage(policy) => json!(policy.handle(stdin_json()?)?),
        Command::Suggest { model } => json!(handlers::suggest(stdin_json()?, &model).await?),
        Command::Review { model } => json!(handlers::review(stdin_json()?, &model).await?),
        Command::CheckDocs => json!(handlers::check_docs(stdin_json()?).await?),
    };
    println!("{}", serde_json::to_string_pretty(&value)?);
    Ok(())
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    if let Err(error) = run(Options::parse().action).await {
        log("E", "syndic", &format!("{error:#}"));
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    }
}
