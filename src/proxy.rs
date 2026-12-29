//! Holds an API key outside the sandbox and forwards the requests of the agent, within its budget, to one provider.
use std::{
    io,
    os::unix::fs::PermissionsExt as _,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use anyhow::{Context as _, Result};
use axum::{
    Router,
    body::{Body, Bytes, to_bytes},
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse as _, Response},
};
use reqwest::redirect::Policy;
use serde_json::{Map, Value, json};
use tokio::{
    net::UnixListener,
    signal::unix::{SignalKind, signal},
    sync::{OwnedSemaphorePermit, Semaphore, mpsc},
};

use crate::{
    gate::Effort,
    input::{self, History},
    key,
    ledger::{Hold, Ledger, Limits, Outcome, Report},
    meter::Meter,
    provider::{self, Provider, Route, Wire},
    quota,
};

const LARGEST_REQUEST: usize = 16 * 1024 * 1024;
const LARGEST_ERROR: usize = 64 * 1024;
/// The output to allow where the request sets no limit of its own.
const USUAL_OUTPUT: u64 = 64_000;
/// The headers of the agent that a provider needs, or that tell it which app asks. Its credentials are not among them.
const FORWARDED: [&str; 4] = ["anthropic-beta", "anthropic-version", "user-agent", "x-app"];

#[derive(clap::Args)]
pub struct Options {
    #[arg(long)]
    provider: Provider,
    /// The model that the agent may use; repeat it for more
    #[arg(long, required = true)]
    model: Vec<String>,
    /// The effort to request on every paid call
    #[arg(long, default_value = "high")]
    effort: Effort,
    /// The Unix socket to listen on
    #[arg(long)]
    socket: PathBuf,
    /// The file for the use of the run
    #[arg(long)]
    ledger: PathBuf,
    /// The most input and output tokens to use in all
    #[arg(long)]
    tokens: u64,
    /// The most requests to send
    #[arg(long)]
    requests: u64,
    /// The minutes after which the container of the agent ends, only to tell the agent
    #[arg(long)]
    minutes: u64,
    /// The percent of each limit of a subscription that the run leaves unused
    #[arg(long, default_value_t = 5)]
    keep: u8,
    /// A test server on this machine, instead of the provider; the ledger marks its use as simulated
    #[arg(long, value_parser = test_server)]
    test_upstream: Option<String>,
}

fn test_server(url: &str) -> Result<String, String> {
    url.strip_prefix("http://127.0.0.1:")
        .and_then(|port| port.parse::<u16>().ok())
        .map(|_| url.to_owned())
        .ok_or_else(|| "use http://127.0.0.1:PORT".into())
}

/// What a paid request holds until its reply is there, which tells how many tokens it had.
struct Paid {
    hold: Hold,
    turn: OwnedSemaphorePermit,
    request: input::Request,
}

struct Proxy {
    provider: Provider,
    base: String,
    models: Vec<String>,
    effort: Effort,
    key: String,
    keep: u8,
    client: reqwest::Client,
    ledger: Mutex<Ledger>,
    history: Mutex<History>,
    /// The paid requests that may run at the same time. With a subscription this is one, as only its reply tells what the plan has left for the next.
    turns: Arc<Semaphore>,
}

/// Reads the key from standard input, which no other process can see, unlike arguments and the environment.
pub async fn run(options: Options) -> Result<()> {
    let key = key::read(io::stdin())?;
    let socket = options.socket.clone();
    let proxy = Arc::new(Proxy::new(options, key)?);
    let listener = UnixListener::bind(&socket).context("cannot listen on the socket")?;
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))?;
    let mut stop = signal(SignalKind::terminate())?;
    let clock = proxy.clone();
    // A command of the agent can take minutes without a request.
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            clock.ledger().tell().ok();
        }
    });
    tokio::select! {
        result = axum::serve(listener, proxy.clone().app()) => result?,
        _ = stop.recv() => {}
    }
    // The agent is gone by now, but the provider may still send the totals of its last replies.
    for _ in 0..100 {
        if proxy.ledger().idle() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Ok(())
}

impl Proxy {
    fn new(options: Options, key: String) -> Result<Self> {
        let base = options.provider.base();
        let simulated = options.test_upstream.is_some();
        let host = base
            .trim_start_matches("https://")
            .split('/')
            .next()
            .unwrap_or(base);
        let report = Report {
            provider: options.provider,
            host: host.to_owned(),
            simulated,
            sent_effort: Some(options.effort),
            limits: Limits {
                tokens: options.tokens,
                requests: options.requests,
            },
            tokens: 0,
            requests: 0,
            refused: 0,
            failed: 0,
            unmetered: 0,
            models: Vec::new(),
        };
        let client = reqwest::Client::builder()
            .https_only(!simulated)
            .no_proxy()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(600))
            .build()?;
        let turns = match options.provider {
            Provider::Subscription => 1,
            _ => Semaphore::MAX_PERMITS,
        };
        Ok(Self {
            provider: options.provider,
            base: options.test_upstream.unwrap_or_else(|| base.to_owned()),
            models: options.model,
            effort: options.effort,
            key,
            keep: options.keep,
            client,
            // The agent sees the directory of the socket, but cannot write there.
            ledger: Mutex::new(Ledger::create(
                &options.ledger,
                &options.socket.with_file_name("left"),
                options.minutes,
                report,
            )?),
            history: Mutex::default(),
            turns: Arc::new(Semaphore::new(turns)),
        })
    }

    fn app(self: Arc<Self>) -> Router {
        Router::new().fallback(answer).with_state(self)
    }

    fn ledger(&self) -> MutexGuard<'_, Ledger> {
        self.ledger.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn history(&self) -> MutexGuard<'_, History> {
        self.history.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn settle(&self, paid: Paid, model: &str, outcome: Outcome) {
        if let Outcome::Used { usage, .. } = &outcome {
            self.history().learn(paid.request, usage.input);
        }
        if let Err(error) = self.ledger().settle(paid.hold, model, outcome) {
            eprintln!("{error:#}");
        }
        drop(paid.turn);
    }

    /// Finds the model of the run that a request means. Agents call some models by a name that says they are a preview.
    fn known(&self, model: &str) -> Option<&String> {
        let name = model.strip_suffix("-preview").unwrap_or(model);
        self.models
            .iter()
            .find(|known| *known == model || *known == name)
    }

    /// Reads a request, or says why the key may not pay for it. Returns the model, the tokens that images may add, and the body.
    async fn check(
        &self,
        route: &Route,
        body: Body,
    ) -> Result<(String, u64, Map<String, Value>), String> {
        let bytes = to_bytes(body, LARGEST_REQUEST)
            .await
            .map_err(|_| "the request is too large or incomplete")?;
        let body = serde_json::from_slice::<Map<String, Value>>(&bytes)
            .map_err(|_| "the request is not a JSON object")?;
        let model = route
            .model
            .as_deref()
            .or_else(|| body.get("model").and_then(Value::as_str))
            .ok_or("the request names no model")?;
        let Some(model) = self.known(model).cloned() else {
            return Err(format!("this run may only use {}", self.models.join(", ")));
        };
        let images = provider::admit(route.wire, &body)?;
        Ok((model, images, body))
    }

    async fn forward(self: &Arc<Self>, route: Route, request: Request) -> Result<Response, String> {
        let (parts, body) = request.into_parts();
        let (model, images, mut body) = self.check(&route, body).await?;
        let paid = if route.free {
            self.ledger().count()?;
            None
        } else {
            provider::apply_effort(route.wire, &mut body, self.effort)?;
            let wanted = provider::output(route.wire, &body).unwrap_or(USUAL_OUTPUT);
            if route.wire == Wire::Responses {
                body.insert("store".into(), false.into());
            }
            let turn = self.turns.clone().acquire_owned().await;
            let turn = turn.map_err(|_| "the proxy stops")?;
            let headers = FORWARDED.map(|name| parts.headers.get(name));
            let target = format!("{model} {} {headers:?}", route.target);
            let request = self.history().read(route.wire, &target, &body);
            let input = self.history().most(&request).saturating_add(images);
            let hold = self.ledger().reserve(input, wanted)?;
            provider::cap(route.wire, &mut body, hold.output);
            Some(Paid {
                hold,
                turn,
                request,
            })
        };
        let sent = self
            .client
            .post(format!("{}{}", self.base, route.target))
            .headers(self.headers(&parts.headers))
            .body(json!(body).to_string());
        // On its own, so that a paid request ends and is counted even if the agent leaves.
        let proxy = self.clone();
        tokio::spawn(async move { proxy.exchange(route.wire, sent, paid, model).await })
            .await
            .map_err(|_| "the proxy failed".to_owned())
    }

    async fn exchange(
        self: Arc<Self>,
        wire: Wire,
        request: reqwest::RequestBuilder,
        paid: Option<Paid>,
        model: String,
    ) -> Response {
        let sent = request.send().await;
        let reply = match sent {
            Ok(reply) if reply.status().is_success() => {
                if paid.is_some() && self.provider == Provider::Subscription {
                    self.watch(reply.headers());
                }
                reply
            }
            Ok(reply) => {
                let failure = self.failure(wire, reply).await;
                if let Some(paid) = paid {
                    self.settle(paid, &model, Outcome::Failed);
                }
                return failure;
            }
            Err(error) => {
                if let Some(paid) = paid {
                    // Without a connection there was nothing to pay for. Otherwise nobody knows.
                    let outcome = if error.is_connect() {
                        Outcome::Failed
                    } else {
                        Outcome::Unmetered
                    };
                    self.settle(paid, &model, outcome);
                }
                let (_, body) = provider::refusal(wire, "the provider did not answer");
                return respond(StatusCode::BAD_GATEWAY, body.to_string());
            }
        };
        self.relay(wire, reply, paid, model)
    }

    fn headers(&self, received: &HeaderMap) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for name in FORWARDED {
            if let Some(value) = received.get(name) {
                headers.insert(name, value.clone());
            }
        }
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        // Compressed totals could not be read.
        headers.insert(
            header::ACCEPT_ENCODING,
            HeaderValue::from_static("identity"),
        );
        let (name, prefix) = self.provider.credential();
        if let Ok(mut value) = HeaderValue::from_str(&format!("{prefix}{}", self.key)) {
            value.set_sensitive(true);
            headers.insert(name, value);
        }
        headers
    }

    /// Lets no request follow one that brought a plan to its mark.
    fn watch(&self, headers: &HeaderMap) {
        if let Some(reason) = quota::spent(headers, self.keep) {
            eprintln!("{reason}");
            self.ledger().close(reason);
        }
    }

    /// Passes an error on without anything about the key and its account.
    async fn failure(&self, wire: Wire, mut reply: reqwest::Response) -> Response {
        let status = reply.status();
        let spent = quota::refused(reply.headers());
        let retry = reply.headers().get(header::RETRY_AFTER).cloned();
        let mut text = Vec::new();
        while let Ok(Some(bytes)) = reply.chunk().await {
            text.extend_from_slice(&bytes);
            if text.len() > LARGEST_ERROR {
                break;
            }
        }
        let text = String::from_utf8_lossy(&text).replace(&self.key, "[key]");
        let text = key::nameless(&text);
        let message = if spent {
            let message = "the plan allows no more requests for now".to_owned();
            self.ledger().close(message.clone());
            eprintln!("{message}");
            Some(message)
        } else if matches!(
            status,
            StatusCode::UNAUTHORIZED | StatusCode::PAYMENT_REQUIRED | StatusCode::FORBIDDEN
        ) {
            let message = format!("the provider refused the key or its account ({status})");
            // Only the person needs the rest.
            let more = key::refused(self.provider, &self.key, &text);
            eprintln!("{message}\n{more}");
            Some(message)
        } else {
            eprintln!("the provider answered {status}");
            None
        };
        if let Some(message) = message {
            let (status, body) = provider::refusal(wire, &message);
            return respond(status, body.to_string());
        }
        let mut response = respond(status, text);
        if let Some(retry) = retry {
            response.headers_mut().insert(header::RETRY_AFTER, retry);
        }
        response
    }

    /// Streams a reply while reading its totals. It is read to the end even if the agent leaves, as it is paid for.
    fn relay(
        self: &Arc<Self>,
        wire: Wire,
        mut reply: reqwest::Response,
        paid: Option<Paid>,
        model: String,
    ) -> Response {
        let kind = reply.headers().get(header::CONTENT_TYPE).cloned();
        let events = kind
            .as_ref()
            .is_some_and(|kind| kind.as_bytes().starts_with(b"text/event-stream"));
        let status = reply.status();
        let (sender, receiver) = mpsc::channel::<io::Result<Bytes>>(16);
        let proxy = self.clone();
        tokio::spawn(async move {
            let mut meter = Meter::new(wire, events);
            let failure = loop {
                match reply.chunk().await {
                    Ok(Some(bytes)) => {
                        meter.push(&bytes);
                        sender.send(Ok(bytes)).await.ok();
                    }
                    Ok(None) => break None,
                    Err(_) => break Some(io::Error::other("the provider stopped early")),
                }
            };
            // The agent sees the end of the reply after this, so its next request finds the budget up to date.
            if let Some(paid) = paid {
                let outcome = match meter.finish() {
                    (served, Some(usage)) if failure.is_none() => Outcome::Used {
                        served: served.unwrap_or_else(|| "unknown".into()),
                        usage,
                    },
                    _ => Outcome::Unmetered,
                };
                proxy.settle(paid, &model, outcome);
            }
            if let Some(failure) = failure {
                sender.send(Err(failure)).await.ok();
            }
        });
        let stream = futures_util::stream::unfold(receiver, |mut receiver| async move {
            receiver.recv().await.map(|item| (item, receiver))
        });
        let mut response = Response::new(Body::from_stream(stream));
        *response.status_mut() = status;
        if let Some(kind) = kind {
            response.headers_mut().insert(header::CONTENT_TYPE, kind);
        }
        response
    }
}

fn respond(status: StatusCode, body: String) -> Response {
    let kind = [(header::CONTENT_TYPE, "application/json")];
    (status, kind, body).into_response()
}

async fn answer(State(proxy): State<Arc<Proxy>>, request: Request) -> Response {
    let route = proxy.provider.route(request.method(), request.uri());
    let (wire, message) = match route {
        Some(route) => {
            let wire = route.wire;
            match proxy.forward(route, request).await {
                Ok(response) => return response,
                Err(message) => (wire, message),
            }
        }
        None => (Wire::Messages, "this address is not allowed".to_owned()),
    };
    eprintln!("refused: {message}");
    if let Err(error) = proxy.ledger().refuse() {
        eprintln!("{error:#}");
    }
    let (status, body) = provider::refusal(wire, &message);
    respond(status, body.to_string())
}
