//! Portable beta feed query/body validation and meta assembly.
//!
//! Mirrors `application/api.ts` exactly for the paths the Work Sociales
//! allowlist still routes to TS (`platform/contracts/work-social-api.ts`):
//! `GET home`, `GET meta`, `GET suggestions`, `POST agent-replies/{id}`.
//! Drafts and uploads are not here: they are native-owned under `feed/*`.
//! All validation failures are `422 VALIDATION_FAILED` (the TS path maps
//! zod `ZodError` through `errorResponse` to that code/message pair).
//! Known divergence: TS lowercases `tag` after NFC normalization; no
//! unicode-normalization crate exists in this workspace, so only Unicode
//! lowercasing is applied here.
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;

pub const MAX_BODY: usize = 24_000;

fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

/// First-value query lookup, mirroring `URLSearchParams.get`.
pub fn query_get<'a>(pairs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}
pub fn query_has(pairs: &[(String, String)], name: &str) -> bool {
    pairs.iter().any(|(key, _)| key == name)
}

fn bounded_text(value: &str, min: usize, max: usize) -> Result<String, BusinessError> {
    let length = value.chars().count();
    if length < min {
        return Err(validation(if min == 1 {
            "String must contain at least 1 character(s)"
        } else {
            "String must contain at least 3 character(s)"
        }));
    }
    if length > max {
        return Err(validation(if max == 160 {
            "String must contain at most 160 character(s)"
        } else {
            "String must contain at most 2000 character(s)"
        }));
    }
    Ok(value.to_owned())
}

fn coerce_int(raw: &str) -> Result<i64, BusinessError> {
    let value: f64 = raw
        .trim()
        .parse()
        .map_err(|_| validation("Expected number, received nan"))?;
    if !value.is_finite() {
        return Err(validation("Expected number, received nan"));
    }
    if value.fract() != 0.0 {
        return Err(validation("Expected integer, received float"));
    }
    Ok(value as i64)
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct BetaHomeFilter {
    pub tag: Option<String>,
    pub following: bool,
    pub branch_id: Option<String>,
    pub team_id: Option<String>,
    pub stream: Option<String>,
    pub before_id: Option<String>,
    pub before: Option<i64>,
    pub limit: Option<i64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BetaHomeQuery {
    /// `?post=` shortcut: TS returns `[postView(actor, post)]`.
    PostView(String),
    Feed(BetaHomeFilter),
}

pub fn parse_home_query(pairs: &[(String, String)]) -> Result<BetaHomeQuery, BusinessError> {
    if let Some(post) = query_get(pairs, "post").filter(|value| !value.is_empty()) {
        return Ok(BetaHomeQuery::PostView(post.to_owned()));
    }
    let tag = query_get(pairs, "tag").map(|value| value.to_lowercase());
    let team_id = if query_has(pairs, "team") {
        Some(bounded_text(
            query_get(pairs, "team").unwrap_or(""),
            1,
            160,
        )?)
    } else {
        None
    };
    let stream = if query_has(pairs, "stream") {
        let value = query_get(pairs, "stream").unwrap_or("");
        if !matches!(value, "conversations" | "milestones") {
            return Err(validation(
                "Invalid enum value. Expected 'conversations' | 'milestones', received string",
            ));
        }
        Some(value.to_owned())
    } else {
        None
    };
    let before_id = if query_has(pairs, "beforeId") {
        Some(bounded_text(
            query_get(pairs, "beforeId").unwrap_or(""),
            0,
            160,
        )?)
    } else {
        None
    };
    let before = if query_has(pairs, "before") {
        let value = coerce_int(query_get(pairs, "before").unwrap_or(""))?;
        if value <= 0 {
            return Err(validation("Number must be greater than 0"));
        }
        Some(value)
    } else {
        None
    };
    let limit = if query_has(pairs, "limit") {
        let value = coerce_int(query_get(pairs, "limit").unwrap_or(""))?;
        if value < 1 {
            return Err(validation("Number must be greater than or equal to 1"));
        }
        if value > 20 {
            return Err(validation("Number must be less than or equal to 20"));
        }
        Some(value)
    } else {
        None
    };
    Ok(BetaHomeQuery::Feed(BetaHomeFilter {
        tag,
        following: query_get(pairs, "filter") == Some("following"),
        branch_id: query_get(pairs, "branch").map(ToOwned::to_owned),
        team_id,
        stream,
        before_id,
        before,
        limit,
    }))
}

pub fn parse_suggestions_query(
    pairs: &[(String, String)],
) -> Result<(String, String), BusinessError> {
    let trigger = query_get(pairs, "trigger").ok_or_else(|| validation("Required"))?;
    if !matches!(trigger, "@" | "#") {
        return Err(validation(
            "Invalid enum value. Expected '@' | '#', received string",
        ));
    }
    let q = bounded_text(query_get(pairs, "q").unwrap_or(""), 0, 160)?;
    Ok((trigger.to_owned(), q))
}

/// TS: `/^[a-zA-Z0-9:_.-]{8,120}$/` on the Idempotency-Key.
pub fn valid_command_key(key: &str) -> bool {
    (8..=120).contains(&key.chars().count())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-'))
}

pub fn command_key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Provide an Idempotency-Key.")
}

/// TS `meta` assembly (`application/api.ts`): actor handoff context first,
/// then people projected to `{id, name, branchId}`, then the owner facts
/// verbatim. `facts` is the composition backend's JSON object with keys
/// `companyId`, `userId`, `assignmentId`, `base`, `people`, `branches`,
/// `audiences`, `projects`, `drafts`, `tasks`; missing keys become
/// `null`/empty arrays — composition must supply every key.
pub fn assemble_meta(facts: &Value) -> Value {
    let people = facts
        .get("people")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|row| {
                    serde_json::json!({
                        "id": row.get("user_id").or_else(|| row.get("id")).cloned().unwrap_or(Value::Null),
                        "name": row.get("legal_name").or_else(|| row.get("name")).cloned().unwrap_or(Value::Null),
                        "branchId": row.get("branch_id").or_else(|| row.get("branchId")).cloned().unwrap_or(Value::Null),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    serde_json::json!({
        "handoffContext": {
            "companyId": facts.get("companyId").cloned().unwrap_or(Value::Null),
            "userId": facts.get("userId").cloned().unwrap_or(Value::Null),
            "assignmentId": facts.get("assignmentId").cloned().unwrap_or(Value::Null),
            "base": facts.get("base").cloned().unwrap_or(Value::Null),
        },
        "people": people,
        "branches": facts.get("branches").cloned().unwrap_or_else(|| serde_json::json!([])),
        "audiences": facts.get("audiences").cloned().unwrap_or_else(|| serde_json::json!([])),
        "projects": facts.get("projects").cloned().unwrap_or_else(|| serde_json::json!([])),
        "drafts": facts.get("drafts").cloned().unwrap_or_else(|| serde_json::json!([])),
        "tasks": facts.get("tasks").cloned().unwrap_or_else(|| serde_json::json!([])),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(raw: &[(&str, &str)]) -> Vec<(String, String)> {
        raw.iter()
            .map(|(k, v)| ((*k).into(), (*v).into()))
            .collect()
    }

    #[test]
    fn home_post_shortcut_requires_a_nonempty_value() {
        assert_eq!(
            parse_home_query(&pairs(&[("post", "p1")])).unwrap(),
            BetaHomeQuery::PostView("p1".into())
        );
        assert!(matches!(
            parse_home_query(&pairs(&[("post", "")])).unwrap(),
            BetaHomeQuery::Feed(_)
        ));
    }

    #[test]
    fn home_filter_mirrors_ts_query_rules() {
        let filter = parse_home_query(&pairs(&[
            ("tag", "News"),
            ("filter", "following"),
            ("branch", "b1"),
            ("team", "team-1"),
            ("stream", "milestones"),
            ("beforeId", "post-9"),
            ("before", "42"),
            ("limit", "20"),
        ]))
        .unwrap();
        assert_eq!(
            filter,
            BetaHomeQuery::Feed(BetaHomeFilter {
                tag: Some("news".into()),
                following: true,
                branch_id: Some("b1".into()),
                team_id: Some("team-1".into()),
                stream: Some("milestones".into()),
                before_id: Some("post-9".into()),
                before: Some(42),
                limit: Some(20),
            })
        );
        for (raw, message) in [
            ("limit=0", "Number must be greater than or equal to 1"),
            ("limit=21", "Number must be less than or equal to 20"),
            ("limit=abc", "Expected number, received nan"),
            ("before=0", "Number must be greater than 0"),
            ("before=1.5", "Expected integer, received float"),
            ("team=", "String must contain at least 1 character(s)"),
        ] {
            let (name, value) = raw.split_once('=').unwrap();
            let error = parse_home_query(&pairs(&[(name, value)])).unwrap_err();
            assert_eq!(
                (error.code, error.message),
                ("VALIDATION_FAILED", message),
                "{raw}"
            );
        }
        let error = parse_home_query(&pairs(&[("stream", "all")])).unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");
        assert!(error.message.starts_with("Invalid enum value"));
        let long_team = "t".repeat(161);
        let error = parse_home_query(&pairs(&[("team", &long_team)])).unwrap_err();
        assert_eq!(
            error.message,
            "String must contain at most 160 character(s)"
        );
    }

    #[test]
    fn suggestions_trigger_and_query_bounds() {
        assert_eq!(
            parse_suggestions_query(&pairs(&[("trigger", "@"), ("q", "ada")])).unwrap(),
            ("@".to_owned(), "ada".to_owned())
        );
        assert_eq!(
            parse_suggestions_query(&pairs(&[("trigger", "#")])).unwrap(),
            ("#".to_owned(), String::new())
        );
        assert_eq!(
            parse_suggestions_query(&pairs(&[("q", "x")]))
                .unwrap_err()
                .message,
            "Required"
        );
        assert_eq!(
            parse_suggestions_query(&pairs(&[("trigger", "!")]))
                .unwrap_err()
                .code,
            "VALIDATION_FAILED"
        );
        let long_q = "q".repeat(161);
        assert_eq!(
            parse_suggestions_query(&pairs(&[("trigger", "@"), ("q", &long_q)]))
                .unwrap_err()
                .message,
            "String must contain at most 160 character(s)"
        );
    }

    #[test]
    fn command_key_regex_equivalent() {
        assert!(valid_command_key("abcd1234"));
        assert!(valid_command_key("key:with.colon-1_2"));
        assert!(!valid_command_key("short12"));
        assert!(!valid_command_key("has space in key"));
        assert!(!valid_command_key(&"k".repeat(121)));
        assert!(valid_command_key(&"k".repeat(120)));
        assert_eq!(command_key_required().code, "COMMAND_KEY_REQUIRED");
        assert_eq!(
            command_key_required().message,
            "Provide an Idempotency-Key."
        );
    }

    #[test]
    fn meta_assembly_projects_people_and_keeps_fact_order() {
        let facts = serde_json::json!({
            "companyId": "c1", "userId": "u1", "assignmentId": "a1", "base": "/work",
            "people": [{"user_id": "u2", "legal_name": "Ada", "branch_id": "b1"}],
            "branches": [{"id": "b1"}], "audiences": [], "projects": [{"id": "p1"}],
            "drafts": [{"id": "d1"}], "tasks": [{"id": "t1"}]
        });
        let meta = assemble_meta(&facts);
        assert_eq!(
            meta["handoffContext"],
            serde_json::json!({"companyId": "c1", "userId": "u1", "assignmentId": "a1", "base": "/work"})
        );
        assert_eq!(
            meta["people"],
            serde_json::json!([{"id": "u2", "name": "Ada", "branchId": "b1"}])
        );
        assert_eq!(meta["branches"], serde_json::json!([{"id": "b1"}]));
        assert_eq!(meta["projects"], serde_json::json!([{"id": "p1"}]));
        assert_eq!(meta["drafts"], serde_json::json!([{"id": "d1"}]));
        assert_eq!(meta["tasks"], serde_json::json!([{"id": "t1"}]));
    }
}
