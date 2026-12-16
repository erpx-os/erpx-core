//! Pure request contract for the post-to-task routes
//! (`GET posts/{id}/task-source`, `POST posts/{id}/task`).
//!
//! Mirrors the two Zod schemas the retained TS `betaHandler` branches
//! parse (in `modules/manage-erpx/server/src/application/api.ts`):
//! `taskSourceSchema` (`modules/collaboration/server/src/domain/
//! social-task.ts`) over `{...input.source, postId: id}` and
//! `taskSchema` (`modules/operations/server/src/domain/staff-tasks.ts`)
//! over `input.task`. Failures keep the `422 VALIDATION_FAILED`
//! first-issue shape the TS error mapper emits, field order follows
//! the schema declarations, unknown keys are stripped, and `.trim()`
//! fields are stored trimmed exactly as Zod returns them. String
//! lengths count UTF-16 units, matching Zod. No SQL or I/O lives here.
use crate::adapters::wave2_posts_collab::social_ai::valid_iso_datetime_offset;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};

fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn expected_string(value: &Value) -> &'static str {
    match value {
        Value::Null => "Expected string, received null",
        Value::Bool(_) => "Expected string, received boolean",
        Value::Number(_) => "Expected string, received number",
        Value::String(_) => "Expected string, received string",
        Value::Array(_) => "Expected string, received array",
        Value::Object(_) => "Expected object, received object",
    }
}

fn expected_array(value: &Value) -> &'static str {
    match value {
        Value::Null => "Expected array, received null",
        Value::Bool(_) => "Expected array, received boolean",
        Value::Number(_) => "Expected array, received number",
        Value::String(_) => "Expected string, received string",
        Value::Array(_) => "Expected array, received array",
        Value::Object(_) => "Expected object, received object",
    }
}

fn expected_object(value: &Value) -> &'static str {
    match value {
        Value::Null => "Expected object, received null",
        Value::Bool(_) => "Expected object, received boolean",
        Value::Number(_) => "Expected object, received number",
        Value::String(_) => "Expected object, received string",
        Value::Array(_) => "Expected object, received array",
        Value::Object(_) => "Expected object, received object",
    }
}

/// TS `TaskSource` (`domain/social-task.ts` `taskSourceSchema`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostTaskSource {
    pub post_id: String,
    pub source_version: i64,
    pub source_hash: String,
    pub comment_ids: Vec<String>,
    pub ai_draft_id: Option<String>,
}

/// Zod `z.string().min(1)` with no maximum (the `assigneeUserId` shape).
fn required_text(
    fields: &serde_json::Map<String, Value>,
    name: &str,
) -> Result<String, BusinessError> {
    let Some(value) = fields.get(name) else {
        return Err(validation("Required"));
    };
    let Some(text) = value.as_str() else {
        return Err(validation(expected_string(value)));
    };
    if utf16_len(text) < 1 {
        return Err(validation("String must contain at least 1 character(s)"));
    }
    Ok(text.to_owned())
}

/// Zod `z.number().int().positive()`: JS numbers are doubles, so an
/// integral float such as `2.0` is a valid integer here.
fn positive_int(value: &Value) -> Result<i64, BusinessError> {
    let Value::Number(number) = value else {
        return Err(validation(match value {
            Value::String(_) => "Expected number, received string",
            Value::Bool(_) => "Expected number, received boolean",
            Value::Null => "Expected number, received null",
            Value::Array(_) => "Expected number, received array",
            Value::Object(_) => "Expected number, received object",
            Value::Number(_) => unreachable!(),
        }));
    };
    let version = if number.is_i64() || number.is_u64() {
        number.as_i64()
    } else if let Some(float) = number.as_f64().filter(|value| {
        value.fract() == 0.0 && *value >= i64::MIN as f64 && *value <= i64::MAX as f64
    }) {
        Some(float as i64)
    } else {
        None
    };
    let Some(version) = version else {
        return Err(validation(if number.is_f64() {
            "Expected integer, received float"
        } else {
            "Number must be greater than 0"
        }));
    };
    if version < 1 {
        return Err(validation("Number must be greater than 0"));
    }
    Ok(version)
}

/// TS spread-then-parse: `{...input.source, postId: id}` against
/// `taskSourceSchema`. A non-object `input.source` spreads to no named
/// fields in JS (arrays contribute indexes, primitives nothing), so the
/// injected `postId` is the only guaranteed field; schema order below
/// then fails first on `sourceVersion`.
pub fn parse_post_task_source(
    input: &Value,
    path_post_id: &str,
) -> Result<PostTaskSource, BusinessError> {
    let source = input.get("source");
    let fields = source.and_then(Value::as_object);
    let get = |name: &str| fields.and_then(|map| map.get(name));

    // postId: injected from the path, still schema-checked (1..=160).
    let post_id = {
        let length = utf16_len(path_post_id);
        if length < 1 {
            return Err(validation("String must contain at least 1 character(s)"));
        }
        if length > 160 {
            return Err(validation("String must contain at most 160 character(s)"));
        }
        path_post_id.to_owned()
    };
    let source_version = match get("sourceVersion") {
        None => return Err(validation("Required")),
        Some(value) => positive_int(value)?,
    };
    let source_hash = match get("sourceHash") {
        None => return Err(validation("Required")),
        Some(Value::String(text)) => {
            let length = utf16_len(text);
            if length != 64 {
                return Err(validation("String must contain exactly 64 character(s)"));
            }
            text.to_owned()
        }
        Some(other) => return Err(validation(expected_string(other))),
    };
    let comment_ids = match get("commentIds") {
        None => Vec::new(),
        Some(Value::Array(items)) => {
            if items.len() > 20 {
                return Err(validation("Array must contain at most 20 element(s)"));
            }
            let mut ids = Vec::with_capacity(items.len());
            for item in items {
                let Some(id) = item.as_str() else {
                    return Err(validation(expected_string(item)));
                };
                if utf16_len(id) > 160 {
                    return Err(validation("String must contain at most 160 character(s)"));
                }
                ids.push(id.to_owned());
            }
            ids
        }
        Some(other) => return Err(validation(expected_array(other))),
    };
    let ai_draft_id = match get("aiDraftId") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => {
            if utf16_len(text) > 160 {
                return Err(validation("String must contain at most 160 character(s)"));
            }
            Some(text.to_owned())
        }
        Some(other) => return Err(validation(expected_string(other))),
    };
    Ok(PostTaskSource {
        post_id,
        source_version,
        source_hash,
        comment_ids,
        ai_draft_id,
    })
}

/// TS `taskSchema` input (`native-beta-task.ts` `TaskInput`, zod
/// `domain/staff-tasks.ts`): trimmed title/description/reason, bounded
/// user ids, approver lists capped at twenty, ISO-offset due date.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostTaskInput {
    pub title: String,
    pub description: String,
    pub assignee_user_id: String,
    pub project_id: Option<String>,
    pub start_approvers: Vec<String>,
    pub completion_approvers: Vec<String>,
    pub due_at: Option<String>,
    pub expected_version: i64,
    pub reason: String,
}

fn trimmed(
    fields: &serde_json::Map<String, Value>,
    name: &str,
    min: usize,
    max: usize,
    default: Option<&str>,
) -> Result<String, BusinessError> {
    match fields.get(name) {
        None => match default {
            Some(value) => Ok(value.to_owned()),
            None => Err(validation("Required")),
        },
        Some(Value::String(text)) => {
            let text = text.trim();
            let length = utf16_len(text);
            if length < min {
                return Err(validation(match min {
                    2 => "String must contain at least 2 character(s)",
                    _ => "String must contain at least 1 character(s)",
                }));
            }
            if length > max {
                return Err(validation(match max {
                    200 => "String must contain at most 200 character(s)",
                    2_000 => "String must contain at most 2000 character(s)",
                    _ => "String must contain at most 10000 character(s)",
                }));
            }
            Ok(text.to_owned())
        }
        Some(other) => Err(validation(expected_string(other))),
    }
}

fn user_list(
    fields: &serde_json::Map<String, Value>,
    name: &str,
) -> Result<Vec<String>, BusinessError> {
    match fields.get(name) {
        None => Ok(Vec::new()),
        Some(Value::Array(items)) => {
            if items.len() > 20 {
                return Err(validation("Array must contain at most 20 element(s)"));
            }
            let mut users = Vec::with_capacity(items.len());
            for item in items {
                let Some(id) = item.as_str() else {
                    return Err(validation(expected_string(item)));
                };
                let length = utf16_len(id);
                if length < 1 {
                    return Err(validation("String must contain at least 1 character(s)"));
                }
                if length > 160 {
                    return Err(validation("String must contain at most 160 character(s)"));
                }
                users.push(id.to_owned());
            }
            Ok(users)
        }
        Some(other) => Err(validation(expected_array(other))),
    }
}

/// TS `taskSchema.parse(input.task)`, including the refinement that
/// approver-gated work needs a due date (`path: ["dueAt"]`).
pub fn parse_post_task_input(input: &Value) -> Result<PostTaskInput, BusinessError> {
    let task = input.get("task");
    let Some(fields) = task.and_then(Value::as_object) else {
        return Err(validation(match task {
            None => "Required",
            Some(value) => expected_object(value),
        }));
    };
    let title = trimmed(fields, "title", 2, 200, None)?;
    let description = trimmed(fields, "description", 0, 10_000, Some(""))?;
    let assignee_user_id = required_text(fields, "assigneeUserId")?;
    let project_id = match fields.get("projectId") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.to_owned()),
        Some(other) => return Err(validation(expected_string(other))),
    };
    // projectId min(1) applies when present and non-null.
    if let Some(project) = &project_id
        && project.is_empty()
    {
        return Err(validation("String must contain at least 1 character(s)"));
    }
    let start_approvers = user_list(fields, "startApprovers")?;
    let completion_approvers = user_list(fields, "completionApprovers")?;
    let due_at = match fields.get("dueAt") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => {
            if !valid_iso_datetime_offset(text) {
                return Err(validation("Invalid ISO datetime"));
            }
            Some(text.to_owned())
        }
        Some(other) => return Err(validation(expected_string(other))),
    };
    let expected_version = match fields.get("expectedVersion") {
        None => 1,
        Some(value) => positive_int(value)?,
    };
    let reason = trimmed(fields, "reason", 0, 2000, Some(""))?;
    if due_at.is_none() && !(start_approvers.is_empty() && completion_approvers.is_empty()) {
        return Err(validation(
            "Set a due date for work that requires approval.",
        ));
    }
    Ok(PostTaskInput {
        title,
        description,
        assignee_user_id,
        project_id,
        start_approvers,
        completion_approvers,
        due_at,
        expected_version,
        reason,
    })
}

/// The parsed task/source pair as the request body the operations
/// creator consumes (TS `saveTaskNative` body, and the raw `input`
/// the landed `BetaTaskCreator` receives): trimmed/defaulted Zod
/// output under `task`/`source`, absent optionals as JSON null.
/// Comment order is the parsed order; snapshot normalization is a
/// `task-source` read concern and does not rewrite this shape.
pub fn task_creator_input(task: &PostTaskInput, source: &PostTaskSource) -> Value {
    json!({
        "source": {
            "postId": source.post_id,
            "sourceVersion": source.source_version,
            "sourceHash": source.source_hash,
            "commentIds": source.comment_ids,
            "aiDraftId": source.ai_draft_id,
        },
        "task": {
            "title": task.title,
            "description": task.description,
            "assigneeUserId": task.assignee_user_id,
            "projectId": task.project_id,
            "startApprovers": task.start_approvers,
            "completionApprovers": task.completion_approvers,
            "dueAt": task.due_at,
            "expectedVersion": task.expected_version,
            "reason": task.reason,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn valid_task(title: &str, assignee: &str) -> Value {
        json!({"task": {"title": title, "assigneeUserId": assignee}})
    }

    #[test]
    fn source_defaults_and_path_post_id() {
        let input = json!({"source": {"sourceVersion": 2, "sourceHash": "b".repeat(64)}});
        let source = parse_post_task_source(&input, "p1").unwrap();
        assert_eq!(source.post_id, "p1");
        assert_eq!(source.source_version, 2);
        assert!(source.comment_ids.is_empty());
        assert_eq!(source.ai_draft_id, None);
    }

    #[test]
    fn source_missing_version_fails_first_after_post_id() {
        let error = parse_post_task_source(&json!({}), "p1").unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");
        assert_eq!(error.message, "Required");
    }

    #[test]
    fn source_hash_must_be_64() {
        let input = json!({"source": {"sourceVersion": 1, "sourceHash": "short"}});
        let error = parse_post_task_source(&input, "p1").unwrap_err();
        assert_eq!(error.message, "String must contain exactly 64 character(s)");
    }

    #[test]
    fn task_trims_and_defaults() {
        let task = parse_post_task_input(&valid_task("  Hi there ", "u9")).unwrap();
        assert_eq!(task.title, "Hi there");
        assert_eq!(task.description, "");
        assert_eq!(task.project_id, None);
        assert_eq!(task.expected_version, 1);
        assert_eq!(task.due_at, None);
        assert_eq!(task.reason, "");
        assert!(task.start_approvers.is_empty());
        assert!(task.completion_approvers.is_empty());
        // A missing assignee fails on that field, after title/description.
        let error = parse_post_task_input(&json!({"task": {"title": "Hi there"}})).unwrap_err();
        assert_eq!(error.message, "Required");
        // Title length is measured after trimming.
        let error = parse_post_task_input(&valid_task("  x ", "u9")).unwrap_err();
        assert_eq!(error.message, "String must contain at least 2 character(s)");
        // JS integral floats are valid `z.number().int()` values.
        let input = json!({"task": {
            "title": "Dated work",
            "assigneeUserId": "u9",
            "expectedVersion": 2.0
        }});
        assert_eq!(parse_post_task_input(&input).unwrap().expected_version, 2);
    }

    #[test]
    fn task_approvers_require_due_date() {
        let input = json!({"task": {
            "title": "Gated work",
            "assigneeUserId": "u9",
            "startApprovers": ["u2"]
        }});
        let error = parse_post_task_input(&input).unwrap_err();
        assert_eq!(
            error.message,
            "Set a due date for work that requires approval."
        );
    }

    #[test]
    fn task_due_date_must_be_iso_offset() {
        let input = json!({"task": {
            "title": "Dated work",
            "assigneeUserId": "u9",
            "dueAt": "tomorrow"
        }});
        let error = parse_post_task_input(&input).unwrap_err();
        assert_eq!(error.message, "Invalid ISO datetime");
        // Offset and `Z` forms pass; approvers are allowed once dated.
        let input = json!({"task": {
            "title": "Gated work",
            "assigneeUserId": "u9",
            "startApprovers": ["u2"],
            "dueAt": "2026-01-02T03:04:05Z"
        }});
        let task = parse_post_task_input(&input).unwrap();
        assert_eq!(task.due_at.as_deref(), Some("2026-01-02T03:04:05Z"));
        let input = json!({"task": {
            "title": "Gated work",
            "assigneeUserId": "u9",
            "dueAt": "2026-01-02T03:04:05+07:00"
        }});
        assert!(parse_post_task_input(&input).is_ok());
    }

    #[test]
    fn source_ai_draft_and_comment_order() {
        let input = json!({"source": {
            "sourceVersion": 1.5,
            "sourceHash": "a".repeat(64)
        }});
        let error = parse_post_task_source(&input, "p1").unwrap_err();
        assert_eq!(error.message, "Expected integer, received float");
        let input = json!({"source": {
            "sourceVersion": 4,
            "sourceHash": "a".repeat(64),
            "commentIds": ["c2", "c1"],
            "aiDraftId": "d1"
        }});
        let source = parse_post_task_source(&input, "p1").unwrap();
        // Schema parse preserves request order and duplicates; the
        // snapshot read, not this parse, dedups and sorts.
        assert_eq!(source.comment_ids, vec!["c2".to_owned(), "c1".to_owned()]);
        assert_eq!(source.ai_draft_id.as_deref(), Some("d1"));
    }

    #[test]
    fn creator_input_is_the_parsed_request_body() {
        let input = json!({
            "source": {
                "sourceVersion": 3,
                "sourceHash": "a".repeat(64),
                "commentIds": ["c2", "c1"]
            },
            "task": {
                "title": "  Follow up  ",
                "assigneeUserId": "u1",
                "projectId": "pr1",
                "startApprovers": ["u2"],
                "dueAt": "2026-01-02T03:04:05Z",
                "expectedVersion": 2,
                "reason": "  why  "
            }
        });
        let source = parse_post_task_source(&input, "p9").unwrap();
        let task = parse_post_task_input(&input).unwrap();
        assert_eq!(
            task_creator_input(&task, &source),
            json!({
                "source": {
                    "postId": "p9",
                    "sourceVersion": 3,
                    "sourceHash": "a".repeat(64),
                    "commentIds": ["c2", "c1"],
                    "aiDraftId": null
                },
                "task": {
                    "title": "Follow up",
                    "description": "",
                    "assigneeUserId": "u1",
                    "projectId": "pr1",
                    "startApprovers": ["u2"],
                    "completionApprovers": [],
                    "dueAt": "2026-01-02T03:04:05Z",
                    "expectedVersion": 2,
                    "reason": "why"
                }
            })
        );
        // Defaults serialize as the Zod output nulls/empties, not omissions.
        let source = parse_post_task_source(
            &json!({"source": {"sourceVersion": 1, "sourceHash": "b".repeat(64)}}),
            "p1",
        )
        .unwrap();
        let task = parse_post_task_input(&valid_task("Plain work", "u9")).unwrap();
        let body = task_creator_input(&task, &source);
        assert_eq!(body["task"]["projectId"], Value::Null);
        assert_eq!(body["task"]["dueAt"], Value::Null);
        assert_eq!(body["source"]["aiDraftId"], Value::Null);
        assert_eq!(body["source"]["commentIds"], json!([]));
    }
}
