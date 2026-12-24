//! The most input tokens that a request can have, since only its reply tells how many it had. A token of text is at least one byte, but mostly about four, so the size alone would stop a run long before its limit. An agent repeats what it sent before, and the replies to that told the real number.
use std::{
    collections::{HashMap, VecDeque},
    hash::{BuildHasher as _, RandomState},
};

use serde_json::{Map, Value};

use crate::provider::Wire;

/// More tokens than the instructions that providers add to a request on their own, such as those for tools.
const OVERHEAD: u64 = 1024;
/// How many requests to compare the next one with, as an agent can have more than one conversation at a time.
const KEPT: usize = 4;
/// The most bytes of a mark for the cache.
const MARK: usize = 100;

/// A part of a request, such as a block of a message, that later requests repeat as a whole.
struct Part {
    size: u64,
    times: u64,
}

/// What a request consists of.
pub struct Request {
    model: String,
    size: u64,
    /// The parts by their hash, unless the provider may count one of them in this request and not in another.
    parts: Option<HashMap<u64, Part>>,
}

/// The last requests, with the input tokens that the provider counted for each. An agent cannot know the keys of the hashes, and so cannot make two parts look the same.
#[derive(Default)]
pub struct History {
    keys: RandomState,
    last: VecDeque<(Request, u64)>,
}

impl History {
    pub fn read(&self, wire: Wire, model: &str, body: &Map<String, Value>) -> Request {
        let mut parts = steady(wire, body).then(HashMap::new);
        if let Some(parts) = &mut parts {
            for (place, value) in body {
                match value {
                    Value::Array(items) => {
                        for item in items {
                            self.split(parts, place, item);
                        }
                    }
                    item => self.split(parts, place, item),
                }
            }
        }
        Request {
            model: model.to_owned(),
            size: size(body),
            parts,
        }
    }

    /// Adds the blocks of a message one by one, and any other item as a whole. A block only counts as the same with the same role.
    fn split(&self, parts: &mut HashMap<u64, Part>, place: &str, item: &Value) {
        let mut add = |head: &str, value: &Value| {
            let hash = self.keys.hash_one((place, head, unmarked(value)));
            let size = size(value);
            let new = Part { size, times: 0 };
            parts.entry(hash).or_insert(new).times += 1;
        };
        let mut head = item.clone();
        let blocks = head.as_object_mut().and_then(|item| {
            let name = ["content", "parts"]
                .into_iter()
                .find(|name| item.get(*name).is_some_and(Value::is_array))?;
            item.remove(name)
        });
        add("", &head);
        for block in blocks.iter().filter_map(Value::as_array).flatten() {
            add(&head.to_string(), block);
        }
    }

    /// The most input tokens that the provider can count for a request.
    pub fn most(&self, request: &Request) -> u64 {
        self.last
            .iter()
            .filter(|(before, _)| before.model == request.model)
            .filter_map(|(before, tokens)| Some(tokens.saturating_add(request.beyond(before)?)))
            .fold(request.size, u64::min)
            .saturating_add(OVERHEAD)
    }

    /// Remembers what the provider counted. Some count nothing, which says nothing.
    pub fn learn(&mut self, request: Request, tokens: u64) {
        if tokens > 0 && request.parts.is_some() {
            self.last.push_front((request, tokens));
            self.last.truncate(KEPT);
        }
    }
}

impl Request {
    /// The bytes of what an earlier request did not have.
    fn beyond(&self, before: &Self) -> Option<u64> {
        let (now, before) = (self.parts.as_ref()?, before.parts.as_ref()?);
        let new = now.iter().map(|(hash, part)| {
            let known = before.get(hash).map_or(0, |part| part.times);
            part.size * part.times.saturating_sub(known)
        });
        Some(new.sum())
    }
}

/// The bytes of a value in JSON, with the comma or the name in front of it.
fn size(value: &impl serde::Serialize) -> u64 {
    serde_json::to_string(value).map_or(u64::MAX, |text| text.len() as u64 + 32)
}

/// The text of a block without its mark for the cache, which is no text for the model, and which agents move from request to request.
fn unmarked(block: &Value) -> String {
    let marked = block
        .get("cache_control")
        .is_some_and(|mark| mark.to_string().len() <= MARK);
    let mut block = block.clone();
    if marked && let Some(block) = block.as_object_mut() {
        block.remove("cache_control");
    }
    block.to_string()
}

/// Whether a provider counts what is in a request the same way each time. Anthropic does not if it leaves out results of tools, or shows a tool only once the agent has found it. With OpenAI, a tool that was found is there once more.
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
mod tests {
    use serde_json::json;

    use super::*;

    fn read(history: &History, wire: Wire, body: &Value) -> Request {
        history.read(wire, "m", body.as_object().unwrap())
    }

    /// The most tokens of a request after another one for which the provider counted ten.
    fn after(wire: Wire, first: &Value, second: &Value) -> u64 {
        let mut history = History::default();
        let request = read(&history, wire, first);
        history.learn(request, 10);
        history.most(&read(&history, wire, second)) - OVERHEAD
    }

    #[test]
    fn what_was_there_before_costs_what_it_did() {
        let text = "x".repeat(5000);
        for (wire, first, second) in [
            (
                Wire::Messages,
                json!({
                    "system": [{"type": "text", "text": text}], "tools": [{"name": "Bash", "description": text}],
                    "context_management": {"edits": [{"type": "clear_thinking_20251015", "keep": "all"}]},
                    "messages": [{"role": "user", "content": [
                        {"type": "text", "text": text},
                        {"type": "text", "text": text, "cache_control": {"type": "ephemeral"}},
                    ]}],
                }),
                json!({
                    "system": [{"type": "text", "text": text}], "tools": [{"name": "Bash", "description": text}],
                    "context_management": {"edits": [{"type": "clear_thinking_20251015", "keep": "all"}]},
                    "messages": [
                        {"role": "user", "content": [{"type": "text", "text": text}, {"type": "text", "text": text}]},
                        {"role": "assistant", "content": [{"type": "tool_use", "id": "1", "name": "Bash", "input": {}}]},
                        {"role": "user", "content": [
                            {"type": "tool_result", "tool_use_id": "1", "content": "ok", "cache_control": {"type": "ephemeral"}},
                        ]},
                    ],
                }),
            ),
            (
                Wire::Responses,
                json!({
                    "instructions": text, "tools": [{"type": "function", "name": "wait", "defer_loading": true}],
                    "input": [{"type": "message", "role": "user", "content": [{"type": "input_text", "text": text}]}],
                }),
                json!({
                    "instructions": text, "tools": [{"type": "function", "name": "wait", "defer_loading": true}],
                    "input": [
                        {"type": "message", "role": "user", "content": [{"type": "input_text", "text": text}]},
                        {"type": "function_call", "call_id": "1", "name": "wait", "arguments": "{}"},
                        {"type": "function_call_output", "call_id": "1", "output": "ok"},
                    ],
                }),
            ),
            (
                Wire::Gemini,
                json!({
                    "systemInstruction": {"parts": [{"text": text}]},
                    "contents": [{"role": "user", "parts": [{"text": text}]}],
                }),
                json!({
                    "systemInstruction": {"parts": [{"text": text}]},
                    "contents": [
                        {"role": "user", "parts": [{"text": text}]},
                        {"role": "model", "parts": [{"functionCall": {"name": "wait"}}]},
                        {"role": "user", "parts": [{"functionResponse": {"name": "wait", "response": {}}}]},
                    ],
                }),
            ),
        ] {
            assert_eq!(after(wire, &first, &first), 10);
            let most = after(wire, &first, &second);
            assert!((100..700).contains(&most), "{wire:?} {most}");
            // Without anything to compare it with, only the size is sure.
            let history = History::default();
            assert!(history.most(&read(&history, wire, &second)) > 10_000);
        }
    }

    #[test]
    fn what_could_count_for_more_counts_with_its_size() {
        let text = "x".repeat(5000);
        let block =
            |kind: &str| json!([{"role": "user", "content": [{"type": kind, "text": text}]}]);
        let messages = block("text");
        let first = json!({"messages": messages});
        for (what, second) in [
            (
                "another role",
                json!({"messages": [{"role": "assistant", "content": [{"type": "text", "text": text}]}]}),
            ),
            ("another type", json!({"messages": block("thinking")})),
            (
                "another place",
                json!({"system": [{"type": "text", "text": text}]}),
            ),
            (
                "a mark that is none",
                json!({"messages": [{"role": "user", "content": [{"type": "text", "text": "", "cache_control": text}]}]}),
            ),
        ] {
            assert!(after(Wire::Messages, &first, &second) > 5000, "{what}");
        }
        let twice = json!({"messages": [messages[0], messages[0]]});
        let most = after(Wire::Messages, &first, &twice);
        assert!((5000..6000).contains(&most), "{most}");

        // Anthropic may have left a part of these out the first time.
        for field in [
            json!({"context_management": {"edits": [{"type": "clear_tool_uses_20250919"}]}}),
            json!({"tools": [{"name": "Bash"}, {"name": "Read", "defer_loading": true}]}),
        ] {
            let mut body = first.clone();
            body.as_object_mut()
                .unwrap()
                .extend(field.as_object().unwrap().clone());
            assert!(after(Wire::Messages, &body, &body) > 5000, "{field}");
        }
    }

    #[test]
    fn only_the_last_requests_of_the_same_model_count() {
        let mut history = History::default();
        let body =
            |text: &str| json!({"input": [{"type": "message", "content": text.repeat(5000)}]});
        let most = |history: &History, model: &str, body: &Value| {
            history.most(&history.read(Wire::Responses, model, body.as_object().unwrap()))
                - OVERHEAD
        };
        let texts = ["a", "b", "c", "d", "e"].map(body);
        for (text, tokens) in texts.iter().zip([1000, 0, 30, 40, 50]) {
            let request = read(&history, Wire::Responses, text);
            history.learn(request, tokens);
        }
        let [a, b, c, _, e] = &texts;
        assert_eq!(most(&history, "m", a), 1000);
        // A provider that counts nothing does not make a request free.
        assert!(most(&history, "m", b) > 5000 && most(&history, "other", c) > 5000);
        assert_eq!((most(&history, "m", c), most(&history, "m", e)), (30, 50));
        let request = read(&history, Wire::Responses, b);
        history.learn(request, 20);
        assert!(most(&history, "m", a) > 5000);

        // A short request after a long one costs no more than its size.
        let short = json!({"input": "hello"});
        assert!(
            most(&history, "m", &short) < 60,
            "{}",
            most(&history, "m", &short)
        );
    }
}
