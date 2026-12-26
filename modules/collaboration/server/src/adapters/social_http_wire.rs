//! Social HTTP/command JSON normalization. This adapter grants no mutation
//! authority; the composition backend resolves the current actor and owner unit.
use crate::domain::beta_reads::{expected_array, expected_string};
use crate::domain::social::{
    Audience, Change, FollowTarget, LinkedRecordInput, MentionInput, MentionKind, STORED_VERSION,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;

pub const MAX_EXPECTED_VERSION: i64 = 9_007_199_254_740_991;

#[derive(Debug)]
pub struct DecodedSocialCommand {
    pub change: Change,
    /// Normalized input retained for the Workflow idempotency fingerprint.
    pub input: Value,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "SOCIAL_INPUT_INVALID",
        "Provide a valid collaboration value.",
    )
}

fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str, BusinessError> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(invalid)
}

fn optional_text<'a>(value: &'a Value, key: &str) -> Result<Option<&'a str>, BusinessError> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if !value.is_empty() => Ok(Some(value)),
        _ => Err(invalid()),
    }
}

fn positive(value: &Value, key: &str) -> Result<i64, BusinessError> {
    let n = value.get(key).and_then(Value::as_f64).ok_or_else(invalid)?;
    if !n.is_finite() || n.fract() != 0.0 || !(1.0..=MAX_EXPECTED_VERSION as f64).contains(&n) {
        return Err(invalid());
    }
    Ok(n as i64)
}

/// Absent/null `expectedVersion` on the TS stored-version actions
/// (retract, delete/edit comment) decodes to [`STORED_VERSION`]; an
/// explicit value must still be a positive integer.
fn stored_version(value: &Value) -> Result<i64, BusinessError> {
    match value.get("expectedVersion") {
        None | Some(Value::Null) => Ok(STORED_VERSION),
        Some(_) => positive(value, "expectedVersion"),
    }
}

/// Strip rich mention ranges (`label`/`start`/`end`) the public post
/// dispatch never forwards: mention resolution keeps only
/// `kind`/`targetId`, and ranged mentions would trip the strict
/// rich-input guard in [`decode_social_command`].
fn plain_mentions(raw: &Value) -> Value {
    let mut out = raw.clone();
    if let Some(items) = out.get_mut("mentions").and_then(Value::as_array_mut) {
        for item in items.iter_mut().filter(|item| item.is_object()) {
            if let Some(map) = item.as_object_mut() {
                map.remove("label");
                map.remove("start");
                map.remove("end");
            }
        }
    }
    out
}

fn boolean(value: &Value, key: &str) -> Result<bool, BusinessError> {
    value.get(key).and_then(Value::as_bool).ok_or_else(invalid)
}

fn handover_date(value: &str) -> bool {
    let b = value.as_bytes();
    if b.len() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || b.iter()
            .enumerate()
            .any(|(i, c)| i != 4 && i != 7 && !c.is_ascii_digit())
    {
        return false;
    }
    let year = value[0..4].parse::<u32>().unwrap_or(0);
    let month = value[5..7].parse::<usize>().unwrap_or(0);
    let day = value[8..10].parse::<u32>().unwrap_or(0);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let lengths = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    (1..=12).contains(&month) && day > 0 && day <= lengths[month - 1]
}

fn strings(value: &Value, key: &str) -> Result<Vec<String>, BusinessError> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| item.as_str().map(str::to_owned).ok_or_else(invalid))
            .collect(),
        _ => Err(invalid()),
    }
}

fn mentions(value: &Value) -> Result<Vec<MentionInput>, BusinessError> {
    match value.get("mentions") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                Ok(MentionInput {
                    kind: MentionKind::parse(text(item, "kind")?)?,
                    target_id: text(item, "targetId")?.to_owned(),
                })
            })
            .collect(),
        _ => Err(invalid()),
    }
}

fn linked_record(value: &Value) -> Result<Option<LinkedRecordInput>, BusinessError> {
    match value.get("linkedRecord") {
        None | Some(Value::Null) => Ok(None),
        Some(record) => Ok(Some(LinkedRecordInput {
            module: text(record, "module")?.to_owned(),
            id: text(record, "id")?.to_owned(),
        })),
    }
}

/// `operation` is selected by the registered route. Path identifiers are only
/// accepted for the operations that own them.
pub fn decode_social_command(
    operation: &str,
    post_id: Option<&str>,
    comment_id: Option<&str>,
    raw: &Value,
) -> Result<DecodedSocialCommand, BusinessError> {
    if !raw.is_object() {
        return Err(invalid());
    }
    // The native comment command does not yet preserve rich documents, mention
    // ranges or uploaded images. Refuse these inputs until the owner can commit
    // them together; accepting them here would silently discard user content.
    if matches!(operation, "social.comment.publish" | "social.comment.edit")
        && (raw.get("richContent").is_some()
            || raw.get("commentDraftId").is_some_and(|v| !v.is_null())
            || raw
                .get("mentions")
                .and_then(Value::as_array)
                .is_some_and(|items| {
                    items.iter().any(|item| {
                        ["label", "start", "end"]
                            .iter()
                            .any(|key| item.get(key).is_some())
                    })
                }))
    {
        return Err(BusinessError::invalid(
            "SOCIAL_COMMENT_RICH_UNAVAILABLE",
            "Rich comments and uploaded images are not yet available.",
        ));
    }
    let post = |value: Option<&str>| value.map(str::to_owned).ok_or_else(invalid);
    let change = match operation {
        "social.post.publish" => Change::PublishPost {
            body: text(raw, "body")?.to_owned(),
            audience: Audience::parse(text(raw, "audience")?)?,
            tags: strings(raw, "tags")?,
            mentions: mentions(raw)?,
            linked_record: linked_record(raw)?,
        },
        "social.story.publish" => story_change(raw)?,
        "social.story.archive" => Change::ArchiveStory {
            id: post(post_id)?,
            expected_version: positive(raw, "expectedVersion")?,
        },
        "social.comment.publish" => Change::PublishComment {
            post_id: post(post_id)?,
            body: text(raw, "body")?.to_owned(),
            parent_comment_id: optional_text(raw, "parentCommentId")?.map(str::to_owned),
            mentions: mentions(raw)?,
            comment_upload_id: optional_text(raw, "commentDraftId")?.map(str::to_owned),
        },
        "social.comment.edit" => Change::EditComment {
            post_id: post(post_id)?,
            id: comment_id.map(str::to_owned).ok_or_else(invalid)?,
            expected_version: stored_version(raw)?,
            body: text(raw, "body")?.to_owned(),
            mentions: mentions(raw)?,
        },
        "social.comment.remove" => Change::TombstoneComment {
            post_id: post(post_id)?,
            id: comment_id.map(str::to_owned).ok_or_else(invalid)?,
            expected_version: stored_version(raw)?,
        },
        "social.post.appreciate" => Change::SetReaction {
            post_id: post(post_id)?,
            active: boolean(raw, "active")?,
        },
        "social.post.follow" => Change::SetFollow {
            target: FollowTarget::Post,
            target_id: post(post_id)?,
            active: boolean(raw, "active")?,
        },
        "social.topic.follow" => Change::SetFollow {
            target: FollowTarget::Topic,
            target_id: post(post_id)?,
            active: boolean(raw, "active")?,
        },
        "social.post.report" => Change::ReportPost {
            post_id: post(post_id)?,
            reason: text(raw, "reason")?.to_owned(),
        },
        "social.post.edit" => Change::EditPost {
            id: post(post_id)?,
            expected_version: positive(raw, "expectedVersion")?,
            body: raw
                .get("body")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            mentions: mentions(raw)?,
            content_json: raw
                .get("content")
                .filter(|value| !value.is_null())
                .map(serde_json::to_string)
                .transpose()
                .map_err(|_| invalid())?,
            rich_content_json: raw
                .get("richContent")
                .filter(|value| !value.is_null())
                .map(serde_json::to_string)
                .transpose()
                .map_err(|_| invalid())?,
            edit_upload_id: optional_text(raw, "editDraftId")?.map(str::to_owned),
        },
        "social.handover.publish" => {
            if raw.as_object().is_none_or(|obj| {
                obj.keys()
                    .any(|k| !["date", "body", "sources", "recipientIds"].contains(&k.as_str()))
            }) {
                return Err(invalid());
            }
            let date = text(raw, "date")?;
            if !handover_date(date) {
                return Err(invalid());
            }
            let recipient_ids = strings(raw, "recipientIds")?;
            if recipient_ids.is_empty()
                || recipient_ids.len() > 20
                || recipient_ids
                    .iter()
                    .any(|id| id.is_empty() || id.chars().count() > 160)
                || recipient_ids
                    .iter()
                    .collect::<std::collections::HashSet<_>>()
                    .len()
                    != recipient_ids.len()
            {
                return Err(invalid());
            }
            let sources = match raw.get("sources") {
                Some(Value::Array(items)) if !items.is_empty() && items.len() <= 5 => items
                    .iter()
                    .map(|item| {
                        let kind = match item.get("kind") {
                            None => "staff_task",
                            Some(Value::String(kind))
                                if matches!(kind.as_str(), "staff_task" | "pms_record") =>
                            {
                                kind
                            }
                            _ => return Err(invalid()),
                        };
                        let id = text(item, "id")?;
                        if id.chars().count() > 160 {
                            return Err(invalid());
                        }
                        Ok(crate::domain::social::HandoverSource {
                            kind: kind.to_owned(),
                            id: text(item, "id")?.to_owned(),
                            source_version: positive(item, "sourceVersion")?,
                        })
                    })
                    .collect::<Result<Vec<_>, BusinessError>>()?,
                _ => return Err(invalid()),
            };
            if sources
                .iter()
                .map(|s| &s.id)
                .collect::<std::collections::HashSet<_>>()
                .len()
                != sources.len()
            {
                return Err(invalid());
            }
            let body = text(raw, "body")?;
            let body = crate::domain::collaboration_work::js_trim(body);
            if body.is_empty() || body.chars().count() > 3000 {
                return Err(invalid());
            }
            Change::PublishHandoverPost {
                date: date.to_owned(),
                body: body.to_owned(),
                recipient_ids,
                sources,
            }
        }
        "social.post.hide" => Change::ModeratePost { id: post(post_id)? },
        "social.post.retract" => Change::RetractPost {
            id: post(post_id)?,
            expected_version: stored_version(raw)?,
        },
        "social.comment.upload.create" => Change::CommentUploadCreate {
            post_id: post(post_id)?,
        },
        "social.comment.upload.cancel" => Change::CommentUploadCancel { id: post(post_id)? },
        "social.post.edit-upload.create" => Change::PostEditUploadCreate {
            post_id: post(post_id)?,
            expected_version: positive(raw, "expectedVersion")?,
        },
        "social.post.edit-upload.cancel" => Change::PostEditUploadCancel { id: post(post_id)? },
        "social.draft.publish" => Change::PublishDraft {
            id: post(post_id)?,
            version: positive(raw, "version")?,
        },
        "social.draft.save" => {
            let mut audience_kind = None;
            let mut audience_id = None;
            let mut participants = Vec::new();
            match raw.get("audience") {
                Some(Value::Null) => {}
                None => match raw.get("branchId") {
                    Some(Value::Null) => audience_kind = Some("company".to_owned()),
                    Some(Value::String(value)) if !value.is_empty() => {
                        audience_kind = Some("branch".to_owned());
                        audience_id = Some(value.clone());
                    }
                    None => {}
                    _ => return Err(invalid()),
                },
                Some(Value::Object(audience)) => {
                    let kind = audience
                        .get("kind")
                        .and_then(Value::as_str)
                        .ok_or_else(invalid)?;
                    match kind {
                        "company" => audience_kind = Some("company".to_owned()),
                        "branch" | "department" | "team" | "project" => {
                            audience_kind = Some(kind.to_owned());
                            audience_id = Some(
                                audience
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .filter(|value| !value.is_empty())
                                    .ok_or_else(invalid)?
                                    .to_owned(),
                            );
                        }
                        "participants" => {
                            audience_kind = Some("participants".to_owned());
                            participants = audience
                                .get("userIds")
                                .and_then(Value::as_array)
                                .ok_or_else(invalid)?
                                .iter()
                                .map(|value| {
                                    value
                                        .as_str()
                                        .filter(|value| !value.is_empty())
                                        .map(str::to_owned)
                                        .ok_or_else(invalid)
                                })
                                .collect::<Result<Vec<_>, _>>()?;
                        }
                        _ => return Err(invalid()),
                    }
                }
                _ => return Err(invalid()),
            }
            let sources = match raw.get("sources") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(items)) if items.len() <= 5 => items.clone(),
                _ => return Err(invalid()),
            };
            let purpose = optional_text(raw, "purpose")?.unwrap_or("update");
            if !matches!(
                purpose,
                "update" | "plan" | "blocker" | "handover" | "announcement"
            ) {
                return Err(invalid());
            }
            let expected_version = match raw.get("expectedVersion") {
                None | Some(Value::Null) => 1,
                Some(value) => value.as_i64().ok_or_else(invalid)?,
            };
            Change::SavePostDraft {
                id: post_id.or(optional_text(raw, "id")?).map(str::to_owned),
                body: raw
                    .get("body")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                audience_kind,
                audience_id,
                participants,
                sources_json: serde_json::to_string(&sources).map_err(|_| invalid())?,
                purpose: purpose.to_owned(),
                mentions: mentions(raw)?,
                content_json: raw
                    .get("content")
                    .filter(|value| !value.is_null())
                    .map(serde_json::to_string)
                    .transpose()
                    .map_err(|_| invalid())?,
                rich_content_json: raw
                    .get("richContent")
                    .filter(|value| !value.is_null())
                    .map(serde_json::to_string)
                    .transpose()
                    .map_err(|_| invalid())?,
                expected_version,
            }
        }
        _ => return Err(invalid()),
    };
    Ok(DecodedSocialCommand {
        change,
        input: raw.clone(),
    })
}

fn validation_failed(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

fn story_text(
    raw: &Value,
    key: &str,
    max: usize,
    too_long: &'static str,
) -> Result<String, BusinessError> {
    let value = match raw.get(key) {
        None => return Err(validation_failed("Required")),
        Some(Value::String(value)) => value.clone(),
        Some(other) => return Err(validation_failed(expected_string(other))),
    };
    let trimmed = crate::domain::collaboration_work::js_trim(&value);
    let length = trimmed.chars().count();
    if length < 1 {
        return Err(validation_failed(
            "String must contain at least 1 character(s)",
        ));
    }
    if length > max {
        return Err(validation_failed(too_long));
    }
    Ok(trimmed.to_owned())
}

/// TS `createStorySchema` (`domain/social.ts`) for the public
/// `POST /stories` route: trimmed `title` 1..=80 and `body` 1..=500,
/// `audience` holding|branch (default holding), `theme`
/// sage|sunset|sky|plum (default sage). Issues keep the
/// `422 VALIDATION_FAILED` first-issue shape in schema key order.
fn story_change(raw: &Value) -> Result<Change, BusinessError> {
    let title = story_text(
        raw,
        "title",
        80,
        "String must contain at most 80 character(s)",
    )?;
    let body = story_text(
        raw,
        "body",
        500,
        "String must contain at most 500 character(s)",
    )?;
    let audience = match raw.get("audience") {
        None => Audience::Holding,
        Some(Value::String(value)) if value == "holding" => Audience::Holding,
        Some(Value::String(value)) if value == "branch" => Audience::Branch,
        Some(_) => {
            return Err(validation_failed(
                "Invalid enum value. Expected 'holding' | 'branch'.",
            ));
        }
    };
    let theme = match raw.get("theme") {
        None => "sage".to_owned(),
        Some(Value::String(value))
            if matches!(value.as_str(), "sage" | "sunset" | "sky" | "plum") =>
        {
            value.clone()
        }
        Some(_) => {
            return Err(validation_failed(
                "Invalid enum value. Expected 'sage' | 'sunset' | 'sky' | 'plum'.",
            ));
        }
    };
    Ok(Change::CreateStory {
        title,
        body,
        theme,
        audience,
    })
}

/// JS `String(value)` for the scalar shapes the retained public report
/// branch forwards (`String(body.body ?? "")` in `posts/[id]/route.ts`):
/// nullish becomes empty, booleans and numbers spell out, arrays join with
/// commas (nullish items empty), objects become `[object Object]`.
pub fn js_string(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| js_string(Some(item)))
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".into(),
    }
}

/// The native-dispatched public post actions (`posts/[id]/route.ts`):
/// `comment` forwards only the comment fields, `report` forwards
/// `{reason: String(body ?? "")}`, and the rest forward the raw body to
/// the feed actions owner operation.
pub fn decode_public_post_action(
    action: &str,
    post_id: &str,
    raw: &Value,
) -> Result<DecodedSocialCommand, BusinessError> {
    match action {
        "comment" => {
            let mut picked = serde_json::Map::new();
            for key in ["body", "parentCommentId", "mentions", "commentDraftId"] {
                if let Some(value) = raw.get(key) {
                    picked.insert(key.to_owned(), value.clone());
                }
            }
            decode_social_command(
                "social.comment.publish",
                Some(post_id),
                None,
                &plain_mentions(&Value::Object(picked)),
            )
        }
        "report" => decode_social_command(
            "social.post.report",
            Some(post_id),
            None,
            &serde_json::json!({"reason": js_string(raw.get("body"))}),
        ),
        "edit" => decode_social_command("social.post.edit", Some(post_id), None, raw),
        "retract" => decode_social_command("social.post.retract", Some(post_id), None, raw),
        "hide" => decode_social_command("social.post.hide", Some(post_id), None, raw),
        "appreciate" => decode_social_command("social.post.appreciate", Some(post_id), None, raw),
        "follow" => decode_social_command("social.post.follow", Some(post_id), None, raw),
        _ => Err(invalid()),
    }
}

fn beta_id(raw: &Value, key: &str) -> Result<(), BusinessError> {
    match raw.get(key) {
        None => Ok(()),
        Some(Value::String(value)) => {
            let length = value.chars().count();
            if length < 1 {
                return Err(validation_failed(
                    "String must contain at least 1 character(s)",
                ));
            }
            if length > 160 {
                return Err(validation_failed(
                    "String must contain at most 160 character(s)",
                ));
            }
            Ok(())
        }
        Some(other) => Err(validation_failed(expected_string(other))),
    }
}

/// Retained beta fall-through for `POST /posts/{id}`: the Zod command
/// schema from `application/api.ts` (action enum plus the bounded optional
/// fields, validated in shape order), then the owner mapping for the
/// comment actions the native dispatch does not claim. Delete/edit comment
/// keep the TS service `COMMENT_ID_REQUIRED` rule and the TS stored-version
/// guard (absent `expectedVersion` decodes to [`STORED_VERSION`]). Beta
/// `edit_comment` drops `richContent` and mention ranges like the public
/// `comment` pick above: the owner update stores plain body/mentions and
/// refuses rich comments (`rich_content_json IS NULL`), so a rich edit
/// still answers the owner conflict instead of silently rewriting it.
pub fn decode_beta_post_command(
    raw: &Value,
    post_id: &str,
) -> Result<DecodedSocialCommand, BusinessError> {
    let action = match raw.get("action") {
        None => return Err(validation_failed("Required")),
        Some(Value::String(value)) => value.as_str(),
        Some(other) => return Err(validation_failed(expected_string(other))),
    };
    if !matches!(
        action,
        "comment"
            | "delete_comment"
            | "edit_comment"
            | "appreciate"
            | "follow"
            | "report"
            | "hide"
            | "edit"
            | "retract"
    ) {
        return Err(validation_failed(
            "Invalid enum value. Expected 'comment' | 'delete_comment' | 'edit_comment' | 'appreciate' | 'follow' | 'report' | 'hide' | 'edit' | 'retract'.",
        ));
    }
    match raw.get("body") {
        None => {}
        Some(Value::String(value)) => {
            if value.chars().count() > 30_000 {
                return Err(validation_failed(
                    "String must contain at most 30000 character(s)",
                ));
            }
        }
        Some(other) => return Err(validation_failed(expected_string(other))),
    }
    if let Some(version) = raw.get("expectedVersion") {
        let number = version.as_f64().ok_or_else(|| {
            validation_failed(match version {
                Value::Bool(_) => "Expected number, received boolean",
                Value::String(_) => "Expected number, received string",
                Value::Array(_) => "Expected number, received array",
                Value::Object(_) => "Expected number, received object",
                _ => "Expected number, received null",
            })
        })?;
        if !number.is_finite() || number.fract() != 0.0 {
            return Err(validation_failed("Expected integer, received float"));
        }
        if number > MAX_EXPECTED_VERSION as f64 {
            return Err(validation_failed(
                "Too big: expected int to be <=9007199254740991",
            ));
        }
        if number < 1.0 {
            return Err(validation_failed("Number must be greater than 0"));
        }
    }
    match raw.get("active") {
        None | Some(Value::Bool(_)) => {}
        Some(other) => {
            return Err(validation_failed(match other {
                Value::Null => "Expected boolean, received null",
                Value::Number(_) => "Expected boolean, received number",
                Value::String(_) => "Expected boolean, received string",
                Value::Array(_) => "Expected boolean, received array",
                _ => "Expected boolean, received object",
            }));
        }
    }
    match raw.get("mentions") {
        None | Some(Value::Array(_)) => {}
        Some(other) => return Err(validation_failed(expected_array(other))),
    }
    match raw.get("mentionUserIds") {
        None => {}
        Some(Value::Array(items)) => {
            if items.len() > 10 {
                return Err(validation_failed(
                    "Array must contain at most 10 element(s)",
                ));
            }
            for item in items {
                match item {
                    Value::String(value) => {
                        if value.chars().count() > 160 {
                            return Err(validation_failed(
                                "String must contain at most 160 character(s)",
                            ));
                        }
                    }
                    other => return Err(validation_failed(expected_string(other))),
                }
            }
        }
        Some(other) => return Err(validation_failed(expected_array(other))),
    }
    for key in [
        "parentCommentId",
        "commentId",
        "commentDraftId",
        "editDraftId",
    ] {
        beta_id(raw, key)?;
    }
    match action {
        "delete_comment" | "edit_comment" => {
            let comment_id = raw
                .get("commentId")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    BusinessError::invalid("COMMENT_ID_REQUIRED", "Choose a comment to delete.")
                })?;
            let operation = if action == "delete_comment" {
                "social.comment.remove"
            } else {
                "social.comment.edit"
            };
            if action == "edit_comment" {
                let mut plain = plain_mentions(raw);
                if let Some(map) = plain.as_object_mut() {
                    map.remove("richContent");
                }
                return decode_social_command(operation, Some(post_id), Some(comment_id), &plain);
            }
            decode_social_command(operation, Some(post_id), Some(comment_id), raw)
        }
        _ => decode_public_post_action(action, post_id, raw),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn story_wire_bounds_count_unicode_scalars() {
        let at_limit = json!({"title": "😀".repeat(80), "body": "x"});
        assert!(
            decode_social_command("social.story.publish", None, None, &at_limit).is_ok()
        );
        let over = json!({"title": "😀".repeat(81), "body": "x"});
        assert!(
            decode_social_command("social.story.publish", None, None, &over).is_err()
        );
    }

    #[test]
    fn handover_wire_retains_date_and_each_selected_version_for_authority_and_replay() {
        let raw = json!({"date":"2024-02-29","body":"  Handover  ","recipientIds":["u-1"],"sources":[{"id":"task-1","sourceVersion":4},{"kind":"pms_record","id":"room-1","sourceVersion":8}]});
        let decoded = decode_social_command("social.handover.publish", None, None, &raw).unwrap();
        match &decoded.change {
            Change::PublishHandoverPost {
                date,
                body,
                sources,
                ..
            } => {
                assert_eq!(date, "2024-02-29");
                assert_eq!(body, "Handover");
                assert_eq!(
                    (&sources[0].kind, sources[0].source_version),
                    (&"staff_task".to_string(), 4)
                );
                assert_eq!(
                    (&sources[1].kind, sources[1].source_version),
                    (&"pms_record".to_string(), 8)
                );
            }
            other => panic!("unexpected change {other:?}"),
        }
        let original = crate::adapters::command_ledger::fingerprint(
            "social.handover.publish",
            &decoded.change,
        );
        for (field, value) in [("date", json!("2024-03-01")), ("version", json!(5))] {
            let mut altered = raw.clone();
            if field == "date" {
                altered["date"] = value;
            } else {
                altered["sources"][0]["sourceVersion"] = value;
            }
            let next =
                decode_social_command("social.handover.publish", None, None, &altered).unwrap();
            assert_ne!(
                original,
                crate::adapters::command_ledger::fingerprint(
                    "social.handover.publish",
                    &next.change
                )
            );
        }
    }

    #[test]
    fn handover_wire_rejects_missing_or_duplicate_source_authority_inputs() {
        let valid = json!({"date":"2024-02-29","body":"Handover","recipientIds":["u-1"],"sources":[{"id":"task-1","sourceVersion":4}]});
        for mutation in 0..7 {
            let mut raw = valid.clone();
            match mutation {
                0 => raw["date"] = json!("2023-02-29"),
                1 => {
                    raw["sources"][0]
                        .as_object_mut()
                        .unwrap()
                        .remove("sourceVersion");
                }
                2 => raw["sources"][0]["sourceVersion"] = json!(0),
                3 => raw["sources"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"id":"task-1","sourceVersion":4,"kind":"pms_record"})),
                4 => raw["recipientIds"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!("u-1")),
                5 => raw["sources"][0]["kind"] = json!("staff_project"),
                _ => raw["unexpected"] = json!(true),
            }
            assert!(
                decode_social_command("social.handover.publish", None, None, &raw).is_err(),
                "mutation {mutation}"
            );
        }
    }

    #[test]
    fn post_and_comment_payloads_normalize_without_granting_authority() {
        let decoded = decode_social_command(
            "social.post.publish",
            None,
            None,
            &json!({
                "body":" Hello #Ops ",
                "audience":"branch",
                "tags":["Policy"],
                "mentions":[{"kind":"person","targetId":"user-1"}],
                "linkedRecord":{"module":"people_payroll","id":"leave-1"}
            }),
        )
        .unwrap();
        match decoded.change {
            Change::PublishPost {
                body,
                audience,
                tags,
                mentions,
                linked_record,
            } => {
                assert_eq!(body, " Hello #Ops ");
                assert_eq!(audience, Audience::Branch);
                assert_eq!(tags, vec!["Policy".to_owned()]);
                assert_eq!(mentions[0].target_id, "user-1");
                assert_eq!(linked_record.unwrap().module, "people_payroll");
            }
            other => panic!("unexpected change {other:?}"),
        }
        let decoded = decode_social_command(
            "social.comment.edit",
            Some("post-1"),
            Some("comment-1"),
            &json!({"body":"Reply","expectedVersion":2}),
        )
        .unwrap();
        assert!(matches!(
            decoded.change,
            Change::EditComment {
                expected_version: 2,
                ..
            }
        ));
    }

    #[test]
    fn upload_draft_identifiers_are_normalized_on_comment_and_post_edit() {
        let decoded = decode_social_command(
            "social.comment.publish",
            Some("post-1"),
            None,
            &json!({
                "body":"Reply",
                "commentDraftId":"comment-upload-1",
                "mentions":[]
            }),
        )
        .unwrap_err();
        assert_eq!(decoded.code, "SOCIAL_COMMENT_RICH_UNAVAILABLE");
        let decoded = decode_social_command(
            "social.post.edit",
            Some("post-1"),
            None,
            &json!({
                "body":"Edited",
                "expectedVersion":2,
                "editDraftId":"post-edit-upload-1",
                "mentions":[]
            }),
        )
        .unwrap();
        assert!(matches!(
            decoded.change,
            Change::EditPost {
                edit_upload_id: Some(id),
                ..
            } if id == "post-edit-upload-1"
        ));
    }

    #[test]
    fn rich_comment_inputs_fail_before_content_is_discarded() {
        for (operation, comment, input) in [
            (
                "social.comment.publish",
                None,
                json!({"body":"hello","richContent":{"version":1,"blocks":[]}}),
            ),
            (
                "social.comment.edit",
                Some("comment-1"),
                json!({"body":"hello","expectedVersion":1,"mentions":[{"kind":"person","targetId":"u","label":"User","start":0,"end":4}]}),
            ),
        ] {
            let error =
                decode_social_command(operation, Some("post-1"), comment, &input).unwrap_err();
            assert_eq!(error.code, "SOCIAL_COMMENT_RICH_UNAVAILABLE");
        }
    }

    #[test]
    fn missing_or_malformed_fields_are_rejected_before_the_owner() {
        for (operation, post, comment, value) in [
            (
                "social.post.publish",
                None,
                None,
                json!({"body":"x","audience":"private"}),
            ),
            ("social.comment.publish", None, None, json!({"body":"x"})),
            (
                "social.comment.remove",
                Some("p"),
                Some("c"),
                json!({"expectedVersion":0}),
            ),
            (
                "social.post.appreciate",
                Some("p"),
                None,
                json!({"active":"yes"}),
            ),
            ("bogus", None, None, json!({})),
        ] {
            assert_eq!(
                decode_social_command(operation, post, comment, &value)
                    .unwrap_err()
                    .code,
                "SOCIAL_INPUT_INVALID"
            );
        }
    }

    #[test]
    fn story_publish_mirrors_create_story_schema() {
        let decoded = decode_social_command(
            "social.story.publish",
            None,
            None,
            &json!({"title":" Launch ","body":" Hello "}),
        )
        .unwrap();
        assert!(matches!(
            decoded.change,
            Change::CreateStory {
                ref title,
                ref body,
                ref theme,
                audience: Audience::Holding,
            } if title == "Launch" && body == "Hello" && theme == "sage"
        ));
        for (input, message) in [
            (json!({"body":"x"}), "Required"),
            (
                json!({"title":"  ","body":"x"}),
                "String must contain at least 1 character(s)",
            ),
            (
                json!({"title":"x".repeat(81),"body":"x"}),
                "String must contain at most 80 character(s)",
            ),
            (
                json!({"title":"t","body":"x".repeat(501)}),
                "String must contain at most 500 character(s)",
            ),
            (
                json!({"title":"t","body":"b","audience":"team"}),
                "Invalid enum value. Expected 'holding' | 'branch'.",
            ),
            (
                json!({"title":"t","body":"b","theme":"neon"}),
                "Invalid enum value. Expected 'sage' | 'sunset' | 'sky' | 'plum'.",
            ),
            (
                json!({"title":7,"body":"b"}),
                "Expected string, received number",
            ),
        ] {
            let error =
                decode_social_command("social.story.publish", None, None, &input).unwrap_err();
            assert_eq!(
                (error.code, error.message),
                ("VALIDATION_FAILED", message),
                "{input}"
            );
        }
    }

    #[test]
    fn public_post_dispatch_picks_fields_and_stringifies_report() {
        let raw = json!({
            "action":"comment","body":"Reply","parentCommentId":"c1",
            "mentions":[],"commentDraftId":null,"extra":true
        });
        let decoded = decode_public_post_action("comment", "post-1", &raw).unwrap();
        assert_eq!(
            decoded.input,
            json!({"body":"Reply","parentCommentId":"c1","mentions":[],"commentDraftId":null})
        );
        assert!(matches!(
            decoded.change,
            Change::PublishComment { ref parent_comment_id, .. }
                if parent_comment_id.as_deref() == Some("c1")
        ));
        let decoded = decode_public_post_action(
            "report",
            "post-1",
            &json!({"action":"report","body":"spam"}),
        )
        .unwrap();
        assert!(matches!(
            decoded.change,
            Change::ReportPost { ref reason, .. } if reason == "spam"
        ));
        // Missing report body forwards the empty reason, which the owner
        // decode rejects instead of dropping the report silently.
        assert_eq!(
            decode_public_post_action("report", "post-1", &json!({"action":"report"}))
                .unwrap_err()
                .code,
            "SOCIAL_INPUT_INVALID"
        );
        let decoded = decode_public_post_action(
            "appreciate",
            "post-1",
            &json!({"action":"appreciate","active":false}),
        )
        .unwrap();
        assert!(matches!(
            decoded.change,
            Change::SetReaction { active: false, .. }
        ));
        assert_eq!(js_string(Some(&json!(["a", null, 7]))), "a,,7");
        assert_eq!(js_string(Some(&json!({"x":1}))), "[object Object]");
        assert_eq!(js_string(None), "");
    }

    #[test]
    fn beta_post_command_validates_schema_then_maps_comment_actions() {
        let error =
            decode_beta_post_command(&json!({"action":"delete_comment"}), "post-1").unwrap_err();
        assert_eq!(
            (error.code, error.message),
            ("COMMENT_ID_REQUIRED", "Choose a comment to delete.")
        );
        let error = decode_beta_post_command(&json!({"action":"explode"}), "post-1").unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");
        assert!(error.message.starts_with("Invalid enum value."));
        let error = decode_beta_post_command(
            &json!({"action":"delete_comment","commentId":"c1","body":"x".repeat(30_001)}),
            "post-1",
        )
        .unwrap_err();
        assert_eq!(
            (error.code, error.message),
            (
                "VALIDATION_FAILED",
                "String must contain at most 30000 character(s)"
            )
        );
        let decoded = decode_beta_post_command(
            &json!({"action":"delete_comment","commentId":"c1","expectedVersion":3}),
            "post-1",
        )
        .unwrap();
        assert!(matches!(
            decoded.change,
            Change::TombstoneComment {
                ref id,
                expected_version: 3,
                ..
            } if id == "c1"
        ));
        let decoded = decode_beta_post_command(
            &json!({"action":"edit_comment","commentId":"c1","expectedVersion":2,"body":"Edited","mentions":[]}),
            "post-1",
        )
        .unwrap();
        assert!(matches!(
            decoded.change,
            Change::EditComment {
                expected_version: 2,
                ..
            }
        ));
    }

    #[test]
    fn stored_version_actions_accept_absent_version_and_reject_explicit_zero() {
        // UI shapes: retract and delete_comment send no version at all.
        let decoded = decode_beta_post_command(&json!({"action":"retract"}), "post-1").unwrap();
        assert!(matches!(
            decoded.change,
            Change::RetractPost {
                expected_version: STORED_VERSION,
                ..
            }
        ));
        let decoded =
            decode_beta_post_command(&json!({"action":"delete_comment","commentId":"c1"}), "post-1")
                .unwrap();
        assert!(matches!(
            decoded.change,
            Change::TombstoneComment {
                expected_version: STORED_VERSION,
                ..
            }
        ));
        let decoded = decode_social_command(
            "social.post.retract",
            Some("post-1"),
            None,
            &json!({"expectedVersion": null}),
        )
        .unwrap();
        assert!(matches!(
            decoded.change,
            Change::RetractPost {
                expected_version: STORED_VERSION,
                ..
            }
        ));
        // An explicit non-positive version is still invalid input.
        let error = decode_social_command(
            "social.comment.remove",
            Some("post-1"),
            Some("c1"),
            &json!({"expectedVersion": 0}),
        )
        .unwrap_err();
        assert_eq!(error.code, "SOCIAL_INPUT_INVALID");
    }

    #[test]
    fn beta_edit_comment_drops_rich_input_and_public_comment_strips_ranges() {
        let decoded = decode_beta_post_command(
            &json!({
                "action":"edit_comment","commentId":"c1","body":"Edited",
                "richContent":{"version":1,"blocks":[]},
                "mentions":[{"kind":"person","targetId":"u1","label":"User","start":0,"end":4}]
            }),
            "post-1",
        )
        .unwrap();
        match decoded.change {
            Change::EditComment {
                expected_version,
                mentions,
                ..
            } => {
                assert_eq!(expected_version, STORED_VERSION);
                assert_eq!(mentions.len(), 1);
                assert_eq!(mentions[0].target_id, "u1");
            }
            other => panic!("unexpected change {other:?}"),
        }
        let decoded = decode_public_post_action(
            "comment",
            "post-1",
            &json!({
                "action":"comment","body":"Hi",
                "mentions":[{"kind":"person","targetId":"u1","label":"User","start":0,"end":2}]
            }),
        )
        .unwrap();
        assert!(matches!(decoded.change, Change::PublishComment { .. }));
        // The strict native feed decode still refuses rich inputs.
        let error = decode_social_command(
            "social.comment.edit",
            Some("post-1"),
            Some("c1"),
            &json!({"body":"Edited","richContent":{"version":1,"blocks":[]}}),
        )
        .unwrap_err();
        assert_eq!(error.code, "SOCIAL_COMMENT_RICH_UNAVAILABLE");
    }
}
