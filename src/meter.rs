//! Reads the model and the token use that a provider reports, from a reply or from its events.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::provider::Wire;

/// The most bytes kept while looking for the end of an event or of a reply.
const BUFFER: usize = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Usage {
    /// All input tokens, the cached ones included.
    pub input: u64,
    pub cached: u64,
    /// All output tokens, the reasoning ones included.
    pub output: u64,
    pub reasoning: u64,
}

impl Usage {
    pub fn total(&self) -> u64 {
        self.input.saturating_add(self.output)
    }

    pub fn add(&mut self, other: &Self) {
        self.input = self.input.saturating_add(other.input);
        self.cached = self.cached.saturating_add(other.cached);
        self.output = self.output.saturating_add(other.output);
        self.reasoning = self.reasoning.saturating_add(other.reasoning);
    }
}

pub struct Meter {
    wire: Wire,
    /// The reply is a stream of server-sent events.
    events: bool,
    buffer: Vec<u8>,
    overflow: bool,
    model: Option<String>,
    usage: Map<String, Value>,
    /// The provider sent the totals, not only a running count.
    complete: bool,
}

impl Meter {
    pub fn new(wire: Wire, events: bool) -> Self {
        Self {
            wire,
            events,
            buffer: Vec::new(),
            overflow: false,
            model: None,
            usage: Map::new(),
            complete: false,
        }
    }

    pub fn push(&mut self, bytes: &[u8]) {
        if self.overflow || self.buffer.len().saturating_add(bytes.len()) > BUFFER {
            self.overflow = true;
            self.buffer = Vec::new();
            return;
        }
        // What the buffer holds already has no end of a line, so only the new bytes need a look.
        let mut rest = bytes;
        while self.events
            && let Some(end) = rest.iter().position(|byte| *byte == b'\n')
        {
            let (line, next) = rest.split_at(end + 1);
            self.buffer.extend_from_slice(line);
            let line = std::mem::take(&mut self.buffer);
            self.line(&line);
            rest = next;
        }
        self.buffer.extend_from_slice(rest);
    }

    fn line(&mut self, line: &[u8]) {
        if let Some(data) = line.strip_prefix(b"data:")
            && let Ok(event) = serde_json::from_slice::<Value>(data)
        {
            self.read(&event);
        }
    }

    fn read(&mut self, event: &Value) {
        if let Value::Array(events) = event {
            return events.iter().for_each(|event| self.read(event));
        }
        let kind = event.get("type").and_then(Value::as_str);
        let (source, complete) = match self.wire {
            Wire::Gemini => (event, ended(event)),
            Wire::Messages => match kind {
                Some("message_start") => (event.get("message").unwrap_or(event), false),
                _ => (event, event.get("usage").is_some()),
            },
            Wire::Responses => match kind {
                Some("response.completed" | "response.incomplete" | "response.failed") => {
                    (event.get("response").unwrap_or(event), true)
                }
                _ => (event, event.get("usage").is_some()),
            },
        };
        self.complete |= complete;
        let (model, usage) = match self.wire {
            Wire::Gemini => ("modelVersion", "usageMetadata"),
            _ => ("model", "usage"),
        };
        if let Some(model) = source.get(model).and_then(Value::as_str) {
            self.model = Some(model.chars().take(100).collect());
        }
        if let Some(usage) = source.get(usage).and_then(Value::as_object) {
            self.usage.extend(usage.clone());
        }
    }

    /// The model that answered, and its use if the provider gave the totals.
    pub fn finish(mut self) -> (Option<String>, Option<Usage>) {
        let rest = std::mem::take(&mut self.buffer);
        if self.events {
            self.line(&rest);
        } else if let Ok(reply) = serde_json::from_slice::<Value>(&rest) {
            self.read(&reply);
        }
        let usage = if self.complete && !self.overflow {
            self.usage()
        } else {
            None
        };
        (self.model, usage)
    }

    /// Adds up the counts, unless the main ones are missing.
    fn usage(&self) -> Option<Usage> {
        let field = |names: &[&str]| {
            let mut value = self.usage.get(*names.first()?)?;
            for name in names.iter().skip(1) {
                value = value.get(name)?;
            }
            value.as_u64()
        };
        let sum = |names: &[&str]| {
            names
                .iter()
                .filter_map(|name| field(&[name]))
                .fold(0, u64::saturating_add)
        };
        let main: &[&str] = match self.wire {
            Wire::Gemini => &["promptTokenCount"],
            _ => &["input_tokens", "output_tokens"],
        };
        if main.iter().any(|name| field(&[name]).is_none()) {
            return None;
        }
        Some(match self.wire {
            Wire::Gemini => Usage {
                input: sum(&["promptTokenCount", "toolUsePromptTokenCount"]),
                cached: sum(&["cachedContentTokenCount"]),
                output: sum(&["candidatesTokenCount", "thoughtsTokenCount"]),
                reasoning: sum(&["thoughtsTokenCount"]),
            },
            Wire::Messages => Usage {
                input: sum(&[
                    "input_tokens",
                    "cache_creation_input_tokens",
                    "cache_read_input_tokens",
                ]),
                cached: sum(&["cache_read_input_tokens"]),
                output: sum(&["output_tokens"]),
                reasoning: 0,
            },
            Wire::Responses => Usage {
                input: sum(&["input_tokens"]),
                cached: field(&["input_tokens_details", "cached_tokens"]).unwrap_or(0),
                output: sum(&["output_tokens"]),
                reasoning: field(&["output_tokens_details", "reasoning_tokens"]).unwrap_or(0),
            },
        })
    }
}

/// Whether Gemini says that the reply ends here. Its earlier events have running counts.
fn ended(event: &Value) -> bool {
    let finished = |candidate: &Value| candidate.get("finishReason").is_some_and(Value::is_string);
    let candidates = event.get("candidates").and_then(Value::as_array);
    candidates.is_some_and(|candidates| candidates.iter().any(finished))
        || event.pointer("/promptFeedback/blockReason").is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(wire: Wire, events: bool, reply: &str) -> (Option<String>, Option<Usage>) {
        // One byte at a time, as a network may split a reply anywhere.
        let mut meter = Meter::new(wire, events);
        reply.as_bytes().chunks(1).for_each(|byte| meter.push(byte));
        meter.finish()
    }

    fn usage(input: u64, cached: u64, output: u64, reasoning: u64) -> Option<Usage> {
        Some(Usage {
            input,
            cached,
            output,
            reasoning,
        })
    }

    #[test]
    fn the_totals_of_each_provider_are_read() {
        for (wire, events, reply, model, expected) in [
            (
                Wire::Gemini,
                true,
                concat!(
                    "data: {\"modelVersion\":\"g\",\"usageMetadata\":{\"promptTokenCount\":100,\"thoughtsTokenCount\":1}}\r\n\r\n",
                    "data: {\"modelVersion\":\"g\",\"usageMetadata\":{\"promptTokenCount\":100,\"cachedContentTokenCount\":60,\"candidatesTokenCount\":5,\"thoughtsTokenCount\":7,\"toolUsePromptTokenCount\":2},\"candidates\":[{\"finishReason\":\"STOP\"}]}",
                ),
                "g",
                usage(102, 60, 12, 7),
            ),
            (
                Wire::Gemini,
                false,
                r#"[{"usageMetadata":{"promptTokenCount":3}},{"promptFeedback":{"blockReason":"SAFETY"},"modelVersion":"g","usageMetadata":{"promptTokenCount":3,"candidatesTokenCount":4}}]"#,
                "g",
                usage(3, 0, 4, 0),
            ),
            (
                Wire::Messages,
                true,
                concat!(
                    "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"model\":\"c\",\"usage\":{\"input_tokens\":3,\"cache_creation_input_tokens\":10,\"cache_read_input_tokens\":20,\"output_tokens\":1}}}\n\n",
                    "event: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":40}}\n\n",
                ),
                "c",
                usage(33, 20, 40, 0),
            ),
            (
                Wire::Messages,
                false,
                r#"{"type":"message","model":"c","usage":{"input_tokens":3,"output_tokens":4}}"#,
                "c",
                usage(3, 0, 4, 0),
            ),
            (
                Wire::Responses,
                true,
                concat!(
                    "data: {\"type\":\"response.created\",\"response\":{\"model\":\"o\",\"usage\":null}}\n\n",
                    "data: {\"type\":\"response.completed\",\"response\":{\"model\":\"o\",\"usage\":{\"input_tokens\":9,\"input_tokens_details\":{\"cached_tokens\":4},\"output_tokens\":5,\"output_tokens_details\":{\"reasoning_tokens\":2}}}}\n\n",
                ),
                "o",
                usage(9, 4, 5, 2),
            ),
            (
                Wire::Responses,
                false,
                r#"{"object":"response","model":"o","usage":{"input_tokens":9,"output_tokens":5}}"#,
                "o",
                usage(9, 0, 5, 0),
            ),
        ] {
            assert_eq!(
                read(wire, events, reply),
                (Some(model.into()), expected),
                "{reply}"
            );
        }
    }

    #[test]
    fn a_reply_that_stops_early_has_no_totals() {
        for (wire, events, reply) in [
            (
                Wire::Messages,
                true,
                "data: {\"type\":\"message_start\",\"message\":{\"model\":\"c\",\"usage\":{\"input_tokens\":3,\"output_tokens\":1}}}\n\n",
            ),
            (
                Wire::Responses,
                true,
                "data: {\"type\":\"response.created\",\"response\":{\"model\":\"o\"}}\n\n",
            ),
            (
                Wire::Gemini,
                true,
                "data: {\"candidates\":[{\"index\":0}],\"usageMetadata\":{\"promptTokenCount\":3}}\n\ndata: {\"error\":{}}\n\n",
            ),
            (
                Wire::Gemini,
                true,
                "data: {\"candidates\":[{\"finishReason\":\"STOP\"}]}\n\n",
            ),
            (
                Wire::Responses,
                false,
                "{\"model\":\"o\",\"usage\":{\"input_tokens\":3}}",
            ),
            (Wire::Gemini, true, "data: [DONE]\n\n"),
            (Wire::Gemini, false, "{\"usageMetadata\":"),
        ] {
            assert_eq!(read(wire, events, reply).1, None, "{reply}");
        }
    }

    #[test]
    fn a_reply_without_line_ends_cannot_fill_the_memory() {
        let mut meter = Meter::new(Wire::Gemini, true);
        for _ in 0..40 {
            meter.push(&vec![b'x'; 1024 * 1024]);
        }
        assert!(meter.buffer.is_empty());
        meter.push(b"\ndata: {\"candidates\":[{\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":1}}\n");
        assert_eq!(meter.finish().1, None);
    }
}
