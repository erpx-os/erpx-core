use crate::port::http::coded;
use crate::port::types::{
    DECISIONS, GenerateInput, MAX_FIELDS, MAX_ID_CHARS, MAX_SYNTHETIC_ROWS, MenuEditorError,
    PermissionImpactInput, PublishInput, REVIEW_DECISIONS, ReviewInput, SAFE_INT, SubmissionInput,
    SubmissionReceipt, WorkspaceGenerateInput, WorkspacePublicationInput, WorkspaceReopenInput,
    unavailable,
};
use crate::port::validate::{
    identifier, instruction_ok, parse_definition, parse_workspace_document,
};
use erpx_client::HttpError;
use erpx_client::wire::{command_key, error_code, error_message};
use erpx_client::workspace_submission as ws;
use serde_json::Value;

pub fn generate_body(input: &GenerateInput) -> Result<Value, MenuEditorError> {
    let invalid = |message: &str| MenuEditorError::Invalid(message.to_owned());
    let source = parse_definition(&input.source)?;
    if !instruction_ok(&input.instruction) {
        return Err(invalid(
            "Provide a bounded generation instruction of at most 4000 characters.",
        ));
    }
    if let Some(count) = input.synthetic_row_count {
        if !(0..=MAX_SYNTHETIC_ROWS).contains(&count) {
            return Err(invalid("Provide at most 100 synthetic rows."));
        }
    }
    let mut body = serde_json::json!({
        "source": serde_json::to_value(&source).map_err(|_| {
            MenuEditorError::Invalid("Provide a valid source menu definition.".to_owned())
        })?,
        "instruction": input.instruction.trim(),
    });
    if let Some(count) = input.synthetic_row_count {
        body["syntheticRowCount"] = Value::from(count);
    }
    Ok(body)
}

pub fn workspace_generate_body(input: &WorkspaceGenerateInput) -> Result<Value, MenuEditorError> {
    let menu = parse_definition(&input.source)?;
    let document = parse_workspace_document(&input.workspace_draft, &menu)?;
    let mut body = generate_body(&GenerateInput {
        source: input.source.clone(),
        instruction: input.instruction.clone(),
        synthetic_row_count: input.synthetic_row_count,
    })?;
    body["workspaceDraft"] = serde_json::to_value(&document).map_err(|_| {
        MenuEditorError::Invalid("Provide a valid supplementary workspace document.".to_owned())
    })?;
    Ok(body)
}

pub fn publish_body(input: &PublishInput, initial: bool) -> Result<Value, MenuEditorError> {
    let invalid = |message: &str| MenuEditorError::Invalid(message.to_owned());
    let draft = parse_definition(&input.draft)?;
    if !DECISIONS.contains(&input.decision.as_str()) {
        return Err(invalid("Provide a supported menu publish decision."));
    }
    let version = match input.version_in_use {
        Some(version) => Some(version),
        None if initial => None,
        None => return Err(invalid("Provide the menu version in use.")),
    };
    if version.is_some_and(|value| value < 0) {
        return Err(invalid("Provide a menu version in use of at least 0."));
    }
    let mut body = serde_json::json!({
        "draft": serde_json::to_value(&draft).map_err(|_| {
            MenuEditorError::Invalid("Provide a valid menu draft definition.".to_owned())
        })?,
        "decision": input.decision,
    });
    if let Some(version) = version {
        body["versionInUse"] = Value::from(version);
    }
    Ok(body)
}

pub fn review_body(input: &ReviewInput) -> Result<Value, MenuEditorError> {
    if !REVIEW_DECISIONS.contains(&input.decision.as_str()) {
        return Err(MenuEditorError::Invalid(
            "Provide a publish-approved or publish-denied review decision.".to_owned(),
        ));
    }
    if input.version_in_use < 0 {
        return Err(MenuEditorError::Invalid(
            "Provide a menu version in use of at least 0.".to_owned(),
        ));
    }
    Ok(serde_json::json!({
        "decision": input.decision,
        "versionInUse": input.version_in_use,
    }))
}

pub fn submission_body(input: &SubmissionInput) -> Result<Value, MenuEditorError> {
    let invalid = |message: &str| MenuEditorError::Invalid(message.to_owned());
    if input.expected_version < 1 {
        return Err(invalid("Provide the published supplementary menu version."));
    }
    let Some(object) = input.values.as_object() else {
        return Err(invalid("Provide supplementary menu submission values."));
    };
    if object.len() > MAX_FIELDS || object.keys().any(|name| !identifier(name)) {
        return Err(invalid(
            "Provide at most 100 snake_case supplementary menu submission fields.",
        ));
    }
    let mut values = serde_json::Map::new();
    for (name, value) in object {
        values.insert(name.clone(), value.clone());
    }
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version,
        "values": Value::Object(values),
    }))
}

pub fn generate_key(body: &str) -> String {
    command_key("agent-menu-generate", &[body])
}

pub fn workspace_generate_key(body: &str) -> String {
    command_key("agent-menu-generate-workspace", &[body])
}

pub fn publish_key(initial: bool, body: &str) -> String {
    command_key(
        if initial {
            "agent-menu-publish-initial"
        } else {
            "agent-menu-publish"
        },
        &[body],
    )
}

pub fn review_key(menu_id: &str, body: &str) -> String {
    command_key("agent-menu-review-decision", &[menu_id, body])
}

pub fn submission_key(menu_id: &str, body: &str) -> String {
    command_key("agent-menu-submit", &[menu_id, body])
}

pub fn workspace_submission_key(
    holding: &str,
    workspace: &str,
    form: &str,
    nonce: &str,
    body: &str,
) -> String {
    ws::key_for(holding, workspace, form, &format!("{nonce}\n{body}"))
}

fn publication_segment_ok(value: &str) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= MAX_ID_CHARS
        && !value
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
        && !value.contains(['/', '?', '#', '\\'])
}

pub fn workspace_publication_body(
    input: &WorkspacePublicationInput,
) -> Result<Value, MenuEditorError> {
    let invalid = |message: &str| MenuEditorError::Invalid(message.to_owned());
    if !publication_segment_ok(&input.workspace) {
        return Err(invalid("Provide a valid supplementary workspace id."));
    }
    if !(1..=SAFE_INT).contains(&input.candidate_version) {
        return Err(invalid(
            "Provide a workspace publication candidate version.",
        ));
    }
    if !(0..=SAFE_INT).contains(&input.expected_pointer_version) {
        return Err(invalid("Provide a workspace publication pointer version."));
    }
    Ok(serde_json::json!({
        "candidateVersion": input.candidate_version,
        "expectedPointerVersion": input.expected_pointer_version,
    }))
}

pub fn workspace_publication_key(
    rollback: bool,
    holding: &str,
    workspace: &str,
    body: &str,
) -> String {
    command_key(
        if rollback {
            "agent-workspace-rollback"
        } else {
            "agent-workspace-publish"
        },
        &[holding, workspace, body],
    )
}

pub fn workspace_reopen_body(input: &WorkspaceReopenInput) -> Result<Value, MenuEditorError> {
    let invalid = |message: &str| MenuEditorError::Invalid(message.to_owned());
    if !publication_segment_ok(&input.workspace) {
        return Err(invalid("Provide a valid supplementary workspace id."));
    }
    if !(1..=SAFE_INT).contains(&input.candidate_version) {
        return Err(invalid("Provide a workspace draft reopen version."));
    }
    Ok(serde_json::json!({
        "candidateVersion": input.candidate_version,
    }))
}

pub fn workspace_reopen_key(holding: &str, workspace: &str, body: &str) -> String {
    command_key("agent-workspace-reopen", &[holding, workspace, body])
}

pub(crate) fn workspace_error(fail: ws::Fail) -> MenuEditorError {
    let key = fail.key.clone();
    let unknown = fail.unknown();
    match fail.error {
        HttpError::SessionExpired { code, message, .. } if unknown => {
            MenuEditorError::Unavailable(format!("{code}: {message} (idempotency-key {key})"))
        }
        HttpError::SessionExpired { .. } => MenuEditorError::Unauthorized,
        HttpError::Status {
            status: 403,
            code,
            message,
        } => MenuEditorError::Forbidden(format!("{code}: {message} (idempotency-key {key})")),
        HttpError::Status { status: 404, .. } => MenuEditorError::NotFound,
        HttpError::Status {
            status: 409,
            code,
            message,
        } => MenuEditorError::Conflict(format!("{code}: {message} (idempotency-key {key})")),
        HttpError::Status {
            status: 400 | 422,
            code,
            message,
        } => MenuEditorError::Invalid(format!("{code}: {message} (idempotency-key {key})")),
        HttpError::Status { message, .. } => {
            MenuEditorError::Unavailable(format!("{message} (idempotency-key {key})"))
        }
        HttpError::Transport(message) => {
            MenuEditorError::Unavailable(format!("{message} (idempotency-key {key})"))
        }
        HttpError::Malformed(message) => {
            MenuEditorError::Unavailable(format!("{message} (idempotency-key {key})"))
        }
        HttpError::Invalid(message) => MenuEditorError::Invalid(message),
        HttpError::Blocked(message) => MenuEditorError::Unavailable(message),
    }
}

pub(crate) fn workspace_receipt(receipt: ws::Receipt) -> SubmissionReceipt {
    SubmissionReceipt {
        menu_id: receipt.menu_id,
        company_id: receipt.company_id,
        version: receipt.version,
        collection: receipt.collection,
        values: Value::Object(receipt.values.into_iter().collect()),
        extension_values: Value::Object(receipt.extension_values.into_iter().collect()),
    }
}

pub(crate) fn stale_publication(key: &str) -> MenuEditorError {
    unavailable(&format!(
        "stale or malformed submission receipt (idempotency-key {key})"
    ))
}

pub(crate) fn malformed_publication(key: &str) -> MenuEditorError {
    unavailable(&format!(
        "malformed row in menu editor response (idempotency-key {key})"
    ))
}

pub(crate) fn publication_http_error(status: u16, body: &str, key: &str) -> MenuEditorError {
    let code = error_code(body);
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    let coded = coded(&code, &message);
    match status {
        401 => MenuEditorError::Unauthorized,
        403 => MenuEditorError::Forbidden(format!("{coded} (idempotency-key {key})")),
        404 => MenuEditorError::NotFound,
        409 => MenuEditorError::Conflict(format!("{coded} (idempotency-key {key})")),
        400 | 422 => MenuEditorError::Invalid(format!("{coded} (idempotency-key {key})")),
        503 if code.as_deref() == Some("SESSION_EXPIRED") => {
            MenuEditorError::Unavailable(format!("{coded} (idempotency-key {key})"))
        }
        _ => MenuEditorError::Unavailable(format!("{message} (idempotency-key {key})")),
    }
}

pub fn permission_impact_body(input: &PermissionImpactInput) -> Result<Value, MenuEditorError> {
    let definition = parse_definition(&input.definition)?;
    Ok(serde_json::json!({
        "definition": serde_json::to_value(&definition).map_err(|_| {
            MenuEditorError::Invalid("Provide a valid menu draft definition.".to_owned())
        })?,
    }))
}

pub fn permission_impact_key(menu_id: &str, body: &str) -> String {
    command_key("agent-menu-permission-impact", &[menu_id, body])
}
