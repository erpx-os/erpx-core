use std::sync::Arc;

use dioxus::prelude::*;

use erpx_client::wire::command_key as wire_command_key;

use crate::port::{
    Access, AdminError, AdminPort, Agent, AgentAction, AgentChange, AgentVersion, Assignment,
    AssignmentChange, BILLING_REASON_LIMIT, BRAND_REASON_LIMIT, BillingChange, BillingCost,
    BillingCostDraft, BillingInvoice, BillingPeriod, BillingWorkspace, BrandCategory,
    BrandChange, BrandDraft, BrandIdentity, BrandLock, BrandLockChange, BrandRollbackChange,
    BrandVersion, BrandWorkspace, EvidenceWorkspace, GovernanceWorkspace, IAM_REASON_LIMIT,
    IamAssignment, IamChange, IamRole, IamWorkspace, Invocation, Pool, PoolAction, PoolChange,
    RecordKind, Session, SessionAction, SessionChange, VersionAction, VersionChange,
};

const CSS: &str = include_str!("admin.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub amount: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a AdminError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, AdminError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn error_line(error: &AdminError) -> String {
    match error {
        AdminError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        AdminError::Forbidden => {
            "You don't have permission to do this in this workspace. Ask an administrator if you need access."
                .to_owned()
        }
        AdminError::NotFound => "That record was not found.".to_owned(),
        AdminError::Conflict(message) => message.clone(),
        AdminError::Unavailable(message) => message.clone(),
        AdminError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &AdminError) -> bool {
    matches!(
        error,
        AdminError::Unauthorized
            | AdminError::Forbidden
            | AdminError::Conflict(_)
            | AdminError::Unavailable(_)
    )
}

pub fn replay_held<T>(held: &Option<T>, error: Option<&AdminError>) -> bool {
    held.is_some() && error.is_some_and(retryable)
}

pub fn needs_refresh(error: &AdminError) -> bool {
    matches!(error, AdminError::Conflict(_))
}

pub fn invitation_note(access: &Access) -> Option<String> {
    if access.can_invite() {
        None
    } else {
        Some(
            "Your role can view this workspace but cannot send account invitations. Invitations need the holding owner."
                .to_owned(),
        )
    }
}

pub fn section_detail(
    kind: Option<RecordKind>,
    id: Option<String>,
) -> Option<(RecordKind, String)> {
    match (kind, id) {
        (Some(kind), Some(id)) if !id.trim().is_empty() => Some((kind, id)),
        _ => None,
    }
}

fn join_bits(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join(" · ")
}

pub fn invocation_row(row: &Invocation) -> Row {
    let version = row.agent_version_id.as_deref().unwrap_or("");
    Row {
        id: row.id.clone(),
        title: row.id.clone(),
        sub: join_bits(&[&row.outcome, version]),
        amount: token_text(row),
    }
}

fn token_text(row: &Invocation) -> String {
    match (row.input_tokens, row.output_tokens) {
        (Some(input), Some(output)) => format!("{} tok", input.saturating_add(output)),
        (Some(input), None) => format!("{input} tok"),
        (None, Some(output)) => format!("{output} tok"),
        (None, None) => String::new(),
    }
}

pub fn session_reason_ready(reason: &str) -> bool {
    (3..=3000).contains(&reason.trim().encode_utf16().count())
}

pub fn session_action_note(
    access: &Access,
    row: &Session,
    action: SessionAction,
) -> Option<String> {
    if !access.can_manage() {
        return Some(
            "Your role can view sessions but cannot change them. Session changes need the ai.manage permission."
                .to_owned(),
        );
    }
    match action {
        SessionAction::Hold if row.legal_hold => {
            Some("This session already has a legal hold.".to_owned())
        }
        SessionAction::ReleaseHold if !row.legal_hold => {
            Some("This session does not have a legal hold to release.".to_owned())
        }
        SessionAction::Expire if row.effective_status == "expired" => {
            Some("This session has already expired.".to_owned())
        }
        _ => None,
    }
}

pub fn session_action_key(
    id: &str,
    action: SessionAction,
    expected_version: i64,
    reason: &str,
) -> String {
    wire_command_key(
        "admin-agent-session",
        &[
            id,
            action.as_str(),
            &expected_version.to_string(),
            reason.trim(),
        ],
    )
}

pub fn workspace_rows(workspace: &EvidenceWorkspace) -> (Vec<Row>, Vec<Row>) {
    (
        workspace.invocations.iter().map(invocation_row).collect(),
        workspace.sessions.iter().map(session_row).collect(),
    )
}

pub fn session_row(row: &Session) -> Row {
    Row {
        id: row.id.clone(),
        title: row.id.clone(),
        sub: join_bits(&[&row.effective_status, &row.user_id]),
        amount: if row.legal_hold {
            "legal hold".to_owned()
        } else {
            String::new()
        },
    }
}

pub fn pool_row(row: &Pool) -> Row {
    Row {
        id: row.id.clone(),
        title: row.name.clone(),
        sub: join_bits(&[&row.status, &row.id]),
        amount: String::new(),
    }
}

pub fn assignment_row(row: &Assignment) -> Row {
    let target = row.pool_id.as_deref().or(row.user_id.as_deref()).unwrap_or("");
    Row {
        id: row.id.clone(),
        title: row.agent_name.clone(),
        sub: join_bits(&[&row.status, &row.scope_path]),
        amount: target.to_owned(),
    }
}

pub fn version_row(row: &AgentVersion) -> Row {
    let number = format!("v{}", row.version_number);
    Row {
        id: row.id.clone(),
        title: row.agent_name.clone(),
        sub: join_bits(&[&row.status, &number]),
        amount: String::new(),
    }
}

pub fn agent_row(row: &Agent) -> Row {
    Row {
        id: row.id.clone(),
        title: row.name.clone(),
        sub: join_bits(&[&row.status, &row.id]),
        amount: String::new(),
    }
}

pub fn governance_rows(
    workspace: &GovernanceWorkspace,
) -> (Vec<Row>, Vec<Row>, Vec<Row>) {
    (
        workspace.pools.iter().map(pool_row).collect(),
        workspace.assignments.iter().map(assignment_row).collect(),
        workspace.versions.iter().map(version_row).collect(),
    )
}

pub fn pool_action_note(access: &Access, row: &Pool, action: PoolAction) -> Option<String> {
    if !access.can_manage() {
        return Some(
            "Your role can view agent pools but cannot change them. Pool changes need the ai.manage permission."
                .to_owned(),
        );
    }
    match action {
        PoolAction::Retire if row.status == "retired" => {
            Some("This pool is already retired.".to_owned())
        }
        PoolAction::ReplaceMembers if row.status == "retired" => {
            Some("This pool is retired and cannot take members.".to_owned())
        }
        _ => None,
    }
}

pub fn assignment_action_note(access: &Access, row: &Assignment) -> Option<String> {
    if !access.can_manage() {
        return Some(
            "Your role can view agent assignments but cannot change them. Assignment changes need the ai.manage permission."
                .to_owned(),
        );
    }
    if row.status == "revoked" {
        return Some("This assignment has already been revoked.".to_owned());
    }
    None
}

pub fn pool_action_key(
    id: &str,
    action: PoolAction,
    expected_version: i64,
    reason: &str,
    user_ids: &[String],
) -> String {
    let members = user_ids.join(",");
    wire_command_key(
        "admin-agent-pool",
        &[
            id,
            action.as_str(),
            &expected_version.to_string(),
            reason.trim(),
            &members,
        ],
    )
}

pub fn pool_members(text: &str) -> Option<Vec<String>> {
    let parts: Vec<&str> = text.split(',').collect();
    if parts.is_empty() || parts.len() > 100 {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    let mut members = Vec::with_capacity(parts.len());
    for part in parts {
        let member = part.trim();
        if member.is_empty()
            || member.chars().count() > 200
            || member
                .chars()
                .any(|c| matches!(c, '\u{0000}'..='\u{001f}' | '\u{007f}'))
            || !seen.insert(member.to_owned())
        {
            return None;
        }
        members.push(member.to_owned());
    }
    Some(members)
}

pub fn version_action_note(
    access: &Access,
    row: &AgentVersion,
    action: VersionAction,
) -> Option<String> {
    if !access.can_manage() {
        return Some(
            "Your role can view agent versions but cannot change them. Version changes need the ai.manage permission."
                .to_owned(),
        );
    }
    match action {
        VersionAction::Approve if row.status != "draft" => {
            Some("Only a draft agent version can be approved.".to_owned())
        }
        VersionAction::Reject if row.status != "draft" => {
            Some("Only a draft agent version can be rejected.".to_owned())
        }
        VersionAction::Retire if row.status != "approved" => {
            Some("Only an approved agent version can be retired.".to_owned())
        }
        _ => None,
    }
}

pub fn version_action_key(
    id: &str,
    action: VersionAction,
    expected_version: i64,
    reason: &str,
) -> String {
    wire_command_key(
        "admin-agent-version",
        &[
            id,
            action.as_str(),
            &expected_version.to_string(),
            reason.trim(),
        ],
    )
}

pub fn agent_action_note(
    access: &Access,
    row: &Agent,
    action: AgentAction,
) -> Option<String> {
    if !access.can_manage() {
        return Some(
            "Your role can view agents but cannot change them. Agent changes need the ai.manage permission."
                .to_owned(),
        );
    }
    match action {
        AgentAction::Approve if row.status != "draft" => {
            Some("Only a draft agent can be approved.".to_owned())
        }
        AgentAction::Reject if row.status != "draft" => {
            Some("Only a draft agent can be rejected.".to_owned())
        }
        AgentAction::Retire if row.status != "approved" => {
            Some("Only an approved agent can be retired.".to_owned())
        }
        _ => None,
    }
}

pub fn agent_action_key(
    id: &str,
    action: AgentAction,
    expected_version: i64,
    reason: &str,
) -> String {
    wire_command_key(
        "admin-agent-catalog",
        &[
            id,
            action.as_str(),
            &expected_version.to_string(),
            reason.trim(),
        ],
    )
}

pub fn agent_create_ready(name: &str, purpose: &str) -> bool {
    (2..=120).contains(&name.trim().encode_utf16().count())
        && (3..=3000).contains(&purpose.trim().encode_utf16().count())
}

pub fn agent_create_key(name: &str, purpose: &str) -> String {
    wire_command_key(
        "admin-agent-create",
        &[name.trim(), purpose.trim()],
    )
}

pub fn assignment_action_key(id: &str, expected_version: i64, reason: &str) -> String {
    wire_command_key(
        "admin-agent-assignment",
        &[id, "revoke", &expected_version.to_string(), reason.trim()],
    )
}

pub fn iam_reason_ready(reason: &str) -> bool {
    let reason = reason.trim();
    (3..=IAM_REASON_LIMIT).contains(&reason.encode_utf16().count())
        && !reason.chars().any(char::is_control)
}

fn iam_status(row: &IamAssignment) -> &'static str {
    if row.revoked_at.is_some() {
        "revoked"
    } else if row.active {
        "active"
    } else {
        "inactive"
    }
}

pub fn iam_assignment_row(row: &IamAssignment) -> Row {
    Row {
        id: row.id.clone(),
        title: row.role.clone(),
        sub: join_bits(&[iam_status(row), &row.user_id]),
        amount: String::new(),
    }
}

pub fn iam_role_row(row: &IamRole) -> Row {
    Row {
        id: row.id.clone(),
        title: row.name.clone(),
        sub: join_bits(&[&row.status, &row.id]),
        amount: String::new(),
    }
}

pub fn iam_rows(workspace: &IamWorkspace) -> (Vec<Row>, Vec<Row>) {
    (
        workspace.assignments.iter().map(iam_assignment_row).collect(),
        workspace.roles.iter().map(iam_role_row).collect(),
    )
}

pub fn iam_revoke_note(access: &Access, row: &IamAssignment) -> Option<String> {
    if !access.can_manage() {
        return Some(
            "Your role can view IAM assignments but cannot revoke them. Revoking an assignment needs the iam.manage permission."
                .to_owned(),
        );
    }
    if row.revoked_at.is_some() {
        return Some("This assignment has already been revoked.".to_owned());
    }
    None
}

pub fn iam_revoke_key(id: &str, expected_version: i64, reason: &str) -> String {
    wire_command_key(
        "admin-iam-assignment-revoke",
        &[id, "revoke", &expected_version.to_string(), reason.trim()],
    )
}

pub fn brand_reason_ready(reason: &str) -> bool {
    (3..=BRAND_REASON_LIMIT).contains(&reason.trim().chars().count())
}

pub fn brand_identity_ready(
    short_name: &str,
    tagline: &str,
    accent_color: &str,
    logo_publication_id: &str,
) -> bool {
    let short_name = short_name.trim();
    let accent_color = accent_color.trim();
    let logo = logo_publication_id.trim();
    (1..=40).contains(&short_name.chars().count())
        && tagline.trim().chars().count() <= 160
        && accent_color.chars().count() == 7
        && accent_color.starts_with('#')
        && accent_color[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
        && logo.chars().count() <= 200
        && !logo
            .chars()
            .any(|c| matches!(c, '\u{0000}'..='\u{001f}' | '\u{007f}'))
}

pub fn brand_draft_row(row: &BrandDraft) -> Row {
    Row {
        id: row.id.clone(),
        title: row.identity.short_name.clone(),
        sub: join_bits(&[&row.status, &row.id]),
        amount: format!("v{}", row.version),
    }
}

pub fn brand_version_row(row: &BrandVersion) -> Row {
    Row {
        id: row.id.clone(),
        title: row.identity.short_name.clone(),
        sub: join_bits(&[&format!("revision {}", row.revision), &row.id]),
        amount: row.published_at.to_string(),
    }
}

pub fn brand_lock_row(row: &BrandLock) -> Row {
    let state = if row.locked { "locked" } else { "open" };
    Row {
        id: row.category.as_str().to_owned(),
        title: row.category.as_str().to_owned(),
        sub: join_bits(&[state, &row.updated_by]),
        amount: format!("v{}", row.version),
    }
}

pub fn brand_event_row(row: &crate::port::BrandEvent) -> Row {
    Row {
        id: row.id.clone(),
        title: row.action.clone(),
        sub: join_bits(&[&row.reason, &row.actor_id]),
        amount: row.created_at.to_string(),
    }
}

pub fn brand_media_row(row: &crate::port::BrandMedia) -> Row {
    Row {
        id: row.id.clone(),
        title: row.id.clone(),
        sub: row.name.as_deref().unwrap_or("").to_owned(),
        amount: String::new(),
    }
}

pub fn brand_save_note(can_manage: bool) -> Option<String> {
    if !can_manage {
        return Some(
            "Your role can view the Brand identity but cannot save drafts. Saving a Brand draft needs the organization.manage permission."
                .to_owned(),
        );
    }
    None
}

pub fn brand_publish_note(
    can_manage: bool,
    actor_id: &str,
    row: &BrandDraft,
) -> Option<String> {
    if !can_manage {
        return Some(
            "Your role can view Brand drafts but cannot publish them. Publishing a Brand draft needs the organization.manage permission."
                .to_owned(),
        );
    }
    if row.status != "draft" {
        return Some("Only a draft Brand identity can be published.".to_owned());
    }
    if row.created_by == actor_id || row.updated_by == actor_id {
        return Some(
            "A different person must publish this draft. The person who created or last updated it cannot publish it."
                .to_owned(),
        );
    }
    None
}

pub fn brand_cancel_note(can_manage: bool, row: &BrandDraft) -> Option<String> {
    if !can_manage {
        return Some(
            "Your role can view Brand drafts but cannot cancel them. Cancelling a Brand draft needs the organization.manage permission."
                .to_owned(),
        );
    }
    if row.status != "draft" {
        return Some("Only a draft Brand identity can be cancelled.".to_owned());
    }
    None
}

pub fn brand_rollback_note(
    can_manage: bool,
    active_id: Option<&str>,
    version_id: &str,
) -> Option<String> {
    if !can_manage {
        return Some(
            "Your role can view published Brand versions but cannot restore them. Rolling back a Brand identity needs the organization.manage permission."
                .to_owned(),
        );
    }
    match active_id {
        None => Some("There is no published Brand identity to roll back from.".to_owned()),
        Some(active) if active == version_id => {
            Some("This version is already the published identity.".to_owned())
        }
        Some(_) => None,
    }
}

pub fn brand_lock_note(can_lock: bool, has_active: bool) -> Option<String> {
    if !can_lock {
        return Some(
            "Your role can view category protection but cannot change it. Category locks need the company.owner permission."
                .to_owned(),
        );
    }
    if !has_active {
        return Some("Publish a Brand identity before locking a category.".to_owned());
    }
    None
}

pub fn brand_save_key(
    id: &str,
    expected_version: i64,
    expected_published_version: i64,
    identity: &BrandIdentity,
    reason: &str,
) -> String {
    let logo = identity.logo_publication_id.as_deref().unwrap_or("");
    wire_command_key(
        "admin-brand-save",
        &[
            id,
            &expected_version.to_string(),
            &expected_published_version.to_string(),
            identity.short_name.trim(),
            identity.tagline.trim(),
            &identity.accent_color.trim().to_ascii_lowercase(),
            logo.trim(),
            reason.trim(),
        ],
    )
}

pub fn brand_publish_key(
    id: &str,
    expected_version: i64,
    expected_published_version: i64,
    reason: &str,
) -> String {
    wire_command_key(
        "admin-brand-publish",
        &[
            id,
            &expected_version.to_string(),
            &expected_published_version.to_string(),
            reason.trim(),
        ],
    )
}

pub fn brand_cancel_key(id: &str, expected_version: i64, reason: &str) -> String {
    wire_command_key(
        "admin-brand-cancel",
        &[id, &expected_version.to_string(), reason.trim()],
    )
}

pub fn brand_rollback_key(
    published_id: &str,
    expected_published_version: i64,
    reason: &str,
) -> String {
    wire_command_key(
        "admin-brand-rollback",
        &[published_id, &expected_published_version.to_string(), reason.trim()],
    )
}

pub fn brand_lock_key(
    category: BrandCategory,
    locked: bool,
    expected_version: i64,
    expected_published_version: i64,
    reason: &str,
) -> String {
    wire_command_key(
        "admin-brand-category-lock",
        &[
            category.as_str(),
            if locked { "locked" } else { "open" },
            &expected_version.to_string(),
            &expected_published_version.to_string(),
            reason.trim(),
        ],
    )
}

pub fn billing_reason_ready(reason: &str) -> bool {
    let reason = reason.trim();
    (3..=BILLING_REASON_LIMIT).contains(&reason.chars().count())
        && !reason
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
}

pub fn billing_money(satang: i64) -> String {
    let sign = if satang < 0 { "-" } else { "" };
    let absolute = satang.unsigned_abs();
    format!("{sign}{}.{:02}", absolute / 100, absolute % 100)
}

pub fn billing_period_row(row: &BillingPeriod) -> Row {
    let state = if row.costs_complete {
        "costs complete"
    } else {
        "costs open"
    };
    Row {
        id: row.id.clone(),
        title: row.month.clone(),
        sub: join_bits(&[&row.plan_id, &row.id, state]),
        amount: billing_money(row.support_satang),
    }
}

pub fn billing_cost_row(row: &BillingCost) -> Row {
    let kind = if row.simulated { "simulated" } else { "" };
    Row {
        id: row.id.clone(),
        title: row.category.clone(),
        sub: join_bits(&[&row.period_id, &row.id, kind]),
        amount: billing_money(row.amount_satang),
    }
}

pub fn billing_invoice_row(row: &BillingInvoice) -> Row {
    Row {
        id: row.id.clone(),
        title: row.kind.clone(),
        sub: join_bits(&[&row.status, &row.period_id, &row.id]),
        amount: billing_money(row.total_satang),
    }
}

pub fn billing_audit_row(row: &crate::port::BillingAudit) -> Row {
    Row {
        id: row.id.clone(),
        title: row.action.clone(),
        sub: join_bits(&[&row.reason, &row.actor]),
        amount: row.created_at.to_string(),
    }
}

pub fn billing_rows(
    workspace: &BillingWorkspace,
) -> (Vec<Row>, Vec<Row>, Vec<Row>, Vec<Row>) {
    (
        workspace.periods.iter().map(billing_period_row).collect(),
        workspace.costs.iter().map(billing_cost_row).collect(),
        workspace.invoices.iter().map(billing_invoice_row).collect(),
        workspace.audit.iter().map(billing_audit_row).collect(),
    )
}

pub fn billing_record_note(
    can_manage: bool,
    has_account: bool,
    has_period: bool,
) -> Option<String> {
    if !can_manage {
        return Some(
            "Your role can view Billing but cannot record costs. Recording a Billing cost needs a platform administrator."
                .to_owned(),
        );
    }
    if !has_account {
        return Some("Enroll this Holding before changing billing costs.".to_owned());
    }
    if !has_period {
        return Some("Choose a billing period.".to_owned());
    }
    None
}

pub fn billing_cost_note(can_manage: bool, row: &BillingCost) -> Option<String> {
    if !can_manage {
        return Some(
            "Your role can view Billing costs but cannot remove them. Removing a Billing cost needs a platform administrator."
                .to_owned(),
        );
    }
    if row.invoice_id.is_some() {
        return Some("Issued costs cannot be removed.".to_owned());
    }
    None
}

pub fn billing_complete_note(
    can_manage: bool,
    row: &BillingPeriod,
    complete: bool,
) -> Option<String> {
    if !can_manage {
        return Some(
            "Your role can view Billing periods but cannot mark cost reviews complete. That needs a platform administrator."
                .to_owned(),
        );
    }
    if row.closed_at.is_some() {
        return Some("This billing period is closed.".to_owned());
    }
    if row.costs_complete == complete {
        return Some(
            if complete {
                "This period's cost review is already complete.".to_owned()
            } else {
                "This period's cost review is not marked complete.".to_owned()
            },
        );
    }
    None
}

pub fn billing_record_ready(
    category: &str,
    amount_satang: i64,
    simulated: bool,
    evidence_id: &str,
    original_invoice_id: &str,
    note: &str,
) -> bool {
    let evidence_id = evidence_id.trim();
    let original_invoice_id = original_invoice_id.trim();
    let note = note.trim();
    matches!(category, "hosting" | "storage" | "provider_ai" | "adjustment")
        && (-100_000_000..=100_000_000).contains(&amount_satang)
        && (category == "adjustment" || amount_satang >= 0)
        && (category != "adjustment" || !original_invoice_id.is_empty())
        && (simulated || !evidence_id.is_empty())
        && evidence_id.chars().count() <= 200
        && original_invoice_id.chars().count() <= 200
        && !evidence_id.chars().any(char::is_control)
        && !original_invoice_id.chars().any(char::is_control)
        && !note.is_empty()
        && note.chars().count() <= 2000
        && !note
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
}

pub fn billing_period_ready(period: &BillingPeriod, service_start: i64, service_end: i64) -> bool {
    service_start >= 0
        && service_start >= period.start_at
        && service_end > service_start
        && service_end <= period.end_at
}

pub fn billing_record_key(
    draft: &BillingCostDraft,
    expected_version: i64,
    reason: &str,
) -> String {
    wire_command_key(
        "admin-billing-cost-record",
        &[
            &draft.period_id,
            draft.cost_id.as_deref().unwrap_or(""),
            &draft.category,
            &draft.amount_satang.to_string(),
            &draft.service_start.to_string(),
            &draft.service_end.to_string(),
            draft.note.trim(),
            if draft.simulated { "simulated" } else { "actual" },
            draft.evidence_id.as_deref().unwrap_or(""),
            draft.original_invoice_id.as_deref().unwrap_or(""),
            &expected_version.to_string(),
            reason.trim(),
        ],
    )
}

pub fn billing_delete_key(cost_id: &str, expected_version: i64, reason: &str) -> String {
    wire_command_key(
        "admin-billing-cost-delete",
        &[cost_id, &expected_version.to_string(), reason.trim()],
    )
}

pub fn billing_complete_key(
    period_id: &str,
    complete: bool,
    expected_version: i64,
    reason: &str,
) -> String {
    wire_command_key(
        "admin-billing-costs-complete",
        &[
            period_id,
            if complete { "complete" } else { "open" },
            &expected_version.to_string(),
            reason.trim(),
        ],
    )
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        header { class: "ad-head",
            p { class: "ad-eyebrow", "{slug}" }
            h1 { class: "ad-title", "{title}" }
        }
    }
}

fn fail_block(error: &AdminError, retry: Callback<()>) -> Element {
    if needs_refresh(error) {
        return rsx! {
            div { class: "ad-load-error",
                p { class: "ad-error", role: "alert", "{error_line(error)}" }
                p { class: "ad-muted", "This record changed since it was loaded. Refresh to see the current version, then try again." }
                button {
                    class: "ad-btn",
                    onclick: move |_| retry.call(()),
                    "Refresh"
                }
            }
        };
    }
    if matches!(error, AdminError::Forbidden) {
        return rsx! {
            div { class: "ad-signin", role: "alert",
                p { class: "ad-signin-title", "No permission" }
                p { class: "ad-muted", "{error_line(error)}" }
                button {
                    class: "ad-btn ad-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        };
    }
    if matches!(error, AdminError::Unauthorized) {
        return rsx! {
            div { class: "ad-signin", role: "alert",
                p { class: "ad-signin-title", "Sign-in required" }
                p { class: "ad-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "ad-btn ad-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        };
    }
    let line = error_line(error);
    rsx! {
        div { class: "ad-load-error",
            p { class: "ad-error", role: "alert", "{line}" }
            if retryable(error) {
                button {
                    class: "ad-btn",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "ad-empty",
            p { class: "ad-empty-title", "{title}" }
            p { class: "ad-muted", "That record was not found." }
        }
    }
}

fn not_found_page(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head(title, slug)}
            section { class: "ad-card", aria_label: "Record",
                {not_found(title)}
            }
        }
    }
}

fn write_fail(error: &AdminError, refresh: Callback<()>) -> Element {
    if needs_refresh(error) {
        return rsx! {
            div {
                p { class: "ad-error", role: "alert", "{error_line(error)}" }
                p { class: "ad-muted", "This record changed since it was loaded. Refresh to see the current version, then try again." }
                button {
                    class: "ad-btn",
                    onclick: move |_| refresh.call(()),
                    "Refresh"
                }
            }
        };
    }
    rsx! {
        p { class: "ad-error", role: "alert", "{error_line(error)}" }
    }
}

fn field(name: &str, value: &str) -> Element {
    let shown = if value.trim().is_empty() { "—" } else { value };
    rsx! {
        div { class: "ad-field",
            dt { "{name}" }
            dd { "{shown}" }
        }
    }
}

fn invocation_view(row: &Invocation) -> Element {
    let version = row.agent_version_id.as_deref().unwrap_or("");
    let failure = row.error.as_deref().unwrap_or("");
    rsx! {
        dl { class: "ad-fields",
            {field("Outcome", &row.outcome)}
            {field("Session", &row.session_id)}
            {field("Turn", &row.turn_id)}
            {field("Agent version", version)}
            {field("User", &row.user_id)}
            {field("Question digest", &row.question_digest)}
            {field("Sources digest", &row.sources_digest)}
            {field("Tokens", &token_text(row))}
            {field("Error", failure)}
            {field("Created", &row.created_at.to_string())}
        }
    }
}

fn session_view(row: &Session) -> Element {
    let hold = row.hold_reason.as_deref().unwrap_or("");
    rsx! {
        dl { class: "ad-fields",
            {field("Status", &row.effective_status)}
            {field("User", &row.user_id)}
            {field("Assignment", &row.assignment_id)}
            {field("Conversation", &row.conversation_key)}
            {field("Generation", &row.generation.to_string())}
            {field("Version", &row.version.to_string())}
            {field("Hold reason", hold)}
            {field("Created", &row.created_at.to_string())}
            {field("Last used", &row.last_used_at.to_string())}
        }
    }
}

fn pool_view(row: &Pool) -> Element {
    rsx! {
        dl { class: "ad-fields",
            {field("Name", &row.name)}
            {field("Status", &row.status)}
            {field("Created by", &row.created_by)}
            {field("Version", &row.version.to_string())}
            {field("Created", &row.created_at.to_string())}
            {field("Updated", &row.updated_at.to_string())}
        }
    }
}

fn assignment_view(row: &Assignment) -> Element {
    let revoked_by = row.revoked_by.as_deref().unwrap_or("");
    let pool = row.pool_id.as_deref().unwrap_or("");
    let user = row.user_id.as_deref().unwrap_or("");
    rsx! {
        dl { class: "ad-fields",
            {field("Agent", &row.agent_name)}
            {field("Version", &format!("v{}", row.version_number))}
            {field("Status", &row.status)}
            {field("Scope", &row.scope_path)}
            {field("Pool", pool)}
            {field("User", user)}
            {field("Created by", &row.created_by)}
            {field("Revoked by", revoked_by)}
            {field("Record version", &row.version.to_string())}
        }
    }
}

fn iam_assignment_view(row: &IamAssignment) -> Element {
    let branch = row.branch_id.as_deref().unwrap_or("");
    let revoked = row.revoked_at.map(|value| value.to_string());
    let revoked = revoked.as_deref().unwrap_or("");
    let scope = match &row.scope_node_id {
        Some(node) => format!("{} · {}", row.scope_kind, node),
        None => row.scope_kind.clone(),
    };
    rsx! {
        dl { class: "ad-fields",
            {field("User", &row.user_id)}
            {field("Role", &row.role)}
            {field("Status", iam_status(row))}
            {field("Company", &row.company_id)}
            {field("Branch", branch)}
            {field("Scope", &scope)}
            {field("Source", &row.source)}
            {field("Valid from", &row.valid_from.to_string())}
            {field("Valid until", &row.valid_until.to_string())}
            {field("Revoked at", revoked)}
            {field("Version", &row.version.to_string())}
        }
    }
}

fn iam_workspace_view(workspace: &IamWorkspace) -> Element {
    let (assignments, roles) = iam_rows(workspace);
    rsx! {
        div {
            h2 { class: "ad-h2", "Assignments" }
            if assignments.is_empty() {
                p { class: "ad-muted", "No IAM assignments in this workspace." }
            } else {
                {row_list(&assignments)}
            }
            h2 { class: "ad-h2", "Roles" }
            if roles.is_empty() {
                p { class: "ad-muted", "No IAM roles in this workspace." }
            } else {
                {row_list(&roles)}
            }
        }
    }
}

fn version_view(row: &AgentVersion) -> Element {
    let reviewed_by = row.reviewed_by.as_deref().unwrap_or("");
    rsx! {
        dl { class: "ad-fields",
            {field("Agent", &row.agent_name)}
            {field("Version", &format!("v{}", row.version_number))}
            {field("Status", &row.status)}
            {field("Created by", &row.created_by)}
            {field("Reviewed by", reviewed_by)}
            {field("Record version", &row.version.to_string())}
            {field("Created", &row.created_at.to_string())}
            {field("Updated", &row.updated_at.to_string())}
        }
    }
}

fn agent_view(row: &Agent) -> Element {
    let reviewed_by = row.reviewed_by.as_deref().unwrap_or("");
    rsx! {
        dl { class: "ad-fields",
            {field("Name", &row.name)}
            {field("Purpose", &row.purpose)}
            {field("Status", &row.status)}
            {field("Created by", &row.created_by)}
            {field("Reviewed by", reviewed_by)}
            {field("Record version", &row.version.to_string())}
            {field("Created", &row.created_at.to_string())}
            {field("Updated", &row.updated_at.to_string())}
        }
    }
}

fn row_list(rows: &[Row]) -> Element {
    rsx! {
        ul { class: "ad-list",
            for row in rows {
                li { class: "ad-row",
                    span { class: "ad-row-title", "{row.title}" }
                    span { class: "ad-muted", "{row.sub}" }
                    if !row.amount.is_empty() {
                        span { class: "ad-row-amount", "{row.amount}" }
                    }
                }
            }
        }
    }
}

fn workspace_view(workspace: &EvidenceWorkspace) -> Element {
    let (invocations, sessions) = workspace_rows(workspace);
    rsx! {
        div {
            h2 { class: "ad-h2", "Invocations" }
            if invocations.is_empty() {
                p { class: "ad-muted", "No invocations in this workspace." }
            } else {
                {row_list(&invocations)}
            }
            h2 { class: "ad-h2", "Sessions" }
            if sessions.is_empty() {
                p { class: "ad-muted", "No sessions in this workspace." }
            } else {
                {row_list(&sessions)}
            }
        }
    }
}

fn governance_view(workspace: &GovernanceWorkspace) -> Element {
    let (pools, assignments, versions) = governance_rows(workspace);
    let agents: Vec<Row> = workspace.agents.iter().map(agent_row).collect();
    rsx! {
        div {
            h2 { class: "ad-h2", "Agents" }
            if agents.is_empty() {
                p { class: "ad-muted", "No agents in this workspace." }
            } else {
                {row_list(&agents)}
            }
            h2 { class: "ad-h2", "Agent pools" }
            if pools.is_empty() {
                p { class: "ad-muted", "No agent pools in this workspace." }
            } else {
                {row_list(&pools)}
            }
            h2 { class: "ad-h2", "Agent assignments" }
            if assignments.is_empty() {
                p { class: "ad-muted", "No agent assignments in this workspace." }
            } else {
                {row_list(&assignments)}
            }
            h2 { class: "ad-h2", "Agent versions" }
            if versions.is_empty() {
                p { class: "ad-muted", "No agent versions in this workspace." }
            } else {
                {row_list(&versions)}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn InvocationRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_invocation(&want).await }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Agent invocation", &holding_slug)}
            section { class: "ad-card", aria_label: "Agent invocation record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(row)) => invocation_view(row),
                    View::Ready(None) => not_found("Agent invocation not found"),
                }
            }
        }
    }
}

#[derive(Clone)]
struct SessionDraft {
    id: String,
    action: SessionAction,
    expected_version: i64,
    reason: String,
    key: String,
}

#[allow(non_snake_case)]
pub fn SessionRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let row = p.get_session(&want).await?;
            let access = p.access().await?;
            Ok((row, access))
        }
    });
    let mut reason = use_signal(String::new);
    let mut draft = use_signal(|| None::<SessionDraft>);
    let mut receipt = use_signal(|| None::<SessionChange>);
    let mut failed = use_signal(|| None::<AdminError>);
    let mut applied = use_signal(|| None::<String>);
    let second = port.clone();
    let write = use_resource(move || {
        let p = second.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => {
                    p.change_session(
                        &want.id,
                        want.action,
                        want.expected_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut draft = draft;
        let mut receipt = receipt;
        let mut failed = failed;
        let mut applied = applied;
        if draft.read().is_none() {
            return;
        }
        let done = {
            let got = write.read();
            match (*got).as_ref() {
                None => None,
                Some(Ok(change)) => Some(Ok(change.clone())),
                Some(Err(error)) => Some(Err(error.clone())),
            }
        };
        let Some(done) = done else {
            return;
        };
        match done {
            Ok(Some(change)) => {
                let fingerprint = format!(
                    "{}:{}:{}",
                    change.id,
                    change.action.as_str(),
                    change.version
                );
                if applied.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                applied.set(Some(fingerprint));
                receipt.set(Some(change));
                failed.set(None);
                draft.set(None);
                let mut r = record;
                r.restart();
            }
            Ok(None) => {}
            Err(error) => {
                failed.set(Some(error));
                draft.set(None);
            }
        }
    });
    let submit = |action: SessionAction| {
        let draft = draft;
        let receipt = receipt;
        let failed = failed;
        let reason = reason;
        Callback::new(move |_: MouseEvent| {
            let mut draft = draft;
            let mut receipt = receipt;
            let mut failed = failed;
            let reason = reason;
            if draft.read().is_some() {
                return;
            }
            let reason_now = reason.read().clone();
            if !session_reason_ready(&reason_now) {
                return;
            }
            let held = {
                let got = record.read();
                match (*got).as_ref() {
                    Some(Ok((Some(row), access))) => Some((row.clone(), access.clone())),
                    _ => None,
                }
            };
            let Some((row, access)) = held else {
                return;
            };
            if session_action_note(&access, &row, action).is_some() {
                return;
            }
            let key = session_action_key(&row.id, action, row.version, &reason_now);
            receipt.set(None);
            failed.set(None);
            draft.set(Some(SessionDraft {
                id: row.id.clone(),
                action,
                expected_version: row.version,
                reason: reason_now.trim().to_owned(),
                key,
            }));
        })
    };
    let on_hold = submit(SessionAction::Hold);
    let on_release = submit(SessionAction::ReleaseHold);
    let on_expire = submit(SessionAction::Expire);
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh = {
        let failed = failed;
        Callback::new(move |_: ()| {
            let mut failed = failed;
            failed.set(None);
            let mut r = record;
            r.restart();
        })
    };
    let reason_now = reason.read().clone();
    let busy = draft.read().is_some();
    let receipt_now = receipt.read().clone();
    let failed_now = failed.read().clone();
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Agent session", &holding_slug)}
            section { class: "ad-card", aria_label: "Agent session record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready((Some(row), access)) => {
                        let ready = session_reason_ready(&reason_now);
                        let hold_note = session_action_note(access, row, SessionAction::Hold);
                        let release_note = session_action_note(access, row, SessionAction::ReleaseHold);
                        let expire_note = session_action_note(access, row, SessionAction::Expire);
                        let mut notes: Vec<String> = Vec::new();
                        for note in [&hold_note, &release_note, &expire_note] {
                            if let Some(note) = note {
                                if !notes.contains(note) {
                                    notes.push(note.clone());
                                }
                            }
                        }
                        rsx! {
                            {session_view(row)}
                            div { class: "ad-actions",
                                label { class: "ad-label", for: "ad-session-reason", "Reason" }
                                input {
                                    id: "ad-session-reason",
                                    class: "ad-input",
                                    value: "{reason_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = reason;
                                        value.set(event.value());
                                    },
                                }
                                for note in &notes {
                                    p { class: "ad-muted", "{note}" }
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn",
                                        disabled: busy || !ready || hold_note.is_some(),
                                        onclick: on_hold,
                                        "Place legal hold"
                                    }
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: busy || !ready || release_note.is_some(),
                                        onclick: on_release,
                                        "Release hold"
                                    }
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: busy || !ready || expire_note.is_some(),
                                        onclick: on_expire,
                                        "Expire session"
                                    }
                                }
                                if busy {
                                    p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                }
                                if let Some(error) = &failed_now {
                                    {write_fail(error, refresh)}
                                }
                                if let Some(change) = &receipt_now {
                                    p { class: "ad-muted", role: "status",
                                        "Session {change.action.as_str()} saved — version {change.version}."
                                    }
                                }
                            }
                        }
                    },
                    View::Ready((None, _)) => not_found("Agent session not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn EvidenceWorkspaceScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move { p.get_evidence_workspace().await }
    });
    let got = workspace.read();
    let retry = Callback::new(move |_: ()| {
        let mut w = workspace;
        w.restart();
    });
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Agent evidence", &holding_slug)}
            section { class: "ad-card", aria_label: "Agent evidence workspace",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(page) => workspace_view(page),
                }
            }
        }
    }
}

#[derive(Clone)]
struct PoolDraft {
    id: String,
    action: PoolAction,
    expected_version: i64,
    user_ids: Vec<String>,
    reason: String,
    key: String,
}

#[allow(non_snake_case)]
pub fn PoolRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let row = p.get_pool(&want).await?;
            let access = p.access().await?;
            Ok((row, access))
        }
    });
    let mut reason = use_signal(String::new);
    let members = use_signal(String::new);
    let mut draft = use_signal(|| None::<PoolDraft>);
    let mut receipt = use_signal(|| None::<PoolChange>);
    let mut failed = use_signal(|| None::<AdminError>);
    let mut applied = use_signal(|| None::<String>);
    let second = port.clone();
    let write = use_resource(move || {
        let p = second.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => {
                    p.change_pool(
                        &want.id,
                        want.action,
                        want.expected_version,
                        &want.user_ids,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut draft = draft;
        let mut receipt = receipt;
        let mut failed = failed;
        let mut applied = applied;
        if draft.read().is_none() {
            return;
        }
        let done = {
            let got = write.read();
            match (*got).as_ref() {
                None => None,
                Some(Ok(change)) => Some(Ok(change.clone())),
                Some(Err(error)) => Some(Err(error.clone())),
            }
        };
        let Some(done) = done else {
            return;
        };
        match done {
            Ok(Some(change)) => {
                let fingerprint = format!(
                    "{}:{}:{}",
                    change.id,
                    change.status,
                    change.version
                );
                if applied.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                applied.set(Some(fingerprint));
                receipt.set(Some(change));
                failed.set(None);
                draft.set(None);
                let mut r = record;
                r.restart();
            }
            Ok(None) => {}
            Err(error) => {
                failed.set(Some(error));
                draft.set(None);
            }
        }
    });
    let submit = |action: PoolAction| {
        let draft = draft;
        let receipt = receipt;
        let failed = failed;
        let reason = reason;
        let members = members;
        Callback::new(move |_: MouseEvent| {
            let mut draft = draft;
            let mut receipt = receipt;
            let mut failed = failed;
            let reason = reason;
            let members = members;
            if draft.read().is_some() {
                return;
            }
            let reason_now = reason.read().clone();
            if !session_reason_ready(&reason_now) {
                return;
            }
            let user_ids = match action {
                PoolAction::Retire => Vec::new(),
                PoolAction::ReplaceMembers => match pool_members(&members.read()) {
                    Some(user_ids) => user_ids,
                    None => return,
                },
            };
            let held = {
                let got = record.read();
                match (*got).as_ref() {
                    Some(Ok((Some(row), access))) => Some((row.clone(), access.clone())),
                    _ => None,
                }
            };
            let Some((row, access)) = held else {
                return;
            };
            if pool_action_note(&access, &row, action).is_some() {
                return;
            }
            let key = pool_action_key(
                &row.id,
                action,
                row.version,
                &reason_now,
                &user_ids,
            );
            receipt.set(None);
            failed.set(None);
            draft.set(Some(PoolDraft {
                id: row.id.clone(),
                action,
                expected_version: row.version,
                user_ids,
                reason: reason_now.trim().to_owned(),
                key,
            }));
        })
    };
    let on_retire = submit(PoolAction::Retire);
    let on_replace = submit(PoolAction::ReplaceMembers);
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh = {
        let failed = failed;
        Callback::new(move |_: ()| {
            let mut failed = failed;
            failed.set(None);
            let mut r = record;
            r.restart();
        })
    };
    let reason_now = reason.read().clone();
    let busy = draft.read().is_some();
    let receipt_now = receipt.read().clone();
    let failed_now = failed.read().clone();
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Agent pool", &holding_slug)}
            section { class: "ad-card", aria_label: "Agent pool record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready((Some(row), access)) => {
                        let ready = session_reason_ready(&reason_now);
                        let members_now = members.read().clone();
                        let members_ready = pool_members(&members_now).is_some();
                        let retire_note = pool_action_note(access, row, PoolAction::Retire);
                        let replace_note =
                            pool_action_note(access, row, PoolAction::ReplaceMembers);
                        let mut notes: Vec<String> = Vec::new();
                        for note in [&retire_note, &replace_note] {
                            if let Some(note) = note {
                                if !notes.contains(note) {
                                    notes.push(note.clone());
                                }
                            }
                        }
                        rsx! {
                            {pool_view(row)}
                            div { class: "ad-actions",
                                label { class: "ad-label", for: "ad-pool-reason", "Reason" }
                                input {
                                    id: "ad-pool-reason",
                                    class: "ad-input",
                                    value: "{reason_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = reason;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-pool-members", "Pool members" }
                                input {
                                    id: "ad-pool-members",
                                    class: "ad-input",
                                    value: "{members_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = members;
                                        value.set(event.value());
                                    },
                                }
                                for note in &notes {
                                    p { class: "ad-muted", "{note}" }
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: busy || !ready || retire_note.is_some(),
                                        onclick: on_retire,
                                        "Retire pool"
                                    }
                                    button {
                                        class: "ad-btn",
                                        disabled: busy || !ready || !members_ready || replace_note.is_some(),
                                        onclick: on_replace,
                                        "Replace members"
                                    }
                                }
                                if busy {
                                    p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                }
                                if let Some(error) = &failed_now {
                                    {write_fail(error, refresh)}
                                }
                                if let Some(change) = &receipt_now {
                                    p { class: "ad-muted", role: "status",
                                        "Pool {change.status} saved — version {change.version}."
                                    }
                                }
                            }
                        }
                    },
                    View::Ready((None, _)) => not_found("Agent pool not found"),
                }
            }
        }
    }
}

#[derive(Clone)]
struct AssignmentDraft {
    id: String,
    expected_version: i64,
    reason: String,
    key: String,
}

#[allow(non_snake_case)]
pub fn AssignmentRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let row = p.get_assignment(&want).await?;
            let access = p.access().await?;
            Ok((row, access))
        }
    });
    let mut reason = use_signal(String::new);
    let mut draft = use_signal(|| None::<AssignmentDraft>);
    let mut receipt = use_signal(|| None::<AssignmentChange>);
    let mut failed = use_signal(|| None::<AdminError>);
    let mut applied = use_signal(|| None::<String>);
    let second = port.clone();
    let write = use_resource(move || {
        let p = second.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => {
                    p.change_assignment(
                        &want.id,
                        want.expected_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut draft = draft;
        let mut receipt = receipt;
        let mut failed = failed;
        let mut applied = applied;
        if draft.read().is_none() {
            return;
        }
        let done = {
            let got = write.read();
            match (*got).as_ref() {
                None => None,
                Some(Ok(change)) => Some(Ok(change.clone())),
                Some(Err(error)) => Some(Err(error.clone())),
            }
        };
        let Some(done) = done else {
            return;
        };
        match done {
            Ok(Some(change)) => {
                let fingerprint = format!(
                    "{}:{}:{}",
                    change.id,
                    change.status,
                    change.version
                );
                if applied.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                applied.set(Some(fingerprint));
                receipt.set(Some(change));
                failed.set(None);
                draft.set(None);
                let mut r = record;
                r.restart();
            }
            Ok(None) => {}
            Err(error) => {
                failed.set(Some(error));
                draft.set(None);
            }
        }
    });
    let on_revoke = {
        let draft = draft;
        let receipt = receipt;
        let failed = failed;
        let reason = reason;
        Callback::new(move |_: MouseEvent| {
            let mut draft = draft;
            let mut receipt = receipt;
            let mut failed = failed;
            let reason = reason;
            if draft.read().is_some() {
                return;
            }
            let reason_now = reason.read().clone();
            if !session_reason_ready(&reason_now) {
                return;
            }
            let held = {
                let got = record.read();
                match (*got).as_ref() {
                    Some(Ok((Some(row), access))) => Some((row.clone(), access.clone())),
                    _ => None,
                }
            };
            let Some((row, access)) = held else {
                return;
            };
            if assignment_action_note(&access, &row).is_some() {
                return;
            }
            let key = assignment_action_key(&row.id, row.version, &reason_now);
            receipt.set(None);
            failed.set(None);
            draft.set(Some(AssignmentDraft {
                id: row.id.clone(),
                expected_version: row.version,
                reason: reason_now.trim().to_owned(),
                key,
            }));
        })
    };
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh = {
        let failed = failed;
        Callback::new(move |_: ()| {
            let mut failed = failed;
            failed.set(None);
            let mut r = record;
            r.restart();
        })
    };
    let reason_now = reason.read().clone();
    let busy = draft.read().is_some();
    let receipt_now = receipt.read().clone();
    let failed_now = failed.read().clone();
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Agent assignment", &holding_slug)}
            section { class: "ad-card", aria_label: "Agent assignment record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready((Some(row), access)) => {
                        let ready = session_reason_ready(&reason_now);
                        let note = assignment_action_note(access, row);
                        rsx! {
                            {assignment_view(row)}
                            div { class: "ad-actions",
                                label { class: "ad-label", for: "ad-assignment-reason", "Reason" }
                                input {
                                    id: "ad-assignment-reason",
                                    class: "ad-input",
                                    value: "{reason_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = reason;
                                        value.set(event.value());
                                    },
                                }
                                if let Some(note) = &note {
                                    p { class: "ad-muted", "{note}" }
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: busy || !ready || note.is_some(),
                                        onclick: on_revoke,
                                        "Revoke assignment"
                                    }
                                }
                                if busy {
                                    p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                }
                                if let Some(error) = &failed_now {
                                    {write_fail(error, refresh)}
                                }
                                if let Some(change) = &receipt_now {
                                    p { class: "ad-muted", role: "status",
                                        "Assignment {change.status} saved — version {change.version}."
                                    }
                                }
                            }
                        }
                    },
                    View::Ready((None, _)) => not_found("Agent assignment not found"),
                }
            }
        }
    }
}

#[derive(Clone)]
struct VersionDraft {
    id: String,
    action: VersionAction,
    expected_version: i64,
    reason: String,
    key: String,
}

#[allow(non_snake_case)]
pub fn VersionRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let row = p.get_version(&want).await?;
            let access = p.access().await?;
            Ok((row, access))
        }
    });
    let reason = use_signal(String::new);
    let draft = use_signal(|| None::<VersionDraft>);
    let receipt = use_signal(|| None::<VersionChange>);
    let failed = use_signal(|| None::<AdminError>);
    let applied = use_signal(|| None::<String>);
    let second = port.clone();
    let write = use_resource(move || {
        let p = second.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => {
                    p.change_version(
                        &want.id,
                        want.action,
                        want.expected_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut draft = draft;
        let mut receipt = receipt;
        let mut failed = failed;
        let mut applied = applied;
        if draft.read().is_none() {
            return;
        }
        let done = {
            let got = write.read();
            match (*got).as_ref() {
                None => None,
                Some(Ok(change)) => Some(Ok(change.clone())),
                Some(Err(error)) => Some(Err(error.clone())),
            }
        };
        let Some(done) = done else {
            return;
        };
        match done {
            Ok(Some(change)) => {
                let fingerprint = format!(
                    "{}:{}:{}",
                    change.id,
                    change.status,
                    change.version
                );
                if applied.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                applied.set(Some(fingerprint));
                receipt.set(Some(change));
                failed.set(None);
                draft.set(None);
                let mut r = record;
                r.restart();
            }
            Ok(None) => {}
            Err(error) => {
                failed.set(Some(error));
                draft.set(None);
            }
        }
    });
    let submit = |action: VersionAction| {
        let draft = draft;
        let receipt = receipt;
        let failed = failed;
        let reason = reason;
        Callback::new(move |_: MouseEvent| {
            let mut draft = draft;
            let mut receipt = receipt;
            let mut failed = failed;
            let reason = reason;
            if draft.read().is_some() {
                return;
            }
            let reason_now = reason.read().clone();
            if !session_reason_ready(&reason_now) {
                return;
            }
            let held = {
                let got = record.read();
                match (*got).as_ref() {
                    Some(Ok((Some(row), access))) => Some((row.clone(), access.clone())),
                    _ => None,
                }
            };
            let Some((row, access)) = held else {
                return;
            };
            if version_action_note(&access, &row, action).is_some() {
                return;
            }
            let key = version_action_key(&row.id, action, row.version, &reason_now);
            receipt.set(None);
            failed.set(None);
            draft.set(Some(VersionDraft {
                id: row.id.clone(),
                action,
                expected_version: row.version,
                reason: reason_now.trim().to_owned(),
                key,
            }));
        })
    };
    let on_approve = submit(VersionAction::Approve);
    let on_reject = submit(VersionAction::Reject);
    let on_retire = submit(VersionAction::Retire);
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh = {
        let failed = failed;
        Callback::new(move |_: ()| {
            let mut failed = failed;
            failed.set(None);
            let mut r = record;
            r.restart();
        })
    };
    let reason_now = reason.read().clone();
    let busy = draft.read().is_some();
    let receipt_now = receipt.read().clone();
    let failed_now = failed.read().clone();
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Agent version", &holding_slug)}
            section { class: "ad-card", aria_label: "Agent version record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready((Some(row), access)) => {
                        let ready = session_reason_ready(&reason_now);
                        let approve_note = version_action_note(access, row, VersionAction::Approve);
                        let reject_note = version_action_note(access, row, VersionAction::Reject);
                        let retire_note = version_action_note(access, row, VersionAction::Retire);
                        let mut notes: Vec<String> = Vec::new();
                        for note in [&approve_note, &reject_note, &retire_note] {
                            if let Some(note) = note {
                                if !notes.contains(note) {
                                    notes.push(note.clone());
                                }
                            }
                        }
                        rsx! {
                            {version_view(row)}
                            div { class: "ad-actions",
                                label { class: "ad-label", for: "ad-version-reason", "Reason" }
                                input {
                                    id: "ad-version-reason",
                                    class: "ad-input",
                                    value: "{reason_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = reason;
                                        value.set(event.value());
                                    },
                                }
                                for note in &notes {
                                    p { class: "ad-muted", "{note}" }
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn",
                                        disabled: busy || !ready || approve_note.is_some(),
                                        onclick: on_approve,
                                        "Approve version"
                                    }
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: busy || !ready || reject_note.is_some(),
                                        onclick: on_reject,
                                        "Reject version"
                                    }
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: busy || !ready || retire_note.is_some(),
                                        onclick: on_retire,
                                        "Retire version"
                                    }
                                }
                                if busy {
                                    p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                }
                                if let Some(error) = &failed_now {
                                    {write_fail(error, refresh)}
                                }
                                if let Some(change) = &receipt_now {
                                    p { class: "ad-muted", role: "status",
                                        "Version {change.status} saved — version {change.version}."
                                    }
                                }
                            }
                        }
                    },
                    View::Ready((None, _)) => not_found("Agent version not found"),
                }
            }
        }
    }
}

#[derive(Clone)]
struct AgentDraft {
    id: String,
    action: AgentAction,
    expected_version: i64,
    reason: String,
    key: String,
}

#[allow(non_snake_case)]
pub fn AgentRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let row = p.get_agent(&want).await?;
            let access = p.access().await?;
            Ok((row, access))
        }
    });
    let reason = use_signal(String::new);
    let draft = use_signal(|| None::<AgentDraft>);
    let receipt = use_signal(|| None::<AgentChange>);
    let failed = use_signal(|| None::<AdminError>);
    let applied = use_signal(|| None::<String>);
    let second = port.clone();
    let write = use_resource(move || {
        let p = second.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => {
                    p.change_agent(
                        &want.id,
                        want.action,
                        want.expected_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut draft = draft;
        let mut receipt = receipt;
        let mut failed = failed;
        let mut applied = applied;
        if draft.read().is_none() {
            return;
        }
        let done = {
            let got = write.read();
            match (*got).as_ref() {
                None => None,
                Some(Ok(change)) => Some(Ok(change.clone())),
                Some(Err(error)) => Some(Err(error.clone())),
            }
        };
        let Some(done) = done else {
            return;
        };
        match done {
            Ok(Some(change)) => {
                let fingerprint = format!(
                    "{}:{}:{}",
                    change.id,
                    change.status,
                    change.version
                );
                if applied.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                applied.set(Some(fingerprint));
                receipt.set(Some(change));
                failed.set(None);
                draft.set(None);
                let mut r = record;
                r.restart();
            }
            Ok(None) => {}
            Err(error) => {
                failed.set(Some(error));
                draft.set(None);
            }
        }
    });
    let submit = |action: AgentAction| {
        let draft = draft;
        let receipt = receipt;
        let failed = failed;
        let reason = reason;
        Callback::new(move |_: MouseEvent| {
            let mut draft = draft;
            let mut receipt = receipt;
            let mut failed = failed;
            let reason = reason;
            if draft.read().is_some() {
                return;
            }
            let reason_now = reason.read().clone();
            if !session_reason_ready(&reason_now) {
                return;
            }
            let held = {
                let got = record.read();
                match (*got).as_ref() {
                    Some(Ok((Some(row), access))) => Some((row.clone(), access.clone())),
                    _ => None,
                }
            };
            let Some((row, access)) = held else {
                return;
            };
            if agent_action_note(&access, &row, action).is_some() {
                return;
            }
            let key = agent_action_key(&row.id, action, row.version, &reason_now);
            receipt.set(None);
            failed.set(None);
            draft.set(Some(AgentDraft {
                id: row.id.clone(),
                action,
                expected_version: row.version,
                reason: reason_now.trim().to_owned(),
                key,
            }));
        })
    };
    let on_approve = submit(AgentAction::Approve);
    let on_reject = submit(AgentAction::Reject);
    let on_retire = submit(AgentAction::Retire);
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh = {
        let failed = failed;
        Callback::new(move |_: ()| {
            let mut failed = failed;
            failed.set(None);
            let mut r = record;
            r.restart();
        })
    };
    let reason_now = reason.read().clone();
    let busy = draft.read().is_some();
    let receipt_now = receipt.read().clone();
    let failed_now = failed.read().clone();
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Agent", &holding_slug)}
            section { class: "ad-card", aria_label: "Agent record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready((Some(row), access)) => {
                        let ready = session_reason_ready(&reason_now);
                        let approve_note = agent_action_note(access, row, AgentAction::Approve);
                        let reject_note = agent_action_note(access, row, AgentAction::Reject);
                        let retire_note = agent_action_note(access, row, AgentAction::Retire);
                        let mut notes: Vec<String> = Vec::new();
                        for note in [&approve_note, &reject_note, &retire_note] {
                            if let Some(note) = note {
                                if !notes.contains(note) {
                                    notes.push(note.clone());
                                }
                            }
                        }
                        rsx! {
                            {agent_view(row)}
                            div { class: "ad-actions",
                                label { class: "ad-label", for: "ad-agent-reason", "Reason" }
                                input {
                                    id: "ad-agent-reason",
                                    class: "ad-input",
                                    value: "{reason_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = reason;
                                        value.set(event.value());
                                    },
                                }
                                for note in &notes {
                                    p { class: "ad-muted", "{note}" }
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn",
                                        disabled: busy || !ready || approve_note.is_some(),
                                        onclick: on_approve,
                                        "Approve agent"
                                    }
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: busy || !ready || reject_note.is_some(),
                                        onclick: on_reject,
                                        "Reject agent"
                                    }
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: busy || !ready || retire_note.is_some(),
                                        onclick: on_retire,
                                        "Retire agent"
                                    }
                                }
                                if busy {
                                    p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                }
                                if let Some(error) = &failed_now {
                                    {write_fail(error, refresh)}
                                }
                                if let Some(change) = &receipt_now {
                                    p { class: "ad-muted", role: "status",
                                        "Agent {change.status} saved — version {change.version}."
                                    }
                                }
                            }
                        }
                    },
                    View::Ready((None, _)) => not_found("Agent not found"),
                }
            }
        }
    }
}

#[derive(Clone)]
struct AgentCreateDraft {
    name: String,
    purpose: String,
    key: String,
}

#[allow(non_snake_case)]
pub fn GovernanceWorkspaceScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move {
            let page = p.get_governance_workspace().await?;
            let access = p.access().await?;
            Ok((page, access))
        }
    });
    let name = use_signal(String::new);
    let purpose = use_signal(String::new);
    let draft = use_signal(|| None::<AgentCreateDraft>);
    let receipt = use_signal(|| None::<AgentChange>);
    let failed = use_signal(|| None::<AdminError>);
    let applied = use_signal(|| None::<String>);
    let second = port.clone();
    let write = use_resource(move || {
        let p = second.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => {
                    p.create_agent(&want.name, &want.purpose, &want.key)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut draft = draft;
        let mut receipt = receipt;
        let mut failed = failed;
        let mut applied = applied;
        if draft.read().is_none() {
            return;
        }
        let done = {
            let got = write.read();
            match (*got).as_ref() {
                None => None,
                Some(Ok(change)) => Some(Ok(change.clone())),
                Some(Err(error)) => Some(Err(error.clone())),
            }
        };
        let Some(done) = done else {
            return;
        };
        match done {
            Ok(Some(change)) => {
                let fingerprint = format!(
                    "{}:{}:{}",
                    change.id,
                    change.status,
                    change.version
                );
                if applied.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                applied.set(Some(fingerprint));
                receipt.set(Some(change));
                failed.set(None);
                draft.set(None);
                let mut w = workspace;
                w.restart();
            }
            Ok(None) => {}
            Err(error) => {
                failed.set(Some(error));
                draft.set(None);
            }
        }
    });
    let on_create = {
        let draft = draft;
        let receipt = receipt;
        let failed = failed;
        let name = name;
        let purpose = purpose;
        Callback::new(move |_: MouseEvent| {
            let mut draft = draft;
            let mut receipt = receipt;
            let mut failed = failed;
            let name_now = name.read().clone();
            let purpose_now = purpose.read().clone();
            if draft.read().is_some() || !agent_create_ready(&name_now, &purpose_now) {
                return;
            }
            let held = {
                let got = workspace.read();
                match (*got).as_ref() {
                    Some(Ok((_, access))) if access.can_manage() => Some(()),
                    _ => None,
                }
            };
            if held.is_none() {
                return;
            }
            let key = agent_create_key(&name_now, &purpose_now);
            receipt.set(None);
            failed.set(None);
            draft.set(Some(AgentCreateDraft {
                name: name_now.trim().to_owned(),
                purpose: purpose_now.trim().to_owned(),
                key,
            }));
        })
    };
    let got = workspace.read();
    let retry = Callback::new(move |_: ()| {
        let mut w = workspace;
        w.restart();
    });
    let refresh = {
        let failed = failed;
        Callback::new(move |_: ()| {
            let mut failed = failed;
            failed.set(None);
            let mut w = workspace;
            w.restart();
        })
    };
    let name_now = name.read().clone();
    let purpose_now = purpose.read().clone();
    let busy = draft.read().is_some();
    let receipt_now = receipt.read().clone();
    let failed_now = failed.read().clone();
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Agent governance", &holding_slug)}
            section { class: "ad-card", aria_label: "Agent governance workspace",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready((page, access)) => {
                        let ready = agent_create_ready(&name_now, &purpose_now);
                        rsx! {
                            {governance_view(page)}
                            div { class: "ad-actions",
                                h2 { class: "ad-h2", "New agent" }
                                label { class: "ad-label", for: "ad-agent-name", "Name" }
                                input {
                                    id: "ad-agent-name",
                                    class: "ad-input",
                                    value: "{name_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = name;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-agent-purpose", "Purpose" }
                                input {
                                    id: "ad-agent-purpose",
                                    class: "ad-input",
                                    value: "{purpose_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = purpose;
                                        value.set(event.value());
                                    },
                                }
                                if !access.can_manage() {
                                    p { class: "ad-muted", "Your role can view agents but cannot create them. Agent creation needs the ai.manage permission." }
                                }
                                button {
                                    class: "ad-btn",
                                    disabled: busy || !ready || !access.can_manage(),
                                    onclick: on_create,
                                    "Create agent"
                                }
                                if busy {
                                    p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                }
                                if let Some(error) = &failed_now {
                                    {write_fail(error, refresh)}
                                }
                                if let Some(change) = &receipt_now {
                                    p { class: "ad-muted", role: "status",
                                        "Agent {change.id} created as {change.status} — version {change.version}."
                                    }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[derive(Clone)]
struct IamAssignmentDraft {
    id: String,
    expected_version: i64,
    reason: String,
    key: String,
}

#[allow(non_snake_case)]
pub fn IamAssignmentRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let row = p.get_iam_assignment(&want).await?;
            let access = p.access().await?;
            Ok((row, access))
        }
    });
    let reason = use_signal(String::new);
    let draft = use_signal(|| None::<IamAssignmentDraft>);
    let receipt = use_signal(|| None::<IamChange>);
    let failed = use_signal(|| None::<AdminError>);
    let applied = use_signal(|| None::<String>);
    let second = port.clone();
    let write = use_resource(move || {
        let p = second.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => {
                    p.revoke_iam_assignment(
                        &want.id,
                        want.expected_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut draft = draft;
        let mut receipt = receipt;
        let mut failed = failed;
        let mut applied = applied;
        if draft.read().is_none() {
            return;
        }
        let done = {
            let got = write.read();
            match (*got).as_ref() {
                None => None,
                Some(Ok(change)) => Some(Ok(change.clone())),
                Some(Err(error)) => Some(Err(error.clone())),
            }
        };
        let Some(done) = done else {
            return;
        };
        match done {
            Ok(Some(change)) => {
                let fingerprint = format!(
                    "{}:{}:{}",
                    change.id,
                    change.status,
                    change.version
                );
                if applied.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                applied.set(Some(fingerprint));
                receipt.set(Some(change));
                failed.set(None);
                draft.set(None);
                let mut r = record;
                r.restart();
            }
            Ok(None) => {}
            Err(error) => {
                failed.set(Some(error));
                draft.set(None);
            }
        }
    });
    let on_revoke = {
        let draft = draft;
        let receipt = receipt;
        let failed = failed;
        let reason = reason;
        Callback::new(move |_: MouseEvent| {
            let mut draft = draft;
            let mut receipt = receipt;
            let mut failed = failed;
            let reason = reason;
            if draft.read().is_some() {
                return;
            }
            let reason_now = reason.read().clone();
            if !iam_reason_ready(&reason_now) {
                return;
            }
            let held = {
                let got = record.read();
                match (*got).as_ref() {
                    Some(Ok((Some(row), access))) => Some((row.clone(), access.clone())),
                    _ => None,
                }
            };
            let Some((row, access)) = held else {
                return;
            };
            if iam_revoke_note(&access, &row).is_some() {
                return;
            }
            let key = iam_revoke_key(&row.id, row.version, &reason_now);
            receipt.set(None);
            failed.set(None);
            draft.set(Some(IamAssignmentDraft {
                id: row.id.clone(),
                expected_version: row.version,
                reason: reason_now.trim().to_owned(),
                key,
            }));
        })
    };
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh = {
        let failed = failed;
        Callback::new(move |_: ()| {
            let mut failed = failed;
            failed.set(None);
            let mut r = record;
            r.restart();
        })
    };
    let reason_now = reason.read().clone();
    let busy = draft.read().is_some();
    let receipt_now = receipt.read().clone();
    let failed_now = failed.read().clone();
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("IAM assignment", &holding_slug)}
            section { class: "ad-card", aria_label: "IAM assignment record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready((Some(row), access)) => {
                        let ready = iam_reason_ready(&reason_now);
                        let note = iam_revoke_note(access, row);
                        rsx! {
                            {iam_assignment_view(row)}
                            div { class: "ad-actions",
                                label { class: "ad-label", for: "ad-iam-assignment-reason", "Reason" }
                                input {
                                    id: "ad-iam-assignment-reason",
                                    class: "ad-input",
                                    value: "{reason_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = reason;
                                        value.set(event.value());
                                    },
                                }
                                if let Some(note) = &note {
                                    p { class: "ad-muted", "{note}" }
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: busy || !ready || note.is_some(),
                                        onclick: on_revoke,
                                        "Revoke assignment"
                                    }
                                }
                                if busy {
                                    p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                }
                                if let Some(error) = &failed_now {
                                    {write_fail(error, refresh)}
                                }
                                if let Some(change) = &receipt_now {
                                    p { class: "ad-muted", role: "status",
                                        "Assignment {change.status} saved — version {change.version}."
                                    }
                                }
                            }
                        }
                    },
                    View::Ready((None, _)) => not_found("IAM assignment not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn IamWorkspaceScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move { p.get_iam_workspace().await }
    });
    let got = workspace.read();
    let retry = Callback::new(move |_: ()| {
        let mut w = workspace;
        w.restart();
    });
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("IAM assignments", &holding_slug)}
            section { class: "ad-card", aria_label: "IAM assignment workspace",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(page) => iam_workspace_view(page),
                }
            }
        }
    }
}

fn brand_identity_view(identity: &BrandIdentity) -> Element {
    let logo = identity.logo_publication_id.as_deref().unwrap_or("");
    rsx! {
        dl { class: "ad-fields",
            {field("Short name", &identity.short_name)}
            {field("Tagline", &identity.tagline)}
            {field("Accent color", &identity.accent_color)}
            {field("Approved logo", logo)}
        }
    }
}

fn brand_workspace_view(workspace: &BrandWorkspace) -> Element {
    let drafts: Vec<Row> = workspace.drafts.iter().map(brand_draft_row).collect();
    let versions: Vec<Row> = workspace.versions.iter().map(brand_version_row).collect();
    let locks: Vec<Row> = workspace.locks.iter().map(brand_lock_row).collect();
    let history: Vec<Row> = workspace.history.iter().map(brand_event_row).collect();
    let media: Vec<Row> = workspace.media.iter().map(brand_media_row).collect();
    rsx! {
        div {
            h2 { class: "ad-h2", "Published identity" }
            match &workspace.active {
                Some(active) => rsx! {
                    {brand_identity_view(&active.identity)}
                    dl { class: "ad-fields",
                        {field("Revision", &active.revision.to_string())}
                        {field("Published by", &active.published_by)}
                        {field("Published at", &active.published_at.to_string())}
                    }
                },
                None => rsx! {
                    p { class: "ad-muted", "Using the existing profile. Publish an independently reviewed identity to start version history." }
                },
            }
            h2 { class: "ad-h2", "Drafts" }
            if drafts.is_empty() {
                p { class: "ad-muted", "No Brand drafts in this workspace." }
            } else {
                {row_list(&drafts)}
            }
            h2 { class: "ad-h2", "Published versions" }
            if versions.is_empty() {
                p { class: "ad-muted", "No published Brand versions in this workspace." }
            } else {
                {row_list(&versions)}
            }
            h2 { class: "ad-h2", "Category protection" }
            if locks.is_empty() {
                p { class: "ad-muted", "No Brand category locks in this workspace." }
            } else {
                {row_list(&locks)}
            }
            h2 { class: "ad-h2", "Identity history" }
            if history.is_empty() {
                p { class: "ad-muted", "No Brand identity history in this workspace." }
            } else {
                {row_list(&history)}
            }
            h2 { class: "ad-h2", "Approved logos" }
            if media.is_empty() {
                p { class: "ad-muted", "No approved Brand logos in this workspace." }
            } else {
                {row_list(&media)}
            }
        }
    }
}

fn billing_workspace_view(workspace: &BillingWorkspace) -> Element {
    let (periods, costs, invoices, audit) = billing_rows(workspace);
    let jobs: Vec<Row> = workspace
        .jobs
        .iter()
        .map(|row| Row {
            id: row.id.clone(),
            title: row.state.clone(),
            sub: join_bits(&[row.last_error.as_deref().unwrap_or(""), &row.id]),
            amount: String::new(),
        })
        .collect();
    rsx! {
        div {
            h2 { class: "ad-h2", "Account" }
            match &workspace.account {
                Some(account) => rsx! {
                    dl { class: "ad-fields",
                        {field("Holding", &account.holding_id)}
                        {field("Version", &account.version.to_string())}
                        {field("Payment mode", &account.payment_mode)}
                        {field("Card on file", if account.card_present { "Yes" } else { "No" })}
                    }
                },
                None => rsx! {
                    p { class: "ad-muted", "This Holding is not enrolled for Billing yet." }
                },
            }
            match &workspace.enrollment {
                Some(enrollment) => rsx! {
                    dl { class: "ad-fields",
                        {field("Plan", &enrollment.plan_id)}
                        {field("Enrollment", &enrollment.id)}
                    }
                },
                None => rsx! {
                    p { class: "ad-muted", "No active Billing enrollment in this workspace." }
                },
            }
            h2 { class: "ad-h2", "Periods" }
            if periods.is_empty() {
                p { class: "ad-muted", "No billing periods in this workspace." }
            } else {
                {row_list(&periods)}
            }
            h2 { class: "ad-h2", "Costs" }
            if costs.is_empty() {
                p { class: "ad-muted", "No billing costs in this workspace." }
            } else {
                {row_list(&costs)}
            }
            h2 { class: "ad-h2", "Statements" }
            if invoices.is_empty() {
                p { class: "ad-muted", "No billing statements in this workspace." }
            } else {
                {row_list(&invoices)}
            }
            h2 { class: "ad-h2", "Audit" }
            if audit.is_empty() {
                p { class: "ad-muted", "No billing audit entries in this workspace." }
            } else {
                {row_list(&audit)}
            }
            if !jobs.is_empty() {
                h2 { class: "ad-h2", "Jobs" }
                {row_list(&jobs)}
            }
            match &workspace.legacy {
                Some(legacy) => rsx! {
                    p { class: "ad-muted", "Legacy subscription · {legacy.status}" }
                },
                None => rsx! {
                    p { class: "ad-muted", "No legacy subscription in this workspace." }
                },
            }
        }
    }
}

fn billing_cost_view(row: &BillingCost) -> Element {
    let evidence = row.evidence_id.as_deref().unwrap_or("");
    let invoice = row.invoice_id.as_deref().unwrap_or("");
    let original = row.original_invoice_id.as_deref().unwrap_or("");
    rsx! {
        dl { class: "ad-fields",
            {field("Category", &row.category)}
            {field("Period", &row.period_id)}
            {field("Amount", &billing_money(row.amount_satang))}
            {field("Service start", &row.service_start.to_string())}
            {field("Service end", &row.service_end.to_string())}
            {field("Note", &row.note)}
            {field("Simulated", if row.simulated { "Yes" } else { "No" })}
            {field("Evidence", evidence)}
            {field("Invoice", invoice)}
            {field("Original invoice", original)}
        }
    }
}

fn billing_statement_view(row: &BillingInvoice) -> Element {
    let stripe = row.stripe_id.as_deref().unwrap_or("");
    let due = row.due_at.map(|value| value.to_string());
    let due = due.as_deref().unwrap_or("");
    let payment = row.payment_state.as_deref().unwrap_or("");
    let original = row.original_invoice_id.as_deref().unwrap_or("");
    rsx! {
        dl { class: "ad-fields",
            {field("Kind", &row.kind)}
            {field("Status", &row.status)}
            {field("Period", &row.period_id)}
            {field("Total", &billing_money(row.total_satang))}
            {field("Lines", &row.line_count.to_string())}
            {field("Stripe", stripe)}
            {field("Hosted invoice", if row.has_hosted_url { "Available" } else { "—" })}
            {field("PDF", if row.has_pdf_url { "Available" } else { "—" })}
            {field("Due", due)}
            {field("Payment", payment)}
            {field("Original invoice", original)}
            {field("Created", &row.created_at.to_string())}
        }
    }
}

fn brand_draft_view(row: &BrandDraft) -> Element {
    rsx! {
        dl { class: "ad-fields",
            {field("Status", &row.status)}
            {field("Based revision", &row.based_revision.to_string())}
            {field("Version", &row.version.to_string())}
            {field("Created by", &row.created_by)}
            {field("Updated by", &row.updated_by)}
            {field("Created", &row.created_at.to_string())}
            {field("Updated", &row.updated_at.to_string())}
        }
        {brand_identity_view(&row.identity)}
    }
}

fn brand_version_view(row: &BrandVersion) -> Element {
    rsx! {
        dl { class: "ad-fields",
            {field("Revision", &row.revision.to_string())}
            {field("Draft", &row.draft_id)}
            {field("Draft version", &row.draft_version.to_string())}
            {field("Created by", &row.created_by)}
            {field("Published by", &row.published_by)}
            {field("Published at", &row.published_at.to_string())}
        }
        {brand_identity_view(&row.identity)}
    }
}

#[derive(Clone)]
struct BrandSaveDraft {
    expected_published_version: i64,
    identity: BrandIdentity,
    reason: String,
    key: String,
}

#[derive(Clone)]
struct BrandLockDraft {
    category: BrandCategory,
    locked: bool,
    expected_version: i64,
    expected_published_version: i64,
    reason: String,
    key: String,
}

#[allow(non_snake_case)]
pub fn BrandWorkspaceScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move { p.get_brand_workspace().await }
    });
    let short_name = use_signal(String::new);
    let tagline = use_signal(String::new);
    let accent = use_signal(String::new);
    let logo = use_signal(String::new);
    let save_reason = use_signal(String::new);
    let lock_reason = use_signal(String::new);
    let seeded = use_signal(|| false);
    let mut save_draft = use_signal(|| None::<BrandSaveDraft>);
    let mut lock_draft = use_signal(|| None::<BrandLockDraft>);
    let mut save_receipt = use_signal(|| None::<BrandChange>);
    let mut lock_receipt = use_signal(|| None::<BrandLockChange>);
    let mut failed_save = use_signal(|| None::<AdminError>);
    let mut failed_lock = use_signal(|| None::<AdminError>);
    let mut applied_save = use_signal(|| None::<String>);
    let mut applied_lock = use_signal(|| None::<String>);
    use_effect(move || {
        let mut short_name = short_name;
        let mut tagline = tagline;
        let mut accent = accent;
        let mut logo = logo;
        let mut seeded = seeded;
        if *seeded.read() {
            return;
        }
        let got = workspace.read();
        if let Some(Ok(page)) = (*got).as_ref() {
            short_name.set(page.initial.short_name.clone());
            tagline.set(page.initial.tagline.clone());
            accent.set(page.initial.accent_color.clone());
            logo.set(page.initial.logo_publication_id.clone().unwrap_or_default());
            seeded.set(true);
        }
    });
    let second = port.clone();
    let save_write = use_resource(move || {
        let p = second.clone();
        async move {
            let current = save_draft.read().clone();
            match current {
                Some(want) => {
                    p.save_brand_draft(
                        None,
                        None,
                        want.expected_published_version,
                        &want.identity,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut save_draft = save_draft;
        let mut save_receipt = save_receipt;
        let mut failed_save = failed_save;
        let mut applied_save = applied_save;
        if save_draft.read().is_none() {
            return;
        }
        let done = {
            let got = save_write.read();
            match (*got).as_ref() {
                None => None,
                Some(Ok(change)) => Some(Ok(change.clone())),
                Some(Err(error)) => Some(Err(error.clone())),
            }
        };
        let Some(done) = done else {
            return;
        };
        match done {
            Ok(Some(change)) => {
                let fingerprint = format!("{}:{}:{}", change.id, change.status, change.version);
                if applied_save.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                applied_save.set(Some(fingerprint));
                save_receipt.set(Some(change));
                failed_save.set(None);
                save_draft.set(None);
                let mut w = workspace;
                w.restart();
            }
            Ok(None) => {}
            Err(error) => {
                failed_save.set(Some(error));
                save_draft.set(None);
            }
        }
    });
    let third = port.clone();
    let lock_write = use_resource(move || {
        let p = third.clone();
        async move {
            let current = lock_draft.read().clone();
            match current {
                Some(want) => {
                    p.change_brand_category_lock(
                        want.category,
                        want.locked,
                        want.expected_version,
                        want.expected_published_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut lock_draft = lock_draft;
        let mut lock_receipt = lock_receipt;
        let mut failed_lock = failed_lock;
        let mut applied_lock = applied_lock;
        if lock_draft.read().is_none() {
            return;
        }
        let done = {
            let got = lock_write.read();
            match (*got).as_ref() {
                None => None,
                Some(Ok(change)) => Some(Ok(change.clone())),
                Some(Err(error)) => Some(Err(error.clone())),
            }
        };
        let Some(done) = done else {
            return;
        };
        match done {
            Ok(Some(change)) => {
                let fingerprint = format!(
                    "{}:{}:{}",
                    change.category.as_str(),
                    change.locked,
                    change.version
                );
                if applied_lock.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                applied_lock.set(Some(fingerprint));
                lock_receipt.set(Some(change));
                failed_lock.set(None);
                lock_draft.set(None);
                let mut w = workspace;
                w.restart();
            }
            Ok(None) => {}
            Err(error) => {
                failed_lock.set(Some(error));
                lock_draft.set(None);
            }
        }
    });
    let on_save = {
        let mut save_draft = save_draft;
        let mut save_receipt = save_receipt;
        let mut failed_save = failed_save;
        let lock_draft = lock_draft;
        let workspace = workspace;
        Callback::new(move |_: MouseEvent| {
            let mut save_draft = save_draft;
            let mut save_receipt = save_receipt;
            let mut failed_save = failed_save;
            if save_draft.read().is_some() || lock_draft.read().is_some() {
                return;
            }
            let short_now = short_name.read().clone();
            let tagline_now = tagline.read().clone();
            let accent_now = accent.read().clone();
            let logo_now = logo.read().clone();
            let reason_now = save_reason.read().clone();
            if !brand_identity_ready(&short_now, &tagline_now, &accent_now, &logo_now)
                || !brand_reason_ready(&reason_now)
            {
                return;
            }
            let held = {
                let got = workspace.read();
                match (*got).as_ref() {
                    Some(Ok(page)) if page.can_manage => Some(page.published_version()),
                    _ => None,
                }
            };
            let Some(expected_published) = held else {
                return;
            };
            let logo_trimmed = logo_now.trim();
            let identity = BrandIdentity {
                short_name: short_now.trim().to_owned(),
                tagline: tagline_now.trim().to_owned(),
                accent_color: accent_now.trim().to_ascii_lowercase(),
                logo_publication_id: if logo_trimmed.is_empty() {
                    None
                } else {
                    Some(logo_trimmed.to_owned())
                },
            };
            let key = brand_save_key("", 0, expected_published, &identity, &reason_now);
            save_receipt.set(None);
            failed_save.set(None);
            save_draft.set(Some(BrandSaveDraft {
                expected_published_version: expected_published,
                identity,
                reason: reason_now.trim().to_owned(),
                key,
            }));
        })
    };
    let submit_lock = |category: BrandCategory| {
        let mut lock_draft = lock_draft;
        let mut lock_receipt = lock_receipt;
        let mut failed_lock = failed_lock;
        let save_draft = save_draft;
        let lock_reason = lock_reason;
        let workspace = workspace;
        Callback::new(move |_: MouseEvent| {
            let mut lock_draft = lock_draft;
            let mut lock_receipt = lock_receipt;
            let mut failed_lock = failed_lock;
            if save_draft.read().is_some() || lock_draft.read().is_some() {
                return;
            }
            let reason_now = lock_reason.read().clone();
            if !brand_reason_ready(&reason_now) {
                return;
            }
            let held = {
                let got = workspace.read();
                match (*got).as_ref() {
                    Some(Ok(page)) => Some(page.clone()),
                    _ => None,
                }
            };
            let Some(page) = held else {
                return;
            };
            if brand_lock_note(page.can_lock, page.active.is_some()).is_some() {
                return;
            }
            let (locked_now, version_now) = match page
                .locks
                .iter()
                .find(|row| row.category == category)
            {
                Some(row) => (row.locked, row.version),
                None => (false, 0),
            };
            let expected_published = page.published_version();
            let target = !locked_now;
            let key = brand_lock_key(category, target, version_now, expected_published, &reason_now);
            lock_receipt.set(None);
            failed_lock.set(None);
            lock_draft.set(Some(BrandLockDraft {
                category,
                locked: target,
                expected_version: version_now,
                expected_published_version: expected_published,
                reason: reason_now.trim().to_owned(),
                key,
            }));
        })
    };
    let on_identity_lock = submit_lock(BrandCategory::Identity);
    let on_visual_lock = submit_lock(BrandCategory::Visual);
    let got = workspace.read();
    let retry = Callback::new(move |_: ()| {
        let mut w = workspace;
        w.restart();
    });
    let refresh = {
        let failed_save = failed_save;
        let failed_lock = failed_lock;
        Callback::new(move |_: ()| {
            let mut failed_save = failed_save;
            failed_save.set(None);
            let mut failed_lock = failed_lock;
            failed_lock.set(None);
            let mut w = workspace;
            w.restart();
        })
    };
    let short_now = short_name.read().clone();
    let tagline_now = tagline.read().clone();
    let accent_now = accent.read().clone();
    let logo_now = logo.read().clone();
    let save_reason_now = save_reason.read().clone();
    let lock_reason_now = lock_reason.read().clone();
    let busy = save_draft.read().is_some() || lock_draft.read().is_some();
    let save_receipt_now = save_receipt.read().clone();
    let lock_receipt_now = lock_receipt.read().clone();
    let failed_save_now = failed_save.read().clone();
    let failed_lock_now = failed_lock.read().clone();
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Brand identity", &holding_slug)}
            section { class: "ad-card", aria_label: "Brand identity workspace",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(page) => {
                        let save_ready = brand_identity_ready(&short_now, &tagline_now, &accent_now, &logo_now)
                            && brand_reason_ready(&save_reason_now);
                        let lock_ready = brand_reason_ready(&lock_reason_now);
                        let save_note = brand_save_note(page.can_manage);
                        let lock_note = brand_lock_note(page.can_lock, page.active.is_some());
                        let identity_lock = page.locks.iter().find(|row| row.category == BrandCategory::Identity);
                        let identity_locked = identity_lock.map(|row| row.locked).unwrap_or(false);
                        let identity_lock_version = identity_lock.map(|row| row.version).unwrap_or(0);
                        let visual_lock = page.locks.iter().find(|row| row.category == BrandCategory::Visual);
                        let visual_locked = visual_lock.map(|row| row.locked).unwrap_or(false);
                        let visual_lock_version = visual_lock.map(|row| row.version).unwrap_or(0);
                        let identity_lock_line = format!(
                            "identity · {} · version {}",
                            if identity_locked { "Locked to approved values" } else { "Open for reviewed changes" },
                            identity_lock_version
                        );
                        let visual_lock_line = format!(
                            "visual · {} · version {}",
                            if visual_locked { "Locked to approved values" } else { "Open for reviewed changes" },
                            visual_lock_version
                        );
                        let identity_lock_label = if identity_locked {
                            "Unlock identity category"
                        } else {
                            "Lock identity category"
                        };
                        let visual_lock_label = if visual_locked {
                            "Unlock visual category"
                        } else {
                            "Lock visual category"
                        };
                        let lock_receipt_line = lock_receipt_now.as_ref().map(|change| {
                            format!(
                                "Category {} {} — version {}.",
                                change.category.as_str(),
                                if change.locked { "locked" } else { "unlocked" },
                                change.version
                            )
                        });
                        rsx! {
                            {brand_workspace_view(page)}
                            div { class: "ad-actions",
                                h2 { class: "ad-h2", "New Brand draft" }
                                label { class: "ad-label", for: "ad-brand-short-name", "Short name" }
                                input {
                                    id: "ad-brand-short-name",
                                    class: "ad-input",
                                    value: "{short_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = short_name;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-brand-tagline", "Tagline" }
                                input {
                                    id: "ad-brand-tagline",
                                    class: "ad-input",
                                    value: "{tagline_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = tagline;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-brand-accent", "Accent color" }
                                input {
                                    id: "ad-brand-accent",
                                    class: "ad-input",
                                    value: "{accent_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = accent;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-brand-logo", "Approved logo" }
                                select {
                                    id: "ad-brand-logo",
                                    class: "ad-input",
                                    disabled: busy,
                                    onchange: move |event| {
                                        let mut value = logo;
                                        value.set(event.value());
                                    },
                                    option { value: "", "Use name without a logo" }
                                    for item in &page.media {
                                        option {
                                            value: "{item.id}",
                                            selected: logo_now == item.id,
                                            "{item.name.clone().unwrap_or_else(|| item.id.clone())}"
                                        }
                                    }
                                }
                                label { class: "ad-label", for: "ad-brand-save-reason", "Reason" }
                                input {
                                    id: "ad-brand-save-reason",
                                    class: "ad-input",
                                    value: "{save_reason_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = save_reason;
                                        value.set(event.value());
                                    },
                                }
                                if let Some(note) = &save_note {
                                    p { class: "ad-muted", "{note}" }
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn",
                                        disabled: busy || !save_ready || save_note.is_some(),
                                        onclick: on_save,
                                        "Save draft"
                                    }
                                }
                                if busy {
                                    p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                }
                                if let Some(error) = &failed_save_now {
                                    {write_fail(error, refresh)}
                                }
                                if let Some(change) = &save_receipt_now {
                                    p { class: "ad-muted", role: "status",
                                        "Brand draft {change.id} saved as {change.status} — version {change.version}."
                                    }
                                }
                            }
                            div { class: "ad-actions",
                                h2 { class: "ad-h2", "Category protection" }
                                label { class: "ad-label", for: "ad-brand-lock-reason", "Owner reason" }
                                input {
                                    id: "ad-brand-lock-reason",
                                    class: "ad-input",
                                    value: "{lock_reason_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = lock_reason;
                                        value.set(event.value());
                                    },
                                }
                                if let Some(note) = &lock_note {
                                    p { class: "ad-muted", "{note}" }
                                }
                                p { class: "ad-muted", "{identity_lock_line}" }
                                p { class: "ad-muted", "{visual_lock_line}" }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: busy || !lock_ready || lock_note.is_some(),
                                        onclick: on_identity_lock,
                                        "{identity_lock_label}"
                                    }
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: busy || !lock_ready || lock_note.is_some(),
                                        onclick: on_visual_lock,
                                        "{visual_lock_label}"
                                    }
                                }
                                if let Some(error) = &failed_lock_now {
                                    {write_fail(error, refresh.clone())}
                                }
                                if let Some(line) = &lock_receipt_line {
                                    p { class: "ad-muted", role: "status", "{line}" }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[derive(Clone)]
struct BrandEditDraft {
    id: String,
    expected_version: i64,
    expected_published_version: i64,
    identity: BrandIdentity,
    reason: String,
    key: String,
}

#[derive(Clone)]
struct BrandDecisionDraft {
    publish: bool,
    id: String,
    expected_version: i64,
    expected_published_version: i64,
    reason: String,
    key: String,
}

#[allow(non_snake_case)]
pub fn BrandDraftRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let page = p.get_brand_workspace().await?;
            let row = page.drafts.iter().find(|row| row.id == want).cloned();
            Ok((row, page))
        }
    });
    let short_name = use_signal(String::new);
    let tagline = use_signal(String::new);
    let accent = use_signal(String::new);
    let logo = use_signal(String::new);
    let edit_reason = use_signal(String::new);
    let decision_reason = use_signal(String::new);
    let seeded = use_signal(|| false);
    let mut edit_draft = use_signal(|| None::<BrandEditDraft>);
    let mut decision_draft = use_signal(|| None::<BrandDecisionDraft>);
    let mut edit_receipt = use_signal(|| None::<BrandChange>);
    let mut decision_receipt = use_signal(|| None::<BrandChange>);
    let mut failed_edit = use_signal(|| None::<AdminError>);
    let mut failed_decision = use_signal(|| None::<AdminError>);
    let mut applied_edit = use_signal(|| None::<String>);
    let mut applied_decision = use_signal(|| None::<String>);
    use_effect(move || {
        let mut short_name = short_name;
        let mut tagline = tagline;
        let mut accent = accent;
        let mut logo = logo;
        let mut seeded = seeded;
        if *seeded.read() {
            return;
        }
        let got = record.read();
        if let Some(Ok((Some(row), _))) = (*got).as_ref() {
            short_name.set(row.identity.short_name.clone());
            tagline.set(row.identity.tagline.clone());
            accent.set(row.identity.accent_color.clone());
            logo.set(row.identity.logo_publication_id.clone().unwrap_or_default());
            seeded.set(true);
        }
    });
    let second = port.clone();
    let edit_write = use_resource(move || {
        let p = second.clone();
        async move {
            let current = edit_draft.read().clone();
            match current {
                Some(want) => {
                    p.save_brand_draft(
                        Some(&want.id),
                        Some(want.expected_version),
                        want.expected_published_version,
                        &want.identity,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut edit_draft = edit_draft;
        let mut edit_receipt = edit_receipt;
        let mut failed_edit = failed_edit;
        let mut applied_edit = applied_edit;
        if edit_draft.read().is_none() {
            return;
        }
        let done = {
            let got = edit_write.read();
            match (*got).as_ref() {
                None => None,
                Some(Ok(change)) => Some(Ok(change.clone())),
                Some(Err(error)) => Some(Err(error.clone())),
            }
        };
        let Some(done) = done else {
            return;
        };
        match done {
            Ok(Some(change)) => {
                let fingerprint = format!("{}:{}:{}", change.id, change.status, change.version);
                if applied_edit.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                applied_edit.set(Some(fingerprint));
                edit_receipt.set(Some(change));
                failed_edit.set(None);
                edit_draft.set(None);
                let mut r = record;
                r.restart();
            }
            Ok(None) => {}
            Err(error) => {
                failed_edit.set(Some(error));
                edit_draft.set(None);
            }
        }
    });
    let third = port.clone();
    let decision_write = use_resource(move || {
        let p = third.clone();
        async move {
            let current = decision_draft.read().clone();
            match current {
                Some(want) => {
                    if want.publish {
                        p.publish_brand_draft(
                            &want.id,
                            want.expected_version,
                            want.expected_published_version,
                            &want.reason,
                            &want.key,
                        )
                        .await
                        .map(Some)
                    } else {
                        p.cancel_brand_draft(
                            &want.id,
                            want.expected_version,
                            &want.reason,
                            &want.key,
                        )
                        .await
                        .map(Some)
                    }
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut decision_draft = decision_draft;
        let mut decision_receipt = decision_receipt;
        let mut failed_decision = failed_decision;
        let mut applied_decision = applied_decision;
        if decision_draft.read().is_none() {
            return;
        }
        let done = {
            let got = decision_write.read();
            match (*got).as_ref() {
                None => None,
                Some(Ok(change)) => Some(Ok(change.clone())),
                Some(Err(error)) => Some(Err(error.clone())),
            }
        };
        let Some(done) = done else {
            return;
        };
        match done {
            Ok(Some(change)) => {
                let fingerprint = format!("{}:{}:{}", change.id, change.status, change.version);
                if applied_decision.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                applied_decision.set(Some(fingerprint));
                decision_receipt.set(Some(change));
                failed_decision.set(None);
                decision_draft.set(None);
                let mut r = record;
                r.restart();
            }
            Ok(None) => {}
            Err(error) => {
                failed_decision.set(Some(error));
                decision_draft.set(None);
            }
        }
    });
    let on_edit = {
        let mut edit_draft = edit_draft;
        let mut edit_receipt = edit_receipt;
        let mut failed_edit = failed_edit;
        let decision_draft = decision_draft;
        let record = record;
        Callback::new(move |_: MouseEvent| {
            let mut edit_draft = edit_draft;
            let mut edit_receipt = edit_receipt;
            let mut failed_edit = failed_edit;
            if edit_draft.read().is_some() || decision_draft.read().is_some() {
                return;
            }
            let short_now = short_name.read().clone();
            let tagline_now = tagline.read().clone();
            let accent_now = accent.read().clone();
            let logo_now = logo.read().clone();
            let reason_now = edit_reason.read().clone();
            if !brand_identity_ready(&short_now, &tagline_now, &accent_now, &logo_now)
                || !brand_reason_ready(&reason_now)
            {
                return;
            }
            let held = {
                let got = record.read();
                match (*got).as_ref() {
                    Some(Ok((Some(row), page))) if page.can_manage => {
                        Some((row.clone(), page.published_version()))
                    }
                    _ => None,
                }
            };
            let Some((row, expected_published)) = held else {
                return;
            };
            let logo_trimmed = logo_now.trim();
            let identity = BrandIdentity {
                short_name: short_now.trim().to_owned(),
                tagline: tagline_now.trim().to_owned(),
                accent_color: accent_now.trim().to_ascii_lowercase(),
                logo_publication_id: if logo_trimmed.is_empty() {
                    None
                } else {
                    Some(logo_trimmed.to_owned())
                },
            };
            let key = brand_save_key(&row.id, row.version, expected_published, &identity, &reason_now);
            edit_receipt.set(None);
            failed_edit.set(None);
            edit_draft.set(Some(BrandEditDraft {
                id: row.id.clone(),
                expected_version: row.version,
                expected_published_version: expected_published,
                identity,
                reason: reason_now.trim().to_owned(),
                key,
            }));
        })
    };
    let submit_decision = |publish: bool| {
        let mut decision_draft = decision_draft;
        let mut decision_receipt = decision_receipt;
        let mut failed_decision = failed_decision;
        let edit_draft = edit_draft;
        let decision_reason = decision_reason;
        let record = record;
        Callback::new(move |_: MouseEvent| {
            let mut decision_draft = decision_draft;
            let mut decision_receipt = decision_receipt;
            let mut failed_decision = failed_decision;
            if edit_draft.read().is_some() || decision_draft.read().is_some() {
                return;
            }
            let reason_now = decision_reason.read().clone();
            if !brand_reason_ready(&reason_now) {
                return;
            }
            let held = {
                let got = record.read();
                match (*got).as_ref() {
                    Some(Ok((Some(row), page))) => Some((row.clone(), page.clone())),
                    _ => None,
                }
            };
            let Some((row, page)) = held else {
                return;
            };
            let note = if publish {
                brand_publish_note(page.can_manage, &page.actor_id, &row)
            } else {
                brand_cancel_note(page.can_manage, &row)
            };
            if note.is_some() {
                return;
            }
            let expected_published = page.published_version();
            let key = if publish {
                brand_publish_key(&row.id, row.version, expected_published, &reason_now)
            } else {
                brand_cancel_key(&row.id, row.version, &reason_now)
            };
            decision_receipt.set(None);
            failed_decision.set(None);
            decision_draft.set(Some(BrandDecisionDraft {
                publish,
                id: row.id.clone(),
                expected_version: row.version,
                expected_published_version: expected_published,
                reason: reason_now.trim().to_owned(),
                key,
            }));
        })
    };
    let on_publish = submit_decision(true);
    let on_cancel = submit_decision(false);
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh = {
        let failed_edit = failed_edit;
        let failed_decision = failed_decision;
        Callback::new(move |_: ()| {
            let mut failed_edit = failed_edit;
            failed_edit.set(None);
            let mut failed_decision = failed_decision;
            failed_decision.set(None);
            let mut r = record;
            r.restart();
        })
    };
    let short_now = short_name.read().clone();
    let tagline_now = tagline.read().clone();
    let accent_now = accent.read().clone();
    let logo_now = logo.read().clone();
    let edit_reason_now = edit_reason.read().clone();
    let decision_reason_now = decision_reason.read().clone();
    let busy = edit_draft.read().is_some() || decision_draft.read().is_some();
    let edit_receipt_now = edit_receipt.read().clone();
    let decision_receipt_now = decision_receipt.read().clone();
    let failed_edit_now = failed_edit.read().clone();
    let failed_decision_now = failed_decision.read().clone();
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Brand draft", &holding_slug)}
            section { class: "ad-card", aria_label: "Brand draft record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready((Some(row), page)) => {
                        let edit_ready = brand_identity_ready(&short_now, &tagline_now, &accent_now, &logo_now)
                            && brand_reason_ready(&edit_reason_now);
                        let decision_ready = brand_reason_ready(&decision_reason_now);
                        let edit_note = brand_save_note(page.can_manage);
                        let publish_note = brand_publish_note(page.can_manage, &page.actor_id, row);
                        let cancel_note = brand_cancel_note(page.can_manage, row);
                        rsx! {
                            {brand_draft_view(row)}
                            div { class: "ad-actions",
                                h2 { class: "ad-h2", "Save reviewed changes" }
                                label { class: "ad-label", for: "ad-brand-draft-short-name", "Short name" }
                                input {
                                    id: "ad-brand-draft-short-name",
                                    class: "ad-input",
                                    value: "{short_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = short_name;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-brand-draft-tagline", "Tagline" }
                                input {
                                    id: "ad-brand-draft-tagline",
                                    class: "ad-input",
                                    value: "{tagline_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = tagline;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-brand-draft-accent", "Accent color" }
                                input {
                                    id: "ad-brand-draft-accent",
                                    class: "ad-input",
                                    value: "{accent_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = accent;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-brand-draft-logo", "Approved logo" }
                                select {
                                    id: "ad-brand-draft-logo",
                                    class: "ad-input",
                                    disabled: busy,
                                    onchange: move |event| {
                                        let mut value = logo;
                                        value.set(event.value());
                                    },
                                    option { value: "", "Use name without a logo" }
                                    for item in &page.media {
                                        option {
                                            value: "{item.id}",
                                            selected: logo_now == item.id,
                                            "{item.name.clone().unwrap_or_else(|| item.id.clone())}"
                                        }
                                    }
                                }
                                label { class: "ad-label", for: "ad-brand-edit-reason", "Reason" }
                                input {
                                    id: "ad-brand-edit-reason",
                                    class: "ad-input",
                                    value: "{edit_reason_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = edit_reason;
                                        value.set(event.value());
                                    },
                                }
                                if let Some(note) = &edit_note {
                                    p { class: "ad-muted", "{note}" }
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn",
                                        disabled: busy || !edit_ready || edit_note.is_some(),
                                        onclick: on_edit,
                                        "Save reviewed changes"
                                    }
                                }
                                if busy {
                                    p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                }
                                if let Some(error) = &failed_edit_now {
                                    {write_fail(error, refresh)}
                                }
                                if let Some(change) = &edit_receipt_now {
                                    p { class: "ad-muted", role: "status",
                                        "Brand draft {change.id} saved as {change.status} — version {change.version}."
                                    }
                                }
                            }
                            div { class: "ad-actions",
                                h2 { class: "ad-h2", "Draft decision" }
                                label { class: "ad-label", for: "ad-brand-decision-reason", "Review reason" }
                                input {
                                    id: "ad-brand-decision-reason",
                                    class: "ad-input",
                                    value: "{decision_reason_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = decision_reason;
                                        value.set(event.value());
                                    },
                                }
                                if let Some(note) = &publish_note {
                                    p { class: "ad-muted", "{note}" }
                                }
                                if let Some(note) = &cancel_note {
                                    if publish_note.as_deref() != Some(note.as_str()) {
                                        p { class: "ad-muted", "{note}" }
                                    }
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn",
                                        disabled: busy || !decision_ready || publish_note.is_some(),
                                        onclick: on_publish,
                                        "Publish identity"
                                    }
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: busy || !decision_ready || cancel_note.is_some(),
                                        onclick: on_cancel,
                                        "Cancel draft"
                                    }
                                }
                                if let Some(error) = &failed_decision_now {
                                    {write_fail(error, refresh.clone())}
                                }
                                if let Some(change) = &decision_receipt_now {
                                    if change.status == "published" {
                                        p { class: "ad-muted", role: "status",
                                            "Brand identity published as {change.published_id.as_deref().unwrap_or(\"\")} — revision {change.revision.unwrap_or_default()}, published version {change.published_version.unwrap_or_default()}."
                                        }
                                    } else {
                                        p { class: "ad-muted", role: "status",
                                            "Brand draft cancelled — version {change.version}."
                                        }
                                    }
                                }
                            }
                        }
                    },
                    View::Ready((None, _)) => not_found("Brand draft not found"),
                }
            }
        }
    }
}

#[derive(Clone)]
struct BrandRollbackDraft {
    published_id: String,
    expected_published_version: i64,
    reason: String,
    key: String,
}

#[allow(non_snake_case)]
pub fn BrandVersionRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let page = p.get_brand_workspace().await?;
            let row = page.versions.iter().find(|row| row.id == want).cloned();
            Ok((row, page))
        }
    });
    let reason = use_signal(String::new);
    let mut draft = use_signal(|| None::<BrandRollbackDraft>);
    let mut receipt = use_signal(|| None::<BrandRollbackChange>);
    let mut failed = use_signal(|| None::<AdminError>);
    let mut applied = use_signal(|| None::<String>);
    let second = port.clone();
    let write = use_resource(move || {
        let p = second.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => {
                    p.rollback_brand_version(
                        &want.published_id,
                        want.expected_published_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut draft = draft;
        let mut receipt = receipt;
        let mut failed = failed;
        let mut applied = applied;
        if draft.read().is_none() {
            return;
        }
        let done = {
            let got = write.read();
            match (*got).as_ref() {
                None => None,
                Some(Ok(change)) => Some(Ok(change.clone())),
                Some(Err(error)) => Some(Err(error.clone())),
            }
        };
        let Some(done) = done else {
            return;
        };
        match done {
            Ok(Some(change)) => {
                let fingerprint = format!(
                    "{}:{}:{}",
                    change.id,
                    change.revision,
                    change.published_version
                );
                if applied.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                applied.set(Some(fingerprint));
                receipt.set(Some(change));
                failed.set(None);
                draft.set(None);
                let mut r = record;
                r.restart();
            }
            Ok(None) => {}
            Err(error) => {
                failed.set(Some(error));
                draft.set(None);
            }
        }
    });
    let on_rollback = {
        let mut draft = draft;
        let mut receipt = receipt;
        let mut failed = failed;
        let reason = reason;
        let record = record;
        Callback::new(move |_: MouseEvent| {
            let mut draft = draft;
            let mut receipt = receipt;
            let mut failed = failed;
            let reason = reason;
            if draft.read().is_some() {
                return;
            }
            let reason_now = reason.read().clone();
            if !brand_reason_ready(&reason_now) {
                return;
            }
            let held = {
                let got = record.read();
                match (*got).as_ref() {
                    Some(Ok((Some(row), page))) => Some((row.clone(), page.clone())),
                    _ => None,
                }
            };
            let Some((row, page)) = held else {
                return;
            };
            let active_id = page.active.as_ref().map(|active| active.id.clone());
            if brand_rollback_note(page.can_manage, active_id.as_deref(), &row.id).is_some() {
                return;
            }
            let expected_published = page.published_version();
            let key = brand_rollback_key(&row.id, expected_published, &reason_now);
            receipt.set(None);
            failed.set(None);
            draft.set(Some(BrandRollbackDraft {
                published_id: row.id.clone(),
                expected_published_version: expected_published,
                reason: reason_now.trim().to_owned(),
                key,
            }));
        })
    };
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh = {
        let failed = failed;
        Callback::new(move |_: ()| {
            let mut failed = failed;
            failed.set(None);
            let mut r = record;
            r.restart();
        })
    };
    let reason_now = reason.read().clone();
    let busy = draft.read().is_some();
    let receipt_now = receipt.read().clone();
    let failed_now = failed.read().clone();
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Brand version", &holding_slug)}
            section { class: "ad-card", aria_label: "Brand version record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready((Some(row), page)) => {
                        let ready = brand_reason_ready(&reason_now);
                        let active_id = page.active.as_ref().map(|active| active.id.as_str());
                        let note = brand_rollback_note(page.can_manage, active_id, &row.id);
                        rsx! {
                            {brand_version_view(row)}
                            div { class: "ad-actions",
                                label { class: "ad-label", for: "ad-brand-rollback-reason", "Rollback reason" }
                                input {
                                    id: "ad-brand-rollback-reason",
                                    class: "ad-input",
                                    value: "{reason_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = reason;
                                        value.set(event.value());
                                    },
                                }
                                if let Some(note) = &note {
                                    p { class: "ad-muted", "{note}" }
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: busy || !ready || note.is_some(),
                                        onclick: on_rollback,
                                        "Restore this published version"
                                    }
                                }
                                if busy {
                                    p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                }
                                if let Some(error) = &failed_now {
                                    {write_fail(error, refresh)}
                                }
                                if let Some(change) = &receipt_now {
                                    p { class: "ad-muted", role: "status",
                                        "Brand identity restored to revision {change.revision} — published version {change.published_version}."
                                    }
                                }
                            }
                        }
                    },
                    View::Ready((None, _)) => not_found("Brand version not found"),
                }
            }
        }
    }
}

#[derive(Clone)]
struct BillingRecordDraft {
    draft: BillingCostDraft,
    expected_version: i64,
    reason: String,
    key: String,
}

#[derive(Clone)]
struct BillingCompleteDraft {
    period_id: String,
    complete: bool,
    expected_version: i64,
    reason: String,
    key: String,
}

#[derive(Clone)]
struct BillingDeleteDraft {
    cost_id: String,
    expected_version: i64,
    reason: String,
    key: String,
}

#[allow(non_snake_case)]
pub fn BillingWorkspaceScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move { p.get_billing_workspace().await }
    });
    let period_id = use_signal(String::new);
    let complete_period = use_signal(String::new);
    let complete_value = use_signal(|| "true".to_owned());
    let category = use_signal(|| "hosting".to_owned());
    let amount_text = use_signal(String::new);
    let start_text = use_signal(String::new);
    let end_text = use_signal(String::new);
    let simulated = use_signal(|| false);
    let evidence_text = use_signal(String::new);
    let original_text = use_signal(String::new);
    let note_text = use_signal(String::new);
    let record_reason = use_signal(String::new);
    let complete_reason = use_signal(String::new);
    let seeded = use_signal(|| false);
    let mut record_draft = use_signal(|| None::<BillingRecordDraft>);
    let mut complete_draft = use_signal(|| None::<BillingCompleteDraft>);
    let mut record_receipt = use_signal(|| None::<BillingChange>);
    let mut complete_receipt = use_signal(|| None::<BillingChange>);
    let mut failed_record = use_signal(|| None::<AdminError>);
    let mut failed_complete = use_signal(|| None::<AdminError>);
    let mut applied_record = use_signal(|| None::<String>);
    let mut applied_complete = use_signal(|| None::<String>);
    use_effect(move || {
        let mut period_id = period_id;
        let mut complete_period = complete_period;
        let mut seeded = seeded;
        if *seeded.read() {
            return;
        }
        let got = workspace.read();
        if let Some(Ok(page)) = (*got).as_ref() {
            if let Some(first_period) = page.periods.first() {
                period_id.set(first_period.id.clone());
                complete_period.set(first_period.id.clone());
            }
            seeded.set(true);
        }
    });
    let second = port.clone();
    let record_write = use_resource(move || {
        let p = second.clone();
        async move {
            let current = record_draft.read().clone();
            match current {
                Some(want) => {
                    p.record_billing_cost(&want.draft, want.expected_version, &want.reason, &want.key)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut record_draft = record_draft;
        let mut record_receipt = record_receipt;
        let mut failed_record = failed_record;
        let mut applied_record = applied_record;
        let Some(key) = record_draft.read().as_ref().map(|want| want.key.clone()) else {
            return;
        };
        let done = {
            let got = record_write.read();
            match (*got).as_ref() {
                None => None,
                Some(Ok(change)) => Some(Ok(change.clone())),
                Some(Err(error)) => Some(Err(error.clone())),
            }
        };
        let Some(done) = done else {
            return;
        };
        match done {
            Ok(Some(change)) => {
                if applied_record.read().as_deref() == Some(key.as_str()) {
                    return;
                }
                applied_record.set(Some(key));
                record_receipt.set(Some(change));
                failed_record.set(None);
                record_draft.set(None);
                let mut w = workspace;
                w.restart();
            }
            Ok(None) => {}
            Err(error) => {
                failed_record.set(Some(error));
                record_draft.set(None);
            }
        }
    });

    let third = port.clone();
    let complete_write = use_resource(move || {
        let p = third.clone();
        async move {
            let current = complete_draft.read().clone();
            match current {
                Some(want) => {
                    p.complete_billing_costs(
                        &want.period_id,
                        want.complete,
                        want.expected_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut complete_draft = complete_draft;
        let mut complete_receipt = complete_receipt;
        let mut failed_complete = failed_complete;
        let mut applied_complete = applied_complete;
        let Some(key) = complete_draft.read().as_ref().map(|want| want.key.clone()) else {
            return;
        };
        let done = {
            let got = complete_write.read();
            match (*got).as_ref() {
                None => None,
                Some(Ok(change)) => Some(Ok(change.clone())),
                Some(Err(error)) => Some(Err(error.clone())),
            }
        };
        let Some(done) = done else {
            return;
        };
        match done {
            Ok(Some(change)) => {
                if applied_complete.read().as_deref() == Some(key.as_str()) {
                    return;
                }
                applied_complete.set(Some(key));
                complete_receipt.set(Some(change));
                failed_complete.set(None);
                complete_draft.set(None);
                let mut w = workspace;
                w.restart();
            }
            Ok(None) => {}
            Err(error) => {
                failed_complete.set(Some(error));
                complete_draft.set(None);
            }
        }
    });
    let on_record = {
        let mut record_draft = record_draft;
        let mut record_receipt = record_receipt;
        let mut failed_record = failed_record;
        let complete_draft = complete_draft;
        let workspace = workspace;
        Callback::new(move |_: MouseEvent| {
            let mut record_draft = record_draft;
            let mut record_receipt = record_receipt;
            let mut failed_record = failed_record;
            if record_draft.read().is_some() || complete_draft.read().is_some() {
                return;
            }
            let period_now = period_id.read().clone();
            let category_now = category.read().clone();
            let amount_now = amount_text.read().trim().parse::<i64>().ok();
            let start_now = start_text.read().trim().parse::<i64>().ok();
            let end_now = end_text.read().trim().parse::<i64>().ok();
            let simulated_now = *simulated.read();
            let evidence_now = evidence_text.read().clone();
            let original_now = original_text.read().clone();
            let note_now = note_text.read().clone();
            let reason_now = record_reason.read().clone();
            let Some(amount) = amount_now else { return };
            let Some(service_start) = start_now else { return };
            let Some(service_end) = end_now else { return };
            if !billing_record_ready(&category_now, amount, simulated_now, &evidence_now, &original_now, &note_now)
                || !billing_reason_ready(&reason_now)
            {
                return;
            }
            let held = {
                let got = workspace.read();
                match (*got).as_ref() {
                    Some(Ok(page)) => Some(page.clone()),
                    _ => None,
                }
            };
            let Some(page) = held else { return };
            let period = page.periods.iter().find(|row| row.id == period_now).cloned();
            let has_period = period.is_some();
            if billing_record_note(page.can_manage, page.account.is_some(), has_period).is_some() {
                return;
            }
            let Some(period) = period else { return };
            if !billing_period_ready(&period, service_start, service_end) {
                return;
            }
            let Some(expected_version) = page.account_version() else {
                return;
            };
            let evidence_trimmed = evidence_now.trim();
            let original_trimmed = original_now.trim();
            let draft = BillingCostDraft {
                period_id: period_now.clone(),
                cost_id: None,
                category: category_now,
                amount_satang: amount,
                service_start,
                service_end,
                note: note_now.trim().to_owned(),
                simulated: simulated_now,
                evidence_id: if evidence_trimmed.is_empty() {
                    None
                } else {
                    Some(evidence_trimmed.to_owned())
                },
                original_invoice_id: if original_trimmed.is_empty() {
                    None
                } else {
                    Some(original_trimmed.to_owned())
                },
            };
            let key = billing_record_key(&draft, expected_version, &reason_now);
            record_receipt.set(None);
            failed_record.set(None);
            record_draft.set(Some(BillingRecordDraft {
                draft,
                expected_version,
                reason: reason_now.trim().to_owned(),
                key,
            }));
        })
    };
    let on_complete = {
        let mut complete_draft = complete_draft;
        let mut complete_receipt = complete_receipt;
        let mut failed_complete = failed_complete;
        let record_draft = record_draft;
        let workspace = workspace;
        Callback::new(move |_: MouseEvent| {
            let mut complete_draft = complete_draft;
            let mut complete_receipt = complete_receipt;
            let mut failed_complete = failed_complete;
            if record_draft.read().is_some() || complete_draft.read().is_some() {
                return;
            }
            let period_now = complete_period.read().clone();
            let complete_now = match complete_value.read().as_str() {
                "true" => true,
                "false" => false,
                _ => return,
            };
            let reason_now = complete_reason.read().clone();
            if !billing_reason_ready(&reason_now) {
                return;
            }
            let held = {
                let got = workspace.read();
                match (*got).as_ref() {
                    Some(Ok(page)) => Some(page.clone()),
                    _ => None,
                }
            };
            let Some(page) = held else { return };
            let Some(period) = page.periods.iter().find(|row| row.id == period_now).cloned() else {
                return;
            };
            if billing_complete_note(page.can_manage, &period, complete_now).is_some() {
                return;
            }
            let Some(expected_version) = page.account_version() else {
                return;
            };
            let key = billing_complete_key(&period_now, complete_now, expected_version, &reason_now);
            complete_receipt.set(None);
            failed_complete.set(None);
            complete_draft.set(Some(BillingCompleteDraft {
                period_id: period_now,
                complete: complete_now,
                expected_version,
                reason: reason_now.trim().to_owned(),
                key,
            }));
        })
    };

    let got = workspace.read();
    let retry = Callback::new(move |_: ()| {
        let mut w = workspace;
        w.restart();
    });
    let refresh = {
        let failed_record = failed_record;
        let failed_complete = failed_complete;
        Callback::new(move |_: ()| {
            let mut failed_record = failed_record;
            failed_record.set(None);
            let mut failed_complete = failed_complete;
            failed_complete.set(None);
            let mut w = workspace;
            w.restart();
        })
    };
    let period_now = period_id.read().clone();
    let complete_period_now = complete_period.read().clone();
    let complete_value_now = complete_value.read().clone();
    let category_now = category.read().clone();
    let amount_now = amount_text.read().clone();
    let start_now = start_text.read().clone();
    let end_now = end_text.read().clone();
    let simulated_now = *simulated.read();
    let evidence_now = evidence_text.read().clone();
    let original_now = original_text.read().clone();
    let note_now = note_text.read().clone();
    let record_reason_now = record_reason.read().clone();
    let complete_reason_now = complete_reason.read().clone();
    let busy = record_draft.read().is_some() || complete_draft.read().is_some();
    let record_receipt_now = record_receipt.read().clone();
    let complete_receipt_now = complete_receipt.read().clone();
    let failed_record_now = failed_record.read().clone();
    let failed_complete_now = failed_complete.read().clone();
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Billing", &holding_slug)}
            section { class: "ad-card", aria_label: "Billing workspace",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(page) => {
                        let amount_parsed = amount_now.trim().parse::<i64>().ok();
                        let start_parsed = start_now.trim().parse::<i64>().ok();
                        let end_parsed = end_now.trim().parse::<i64>().ok();
                        let selected_period = page.periods.iter().find(|row| row.id == period_now);
                        let record_ready = amount_parsed.is_some_and(|amount| {
                            billing_record_ready(&category_now, amount, simulated_now, &evidence_now, &original_now, &note_now)
                        }) && start_parsed.is_some()
                            && end_parsed.is_some()
                            && selected_period.is_some_and(|period| {
                                billing_period_ready(period, start_parsed.unwrap_or(0), end_parsed.unwrap_or(0))
                            })
                            && billing_reason_ready(&record_reason_now);
                        let record_note = billing_record_note(
                            page.can_manage,
                            page.account.is_some(),
                            selected_period.is_some(),
                        );
                        let complete_period_row = page.periods.iter().find(|row| row.id == complete_period_now);
                        let complete_now = complete_value_now == "true";
                        let complete_ready = matches!(complete_value_now.as_str(), "true" | "false")
                            && billing_reason_ready(&complete_reason_now);
                        let complete_note = complete_period_row.and_then(|period| {
                            billing_complete_note(page.can_manage, period, complete_now)
                        });
                        rsx! {
                            {billing_workspace_view(page)}
                            div { class: "ad-actions",
                                h2 { class: "ad-h2", "Record cost" }
                                label { class: "ad-label", for: "ad-billing-period", "Period" }
                                select {
                                    id: "ad-billing-period",
                                    class: "ad-input",
                                    disabled: busy,
                                    onchange: move |event| {
                                        let mut value = period_id;
                                        value.set(event.value());
                                    },
                                    for period in &page.periods {
                                        option {
                                            value: "{period.id}",
                                            selected: period_now == period.id,
                                            "{period.month} · {period.id}"
                                        }
                                    }
                                }
                                label { class: "ad-label", for: "ad-billing-category", "Category" }
                                select {
                                    id: "ad-billing-category",
                                    class: "ad-input",
                                    disabled: busy,
                                    onchange: move |event| {
                                        let mut value = category;
                                        value.set(event.value());
                                    },
                                    option { value: "hosting", selected: category_now == "hosting", "Hosting" }
                                    option { value: "storage", selected: category_now == "storage", "Storage" }
                                    option { value: "provider_ai", selected: category_now == "provider_ai", "Provider AI" }
                                    option { value: "adjustment", selected: category_now == "adjustment", "Adjustment" }
                                }
                                label { class: "ad-label", for: "ad-billing-amount", "Amount (satang)" }
                                input {
                                    id: "ad-billing-amount",
                                    class: "ad-input",
                                    value: "{amount_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = amount_text;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-billing-start", "Service start (ms)" }
                                input {
                                    id: "ad-billing-start",
                                    class: "ad-input",
                                    value: "{start_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = start_text;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-billing-end", "Service end (ms)" }
                                input {
                                    id: "ad-billing-end",
                                    class: "ad-input",
                                    value: "{end_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = end_text;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-billing-simulated", "Simulated fixture" }
                                input {
                                    id: "ad-billing-simulated",
                                    r#type: "checkbox",
                                    checked: simulated_now,
                                    disabled: busy,
                                    onchange: move |event| {
                                        let mut value = simulated;
                                        value.set(event.checked());
                                    },
                                }
                                label { class: "ad-label", for: "ad-billing-evidence", "Evidence ID" }
                                input {
                                    id: "ad-billing-evidence",
                                    class: "ad-input",
                                    value: "{evidence_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = evidence_text;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-billing-original", "Original invoice" }
                                select {
                                    id: "ad-billing-original",
                                    class: "ad-input",
                                    disabled: busy,
                                    onchange: move |event| {
                                        let mut value = original_text;
                                        value.set(event.value());
                                    },
                                    option { value: "", selected: original_now.is_empty(), "None" }
                                    for invoice in page.invoices.iter().filter(|row| row.period_id == period_now) {
                                        option {
                                            value: "{invoice.id}",
                                            selected: original_now == invoice.id,
                                            "{invoice.kind} · {invoice.id}"
                                        }
                                    }
                                }
                                label { class: "ad-label", for: "ad-billing-note", "Note" }
                                input {
                                    id: "ad-billing-note",
                                    class: "ad-input",
                                    value: "{note_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = note_text;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-billing-record-reason", "Reason" }
                                input {
                                    id: "ad-billing-record-reason",
                                    class: "ad-input",
                                    value: "{record_reason_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = record_reason;
                                        value.set(event.value());
                                    },
                                }
                                if let Some(note) = &record_note {
                                    p { class: "ad-muted", "{note}" }
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn",
                                        disabled: busy || !record_ready || record_note.is_some(),
                                        onclick: on_record,
                                        "Record cost"
                                    }
                                }
                                if busy {
                                    p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                }
                                if let Some(error) = &failed_record_now {
                                    {write_fail(error, refresh.clone())}
                                }
                                if record_receipt_now.is_some() {
                                    p { class: "ad-muted", role: "status", "Billing cost recorded." }
                                }
                            }
                            div { class: "ad-actions",
                                h2 { class: "ad-h2", "Cost review" }
                                label { class: "ad-label", for: "ad-billing-complete-period", "Period" }
                                select {
                                    id: "ad-billing-complete-period",
                                    class: "ad-input",
                                    disabled: busy,
                                    onchange: move |event| {
                                        let mut value = complete_period;
                                        value.set(event.value());
                                    },
                                    for period in &page.periods {
                                        option {
                                            value: "{period.id}",
                                            selected: complete_period_now == period.id,
                                            "{period.month} · {period.id}"
                                        }
                                    }
                                }
                                label { class: "ad-label", for: "ad-billing-complete-value", "Cost review" }
                                select {
                                    id: "ad-billing-complete-value",
                                    class: "ad-input",
                                    disabled: busy,
                                    onchange: move |event| {
                                        let mut value = complete_value;
                                        value.set(event.value());
                                    },
                                    option { value: "true", selected: complete_value_now == "true", "Mark complete" }
                                    option { value: "false", selected: complete_value_now == "false", "Reopen" }
                                }
                                label { class: "ad-label", for: "ad-billing-complete-reason", "Reason" }
                                input {
                                    id: "ad-billing-complete-reason",
                                    class: "ad-input",
                                    value: "{complete_reason_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = complete_reason;
                                        value.set(event.value());
                                    },
                                }
                                if let Some(note) = &complete_note {
                                    p { class: "ad-muted", "{note}" }
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: busy || !complete_ready || complete_note.is_some(),
                                        onclick: on_complete,
                                        "Save cost review"
                                    }
                                }
                                if let Some(error) = &failed_complete_now {
                                    {write_fail(error, refresh)}
                                }
                                if complete_receipt_now.is_some() {
                                    p { class: "ad-muted", role: "status", "Billing cost review updated." }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn BillingCostRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let page = p.get_billing_workspace().await?;
            let row = page.costs.iter().find(|row| row.id == want).cloned();
            Ok((row, page))
        }
    });
    let reason = use_signal(String::new);
    let mut draft = use_signal(|| None::<BillingDeleteDraft>);
    let mut receipt = use_signal(|| None::<BillingChange>);
    let mut failed = use_signal(|| None::<AdminError>);
    let mut applied = use_signal(|| None::<String>);
    let second = port.clone();
    let write = use_resource(move || {
        let p = second.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => {
                    p.delete_billing_cost(&want.cost_id, want.expected_version, &want.reason, &want.key)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut draft = draft;
        let mut receipt = receipt;
        let mut failed = failed;
        let mut applied = applied;
        let Some(key) = draft.read().as_ref().map(|want| want.key.clone()) else {
            return;
        };
        let done = {
            let got = write.read();
            match (*got).as_ref() {
                None => None,
                Some(Ok(change)) => Some(Ok(change.clone())),
                Some(Err(error)) => Some(Err(error.clone())),
            }
        };
        let Some(done) = done else {
            return;
        };
        match done {
            Ok(Some(change)) => {
                if applied.read().as_deref() == Some(key.as_str()) {
                    return;
                }
                applied.set(Some(key));
                receipt.set(Some(change));
                failed.set(None);
                draft.set(None);
                let mut r = record;
                r.restart();
            }
            Ok(None) => {}
            Err(error) => {
                failed.set(Some(error));
                draft.set(None);
            }
        }
    });
    let on_delete = {
        let mut draft = draft;
        let mut receipt = receipt;
        let mut failed = failed;
        let reason = reason;
        let record = record;
        Callback::new(move |_: MouseEvent| {
            let mut draft = draft;
            let mut receipt = receipt;
            let mut failed = failed;
            let reason = reason;
            if draft.read().is_some() {
                return;
            }
            let reason_now = reason.read().clone();
            if !billing_reason_ready(&reason_now) {
                return;
            }
            let held = {
                let got = record.read();
                match (*got).as_ref() {
                    Some(Ok((Some(row), page))) => Some((row.clone(), page.clone())),
                    _ => None,
                }
            };
            let Some((row, page)) = held else {
                return;
            };
            if billing_cost_note(page.can_manage, &row).is_some() {
                return;
            }
            let Some(expected_version) = page.account_version() else {
                return;
            };
            let key = billing_delete_key(&row.id, expected_version, &reason_now);
            receipt.set(None);
            failed.set(None);
            draft.set(Some(BillingDeleteDraft {
                cost_id: row.id.clone(),
                expected_version,
                reason: reason_now.trim().to_owned(),
                key,
            }));
        })
    };
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh = {
        let failed = failed;
        Callback::new(move |_: ()| {
            let mut failed = failed;
            failed.set(None);
            let mut r = record;
            r.restart();
        })
    };
    let reason_now = reason.read().clone();
    let busy = draft.read().is_some();
    let receipt_now = receipt.read().clone();
    let failed_now = failed.read().clone();
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Billing cost", &holding_slug)}
            section { class: "ad-card", aria_label: "Billing cost record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready((Some(row), page)) => {
                        let ready = billing_reason_ready(&reason_now);
                        let note = billing_cost_note(page.can_manage, row);
                        rsx! {
                            {billing_cost_view(row)}
                            div { class: "ad-actions",
                                label { class: "ad-label", for: "ad-billing-delete-reason", "Remove reason" }
                                input {
                                    id: "ad-billing-delete-reason",
                                    class: "ad-input",
                                    value: "{reason_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = reason;
                                        value.set(event.value());
                                    },
                                }
                                if let Some(note) = &note {
                                    p { class: "ad-muted", "{note}" }
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: busy || !ready || note.is_some(),
                                        onclick: on_delete,
                                        "Remove this cost"
                                    }
                                }
                                if busy {
                                    p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                }
                                if let Some(error) = &failed_now {
                                    {write_fail(error, refresh)}
                                }
                                if receipt_now.is_some() {
                                    p { class: "ad-muted", role: "status", "Billing cost removed." }
                                }
                            }
                        }
                    },
                    View::Ready((None, _)) => not_found("Billing cost not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn BillingStatementRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let page = p.get_billing_workspace().await?;
            Ok(page.invoices.iter().find(|row| row.id == want).cloned())
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Billing statement", &holding_slug)}
            section { class: "ad-card", aria_label: "Billing statement record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(row)) => rsx! {
                        {billing_statement_view(row)}
                    },
                    View::Ready(None) => not_found("Billing statement not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn EvidenceSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<RecordKind>,
    detail_id: Option<String>,
) -> Element {
    if let Some((kind, id)) = section_detail(detail_kind, detail_id.clone()) {
        return match kind {
            RecordKind::AgentInvocation => InvocationRecord(port, holding_slug, id),
            RecordKind::AgentSession => SessionRecord(port, holding_slug, id),
            _ => not_found_page("Agent evidence record not found", &holding_slug),
        };
    }
    if detail_kind.is_some() || detail_id.is_some() {
        return not_found_page("Agent evidence record not found", &holding_slug);
    }
    EvidenceWorkspaceScreen(port, holding_slug)
}

#[allow(non_snake_case)]
pub fn GovernanceSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<RecordKind>,
    detail_id: Option<String>,
) -> Element {
    if let Some((kind, id)) = section_detail(detail_kind, detail_id.clone()) {
        return match kind {
            RecordKind::AgentPool => PoolRecord(port, holding_slug, id),
            RecordKind::AgentAssignment => AssignmentRecord(port, holding_slug, id),
            RecordKind::AgentVersion => VersionRecord(port, holding_slug, id),
            _ => not_found_page("Agent record not found", &holding_slug),
        };
    }
    if detail_kind.is_some() || detail_id.is_some() {
        return not_found_page("Agent record not found", &holding_slug);
    }
    GovernanceWorkspaceScreen(port, holding_slug)
}

#[allow(non_snake_case)]
pub fn IamSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<RecordKind>,
    detail_id: Option<String>,
) -> Element {
    if let Some((kind, id)) = section_detail(detail_kind, detail_id.clone()) {
        return match kind {
            RecordKind::IamAssignment => IamAssignmentRecord(port, holding_slug, id),
            _ => not_found_page("IAM assignment not found", &holding_slug),
        };
    }
    if detail_kind.is_some() || detail_id.is_some() {
        return not_found_page("IAM assignment not found", &holding_slug);
    }
    IamWorkspaceScreen(port, holding_slug)
}

#[allow(non_snake_case)]
pub fn BrandSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<RecordKind>,
    detail_id: Option<String>,
) -> Element {
    if let Some((kind, id)) = section_detail(detail_kind, detail_id.clone()) {
        return match kind {
            RecordKind::BrandDraft => BrandDraftRecord(port, holding_slug, id),
            RecordKind::BrandVersion => BrandVersionRecord(port, holding_slug, id),
            _ => not_found_page("Brand record not found", &holding_slug),
        };
    }
    if detail_kind.is_some() || detail_id.is_some() {
        return not_found_page("Brand record not found", &holding_slug);
    }
    BrandWorkspaceScreen(port, holding_slug)
}

#[allow(non_snake_case)]
pub fn BillingSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<RecordKind>,
    detail_id: Option<String>,
) -> Element {
    if let Some((kind, id)) = section_detail(detail_kind, detail_id.clone()) {
        return match kind {
            RecordKind::BillingCost => BillingCostRecord(port, holding_slug, id),
            RecordKind::BillingStatement => BillingStatementRecord(port, holding_slug, id),
            _ => not_found_page("Billing record not found", &holding_slug),
        };
    }
    if detail_kind.is_some() || detail_id.is_some() {
        return not_found_page("Billing record not found", &holding_slug);
    }
    BillingWorkspaceScreen(port, holding_slug)
}

#[allow(non_snake_case)]
pub fn AdminSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<RecordKind>,
    detail_id: Option<String>,
) -> Element {
    if let Some((kind, id)) = section_detail(detail_kind, detail_id.clone()) {
        return match kind {
            RecordKind::AgentInvocation => InvocationRecord(port, holding_slug, id),
            RecordKind::AgentSession => SessionRecord(port, holding_slug, id),
            RecordKind::AgentPool => PoolRecord(port, holding_slug, id),
            RecordKind::AgentAssignment => AssignmentRecord(port, holding_slug, id),
            RecordKind::AgentVersion => VersionRecord(port, holding_slug, id),
            RecordKind::IamAssignment => IamAssignmentRecord(port, holding_slug, id),
            RecordKind::BrandDraft => BrandDraftRecord(port, holding_slug, id),
            RecordKind::BrandVersion => BrandVersionRecord(port, holding_slug, id),
            RecordKind::BillingCost => BillingCostRecord(port, holding_slug, id),
            RecordKind::BillingStatement => BillingStatementRecord(port, holding_slug, id),
            _ => not_found_page("Record not found", &holding_slug),
        };
    }
    if detail_kind.is_some() || detail_id.is_some() {
        return not_found_page("Record not found", &holding_slug);
    }
    EvidenceWorkspaceScreen(port, holding_slug)
}

#[allow(non_snake_case)]
pub fn AdminEntry(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<String>,
    detail_id: Option<String>,
) -> Element {
    match detail_kind.as_deref() {
        Some("agent" | "agent_catalog") => {
            return match detail_id {
                Some(id) if !id.trim().is_empty() => AgentRecord(port, holding_slug, id),
                _ => not_found_page("Agent not found", &holding_slug),
            };
        }
        Some(kind) => {
            return match RecordKind::parse(kind) {
                Some(parsed) => AdminSection(port, holding_slug, Some(parsed), detail_id),
                None => not_found_page("Record not found", &holding_slug),
            };
        }
        None => {}
    }
    if detail_id.is_some() {
        return not_found_page("Record not found", &holding_slug);
    }
    EvidenceWorkspaceScreen(port, holding_slug)
}
