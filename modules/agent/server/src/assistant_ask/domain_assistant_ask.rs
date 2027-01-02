//! Pure rules for the native assistant ask (`POST /assistant`). Mirrors the
//! retained `assistantAskSchema` / `assistantAnswerSchema` bounds: path and
//! mode come from the page schema, the trimmed question is 1..4000 chars and
//! at most five context paths are accepted.
use crate::assistant_view::domain_assistant_view::AssistantViewMode;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssistantAskRequest {
    pub path: String,
    pub mode: AssistantViewMode,
    pub question: String,
    pub context_paths: Vec<String>,
}

/// Parse the exact client body. Unknown keys fail closed, matching the
/// bounded transport of the retained route.
pub fn parse_ask_body(value: &Value) -> Result<AssistantAskRequest, BusinessError> {
    let object = value
        .as_object()
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Use a valid assistant question."))?;
    let keys: BTreeSet<&str> = object.keys().map(String::as_str).collect();
    if !keys.is_subset(&BTreeSet::from([
        "path",
        "mode",
        "question",
        "contextPaths",
    ])) {
        return Err(invalid(
            "VALIDATION_FAILED",
            "Use a valid assistant question.",
        ));
    }
    let path = object
        .get("path")
        .and_then(Value::as_str)
        .filter(|value| (1..=1500).contains(&value.chars().count()))
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Use a valid assistant question."))?
        .to_owned();
    let mode = match object.get("mode") {
        None => AssistantViewMode::Page,
        Some(Value::String(mode)) => AssistantViewMode::parse(mode)
            .map_err(|_| invalid("VALIDATION_FAILED", "Use a valid assistant question."))?,
        _ => {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Use a valid assistant question.",
            ));
        }
    };
    let question = object
        .get("question")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| (1..=4000).contains(&value.chars().count()))
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Use a valid assistant question."))?
        .to_owned();
    let context_paths = match object.get("contextPaths") {
        None => Vec::new(),
        Some(Value::Array(items)) if items.len() <= 5 => items
            .iter()
            .map(|item| {
                item.as_str()
                    .filter(|value| (1..=1500).contains(&value.chars().count()))
                    .map(str::to_owned)
                    .ok_or_else(|| invalid("VALIDATION_FAILED", "Use a valid assistant question."))
            })
            .collect::<Result<Vec<_>, _>>()?,
        _ => {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Use a valid assistant question.",
            ));
        }
    };
    Ok(AssistantAskRequest {
        path,
        mode,
        question,
        context_paths,
    })
}

/// Validate and normalise a generated answer exactly as the retained answer
/// schema does: answer 1..12000 chars, at most twenty source ids (unknown ids
/// dropped) and at most three follow-ups.
pub fn validate_answer(
    value: &Value,
    known_source_ids: &BTreeSet<String>,
) -> Result<Value, BusinessError> {
    let invalid_answer = || {
        invalid(
            "AI_ANSWER_INVALID",
            "The assistant returned an unusable answer. Retry or continue manually.",
        )
    };
    let object = value.as_object().ok_or_else(invalid_answer)?;
    let keys: BTreeSet<&str> = object.keys().map(String::as_str).collect();
    if !keys.is_subset(&BTreeSet::from(["answer", "sourceIds", "followUps"])) {
        return Err(invalid_answer());
    }
    let answer = object
        .get("answer")
        .and_then(Value::as_str)
        .filter(|value| (1..=12000).contains(&value.chars().count()))
        .ok_or_else(invalid_answer)?;
    let mut source_ids: Vec<Value> = Vec::new();
    if let Some(Value::Array(items)) = object.get("sourceIds") {
        if items.len() > 20 {
            return Err(invalid_answer());
        }
        for item in items {
            let id = item
                .as_str()
                .filter(|value| value.chars().count() <= 180)
                .ok_or_else(invalid_answer)?;
            if known_source_ids.contains(id) {
                source_ids.push(Value::String(id.to_owned()));
            }
        }
    } else if object.contains_key("sourceIds") {
        return Err(invalid_answer());
    }
    let mut follow_ups: Vec<Value> = Vec::new();
    if let Some(Value::Array(items)) = object.get("followUps") {
        if items.len() > 3 {
            return Err(invalid_answer());
        }
        for item in items {
            let text = item
                .as_str()
                .filter(|value| value.chars().count() <= 250)
                .ok_or_else(invalid_answer)?;
            follow_ups.push(Value::String(text.to_owned()));
        }
    } else if object.contains_key("followUps") {
        return Err(invalid_answer());
    }
    Ok(json!({
        "answer": answer,
        "sourceIds": source_ids,
        "followUps": follow_ups,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_exact_ask_bodies() {
        let request = parse_ask_body(&json!({
            "path": "/work", "question": "  What next?  "
        }))
        .unwrap();
        assert_eq!(request.mode, AssistantViewMode::Page);
        assert_eq!(request.question, "What next?");
        assert!(request.context_paths.is_empty());
        let request = parse_ask_body(&json!({
            "path": "/work", "mode": "workspace", "question": "Summarize",
            "contextPaths": ["/home", "/work"]
        }))
        .unwrap();
        assert_eq!(request.mode, AssistantViewMode::Workspace);
        assert_eq!(request.context_paths, vec!["/home", "/work"]);
    }

    #[test]
    fn rejects_unbounded_or_unknown_ask_bodies() {
        for body in [
            json!({"path": "/work", "question": " "}),
            json!({"path": "/work", "question": "x", "extra": 1}),
            json!({"path": "/work", "question": "x", "mode": "other"}),
            json!({"path": "/work", "question": "x", "contextPaths": ["/a", "/b", "/c", "/d", "/e", "/f"]}),
            json!({"question": "x"}),
        ] {
            assert!(parse_ask_body(&body).is_err(), "{body}");
        }
    }

    #[test]
    fn answer_validation_drops_unknown_sources() {
        let known: BTreeSet<String> = ["guide-1".into()].into_iter().collect();
        let answer = validate_answer(
            &json!({"answer": "Do it", "sourceIds": ["guide-1", "foreign"], "followUps": ["Why?"]}),
            &known,
        )
        .unwrap();
        assert_eq!(answer["sourceIds"], json!(["guide-1"]));
        assert_eq!(answer["followUps"], json!(["Why?"]));
        assert!(validate_answer(&json!({"answer": ""}), &known).is_err());
        assert!(validate_answer(&json!({"answer": "x", "extra": 1}), &known).is_err());
    }
}
