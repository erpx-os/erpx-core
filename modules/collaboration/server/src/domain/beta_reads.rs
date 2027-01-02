//! Pure beta read contract for `home`, `task` and `task-source`.
//!
//! Mirrors the retained TypeScript branches in
//! `modules/manage-erpx/server/src/application/api.ts` (GET `home`,
//! GET `task-source`, POST `task`): first-value query reads, the
//! `?post=` single-view shortcut, dedup/sort comment selection, the
//! 422/409 source-snapshot errors, and the `{id,state,existing}` reply.
//! No SQL, axum or I/O lives here. The `ai-drafts` request schema also
//! lives here ([`parse_ai_request`]); provider capture and usage
//! reservation stay behind the composition-owned beta port, whose default
//! fails closed until the agent provider port is bound.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value, json};

pub const MAX_BODY: usize = 24_000;

fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

/// First-value lookup, mirroring `URLSearchParams.get`.
pub fn query_get<'a>(pairs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

pub fn query_has(pairs: &[(String, String)], name: &str) -> bool {
    pairs.iter().any(|(key, _)| key == name)
}

/// Every value for `name`, mirroring `URLSearchParams.getAll`.
pub fn query_get_all(pairs: &[(String, String)], name: &str) -> Vec<String> {
    pairs
        .iter()
        .filter(|(key, _)| key == name)
        .map(|(_, value)| value.clone())
        .collect()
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
    // JS `Number(raw)` coercion: trim JS whitespace (incl. U+FEFF), empty
    // is 0, `0x`/`0b`/`0o` literals are unsigned, and the `inf`/`nan`
    // spellings Rust accepts are NaN to JS. Zod `.int()` then requires a
    // safe integer, so `|value| <= 2^53 - 1` is part of the int check.
    const MAX_SAFE: f64 = 9_007_199_254_740_991.0;
    let value = raw.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let number: f64 = if value.is_empty() {
        0.0
    } else if let Some(hex) = value.strip_prefix("0x").or(value.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16)
            .map(|v| v as f64)
            .unwrap_or(f64::NAN)
    } else if let Some(bin) = value.strip_prefix("0b").or(value.strip_prefix("0B")) {
        u64::from_str_radix(bin, 2)
            .map(|v| v as f64)
            .unwrap_or(f64::NAN)
    } else if let Some(oct) = value.strip_prefix("0o").or(value.strip_prefix("0O")) {
        u64::from_str_radix(oct, 8)
            .map(|v| v as f64)
            .unwrap_or(f64::NAN)
    } else {
        match value {
            "Infinity" | "+Infinity" => f64::INFINITY,
            "-Infinity" => f64::NEG_INFINITY,
            _ if value.eq_ignore_ascii_case("inf")
                || value.eq_ignore_ascii_case("infinity")
                || value.eq_ignore_ascii_case("nan") =>
            {
                f64::NAN
            }
            _ => value.parse::<f64>().unwrap_or(f64::NAN),
        }
    };
    if !number.is_finite() {
        return Err(validation("Expected number, received nan"));
    }
    if number.fract() != 0.0 {
        return Err(validation("Expected integer, received float"));
    }
    if number > MAX_SAFE {
        return Err(validation("Too big: expected int to be <=9007199254740991"));
    }
    if number < -MAX_SAFE {
        return Err(validation(
            "Too small: expected int to be >=-9007199254740991",
        ));
    }
    Ok(number as i64)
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

/// TS `home` branch (`application/api.ts`): `tag` is NFC-lowercased (only
/// Unicode lowercasing exists in this workspace), `following` is exactly
/// `filter=following`, and team/stream/beforeId/before/limit keep their
/// zod bounds. All failures are `422 VALIDATION_FAILED`.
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

/// TS `task-source` branch: every `commentId` value, in request order.
pub fn parse_task_source_query(pairs: &[(String, String)]) -> Vec<String> {
    query_get_all(pairs, "commentId")
}

fn enforcement_error(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

/// TS `PackageEnforcementMode` (`development-package-enforcement.ts`).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ScopeMode {
    #[default]
    Disabled,
    Shadow,
    Enforced,
}

/// TS `socialOwnerModes`: work, project and PMS enforcement modes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScopeModes {
    pub work: ScopeMode,
    pub project: ScopeMode,
    pub pms: ScopeMode,
}

/// TS `developmentPackageEnforcementMode`: unset is `disabled`, unknown
/// values are `503 PACKAGE_ENFORCEMENT_CONFIGURATION`, and any
/// non-disabled mode outside `ERPX_ENVIRONMENT=local` is
/// `503 PACKAGE_ENFORCEMENT_ENVIRONMENT`.
pub fn resolve_scope_mode(
    raw: Option<&str>,
    environment: Option<&str>,
) -> Result<ScopeMode, BusinessError> {
    let mode = match raw.unwrap_or("disabled") {
        "disabled" => return Ok(ScopeMode::Disabled),
        "shadow" => ScopeMode::Shadow,
        "enforced" => ScopeMode::Enforced,
        _ => {
            return Err(enforcement_error(
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if environment != Some("local") {
        return Err(enforcement_error(
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

/// The purchase scope one beta read executes with (TS `ReadScope`:
/// `prefix`, `where`, `args`; this crate binds no scope args today).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReadScope {
    pub prefix: String,
    pub predicate: &'static str,
}

/// TS `workSocialReadScope(db, actor)` at `stories=false`, restricted
/// to the shapes this crate can render today: with no mode enforced the
/// TS scope is the open `{prefix:'', where:'TRUE', args:[]}` (shadow
/// modes keep that predicate; work shadow only adds the TS-side
/// purchased-access observation read). Any enforced mode needs the
/// actor CTE plus the purchased/project/PMS predicates, which need
/// actor role/authority/iam facts the gateway does not send yet, so
/// the read fails closed `503` instead of serving with `TRUE`.
pub fn read_scope(modes: ScopeModes) -> Result<ReadScope, BusinessError> {
    if modes.work == ScopeMode::Enforced
        || modes.project == ScopeMode::Enforced
        || modes.pms == ScopeMode::Enforced
    {
        return Err(enforcement_error(
            "WORK_SOCIAL_SCOPE_UNAVAILABLE",
            "The native beta read is unavailable while package enforcement is enforced.",
        ));
    }
    Ok(ReadScope {
        prefix: String::new(),
        predicate: "ws:open",
    })
}

/// TS non-GET gate: `/^[a-zA-Z0-9:_.-]{8,120}$/` on the Idempotency-Key.
pub fn valid_command_key(key: &str) -> bool {
    (8..=120).contains(&key.len())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-'))
}

pub fn command_key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Provide an Idempotency-Key.")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AiDraftKind {
    Summary,
    Task,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AiDraftRequest {
    pub kind: AiDraftKind,
    pub comment_ids: Vec<String>,
}

/// TS `aiRequestSchema` (`domain/social-ai.ts`): `kind` is the `summary` or
/// `task` enum, `commentIds` defaults to an empty list and holds at most
/// twenty ids of 1..=160 UTF-16 units each. Unknown keys are stripped, as
/// the default Zod object behavior. Failures keep the
/// `422 VALIDATION_FAILED` first-issue shape the TS error mapper emits.
pub fn parse_ai_request(input: &Value) -> Result<AiDraftRequest, BusinessError> {
    let Some(fields) = input.as_object() else {
        return Err(validation(match input {
            Value::Null => "Expected object, received null",
            Value::Bool(_) => "Expected object, received boolean",
            Value::Number(_) => "Expected object, received number",
            Value::String(_) => "Expected object, received string",
            Value::Array(_) => "Expected object, received array",
            Value::Object(_) => "Expected object, received object",
        }));
    };
    let kind = match fields.get("kind") {
        Some(Value::String(value)) if value == "summary" => AiDraftKind::Summary,
        Some(Value::String(value)) if value == "task" => AiDraftKind::Task,
        Some(_) => {
            return Err(validation(
                "Invalid enum value. Expected 'summary' | 'task'.",
            ));
        }
        None => return Err(validation("Required")),
    };
    let comment_ids = match fields.get("commentIds") {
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
                let length = id.encode_utf16().count();
                if length < 1 {
                    return Err(validation("String must contain at least 1 character(s)"));
                }
                if length > 160 {
                    return Err(validation("String must contain at most 160 character(s)"));
                }
                ids.push(id.to_owned());
            }
            ids
        }
        Some(other) => {
            return Err(validation(expected_array(other)));
        }
    };
    Ok(AiDraftRequest { kind, comment_ids })
}

pub(crate) fn expected_string(value: &Value) -> &'static str {
    match value {
        Value::Null => "Expected string, received null",
        Value::Bool(_) => "Expected string, received boolean",
        Value::Number(_) => "Expected string, received number",
        Value::String(_) => "Expected string, received string",
        Value::Array(_) => "Expected string, received array",
        Value::Object(_) => "Expected string, received object",
    }
}

pub(crate) fn expected_array(value: &Value) -> &'static str {
    match value {
        Value::Null => "Expected array, received null",
        Value::Bool(_) => "Expected array, received boolean",
        Value::Number(_) => "Expected array, received number",
        Value::String(_) => "Expected array, received string",
        Value::Array(_) => "Expected array, received array",
        Value::Object(_) => "Expected array, received object",
    }
}

fn source_limit(message: &'static str) -> BusinessError {
    BusinessError::invalid("SOURCE_LIMIT", message)
}

/// TS `sourceSnapshot`: dedup then sort the selected comment ids, then
/// refuse more than twenty (`422 SOURCE_LIMIT`).
pub fn normalize_comment_ids(comment_ids: &[String]) -> Result<Vec<String>, BusinessError> {
    let mut ids: Vec<String> = comment_ids.to_vec();
    ids.sort();
    ids.dedup();
    if ids.len() > 20 {
        return Err(source_limit("Select up to 20 comments."));
    }
    Ok(ids)
}

fn source_item(id: &Value, body: &Value, author: &Value, version: &Value) -> Value {
    json!({"id": id, "body": body, "author": author, "version": version})
}

/// The exact `JSON.stringify(sources)` bytes TS hashes: post first, then
/// comments in id order, keys `id,body,author,version` per item.
pub fn serialize_sources(post: &Value, comments: &[Value]) -> String {
    let mut items = vec![source_item(
        &post["id"],
        &post["body"],
        &post["author_name"],
        &post["version"],
    )];
    for comment in comments {
        items.push(source_item(
            &comment["id"],
            &comment["body"],
            &comment["author_name"],
            &comment["version"],
        ));
    }
    let parts: Vec<String> = items
        .iter()
        .map(|item| {
            format!(
                "{{\"id\":{},\"body\":{},\"author\":{},\"version\":{}}}",
                serde_json::to_string(&item["id"]).unwrap_or_else(|_| "null".into()),
                serde_json::to_string(&item["body"]).unwrap_or_else(|_| "null".into()),
                serde_json::to_string(&item["author"]).unwrap_or_else(|_| "null".into()),
                serde_json::to_string(&item["version"]).unwrap_or_else(|_| "null".into()),
            )
        })
        .collect();
    format!("[{}]", parts.join(","))
}

/// TS `sourceSnapshot` tail: linked posts are unsupported (422), a missing
/// selected comment is a conflict (409), and the serialized sources are
/// capped at 18000 bytes (422). `hash` is the caller-computed SHA-256 hex
/// of [`serialize_sources`]; `comment_ids` must already be normalized and
/// `comments` must be the published rows for exactly those ids.
pub fn assemble_snapshot(
    post: Value,
    comments: Vec<Value>,
    comment_ids: &[String],
    hash: String,
) -> Result<Value, BusinessError> {
    if post
        .get("linked_module")
        .is_some_and(|value| !value.is_null())
    {
        return Err(BusinessError::invalid(
            "SOURCE_UNSUPPORTED",
            "Create a standalone team post for this workflow. Linked business records keep their existing permissions.",
        ));
    }
    if comments.len() != comment_ids.len() {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "SOURCE_CHANGED",
            "A selected comment is unavailable. Review the conversation again.",
        ));
    }
    let serialized = serialize_sources(&post, &comments);
    if serialized.len() > 18_000 {
        return Err(source_limit("Select fewer comments."));
    }
    let sources: Vec<Value> = std::iter::once(source_item(
        &post["id"],
        &post["body"],
        &post["author_name"],
        &post["version"],
    ))
    .chain(comments.iter().map(|comment| {
        source_item(
            &comment["id"],
            &comment["body"],
            &comment["author_name"],
            &comment["version"],
        )
    }))
    .collect();
    Ok(json!({
        "post": post,
        "sources": sources,
        "hash": hash,
        "commentIds": comment_ids,
    }))
}

/// TS POST `task` existing shortcut: `{id, state, existing: true}`.
pub fn existing_task_response(id: &str, state: &str) -> Value {
    json!({"id": id, "state": state, "existing": true})
}

fn parse_json_text(raw: &Value) -> Value {
    match raw.as_str() {
        Some(text) => serde_json::from_str(text).unwrap_or(Value::Null),
        None => Value::Null,
    }
}

/// TS `commentView`: the row spread plus parsed `mentions`/`richContent`.
pub fn comment_view(row: &Value) -> Value {
    let mut view = row.as_object().cloned().unwrap_or_default();
    view.insert(
        "mentions".into(),
        parse_json_text(row.get("mentions_json").unwrap_or(&Value::Null)),
    );
    let rich = row.get("rich_content_json").unwrap_or(&Value::Null);
    view.insert(
        "richContent".into(),
        if rich.is_null() {
            Value::Null
        } else {
            parse_json_text(rich)
        },
    );
    Value::Object(view)
}

fn content_image_ids(content: &Value) -> Option<Vec<String>> {
    let blocks = content.as_array()?;
    Some(
        blocks
            .iter()
            .filter(|block| block.get("type").and_then(Value::as_str) == Some("image"))
            .filter_map(|block| block.get("attachmentId").and_then(Value::as_str))
            .map(ToOwned::to_owned)
            .collect(),
    )
}

/// TS `postViews` one-post projection (`application/social-home.ts`):
/// the post row plus audience label, AI name, parsed content/mentions,
/// linked sources, comments, files, agent replies, counts, task facts.
/// `files` is already the owner file rows for this post; content-referenced
/// images narrow it exactly as TS does.
#[allow(clippy::too_many_arguments)]
pub fn assemble_post_view(
    post: Value,
    comments: Vec<Value>,
    counts: Option<&Value>,
    task: Option<Value>,
    tracking_state: Option<String>,
    replies: Vec<Value>,
    linked_sources: Vec<Value>,
    files: Vec<Value>,
    ai_name: &str,
) -> Value {
    let mut view: Map<String, Value> = post.as_object().cloned().unwrap_or_default();
    let within = if post.get("department_id").is_some_and(|v| !v.is_null()) {
        " · in department"
    } else if post.get("branch_id").is_some_and(|v| !v.is_null()) {
        " · in branch"
    } else {
        ""
    };
    let audience_count = post
        .get("audience_count")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let audience_name = post
        .get("audience_name")
        .and_then(Value::as_str)
        .unwrap_or("");
    let audience_label = match post.get("audience_kind").and_then(Value::as_str) {
        Some("participants") => format!("Selected people ({audience_count}){within}"),
        Some("team") => format!(
            "Team · {}{within}",
            if audience_name.is_empty() {
                "Team"
            } else {
                audience_name
            }
        ),
        Some("project") => format!(
            "Project · {}{within}",
            if audience_name.is_empty() {
                "Project"
            } else {
                audience_name
            }
        ),
        _ if post.get("department_id").is_some_and(|v| !v.is_null()) => format!(
            "Department · {}",
            if audience_name.is_empty() {
                "Your department"
            } else {
                audience_name
            }
        ),
        _ if post.get("branch_id").is_some_and(|v| !v.is_null()) => format!(
            "Branch · {}",
            if audience_name.is_empty() {
                "Branch"
            } else {
                audience_name
            }
        ),
        _ => "Everyone in the company".into(),
    };
    let content_raw = post.get("content_json").unwrap_or(&Value::Null);
    let content = if content_raw.is_null() {
        Value::Null
    } else {
        parse_json_text(content_raw)
    };
    let referenced = content_image_ids(&content);
    let files: Vec<Value> = files
        .into_iter()
        .filter(|file| match &referenced {
            None => true,
            Some(ids) => file
                .get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| ids.iter().any(|seen| seen == id)),
        })
        .collect();
    let rich_raw = post.get("rich_content_json").unwrap_or(&Value::Null);
    let has_task = task.is_some();
    view.insert("audienceLabel".into(), Value::String(audience_label));
    view.insert("aiName".into(), Value::String(ai_name.to_owned()));
    view.insert("content".into(), content);
    view.insert(
        "richContent".into(),
        if rich_raw.is_null() {
            Value::Null
        } else {
            parse_json_text(rich_raw)
        },
    );
    view.insert(
        "mentions".into(),
        parse_json_text(post.get("mentions_json").unwrap_or(&Value::Null)),
    );
    view.insert("linkedSources".into(), Value::Array(linked_sources));
    view.insert(
        "comments".into(),
        Value::Array(comments.iter().map(comment_view).collect()),
    );
    view.insert("files".into(), Value::Array(files));
    view.insert("agentReplies".into(), Value::Array(replies));
    let count = |name: &str| {
        counts
            .and_then(|row| row.get(name))
            .cloned()
            .unwrap_or_else(|| json!(0))
    };
    view.insert("appreciationCount".into(), count("appreciationCount"));
    view.insert(
        "appreciated".into(),
        counts
            .and_then(|row| row.get("appreciated"))
            .cloned()
            .unwrap_or_else(|| json!(false)),
    );
    view.insert(
        "followed".into(),
        counts
            .and_then(|row| row.get("followed"))
            .cloned()
            .unwrap_or_else(|| json!(false)),
    );
    view.insert("commentCount".into(), count("commentCount"));
    view.insert("task".into(), task.unwrap_or(Value::Null));
    view.insert(
        "trackingState".into(),
        tracking_state.map_or(Value::Null, Value::String),
    );
    view.insert("hasTask".into(), Value::Bool(has_task));
    Value::Object(view)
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
    fn home_query_mirrors_ts_rules() {
        assert_eq!(
            parse_home_query(&pairs(&[("post", "p1")])).unwrap(),
            BetaHomeQuery::PostView("p1".into())
        );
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
        assert_eq!(
            parse_home_query(&pairs(&[("stream", "all")]))
                .unwrap_err()
                .code,
            "VALIDATION_FAILED"
        );
    }

    #[test]
    fn home_query_number_coercion_mirrors_js_number() {
        // JS Number(): radix literals, JS-whitespace trimming, empty is 0.
        for (name, raw, expected) in [
            ("before", "0x10", 16),
            ("before", "0X1f", 31),
            ("before", "0b101", 5),
            ("before", "0o17", 15),
            ("limit", "0x14", 20),
            ("before", " 42 ", 42),
            ("before", "\u{feff}42\u{feff}", 42),
            ("before", "+42", 42),
            ("before", "42.", 42),
            ("before", "1e3", 1000),
            ("before", "9007199254740991", 9007199254740991),
            ("before", "0x1FFFFFFFFFFFFF", 9007199254740991),
        ] {
            let BetaHomeQuery::Feed(filter) = parse_home_query(&pairs(&[(name, raw)])).unwrap()
            else {
                panic!("{name}={raw}");
            };
            let actual = if name == "before" {
                filter.before
            } else {
                filter.limit
            };
            assert_eq!(actual, Some(expected), "{name}={raw}");
        }
        // Empty and whitespace-only coerce to 0, so the range checks fire
        // with their existing messages (TS: positive / min(1)).
        for (name, raw, message) in [
            ("before", "", "Number must be greater than 0"),
            ("before", "   ", "Number must be greater than 0"),
            ("limit", "", "Number must be greater than or equal to 1"),
            ("limit", "0x15", "Number must be less than or equal to 20"),
            ("before", "+0x10", "Expected number, received nan"),
            ("before", "-0x10", "Expected number, received nan"),
            ("before", "0x", "Expected number, received nan"),
            ("before", "0xG", "Expected number, received nan"),
            ("before", "0b2", "Expected number, received nan"),
            ("before", "0o8", "Expected number, received nan"),
            ("before", "Infinity", "Expected number, received nan"),
            ("before", "inf", "Expected number, received nan"),
            (
                "before",
                "9007199254740992",
                "Too big: expected int to be <=9007199254740991",
            ),
            (
                "limit",
                "9007199254740993",
                "Too big: expected int to be <=9007199254740991",
            ),
            (
                "before",
                "-9007199254740992",
                "Too small: expected int to be >=-9007199254740991",
            ),
        ] {
            let error = parse_home_query(&pairs(&[(name, raw)])).unwrap_err();
            assert_eq!(
                (error.code, error.message),
                ("VALIDATION_FAILED", message),
                "{name}={raw}"
            );
        }
    }

    #[test]
    fn task_source_ids_dedup_sort_and_limit() {
        assert_eq!(
            parse_task_source_query(&pairs(&[
                ("commentId", "c2"),
                ("x", "1"),
                ("commentId", "c1"),
                ("commentId", "c2"),
            ])),
            vec!["c2".to_owned(), "c1".to_owned(), "c2".to_owned()]
        );
        assert_eq!(
            normalize_comment_ids(&["c2".into(), "c1".into(), "c2".into()]).unwrap(),
            vec!["c1".to_owned(), "c2".to_owned()]
        );
        let many: Vec<String> = (0..21).map(|n| format!("c{n}")).collect();
        let error = normalize_comment_ids(&many).unwrap_err();
        assert_eq!(
            (error.code, error.message),
            ("SOURCE_LIMIT", "Select up to 20 comments.")
        );
    }

    #[test]
    fn snapshot_rules_and_serialization_order() {
        let post =
            json!({"id":"p1","body":"hi","author_name":"Ada","version":3,"linked_module":null});
        let comments = vec![json!({"id":"c1","body":"yo","author_name":"Bo","version":1})];
        assert_eq!(
            serialize_sources(&post, &comments),
            "[{\"id\":\"p1\",\"body\":\"hi\",\"author\":\"Ada\",\"version\":3},{\"id\":\"c1\",\"body\":\"yo\",\"author\":\"Bo\",\"version\":1}]"
        );
        let snapshot =
            assemble_snapshot(post.clone(), comments.clone(), &["c1".into()], "h".into()).unwrap();
        assert_eq!(snapshot["hash"], "h");
        assert_eq!(snapshot["commentIds"], json!(["c1"]));
        assert_eq!(snapshot["sources"][1]["author"], "Bo");
        let linked =
            json!({"id":"p1","body":"hi","author_name":"Ada","version":3,"linked_module":"pms"});
        let error = assemble_snapshot(linked, vec![], &[], "h".into()).unwrap_err();
        assert_eq!(error.code, "SOURCE_UNSUPPORTED");
        let error =
            assemble_snapshot(post.clone(), vec![], &["c1".into()], "h".into()).unwrap_err();
        assert_eq!(
            (error.code, error.message),
            (
                "SOURCE_CHANGED",
                "A selected comment is unavailable. Review the conversation again."
            )
        );
        let big = json!({"id":"p1","body":"x".repeat(18_001),"author_name":"Ada","version":3,"linked_module":null});
        let error = assemble_snapshot(big, vec![], &[], "h".into()).unwrap_err();
        assert_eq!(error.code, "SOURCE_LIMIT");
    }

    #[test]
    fn post_view_projection_matches_ts_fields() {
        let post = json!({
            "id":"p1","branch_id":"b1","department_id":null,"audience_kind":"team",
            "audience_name":"Ops","audience_count":4,"content_json":"[{\"type\":\"image\",\"attachmentId\":\"f1\"}]",
            "rich_content_json":null,"mentions_json":"[]","linked_module":null
        });
        let comments = vec![json!({
            "id":"c1","post_id":"p1","body":"yo","mentions_json":"[]","rich_content_json":null
        })];
        let counts =
            json!({"commentCount":7,"appreciationCount":2,"appreciated":true,"followed":false});
        let files = vec![json!({"id":"f1"}), json!({"id":"f2"})];
        let view = assemble_post_view(
            post,
            comments,
            Some(&counts),
            Some(json!({"id":"t1","state":"open"})),
            None,
            vec![],
            vec![],
            files,
            "AI",
        );
        assert_eq!(view["audienceLabel"], "Team · Ops · in branch");
        assert_eq!(view["aiName"], "AI");
        assert_eq!(view["files"], json!([{"id":"f1"}]));
        assert_eq!(view["comments"][0]["richContent"], Value::Null);
        assert_eq!(view["commentCount"], 7);
        assert_eq!(view["appreciated"], true);
        assert_eq!(view["task"], json!({"id":"t1","state":"open"}));
        assert_eq!(view["hasTask"], true);
        assert_eq!(view["trackingState"], Value::Null);
        assert_eq!(
            existing_task_response("t1", "open"),
            json!({"id":"t1","state":"open","existing":true})
        );
    }

    #[test]
    fn command_key_regex_equivalent() {
        assert!(valid_command_key("abcd1234"));
        assert!(valid_command_key(&"k".repeat(120)));
        assert!(!valid_command_key("short12"));
        assert!(!valid_command_key("has space in key"));
        assert!(!valid_command_key(&"k".repeat(121)));
        assert_eq!(command_key_required().code, "COMMAND_KEY_REQUIRED");
    }

    #[test]
    fn ai_request_schema_mirrors_ts() {
        assert_eq!(
            parse_ai_request(&json!({"kind": "summary"})).unwrap(),
            AiDraftRequest {
                kind: AiDraftKind::Summary,
                comment_ids: vec![]
            }
        );
        assert_eq!(
            parse_ai_request(&json!({"kind": "task", "commentIds": ["c1"], "extra": 1})).unwrap(),
            AiDraftRequest {
                kind: AiDraftKind::Task,
                comment_ids: vec!["c1".into()]
            }
        );
        for (input, message) in [
            (json!({}), "Required"),
            (
                json!({"kind": "bogus"}),
                "Invalid enum value. Expected 'summary' | 'task'.",
            ),
            (
                json!({"kind": "task", "commentIds": "c1"}),
                "Expected array, received string",
            ),
            (
                json!({"kind": "task", "commentIds": [7]}),
                "Expected string, received number",
            ),
            (
                json!({"kind": "task", "commentIds": [""]}),
                "String must contain at least 1 character(s)",
            ),
            (
                json!({"kind": "task", "commentIds": ["x".repeat(161)]}),
                "String must contain at most 160 character(s)",
            ),
            (
                json!({"kind": "task", "commentIds": vec!["c"; 21]}),
                "Array must contain at most 20 element(s)",
            ),
        ] {
            let error = parse_ai_request(&input).unwrap_err();
            assert_eq!(
                (error.code, error.message),
                ("VALIDATION_FAILED", message),
                "{input}"
            );
        }
        assert_eq!(
            parse_ai_request(&json!(null)).unwrap_err().code,
            "VALIDATION_FAILED"
        );
    }

    #[test]
    fn scope_mode_resolution_mirrors_ts() {
        for (raw, environment, expected) in [
            (None, None, ScopeMode::Disabled),
            (None, Some("production"), ScopeMode::Disabled),
            (Some("disabled"), None, ScopeMode::Disabled),
            (Some("disabled"), Some("production"), ScopeMode::Disabled),
            (Some("shadow"), Some("local"), ScopeMode::Shadow),
            (Some("enforced"), Some("local"), ScopeMode::Enforced),
        ] {
            assert_eq!(
                resolve_scope_mode(raw, environment).unwrap(),
                expected,
                "{raw:?}@{environment:?}"
            );
        }
        // Non-disabled modes require the local environment (TS order:
        // value validation first, so unknown values are configuration
        // errors even outside local).
        for (raw, environment, code, message) in [
            (
                Some("shadow"),
                None,
                "PACKAGE_ENFORCEMENT_ENVIRONMENT",
                "Package enforcement is unavailable in this environment.",
            ),
            (
                Some("enforced"),
                Some("production"),
                "PACKAGE_ENFORCEMENT_ENVIRONMENT",
                "Package enforcement is unavailable in this environment.",
            ),
            (
                Some("bogus"),
                Some("local"),
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ),
            (
                Some(""),
                Some("local"),
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ),
            (
                Some("bogus"),
                Some("production"),
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ),
        ] {
            let error = resolve_scope_mode(raw, environment).unwrap_err();
            assert_eq!(
                (error.kind, error.code, error.message),
                (FailureKind::Unavailable, code, message),
                "{raw:?}@{environment:?}"
            );
        }
    }

    #[test]
    fn read_scope_is_open_unless_a_mode_is_enforced() {
        let open = ReadScope {
            prefix: String::new(),
            predicate: "ws:open",
        };
        for modes in [
            ScopeModes {
                work: ScopeMode::Disabled,
                project: ScopeMode::Disabled,
                pms: ScopeMode::Disabled,
            },
            ScopeModes {
                work: ScopeMode::Shadow,
                project: ScopeMode::Shadow,
                pms: ScopeMode::Shadow,
            },
            ScopeModes {
                work: ScopeMode::Shadow,
                project: ScopeMode::Disabled,
                pms: ScopeMode::Disabled,
            },
            ScopeModes {
                work: ScopeMode::Disabled,
                project: ScopeMode::Shadow,
                pms: ScopeMode::Disabled,
            },
            ScopeModes {
                work: ScopeMode::Disabled,
                project: ScopeMode::Disabled,
                pms: ScopeMode::Shadow,
            },
        ] {
            assert_eq!(read_scope(modes).unwrap(), open, "{modes:?}");
        }
        // Any enforced owner mode fails closed instead of serving TRUE.
        for modes in [
            ScopeModes {
                work: ScopeMode::Enforced,
                project: ScopeMode::Disabled,
                pms: ScopeMode::Disabled,
            },
            ScopeModes {
                work: ScopeMode::Disabled,
                project: ScopeMode::Enforced,
                pms: ScopeMode::Disabled,
            },
            ScopeModes {
                work: ScopeMode::Disabled,
                project: ScopeMode::Disabled,
                pms: ScopeMode::Enforced,
            },
            ScopeModes {
                work: ScopeMode::Shadow,
                project: ScopeMode::Enforced,
                pms: ScopeMode::Shadow,
            },
        ] {
            let error = read_scope(modes).unwrap_err();
            assert_eq!(
                (error.kind, error.code, error.message),
                (
                    FailureKind::Unavailable,
                    "WORK_SOCIAL_SCOPE_UNAVAILABLE",
                    "The native beta read is unavailable while package enforcement is enforced."
                ),
                "{modes:?}"
            );
        }
    }
}
