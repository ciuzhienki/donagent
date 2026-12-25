//! The most input tokens that a request can have, since only its reply tells how many it had. A token of text is at least one byte, but mostly about four, so the size alone would stop a run long before its limit. An agent mostly sends its last request again with more at the end, and the reply to that one told its real number.
use std::{
    collections::VecDeque,
    hash::{BuildHasher as _, RandomState},
};

use serde_json::{Map, Value, json};

use crate::provider::Wire;

/// More tokens than the instructions that providers add to a request on their own, such as those for tools.
const OVERHEAD: u64 = 1024;
/// How many requests to compare the next one with, as an agent can have more than one conversation at a time.
const KEPT: usize = 4;
/// The bytes between two parts, and the tokens that providers put there.
const JOINT: u64 = 32;
/// The most bytes of a mark for the cache.
const MARK: usize = 100;

/// A block of the system prompt, or an item of the conversation.
#[derive(Eq, PartialEq)]
struct Part {
    hash: u64,
    size: u64,
}

/// What a request consists of.
pub struct Request {
    size: u64,
    /// The hash of all else, such as the model and the tools. With one setting, a provider can leave out what it counts with another.
    settings: u64,
    system: Vec<Part>,
    talk: Vec<Part>,
    /// Whether a later request that only adds to this one can cost no more than this one and what it adds.
    steady: bool,
}

/// The last requests, with the input tokens that the provider counted for each. An agent cannot know the keys of the hashes, and so cannot make two parts look the same.
#[derive(Default)]
pub struct History {
    keys: RandomState,
    last: VecDeque<(Request, u64)>,
}

impl History {
    /// Reads a request to a route, which stands for all that the provider gets besides the body.
    pub fn read(&self, wire: Wire, route: &str, body: &Map<String, Value>) -> Request {
        let (system, talk) = match wire {
            Wire::Gemini => ("systemInstruction", "contents"),
            Wire::Messages => ("system", "messages"),
            Wire::Responses => ("instructions", "input"),
        };
        let part = |item: &Value| {
            let text = plain(item);
            Part {
                hash: self.keys.hash_one(&text),
                size: text.len() as u64 + JOINT,
            }
        };
        let parts = |place: &str| match body.get(place) {
            Some(Value::Array(items)) => items.iter().map(part).collect(),
            Some(item) => vec![part(item)],
            None => Vec::new(),
        };
        let settings = body
            .iter()
            .filter(|(place, _)| ![system, talk].contains(&place.as_str()));
        let settings: Vec<_> = settings
            .map(|(place, value)| {
                let mut value = value.clone();
                // Codex writes these in another order each time.
                if place == "client_metadata" {
                    value.sort_all_objects();
                }
                (place, value.to_string())
            })
            .collect();
        Request {
            size: json!(body).to_string().len() as u64,
            settings: self.keys.hash_one((route, settings)),
            system: parts(system),
            talk: parts(talk),
            steady: steady(wire, body) && body.get(talk).is_some_and(asks),
        }
    }

    /// The most input tokens that the provider can count for a request.
    pub fn most(&self, request: &Request) -> u64 {
        self.last
            .iter()
            .filter_map(|(before, tokens)| Some(tokens.saturating_add(request.beyond(before)?)))
            .fold(request.size, u64::min)
            .saturating_add(OVERHEAD)
    }

    /// Remembers what the provider counted. Some count nothing, which says nothing.
    pub fn learn(&mut self, request: Request, tokens: u64) {
        if tokens > 0 && request.steady {
            self.last.push_front((request, tokens));
            self.last.truncate(KEPT);
        }
    }
}

impl Request {
    /// The bytes that this request has besides an earlier one, if it only adds to the end of that conversation.
    fn beyond(&self, before: &Self) -> Option<u64> {
        let new = self.talk.strip_prefix(before.talk.as_slice())?;
        // A line of the system prompt can change each time.
        let system = self.system.iter().enumerate();
        let system = system.filter(|(place, part)| before.system.get(*place) != Some(part));
        let parts = new.iter().chain(system.map(|(_, part)| part));
        (self.settings == before.settings).then(|| parts.map(|part| part.size).sum())
    }
}

/// An item without the marks for the cache, which are no text for the model. Agents move them from request to request, and a message that is only a text becomes a list of blocks to have one.
fn plain(item: &Value) -> String {
    let unmark = |block: &mut Value| {
        if let Some(block) = block.as_object_mut()
            && let Some(mark) = block.get("cache_control")
            && mark.to_string().len() <= MARK
        {
            block.remove("cache_control");
        }
    };
    let mut item = item.clone();
    unmark(&mut item);
    if let Some(content) = item.get_mut("content") {
        if content.is_string() {
            *content = json!([{"type": "text", "text": content.take()}]);
        }
        content
            .as_array_mut()
            .into_iter()
            .flatten()
            .for_each(unmark);
    }
    item.to_string()
}

/// Whether a conversation ends with words for the model. Its own thoughts may only count once something follows them.
fn asks(talk: &Value) -> bool {
    let last = talk.as_array().and_then(|items| items.last());
    last.is_some_and(|item| {
        let word = |key| item.get(key).and_then(Value::as_str);
        let kind = word("type").unwrap_or("message");
        // To `agy`, the results of tools are words of the model too.
        let results = item
            .get("parts")
            .and_then(Value::as_array)
            .is_some_and(|parts| {
                let mut parts = parts.iter();
                parts.all(|part| part.get("functionResponse").is_some())
            });
        (kind == "message" || kind.ends_with("_output"))
            && (results || !matches!(word("role"), Some("assistant" | "model")))
    })
}

/// Whether a provider goes on to count what it counted before. Anthropic can leave out results of tools, and shows some tools only once the agent has found them. With OpenAI, a tool that was found is there once more.
fn steady(wire: Wire, body: &Map<String, Value>) -> bool {
    let each = |value: Option<&Value>, test: fn(&Value) -> bool| {
        value
            .and_then(Value::as_array)
            .is_none_or(|items| items.iter().all(test))
    };
    let edits = body
        .get("context_management")
        .and_then(|management| management.get("edits"));
    wire != Wire::Messages
        || each(edits, |edit| {
            let kind = edit.get("type").and_then(Value::as_str);
            kind.is_some_and(|kind| kind.starts_with("clear_thinking"))
        }) && each(body.get("tools"), |tool| {
            tool.get("defer_loading").is_none()
        })
}

#[cfg(test)]
mod tests;
