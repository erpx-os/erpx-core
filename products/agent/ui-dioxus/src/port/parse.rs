use crate::port::http::malformed;
use crate::port::types::{
    ACCESS_ACTIONS, AffectedField, DECISIONS, FUNDINGS, GATE_REASONS, GenerationRecord,
    IMPACT_LEVELS, IMPACT_REASONS, InvocationEvidence, MAX_AUDIENCE_CHARS, MAX_FIELDS,
    MAX_ID_CHARS, MAX_INVOCATIONS, MAX_NAME_CHARS, MAX_NODES, MAX_PAGES, MAX_ROUTE_CHARS,
    MAX_SUBMISSION_ROWS, MAX_TITLE_CHARS, MenuDefinition, MenuDraftRecord, MenuEditorError,
    OUTCOMES, PendingReview, PermissionImpact, PermissionImpactChange, PublishGate, SAFE_INT,
    SubmissionReceipt, SubmissionRow, WORKSPACE_GENERATION_FEATURE, WorkspaceDocument,
    WorkspaceDraftPreview, WorkspaceDraftRecord, WorkspaceDraftReopen, WorkspaceGenerationRecord,
    WorkspacePublicationInput, WorkspacePublicationReceipt, WorkspaceReopenInput,
};
use crate::port::validate::{
    binding, bounded, core_ref, definition_value, validate_definition, validate_workspace_document,
    workspace_value,
};
use serde_json::Value;
use std::collections::BTreeSet;

pub(crate) fn data_of(body: &str) -> Result<Value, MenuEditorError> {
    let root: Value = serde_json::from_str(body).map_err(|_| malformed())?;
    let data = root.get("data").ok_or_else(malformed)?;
    if !data.is_object() {
        return Err(malformed());
    }
    Ok(data.clone())
}

pub(crate) fn published_workspace_of(data: &Value) -> Option<String> {
    let object = data.as_object()?;
    if !object
        .keys()
        .all(|key| matches!(key.as_str(), "menuVersion" | "pageId" | "document"))
    {
        return None;
    }
    if safe_int(data, "menuVersion").is_none_or(|value| value < 1) {
        return None;
    }
    let page_id = text_of(data, "pageId")?;
    if !bounded(&page_id, MAX_ID_CHARS) {
        return None;
    }
    let document = data.get("document")?;
    let document_object = document.as_object()?;
    if !document_object
        .keys()
        .all(|key| matches!(key.as_str(), "id" | "title" | "version" | "pages"))
    {
        return None;
    }
    let document_id = text_of(document, "id")?;
    let document_title = text_of(document, "title")?;
    if !bounded(&document_id, MAX_ID_CHARS)
        || !bounded(&document_title, MAX_TITLE_CHARS)
        || safe_int(document, "version").is_none_or(|value| value < 1)
    {
        return None;
    }
    let pages = document_object.get("pages")?.as_array()?;
    if pages.is_empty()
        || !pages
            .iter()
            .any(|page| text_of(page, "id").as_deref() == Some(page_id.as_str()))
    {
        return None;
    }
    Some(data.to_string())
}

fn text_of(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn int_of(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64)
}

fn safe_int(row: &Value, key: &str) -> Option<i64> {
    int_of(row, key).filter(|value| (0..=SAFE_INT).contains(value))
}

fn response_definition(row: &Value) -> Result<MenuDefinition, MenuEditorError> {
    let definition = definition_value(row).ok_or_else(malformed)?;
    validate_definition(&definition).map_err(|_| malformed())?;
    Ok(definition)
}

pub(crate) fn generation_of(
    data: &Value,
    source: &MenuDefinition,
    scope: Option<&str>,
) -> Result<GenerationRecord, MenuEditorError> {
    let draft_value = data.get("draft").ok_or_else(malformed)?;
    let draft: MenuDraftRecord =
        serde_json::from_value(draft_value.clone()).map_err(|_| malformed())?;
    let definition = draft.definition.clone();
    validate_definition(&definition).map_err(|_| malformed())?;
    if definition.id != source.id
        || definition.company_id != source.company_id
        || scope.is_some_and(|held| held != definition.company_id)
    {
        return Err(malformed());
    }
    let provenance = &draft.provenance;
    if !FUNDINGS.contains(&provenance.funding.as_str())
        || !bounded(&provenance.provider, MAX_ID_CHARS)
        || !bounded(&provenance.model, MAX_ID_CHARS)
        || !bounded(&provenance.feature, MAX_ID_CHARS)
        || provenance.source_version < 1
    {
        return Err(malformed());
    }
    let funding = text_of(data, "funding").ok_or_else(malformed)?;
    let provider = text_of(data, "provider").ok_or_else(malformed)?;
    let model = text_of(data, "model").ok_or_else(malformed)?;
    if funding != provenance.funding || provider != provenance.provider || model != provenance.model
    {
        return Err(malformed());
    }
    let input_tokens = safe_int(data, "inputTokens").ok_or_else(malformed)?;
    let output_tokens = safe_int(data, "outputTokens").ok_or_else(malformed)?;
    Ok(GenerationRecord {
        draft,
        funding,
        provider,
        model,
        input_tokens,
        output_tokens,
    })
}

pub(crate) fn workspace_draft_of(
    data: &Value,
    menu: &MenuDefinition,
    source: &WorkspaceDocument,
    scope: Option<&str>,
) -> Result<WorkspaceGenerationRecord, MenuEditorError> {
    let draft_value = data.get("workspaceDraft").ok_or_else(malformed)?;
    let mut record: WorkspaceDraftRecord =
        serde_json::from_value(draft_value.clone()).map_err(|_| malformed())?;
    if record.definition.state.is_empty() {
        record.definition.state = "draft".to_owned();
    }
    let definition = &record.definition;
    if definition.state != "draft"
        || definition.id != source.id
        || definition.company_id != source.company_id
        || definition.company_id != menu.company_id
        || definition.menu_id != menu.id
        || definition.version != source.version
        || scope.is_some_and(|held| held != definition.company_id)
    {
        return Err(malformed());
    }
    validate_workspace_document(definition, menu).map_err(|_| malformed())?;
    let provenance = &record.provenance;
    if !FUNDINGS.contains(&provenance.funding.as_str())
        || !bounded(&provenance.snapshot_id, MAX_ID_CHARS)
        || !bounded(&provenance.provider, MAX_ID_CHARS)
        || !bounded(&provenance.model, MAX_ID_CHARS)
        || provenance.feature != WORKSPACE_GENERATION_FEATURE
        || provenance.source_version != source.version
        || provenance.menu_version != menu.version
        || provenance
            .connection_id
            .as_deref()
            .is_some_and(|value| !bounded(value, MAX_ID_CHARS))
    {
        return Err(malformed());
    }
    Ok(WorkspaceGenerationRecord { draft: record })
}

pub(crate) fn gate_of(
    data: &Value,
    menu_id: &str,
    company: Option<&str>,
    scope: Option<&str>,
) -> Result<PublishGate, MenuEditorError> {
    let outcome = text_of(data, "outcome").ok_or_else(malformed)?;
    let reason = text_of(data, "reason").ok_or_else(malformed)?;
    let decision = text_of(data, "decision").ok_or_else(malformed)?;
    if !OUTCOMES.contains(&outcome.as_str())
        || !GATE_REASONS.contains(&reason.as_str())
        || !DECISIONS.contains(&decision.as_str())
    {
        return Err(malformed());
    }
    let version_in_use = safe_int(data, "versionInUse").ok_or_else(malformed)?;
    let has_publish_permission = data
        .get("hasPublishPermission")
        .and_then(Value::as_bool)
        .ok_or_else(malformed)?;
    let actor_id = match data.get("actorId") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => return Err(malformed()),
    };
    let assessment = data.get("assessment").ok_or_else(malformed)?;
    let assessed_company = text_of(assessment, "companyId");
    if text_of(assessment, "menuId").as_deref() != Some(menu_id)
        || assessed_company
            .as_deref()
            .is_none_or(|value| !bounded(value, MAX_ID_CHARS))
        || company.is_some_and(|held| Some(held) != assessed_company.as_deref())
        || scope.is_some_and(|held| Some(held) != assessed_company.as_deref())
    {
        return Err(malformed());
    }
    let published_version = safe_int(assessment, "publishedVersion").ok_or_else(malformed)?;
    let draft_version = safe_int(assessment, "draftVersion").ok_or_else(malformed)?;
    if draft_version < 1 {
        return Err(malformed());
    }
    let impact = assessment.get("impact").ok_or_else(malformed)?;
    let impact_level = text_of(impact, "level").ok_or_else(malformed)?;
    if !IMPACT_LEVELS.contains(&impact_level.as_str()) {
        return Err(malformed());
    }
    let reason_rows = impact
        .get("reasons")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if reason_rows.len() > IMPACT_REASONS.len() {
        return Err(malformed());
    }
    let mut reasons = Vec::new();
    for row in reason_rows {
        let reason = row.as_str().ok_or_else(malformed)?;
        if !IMPACT_REASONS.contains(&reason) {
            return Err(malformed());
        }
        reasons.push(reason.to_owned());
    }
    if outcome == "allowed"
        && (reason != "approved-to-publish"
            || decision != "publish-approved"
            || !has_publish_permission
            || actor_id
                .as_deref()
                .is_none_or(|actor| actor.trim().is_empty())
            || version_in_use != published_version)
    {
        return Err(malformed());
    }
    Ok(PublishGate {
        outcome,
        reason,
        decision,
        version_in_use,
        has_publish_permission,
        actor_id,
        published_version,
        draft_version,
        impact_level,
        reasons,
    })
}

pub(crate) fn pending_of(
    data: &Value,
    menu_id: &str,
    scope: Option<&str>,
) -> Result<PendingReview, MenuEditorError> {
    let definition_row = data.get("definition").ok_or_else(malformed)?;
    let definition = response_definition(definition_row)?;
    if definition.id != menu_id || scope.is_some_and(|held| held != definition.company_id) {
        return Err(malformed());
    }
    let gate_row = data.get("gate").ok_or_else(malformed)?;
    let gate = gate_of(gate_row, menu_id, Some(&definition.company_id), scope)?;
    Ok(PendingReview { definition, gate })
}

pub(crate) fn receipt_of(
    data: &Value,
    menu_id: &str,
    expected_version: i64,
    scope: Option<&str>,
) -> Result<SubmissionReceipt, MenuEditorError> {
    let got_menu = text_of(data, "menuId").ok_or_else(malformed)?;
    let company_id = text_of(data, "companyId").ok_or_else(malformed)?;
    let collection = text_of(data, "collection").ok_or_else(malformed)?;
    let version = int_of(data, "version").ok_or_else(malformed)?;
    let values = data.get("values").cloned().ok_or_else(malformed)?;
    let extension_values = data.get("extensionValues").cloned().ok_or_else(malformed)?;
    let values_ok = values
        .as_object()
        .is_some_and(|row| row.len() <= MAX_FIELDS);
    let extension_ok = extension_values
        .as_object()
        .is_some_and(|row| row.len() <= MAX_FIELDS);
    if got_menu != menu_id
        || version != expected_version
        || !bounded(&company_id, MAX_ID_CHARS)
        || scope.is_some_and(|held| held != company_id)
        || !binding(&collection)
        || core_ref(&collection)
        || !values_ok
        || !extension_ok
    {
        return Err(malformed());
    }
    Ok(SubmissionReceipt {
        menu_id: got_menu,
        company_id,
        version,
        collection,
        values,
        extension_values,
    })
}

pub(crate) fn workspace_publication_of(
    data: &Value,
    input: &WorkspacePublicationInput,
    company: &str,
    actor: &str,
    scope: Option<&str>,
) -> Option<WorkspacePublicationReceipt> {
    let object = data.as_object()?;
    let keys: BTreeSet<&str> = object.keys().map(String::as_str).collect();
    if keys
        != BTreeSet::from([
            "actorId",
            "baselineHash",
            "baselineVersion",
            "candidateHash",
            "candidateVersion",
            "companyId",
            "menuId",
            "pointerVersion",
            "workspaceId",
        ])
    {
        return None;
    }
    let company_id = text_of(data, "companyId")?;
    let workspace_id = text_of(data, "workspaceId")?;
    let menu_id = text_of(data, "menuId")?;
    let actor_id = text_of(data, "actorId")?;
    let candidate_hash = text_of(data, "candidateHash")?;
    let baseline_hash = text_of(data, "baselineHash")?;
    let candidate_version = safe_int(data, "candidateVersion")?;
    let baseline_version = safe_int(data, "baselineVersion")?;
    let pointer_version = safe_int(data, "pointerVersion")?;
    if !bounded(&company_id, MAX_ID_CHARS)
        || company_id != company
        || scope.is_some_and(|held| held != company_id)
        || workspace_id != input.workspace
        || !bounded(&menu_id, MAX_ID_CHARS)
        || actor_id != actor
        || !bounded(&candidate_hash, MAX_ID_CHARS)
        || !bounded(&baseline_hash, MAX_ID_CHARS)
        || candidate_version != input.candidate_version
        || input
            .expected_pointer_version
            .checked_add(1)
            .is_none_or(|expected| pointer_version != expected)
    {
        return None;
    }
    Some(WorkspacePublicationReceipt {
        company_id,
        workspace_id,
        menu_id,
        candidate_version,
        candidate_hash,
        baseline_version,
        baseline_hash,
        pointer_version,
        actor_id,
    })
}

pub(crate) fn workspace_preview_of(data: &Value, version: i64) -> Option<WorkspaceDraftPreview> {
    let object = data.as_object()?;
    let keys: BTreeSet<&str> = object.keys().map(String::as_str).collect();
    if keys != BTreeSet::from(["id", "title", "version", "pages"]) {
        return None;
    }
    let document_id = text_of(data, "id")?;
    let title = text_of(data, "title")?;
    if !bounded(&document_id, MAX_ID_CHARS)
        || !bounded(&title, MAX_TITLE_CHARS)
        || safe_int(data, "version") != Some(version)
    {
        return None;
    }
    let pages = data.get("pages")?.as_array()?;
    if pages.is_empty() || pages.len() > MAX_PAGES {
        return None;
    }
    let mut page_ids = BTreeSet::new();
    for page in pages {
        let page_object = page.as_object()?;
        let page_keys: BTreeSet<&str> = page_object.keys().map(String::as_str).collect();
        if page_keys != BTreeSet::from(["id", "title", "route", "nodes"]) {
            return None;
        }
        let page_id = text_of(page, "id")?;
        let page_title = text_of(page, "title")?;
        let route = text_of(page, "route")?;
        let nodes = page.get("nodes")?.as_array()?;
        if !bounded(&page_id, MAX_ID_CHARS)
            || !page_ids.insert(page_id)
            || !bounded(&page_title, MAX_TITLE_CHARS)
            || !bounded(&route, MAX_ROUTE_CHARS)
            || nodes.is_empty()
            || nodes.len() > MAX_NODES
        {
            return None;
        }
    }
    Some(WorkspaceDraftPreview {
        version,
        wire: data.to_string(),
    })
}

pub(crate) fn workspace_draft_reopen_of(
    data: &Value,
    input: &WorkspaceReopenInput,
    company: &str,
    actor: &str,
    scope: Option<&str>,
) -> Option<WorkspaceDraftReopen> {
    let object = data.as_object()?;
    let keys: BTreeSet<&str> = object.keys().map(String::as_str).collect();
    if keys
        != BTreeSet::from([
            "actorId",
            "companyId",
            "createdAt",
            "createdBy",
            "document",
            "menuId",
            "version",
            "workspaceId",
        ])
    {
        return None;
    }
    let company_id = text_of(data, "companyId")?;
    let workspace_id = text_of(data, "workspaceId")?;
    let menu_id = text_of(data, "menuId")?;
    let created_by = text_of(data, "createdBy")?;
    let actor_id = text_of(data, "actorId")?;
    let version = safe_int(data, "version")?;
    let created_at = safe_int(data, "createdAt")?;
    if !bounded(&company_id, MAX_ID_CHARS)
        || company_id != company
        || scope.is_some_and(|held| held != company_id)
        || workspace_id != input.workspace
        || !bounded(&menu_id, MAX_ID_CHARS)
        || created_by != actor
        || actor_id != actor
        || version != input.candidate_version
        || version < 1
        || created_at < 1
    {
        return None;
    }
    let document = workspace_value(data.get("document")?)?;
    if document.state != "draft"
        || document.id != workspace_id
        || document.company_id != company_id
        || document.menu_id != menu_id
        || document.version != version
        || !bounded(&document.title, MAX_TITLE_CHARS)
        || document.pages.is_empty()
        || document.pages.len() > MAX_PAGES
        || document
            .pages
            .iter()
            .any(|page| !bounded(&page.id, MAX_ID_CHARS) || !bounded(&page.route, MAX_ROUTE_CHARS))
    {
        return None;
    }
    Some(WorkspaceDraftReopen {
        company_id,
        workspace_id,
        menu_id,
        version,
        document,
        created_by,
        created_at,
        actor_id,
    })
}

pub(crate) fn submission_rows_of(
    data: &Value,
    menu_id: &str,
    expected_version: i64,
    scope: Option<&str>,
) -> Result<Vec<SubmissionRow>, MenuEditorError> {
    let rows = data
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if rows.len() > MAX_SUBMISSION_ROWS {
        return Err(malformed());
    }
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for row in rows {
        let id = int_of(row, "id").ok_or_else(malformed)?;
        let got_menu = text_of(row, "menuId").ok_or_else(malformed)?;
        let company_id = text_of(row, "companyId").ok_or_else(malformed)?;
        let version = int_of(row, "version").ok_or_else(malformed)?;
        let actor_id = text_of(row, "actorId").ok_or_else(malformed)?;
        let values = row.get("values").cloned().ok_or_else(malformed)?;
        let values_ok = values
            .as_object()
            .is_some_and(|map| map.len() <= MAX_FIELDS);
        if got_menu != menu_id
            || version != expected_version
            || !bounded(&company_id, MAX_ID_CHARS)
            || scope.is_some_and(|held| held != company_id)
            || actor_id.trim().is_empty()
            || !values_ok
            || !seen.insert(id)
        {
            return Err(malformed());
        }
        out.push(SubmissionRow {
            id,
            menu_id: got_menu,
            company_id,
            version,
            actor_id,
            values,
        });
    }
    Ok(out)
}

pub(crate) fn impact_of(
    data: &Value,
    menu_id: &str,
    company: &str,
    scope: Option<&str>,
) -> Result<PermissionImpact, MenuEditorError> {
    let got_menu = text_of(data, "menuId").ok_or_else(malformed)?;
    let company_id = text_of(data, "companyId").ok_or_else(malformed)?;
    if got_menu != menu_id
        || !bounded(&company_id, MAX_ID_CHARS)
        || company_id != company
        || scope.is_some_and(|held| held != company_id)
    {
        return Err(malformed());
    }
    let assessment = data.get("assessment").ok_or_else(malformed)?;
    if text_of(assessment, "menuId").as_deref() != Some(menu_id)
        || text_of(assessment, "companyId") != Some(company_id.clone())
    {
        return Err(malformed());
    }
    let published_version = safe_int(assessment, "publishedVersion").ok_or_else(malformed)?;
    let draft_version = safe_int(assessment, "draftVersion").ok_or_else(malformed)?;
    if draft_version < 1 {
        return Err(malformed());
    }
    let impact = assessment.get("impact").ok_or_else(malformed)?;
    let impact_level = text_of(impact, "level").ok_or_else(malformed)?;
    if !IMPACT_LEVELS.contains(&impact_level.as_str()) {
        return Err(malformed());
    }
    let reason_rows = impact
        .get("reasons")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if reason_rows.len() > IMPACT_REASONS.len() {
        return Err(malformed());
    }
    let mut reasons = Vec::new();
    for row in reason_rows {
        let reason = row.as_str().ok_or_else(malformed)?;
        if !IMPACT_REASONS.contains(&reason) {
            return Err(malformed());
        }
        reasons.push(reason.to_owned());
    }
    let field_rows = data
        .get("affectedFields")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if field_rows.len() > 200 {
        return Err(malformed());
    }
    let mut affected_fields = Vec::new();
    let mut seen = BTreeSet::new();
    for row in field_rows {
        let name = text_of(row, "name").ok_or_else(malformed)?;
        let sensitive = row
            .get("sensitive")
            .and_then(Value::as_bool)
            .ok_or_else(malformed)?;
        let added = row
            .get("added")
            .and_then(Value::as_bool)
            .ok_or_else(malformed)?;
        let removed = row
            .get("removed")
            .and_then(Value::as_bool)
            .ok_or_else(malformed)?;
        if !bounded(&name, MAX_NAME_CHARS) || !seen.insert(name.clone()) {
            return Err(malformed());
        }
        affected_fields.push(AffectedField {
            name,
            sensitive,
            added,
            removed,
        });
    }
    let changes_of = |key: &str| -> Result<Vec<PermissionImpactChange>, MenuEditorError> {
        let rows = data
            .get(key)
            .and_then(Value::as_array)
            .ok_or_else(malformed)?;
        if rows.len() > 600 {
            return Err(malformed());
        }
        let mut out = Vec::new();
        for row in rows {
            let field = text_of(row, "field").ok_or_else(malformed)?;
            let action = text_of(row, "action").ok_or_else(malformed)?;
            let sensitive = row
                .get("sensitive")
                .and_then(Value::as_bool)
                .ok_or_else(malformed)?;
            let tag_rows = row
                .get("tags")
                .and_then(Value::as_array)
                .ok_or_else(malformed)?;
            if !bounded(&field, MAX_NAME_CHARS)
                || !ACCESS_ACTIONS.contains(&action.as_str())
                || tag_rows.len() > 64
            {
                return Err(malformed());
            }
            let mut tags = Vec::new();
            for tag in tag_rows {
                let tag = tag.as_str().ok_or_else(malformed)?;
                if !bounded(tag, MAX_AUDIENCE_CHARS) {
                    return Err(malformed());
                }
                tags.push(tag.to_owned());
            }
            out.push(PermissionImpactChange {
                field,
                action,
                sensitive,
                tags,
            });
        }
        Ok(out)
    };
    let denied_by_change = changes_of("deniedByChange")?;
    let gained_by_change = changes_of("gainedByChange")?;
    let affected_records = safe_int(data, "affectedRecords").ok_or_else(malformed)?;
    let records_examined = safe_int(data, "recordsExamined").ok_or_else(malformed)?;
    if affected_records > records_examined {
        return Err(malformed());
    }
    Ok(PermissionImpact {
        menu_id: got_menu,
        company_id,
        published_version,
        draft_version,
        impact_level,
        reasons,
        affected_fields,
        denied_by_change,
        gained_by_change,
        affected_records,
        records_examined,
    })
}

pub(crate) fn invocations_of(
    data: &Value,
    scope: Option<&str>,
) -> Result<Vec<InvocationEvidence>, MenuEditorError> {
    let rows = data
        .get("invocations")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if rows.len() > MAX_INVOCATIONS {
        return Err(malformed());
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        if !row.is_object() {
            return Err(malformed());
        }
        let id = text_of(row, "id").ok_or_else(malformed)?;
        let turn_id = text_of(row, "turn_id").ok_or_else(malformed)?;
        let outcome = text_of(row, "outcome").ok_or_else(malformed)?;
        if !bounded(&id, 200)
            || !bounded(&turn_id, 200)
            || !matches!(outcome.as_str(), "succeeded" | "failed")
            || !seen.insert(id.clone())
        {
            return Err(malformed());
        }
        if let Some(held) = scope {
            if text_of(row, "company_id").as_deref() != Some(held) {
                return Err(malformed());
            }
        }
        let created_at = safe_int(row, "created_at").ok_or_else(malformed)?;
        let agent_version_id = match row.get("agent_version_id") {
            None | Some(Value::Null) => None,
            Some(Value::String(value)) if bounded(value, 200) => Some(value.clone()),
            _ => return Err(malformed()),
        };
        out.push(InvocationEvidence {
            id,
            turn_id,
            outcome,
            created_at,
            agent_version_id,
        });
    }
    Ok(out)
}
