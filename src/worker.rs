use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    process::Stdio,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use chrono::Utc;
use clap::{Args, Subcommand};
use reqwest::{Client, RequestBuilder, StatusCode, Url};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
};

use crate::{
    github::{bounded, client},
    protocol::{Answer, Claim, Grant, Job, Kind, Receipt, Report},
};

#[derive(Args)]
pub struct Options {
    #[arg(long, default_value = "http://127.0.0.1:8787")]
    server: String,
    #[command(subcommand)]
    action: Operation,
}

#[derive(Args)]
struct Filter {
    #[arg(long)]
    repo: Option<String>,
    #[arg(long, value_enum)]
    kind: Option<Kind>,
}

#[derive(Subcommand)]
enum Operation {
    /// Show the projects and remaining claim budget of this worker.
    Me,
    /// Cap new claims per UTC day across all projects. Zero pauses new work.
    Budget { daily_claims: u32 },
    /// Inspect a case you participate in.
    Status { case_id: i64 },
    /// Print a job and store its private receipt separately.
    Claim {
        #[command(flatten)]
        filter: Filter,
        #[arg(long)]
        receipt: PathBuf,
    },
    /// Read one answer from standard input.
    Submit {
        #[arg(long)]
        receipt: PathBuf,
    },
    /// Return the task to the queue without submitting an answer.
    Release {
        #[arg(long)]
        receipt: PathBuf,
    },
    /// Run one trusted local handler with JSON on standard input and output.
    Once(Invocation),
    /// Poll for a bounded window, stopping after at most the requested number of jobs.
    Contribute {
        #[arg(long,value_parser=clap::value_parser!(u16).range(1..=1000))]
        jobs: u16,
        #[arg(long,value_parser=clap::value_parser!(u64).range(1..=1440))]
        minutes: u64,
        #[command(flatten)]
        invocation: Invocation,
    },
}

#[derive(Args)]
struct Invocation {
    #[arg(long, required_unless_present = "all_projects")]
    repo: Option<String>,
    /// Accept work across the entire configured membership of this credential.
    #[arg(long, conflicts_with = "repo")]
    all_projects: bool,
    #[arg(long = "kind", required = true, value_enum, value_delimiter = ',')]
    kinds: Vec<Kind>,
    #[arg(long,default_value_t=120,value_parser=clap::value_parser!(u64).range(1..=3600))]
    timeout: u64,
    #[arg(required=true,last=true,num_args=1..)]
    handler: Vec<OsString>,
}

struct WorkerClient {
    base: Url,
    token: String,
    client: Client,
}

impl WorkerClient {
    fn new(server: &str, token: String) -> Result<Self> {
        let base = Url::parse(server).map_err(|_| anyhow::anyhow!("Invalid coordinator URL"))?;
        let local = matches!(base.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"));
        ensure!(
            base.host_str().is_some()
                && (base.scheme() == "https" || local && base.scheme() == "http")
                && base.username().is_empty()
                && base.password().is_none()
                && base.path() == "/"
                && base.query().is_none()
                && base.fragment().is_none(),
            "Use an HTTPS origin or a loopback HTTP origin"
        );
        ensure!(
            token.len() >= 32 && token.bytes().all(|b| b.is_ascii_graphic()),
            "Invalid SYNDIC_TOKEN"
        );
        Ok(Self {
            base,
            token,
            client: client()?,
        })
    }

    fn request(&self, path: &str) -> Result<RequestBuilder> {
        let url = self.base.join(&format!("v1/{path}"))?;
        let request = if path == "me" || path.starts_with("cases/") {
            self.client.get(url)
        } else {
            self.client.post(url)
        };
        Ok(request.bearer_auth(&self.token))
    }

    async fn claim(&self, req: &Claim) -> Result<Option<Grant>> {
        let reply = self.request("claim")?.json(req).send().await?;
        if reply.status() == StatusCode::NO_CONTENT {
            return Ok(None);
        }
        let grant: Grant = bounded(reply, 256 * 1024).await?;
        ensure!(
            grant.receipt.kind == grant.job.kind
                && (req.kinds.is_empty() || req.kinds.contains(&grant.job.kind))
                && req
                    .repo
                    .as_ref()
                    .is_none_or(|r| r == &grant.job.subject.repo),
            "Unexpected task from coordinator"
        );
        Ok(Some(grant))
    }

    async fn perform(&self, invocation: &Invocation) -> Result<Option<Value>> {
        let request = Claim {
            repo: invocation.repo.clone(),
            kinds: invocation.kinds.clone(),
        };
        let Some(grant) = self.claim(&request).await? else {
            return Ok(None);
        };
        let remaining = grant
            .expires_at
            .saturating_sub(Utc::now().timestamp())
            .saturating_sub(2);
        let seconds = invocation
            .timeout
            .min(u64::try_from(remaining).unwrap_or(0));
        if seconds == 0 {
            self.release(&grant.receipt).await?;
            bail!("Insufficient lease time");
        }
        let result = tokio::time::timeout(
            Duration::from_secs(seconds),
            invoke(&invocation.handler, &grant.job),
        )
        .await;
        match result.context("Local handler timed out").and_then(|r| r) {
            Ok(answer) => self.submit(grant.receipt, answer).await.map(Some),
            Err(error) => {
                self.release(&grant.receipt).await?;
                Err(error)
            }
        }
    }

    async fn submit(&self, receipt: Receipt, answer: Answer) -> Result<Value> {
        answer.validate()?;
        let res = self
            .request("submit")?
            .json(&Report { receipt, answer })
            .send()
            .await?;
        bounded(res, 65536).await
    }

    async fn release(&self, receipt: &Receipt) -> Result<Value> {
        bounded(self.request("release")?.json(receipt).send().await?, 65536).await
    }
}

fn write_receipt(path: &PathBuf, receipt: &Receipt) -> Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(&serde_json::to_vec(receipt)?)?;
    file.sync_all()?;
    Ok(())
}

async fn invoke(handler: &[OsString], job: &Job) -> Result<Answer> {
    let (exe, args) = handler.split_first().context("Missing local handler")?;
    let mut command = Command::new(exe);
    command.args(args).env_clear();
    if let Some(path) = std::env::var_os("PATH") {
        command.env("PATH", path);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let mut stdin = child.stdin.take().context("Missing handler input")?;
    let mut stdout = child
        .stdout
        .take()
        .context("Missing handler output")?
        .take(128 * 1024 + 1);
    let mut bytes = Vec::new();
    let input = serde_json::to_vec(job)?;
    let write = async move {
        stdin.write_all(&input).await?;
        stdin.shutdown().await
    };
    tokio::try_join!(write, stdout.read_to_end(&mut bytes))?;
    ensure!(bytes.len() <= 128 * 1024, "Handler response too large");
    ensure!(child.wait().await?.success(), "Local handler failed");
    let answer: Answer = serde_json::from_slice(&bytes).context("Invalid handler response")?;
    answer.validate()?;
    Ok(answer)
}

pub async fn run(options: Options) -> Result<Value> {
    let api = WorkerClient::new(
        &options.server,
        std::env::var("SYNDIC_TOKEN").context("Set SYNDIC_TOKEN")?,
    )?;
    let empty = || Ok(json!({"status":"idle"}));
    match options.action {
        Operation::Budget { daily_claims } => {
            let body = crate::protocol::Budget { daily_claims };
            bounded(api.request("budget")?.json(&body).send().await?, 65536).await
        }
        Operation::Me => bounded(api.request("me")?.send().await?, 65536).await,
        Operation::Status { case_id } => {
            bounded(
                api.request(&format!("cases/{case_id}"))?.send().await?,
                512 * 1024,
            )
            .await
        }
        Operation::Claim { filter, receipt } => {
            ensure!(!receipt.try_exists()?, "Choose a new receipt file");
            let Some(grant) = api
                .claim(&Claim {
                    repo: filter.repo,
                    kinds: filter.kind.into_iter().collect(),
                })
                .await?
            else {
                return empty();
            };
            if let Err(error) = write_receipt(&receipt, &grant.receipt) {
                api.release(&grant.receipt).await?;
                return Err(error);
            }
            Ok(
                json!({"job":grant.job,"case_id":grant.receipt.case_id,"expires_at":grant.expires_at}),
            )
        }
        Operation::Submit { receipt } => {
            api.submit(
                serde_json::from_slice(&fs::read(receipt)?)?,
                crate::stdin_json()?,
            )
            .await
        }
        Operation::Release { receipt } => {
            api.release(&serde_json::from_slice(&fs::read(receipt)?)?)
                .await
        }
        Operation::Once(invocation) => match api.perform(&invocation).await? {
            Some(result) => Ok(result),
            None => empty(),
        },
        Operation::Contribute {
            jobs,
            minutes,
            invocation,
        } => {
            let end = tokio::time::Instant::now() + Duration::from_secs(minutes * 60);
            let mut submitted = 0;
            while submitted < jobs && tokio::time::Instant::now() < end {
                if api.perform(&invocation).await?.is_some() {
                    submitted += 1;
                    crate::log(
                        "I",
                        "contribute",
                        &format!("submitted {submitted} of {jobs}"),
                    );
                } else {
                    let wake = tokio::time::Instant::now() + Duration::from_secs(30);
                    tokio::time::sleep_until(wake.min(end)).await;
                }
            }
            Ok(json!({"status":"finished","submitted":submitted}))
        }
    }
}
