//! The approved plan controls the effort on each paid request.
use serde_json::{Map, Value, json};

use super::Wire;
use crate::gate::Effort;

fn object<'a>(
    body: &'a mut Map<String, Value>,
    key: &str,
) -> Result<&'a mut Map<String, Value>, String> {
    body.entry(key)
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| format!("expected an object for {key}"))
}

/// Fill an omitted setting and reject a conflicting one. A numeric budget has no equivalent on the project's scale.
pub fn apply(wire: Wire, body: &mut Map<String, Value>, effort: Effort) -> Result<(), String> {
    let name = effort.name();
    let (config, field, value) = match wire {
        Wire::Messages => {
            if let Some(thinking) = body.get("thinking")
                && (thinking.get("type").and_then(Value::as_str) != Some("adaptive")
                    || thinking.get("budget_tokens").is_some())
            {
                return Err("the thinking settings conflict with the planned effort".into());
            }
            (object(body, "output_config")?, "effort", name.to_owned())
        }
        Wire::Responses => (object(body, "reasoning")?, "effort", name.to_owned()),
        Wire::Gemini => {
            let config = object(object(body, "generationConfig")?, "thinkingConfig")?;
            if config.contains_key("thinkingBudget") {
                return Err("use the planned thinking level instead of a token budget".into());
            }
            (config, "thinkingLevel", name.to_ascii_uppercase())
        }
    };
    if let Some(given) = config.get(field)
        && !given
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(&value))
    {
        return Err(format!("the plan requires {name} effort"));
    }
    config.insert(field.into(), value.into());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_proxy_keeps_the_planned_level_on_each_format() {
        for (wire, pointer) in [
            (Wire::Messages, "/output_config/effort"),
            (Wire::Responses, "/reasoning/effort"),
            (
                Wire::Gemini,
                "/generationConfig/thinkingConfig/thinkingLevel",
            ),
        ] {
            for effort in [Effort::Low, Effort::Medium, Effort::High] {
                let mut body = json!({});
                apply(wire, body.as_object_mut().unwrap(), effort).unwrap();
                assert_eq!(
                    body.pointer(pointer)
                        .unwrap()
                        .as_str()
                        .unwrap()
                        .to_ascii_lowercase(),
                    effort.name()
                );
                apply(wire, body.as_object_mut().unwrap(), effort).unwrap();
                for other in [
                    json!("none"),
                    json!(null),
                    json!(false),
                    json!(if effort == Effort::Low { "high" } else { "low" }),
                ] {
                    *body.pointer_mut(pointer).unwrap() = other;
                    assert!(apply(wire, body.as_object_mut().unwrap(), effort).is_err());
                }
            }
        }
        for (wire, mut body) in [
            (Wire::Messages, json!({"thinking":{"type":"disabled"}})),
            (
                Wire::Messages,
                json!({"thinking":{"type":"enabled","budget_tokens":1000}}),
            ),
            (Wire::Responses, json!({"reasoning":null})),
            (
                Wire::Gemini,
                json!({"generationConfig":{"thinkingConfig":{"thinkingBudget":0}}}),
            ),
        ] {
            assert!(apply(wire, body.as_object_mut().unwrap(), Effort::High).is_err());
        }
    }
}
