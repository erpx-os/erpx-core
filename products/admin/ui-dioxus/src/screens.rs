use std::collections::{BTreeMap, HashMap};
use std::sync::{
    Arc, Mutex, OnceLock, Weak,
    atomic::{AtomicUsize, Ordering},
};

use dioxus::prelude::*;

use erpx_client::wire::command_key as wire_command_key;

use crate::port::{
    AUTOMATION_CROSS_COMPANY_MANAGE, AUTOMATION_MANAGE_MODULE, Access, AccountInvitation,
    AdminError, AdminPort, Agent, AgentAction, AgentChange,
    AgentVersion, Assignment, AssignmentChange, BILLING_REASON_LIMIT, BRAND_REASON_LIMIT,
    BillingChange, BillingCost, BillingCostDraft, BillingInvoice, BillingLine, BillingPeriod,
    BillingPlan, BillingSource,
    BillingWorkspace, BrandCategory, BrandChange, BrandDraft, BrandIdentity, BrandLock,
    BrandLockChange, BrandRollbackChange, BrandVersion, BrandWorkspace, CompanyRecord,
    CommercialCompanies, CommercialCompany, CompanySection, DirectoryWork, DirectoryWorkJob,
    BetaReportRow, EvidenceWorkspace, FeedbackWorkspace,
    ExecutiveUsage, FieldSyncChange, FieldSyncDirection, FieldSyncDraft, FieldSyncPreview,
    can_read_feedback_reports, feedback_body_of,
    OrganizationIndexRecord, UsageGroup,
    FieldSyncReceipt, GovernanceWorkspace, IAM_REASON_LIMIT, IAM_ROLE_ID_LIMIT,
    IAM_ROLE_NAME_LIMIT, IAM_ROLE_PERMISSION_LIMIT, IAM_VERSION_LIMIT, INVITE_ROLES,
    IamAssignment, IamChange, IamReviewDecision, IamReviewDraft, IamReviewReceipt, IamRole,
    IamRoleDraft, IamRoleSaveReceipt, IamUserAction, IamUserChange, IamWorkspace, Invocation,
    InviteDraft, InviteReceipt, InvitationReceipt, Pool, PoolAction, PoolChange,
    PreviewEmployee, ProvisioningChange, ProvisioningDraft, ProvisioningPreview, READINESS_FILES_LIMIT,
    READINESS_REASON_LIMIT, ReadinessEvidenceEntry, ReadinessEvidenceFile, ReadinessGate,
    ReadinessRelease, ReadinessReviewDraft, ReadinessReviewReceipt,
    ReadinessReviewState,
    ReadinessRevokeDraft, ReadinessRevokeReceipt, ReadinessScope, ReadinessSubmitDraft,
    ReadinessSubmitReceipt, ReadinessWorkspace, RecordDetail, RecordKind, Session, SessionAction,
    SessionChange,
    ControlHealthRow, MIGRATION_TRACK, OperationsWorkspace, PlatformDeadLetterRow,
    PlatformHoldingOp,
    PlatformProvisionRow, PlatformSlot, ProvisionHoldingDraft, ProvisionHoldingResult,
    RecoverDeadLetterDraft, RecoverDeadLetterResult, RunMigrationDraft, RunMigrationResult,
    TECH_ID_LIMIT, TECH_REASON_LIMIT, TechnologyApplication, TechnologyOperation,
    TechnologyOrganizationLevel, TechnologyOrganizationNode, TechnologyOrganizationPerson,
    TechnologyOrganizationPosition, TechnologyOrganizationWorkspace,
    TechnologyWorkspace,
    VersionAction, VersionChange, company_record, invite_date_ok, ops_holding_id_ok,
    organization_index_record,
    ops_slug_ok, readiness_criterion_permission,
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

pub fn invitation_manage_note(access: &Access) -> Option<String> {
    if access.can_iam_manage() {
        None
    } else {
        Some(
            "Your role can view account invitations but cannot send, retry or revoke them. Invitation changes need the iam.manage permission."
                .to_owned(),
        )
    }
}

pub fn invitation_retry_note(access: &Access, row: &AccountInvitation) -> Option<String> {
    if let Some(note) = invitation_manage_note(access) {
        return Some(note);
    }
    if row.status != "pending" {
        return Some("Only a pending invitation can be retried.".to_owned());
    }
    if row.delivery_state.as_deref() != Some("failed") {
        return Some("Only a failed delivery can be retried.".to_owned());
    }
    None
}

pub fn invitation_revoke_note(access: &Access, row: &AccountInvitation) -> Option<String> {
    if let Some(note) = invitation_manage_note(access) {
        return Some(note);
    }
    if row.status != "pending" {
        return Some("Only a pending invitation can be revoked.".to_owned());
    }
    None
}

pub fn invitation_row(row: &AccountInvitation) -> Row {
    Row {
        id: row.id.clone(),
        title: row.email.clone(),
        sub: join_bits(&[&row.status, row.delivery_state.as_deref().unwrap_or("")]),
        amount: match row.attempts {
            Some(1) => "1 attempt".to_owned(),
            Some(count) => format!("{count} attempts"),
            None => String::new(),
        },
    }
}

pub fn invitation_rows(invitations: &[AccountInvitation]) -> Vec<Row> {
    invitations.iter().map(invitation_row).collect()
}

pub fn invite_draft(role: &str, scope: &str, expires_at: &str) -> Option<InviteDraft> {
    let role = role.trim();
    let scope = scope.trim();
    let expires_at = expires_at.trim();
    if !INVITE_ROLES.contains(&role) {
        return None;
    }
    if !matches!(scope, "holding" | "branch" | "department") {
        return None;
    }
    if !invite_date_ok(expires_at) {
        return None;
    }
    if role == "it_admin" && scope != "holding" {
        return None;
    }
    Some(InviteDraft {
        role: role.to_owned(),
        scope: scope.to_owned(),
        expires_at: expires_at.to_owned(),
    })
}

pub fn invite_ready(person_id: &str, role: &str, scope: &str, expires_at: &str) -> bool {
    iam_user_id_ready(person_id) && invite_draft(role, scope, expires_at).is_some()
}

pub fn invite_key(person_id: &str, draft: &InviteDraft) -> String {
    wire_command_key(
        "admin-account-invite",
        &[
            person_id.trim(),
            draft.role.trim(),
            draft.scope.trim(),
            draft.expires_at.trim(),
        ],
    )
}

pub fn invitation_retry_key(person_id: &str, invitation_id: &str) -> String {
    wire_command_key(
        "admin-invitation-retry",
        &[person_id.trim(), invitation_id.trim()],
    )
}

pub fn invitation_revoke_key(person_id: &str, invitation_id: &str) -> String {
    wire_command_key(
        "admin-invitation-revoke",
        &[person_id.trim(), invitation_id.trim()],
    )
}

pub fn invite_line(receipt: &InviteReceipt) -> String {
    format!(
        "Invitation {} prepared — review {} is pending independent review.",
        receipt.invitation_id, receipt.review_id
    )
}

pub fn invitation_change_line(receipt: &InvitationReceipt) -> String {
    format!("Invitation {} {}.", receipt.invitation_id, receipt.status)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdminWorkRoleTarget {
    pub company_id: String,
    pub target: String,
    pub slug: String,
    pub management: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdminWorkRoleOption {
    pub assignment_id: String,
    pub assignment_version: i64,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdminWorkRoleChoices {
    pub company_name: String,
    pub options: Vec<AdminWorkRoleOption>,
    pub revision: i64,
    pub current_target: bool,
}

pub enum AdminWorkRoleStep<'a> {
    SignIn,
    Denied,
    Fail(&'a AdminError),
    Launch(String),
    Choices(&'a AdminWorkRoleChoices),
}

fn work_role_pct_decode(segment: &str) -> Option<String> {
    let bytes = segment.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let part = segment.get(index + 1..index + 3)?;
            let byte = u8::from_str_radix(part, 16).ok()?;
            decoded.push(byte);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

fn work_role_query_encode(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'*' => {
                encoded.push(byte as char)
            }
            b' ' => encoded.push('+'),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

pub fn admin_work_role_target(
    company_id: Option<&str>,
    next: Option<&str>,
) -> Option<AdminWorkRoleTarget> {
    let company_id = company_id?;
    if company_id.is_empty()
        || company_id.encode_utf16().count() > 128
        || company_id
            .chars()
            .any(|ch| (ch as u32) <= 0x20 || ch == '\u{7f}')
    {
        return None;
    }
    let next = next?;
    if next.encode_utf16().count() > 2000
        || next.chars().any(|ch| (ch as u32) <= 0x20)
        || (!next.starts_with("/holdings/") && !next.starts_with("/platform/"))
    {
        return None;
    }
    let path = next.split(['?', '#']).next().unwrap_or_default();
    let lower = path.to_ascii_lowercase();
    if path.contains('\\')
        || lower.contains("%2f")
        || lower.contains("%5c")
        || (0..32).any(|byte| lower.contains(&format!("%{byte:02x}")))
    {
        return None;
    }
    let mut segments = Vec::new();
    for raw in path.split('/').filter(|part| !part.is_empty()) {
        let decoded = work_role_pct_decode(raw)?;
        if decoded == "."
            || decoded == ".."
            || decoded
                .chars()
                .any(|ch| matches!(ch, '/' | '\\') || (ch as u32) <= 0x1f || ch == '\u{7f}')
        {
            return None;
        }
        segments.push(decoded);
    }
    if segments.first().map(String::as_str) != Some("holdings") {
        return None;
    }
    let slug = segments.get(1)?.clone();
    let rest = &segments[2..];
    let (scoped, destination_parts): (bool, &[String]) = match rest {
        [head, ..] if head == "branches" && rest.len() >= 2 => {
            if rest.len() >= 4 && rest[2] == "departments" {
                (true, &rest[4..])
            } else {
                (true, &rest[2..])
            }
        }
        [head, ..] if head == "departments" && rest.len() >= 2 => (true, &rest[2..]),
        _ => (false, rest),
    };
    let destination = destination_parts.join("/");
    let management =
        destination == "erpx-management" || destination.starts_with("erpx-management/");
    if management {
        if slug != "erpx" || scoped {
            return None;
        }
    } else if destination != "administration" && !destination.starts_with("administration/") {
        return None;
    }
    Some(AdminWorkRoleTarget {
        company_id: company_id.to_owned(),
        target: next.to_owned(),
        slug,
        management,
    })
}

pub fn admin_launch_path(target: &AdminWorkRoleTarget) -> String {
    format!(
        "/admin/launch?companyId={}&next={}",
        work_role_query_encode(&target.company_id),
        work_role_query_encode(&target.target)
    )
}

pub fn admin_work_role_path(target: &AdminWorkRoleTarget, access_changed: bool) -> String {
    let notice = if access_changed { "&notice=access-changed" } else { "" };
    format!(
        "/admin/choose-work-role?companyId={}&next={}{notice}",
        work_role_query_encode(&target.company_id),
        work_role_query_encode(&target.target)
    )
}

pub fn admin_work_role_step<'a>(
    target: &AdminWorkRoleTarget,
    result: &'a Result<AdminWorkRoleChoices, AdminError>,
    access_changed: bool,
) -> AdminWorkRoleStep<'a> {
    match result {
        Err(AdminError::Unauthorized) => AdminWorkRoleStep::SignIn,
        Err(AdminError::Forbidden | AdminError::NotFound) => AdminWorkRoleStep::Denied,
        Err(error) => AdminWorkRoleStep::Fail(error),
        Ok(choices) => {
            if choices.options.is_empty() {
                return AdminWorkRoleStep::Denied;
            }
            if choices.current_target && !access_changed {
                return AdminWorkRoleStep::Launch(admin_launch_path(target));
            }
            AdminWorkRoleStep::Choices(choices)
        }
    }
}

pub fn admin_work_role_choice_ok(
    choices: &AdminWorkRoleChoices,
    assignment_id: &str,
    assignment_version: i64,
    revision: i64,
) -> bool {
    assignment_version >= 1
        && choices.revision == revision
        && choices
            .options
            .iter()
            .any(|option| {
                option.assignment_id == assignment_id
                    && option.assignment_version == assignment_version
            })
}

pub fn admin_work_role_kind_label(target: &AdminWorkRoleTarget) -> &'static str {
    if target.management {
        "ERPX Management"
    } else {
        "Company Admin"
    }
}

pub fn admin_work_role_denied_note() -> &'static str {
    "No current role can open this page. Return to Apps to choose a workspace."
}

pub fn admin_work_role_changed_note() -> &'static str {
    "Your access or selected role changed. Review the current choices."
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

pub fn evidence_detail(kind: RecordKind, id: &str) -> Option<(RecordKind, String)> {
    match kind {
        RecordKind::AgentInvocation | RecordKind::AgentSession => {
            section_detail(Some(kind), Some(id.to_owned()))
        }
        _ => None,
    }
}

pub fn governance_detail(kind: RecordKind, id: &str) -> Option<(RecordKind, String)> {
    if kind.governance_kind() {
        section_detail(Some(kind), Some(id.to_owned()))
    } else {
        None
    }
}

pub fn assignment_record_section_ok(section: &str) -> bool {
    section.is_empty() || section == "overview"
}

pub fn billing_cost_record_section_ok(section: &str) -> bool {
    section == "overview"
}

pub fn billing_statement_record_section_ok(section: &str) -> bool {
    section == "overview"
}

pub fn billing_line_record_section_ok(section: &str) -> bool {
    section == "overview"
}

pub fn billing_source_record_section_ok(section: &str) -> bool {
    section == "overview"
}

pub fn iam_assignment_record_section_ok(section: &str) -> bool {
    section == "overview"
}

pub fn iam_group_record_section_ok(section: &str) -> bool {
    section == "overview"
}

pub fn agent_pool_record_section_ok(section: &str) -> bool {
    section == "overview"
}

pub fn agent_version_record_section_ok(section: &str) -> bool {
    section == "overview"
}

pub fn agent_invocation_record_section_ok(section: &str) -> bool {
    section == "overview"
}

pub fn brand_draft_record_section_ok(section: &str) -> bool {
    section == "overview"
}

pub fn brand_version_record_section_ok(section: &str) -> bool {
    section == "overview"
}

pub fn assignment_overlay(
    open: &Option<(RecordKind, String)>,
    list_ready: bool,
    listed: &[String],
) -> Option<String> {
    if !list_ready {
        return None;
    }
    match open {
        Some((RecordKind::AgentAssignment, id)) => governance_detail(RecordKind::AgentAssignment, id)
            .filter(|(_, id)| listed.iter().any(|listed| listed == id))
            .map(|(_, id)| id),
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
    if !access.can_ai_manage() {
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

pub fn session_load_clears(error: &AdminError) -> bool {
    matches!(
        error,
        AdminError::Unauthorized
            | AdminError::Forbidden
            | AdminError::NotFound
            | AdminError::Conflict(_)
            | AdminError::Unavailable(_)
    )
}

pub fn detail_index_fallback(error: &AdminError) -> bool {
    matches!(error, AdminError::Forbidden)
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
    if !access.can_ai_manage() {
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
    if !access.can_ai_manage() {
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

pub fn pool_create_ready(name: &str, members: &str) -> bool {
    (2..=120).contains(&name.trim().encode_utf16().count())
        && pool_members(members).is_some()
}

pub fn pool_create_note(access: &Access) -> Option<String> {
    if access.can_ai_manage() {
        return None;
    }
    Some(
        "Your role can view agent pools but cannot create them. Pool creation needs the ai.manage permission."
            .to_owned(),
    )
}

pub fn pool_create_key(name: &str, user_ids: &[String]) -> String {
    wire_command_key(
        "admin-agent-pool-create",
        &[name.trim(), &user_ids.join(",")],
    )
}

pub fn version_action_note(
    access: &Access,
    row: &AgentVersion,
    action: VersionAction,
) -> Option<String> {
    if !access.can_ai_manage() {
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
    if !access.can_ai_manage() {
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

pub fn iam_group_id_parts(id: &str) -> Option<(&str, &str)> {
    let (connection_id, external_id) = id.split_once(':')?;
    if connection_id.is_empty()
        || external_id.is_empty()
        || connection_id.chars().count() > 200
        || external_id.chars().count() > 200
        || id.chars().any(|ch| (ch as u32) < 0x20 || ch == '\u{7f}')
    {
        return None;
    }
    Some((connection_id, external_id))
}

pub fn iam_group_read_note(access: &Access) -> Option<String> {
    let directory_scope = !matches!(
        access.scope_kind.as_deref(),
        Some("branch" | "department")
    );
    if access.can_iam_manage() || (access.directory_manage && directory_scope) {
        None
    } else {
        Some(
            "Your role cannot view IAM groups. Viewing IAM groups needs the iam.manage or iam.directory.manage permission."
                .to_owned(),
        )
    }
}

pub fn iam_revoke_note(access: &Access, row: &IamAssignment) -> Option<String> {
    if !access.can_iam_manage() {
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

pub fn iam_user_id_ready(user_id: &str) -> bool {
    let user_id = user_id.trim();
    !user_id.is_empty()
        && user_id.chars().count() <= 200
        && user_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
}

pub fn iam_user_version(text: &str) -> Option<i64> {
    let version = text.trim().parse::<i64>().ok()?;
    (1..=IAM_VERSION_LIMIT).contains(&version).then_some(version)
}

pub fn iam_user_note(access: &Access) -> Option<String> {
    if access.can_platform_iam_manage() {
        None
    } else {
        Some(
            "Your role can view IAM assignments but cannot change user access. Suspending a user, proposing a restore and revoking company sessions need the platform_admin role."
                .to_owned(),
        )
    }
}

pub fn automation_manage_note(access: &Access) -> Option<String> {
    if access.can_automation_cross_company_manage() {
        None
    } else {
        Some(format!(
            "Cross-company automation management is not effective for this role. It needs the {AUTOMATION_CROSS_COMPANY_MANAGE} permission, which the server admits only in an Enterprise deployment, and the {AUTOMATION_MANAGE_MODULE} module."
        ))
    }
}

pub fn automation_boundary_rows(access: &Access) -> Vec<Row> {
    vec![
        Row {
            id: AUTOMATION_CROSS_COMPANY_MANAGE.to_owned(),
            title: "Manage automatic cross-company actions".to_owned(),
            sub: AUTOMATION_CROSS_COMPANY_MANAGE.to_owned(),
            amount: if access.automation_cross_company_manage {
                "Effective".to_owned()
            } else {
                "Not effective".to_owned()
            },
        },
        Row {
            id: AUTOMATION_MANAGE_MODULE.to_owned(),
            title: "Module".to_owned(),
            sub: AUTOMATION_MANAGE_MODULE.to_owned(),
            amount: if access
                .modules
                .iter()
                .any(|module| module == AUTOMATION_MANAGE_MODULE)
            {
                "Available".to_owned()
            } else {
                "Unavailable".to_owned()
            },
        },
        Row {
            id: "scope".to_owned(),
            title: "Selected scope".to_owned(),
            sub: access.scope_kind.as_deref().unwrap_or("Not reported").to_owned(),
            amount: String::new(),
        },
        Row {
            id: "edition".to_owned(),
            title: "Deployment edition".to_owned(),
            sub: access
                .deployment_edition
                .as_deref()
                .unwrap_or("Not reported")
                .to_owned(),
            amount: if access.deployment_edition.as_deref() == Some("enterprise") {
                "Enterprise".to_owned()
            } else if access.deployment_edition.as_deref() == Some("community") {
                "Community".to_owned()
            } else {
                String::new()
            },
        },
    ]
}

pub fn iam_user_rows(workspace: &IamWorkspace) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for assignment in &workspace.assignments {
        if let Some(row) = rows.iter_mut().find(|row| row.id == assignment.user_id) {
            let count: i64 = row.amount.parse().unwrap_or(0) + 1;
            row.amount = count.to_string();
            row.sub = if count == 1 {
                "1 assignment".to_owned()
            } else {
                format!("{count} assignments")
            };
        } else {
            rows.push(Row {
                id: assignment.user_id.clone(),
                title: assignment.user_id.clone(),
                sub: "1 assignment".to_owned(),
                amount: "1".to_owned(),
            });
        }
    }
    rows
}

pub fn account_people_rows(
    workspace: &TechnologyOrganizationWorkspace,
    iam: &IamWorkspace,
) -> Vec<Row> {
    let mut seen = std::collections::HashSet::new();
    let mut rows = Vec::new();
    for person in &workspace.people {
        if !seen.insert(person.person_id.clone()) {
            continue;
        }
        let account = person.user_id.as_deref().unwrap_or("No account");
        let amount = match &person.user_id {
            Some(user_id) => iam
                .assignments
                .iter()
                .filter(|row| row.user_id == *user_id)
                .count()
                .to_string(),
            None => String::new(),
        };
        rows.push(Row {
            id: person.person_id.clone(),
            title: person.legal_name.clone(),
            sub: join_bits(&[
                person.email.as_deref().unwrap_or("No email"),
                "Employee",
                &person.person_status,
                account,
            ]),
            amount,
        });
    }
    rows
}

pub fn iam_user_suspend_key(user_id: &str, expected_version: i64, reason: &str) -> String {
    wire_command_key(
        "admin-iam-user-suspend",
        &[
            user_id.trim(),
            "suspend",
            &expected_version.to_string(),
            reason.trim(),
        ],
    )
}

pub fn iam_user_restore_key(user_id: &str, expected_version: i64, reason: &str) -> String {
    wire_command_key(
        "admin-iam-user-restore",
        &[
            user_id.trim(),
            "restore",
            &expected_version.to_string(),
            reason.trim(),
        ],
    )
}

pub fn iam_user_sessions_key(user_id: &str) -> String {
    wire_command_key(
        "admin-iam-user-sessions",
        &[user_id.trim(), "sessions"],
    )
}

pub fn iam_user_change_line(change: &IamUserChange) -> String {
    match change {
        IamUserChange::Suspended { user_id } => format!("User {user_id} suspended."),
        IamUserChange::RestoreProposed { review_id, .. } => {
            format!("Restore proposed — review {review_id} is pending independent review.")
        }
        IamUserChange::SessionsRevoked { revoked, .. } => {
            format!("Revoked {revoked} company sessions. The user must sign in again.")
        }
    }
}

pub fn iam_role_list(text: &str, allow_empty: bool) -> Option<Vec<String>> {
    if text.trim().is_empty() {
        return allow_empty.then(Vec::new);
    }
    let mut out: Vec<String> = Vec::new();
    for value in text.split(',') {
        let value = value.trim();
        if value.is_empty()
            || value.encode_utf16().count() > IAM_ROLE_ID_LIMIT
            || value.chars().any(char::is_control)
        {
            return None;
        }
        out.push(value.to_owned());
    }
    if out.len() > IAM_ROLE_PERMISSION_LIMIT {
        return None;
    }
    out.sort();
    out.dedup();
    Some(out)
}

pub fn iam_role_version(text: &str) -> Option<i64> {
    let version: i64 = text.trim().parse().ok()?;
    (0..=IAM_VERSION_LIMIT).contains(&version).then_some(version)
}

pub fn iam_role_save_draft(
    id: &str,
    name: &str,
    version_text: &str,
    permissions: &str,
    grantable_permissions: &str,
    scopes: &str,
    reason: &str,
) -> Option<IamRoleDraft> {
    let name = name.trim();
    if !(2..=IAM_ROLE_NAME_LIMIT).contains(&name.encode_utf16().count())
        || name.chars().any(char::is_control)
    {
        return None;
    }
    let expected_version = iam_role_version(version_text)?;
    let id = id.trim();
    let id = if id.is_empty() {
        if expected_version != 0 {
            return None;
        }
        None
    } else {
        if id.encode_utf16().count() > IAM_ROLE_ID_LIMIT
            || id.chars().any(char::is_control)
            || !id.starts_with("custom_")
        {
            return None;
        }
        Some(id.to_owned())
    };
    let permissions = iam_role_list(permissions, false)?;
    let grantable_permissions = iam_role_list(grantable_permissions, true)?;
    let scopes = iam_role_list(scopes, false)?;
    if scopes
        .iter()
        .any(|scope| !matches!(scope.as_str(), "holding" | "branch" | "department"))
    {
        return None;
    }
    if !iam_reason_ready(reason) {
        return None;
    }
    Some(IamRoleDraft {
        id,
        name: name.to_owned(),
        expected_version,
        permissions,
        grantable_permissions,
        scopes,
        reason: reason.trim().to_owned(),
    })
}

pub fn iam_role_save_ready(
    id: &str,
    name: &str,
    version_text: &str,
    permissions: &str,
    grantable_permissions: &str,
    scopes: &str,
    reason: &str,
) -> bool {
    iam_role_save_draft(
        id,
        name,
        version_text,
        permissions,
        grantable_permissions,
        scopes,
        reason,
    )
    .is_some()
}

pub fn iam_role_save_key(draft: &IamRoleDraft) -> String {
    wire_command_key(
        "admin-iam-role-save",
        &[
            draft.id.as_deref().unwrap_or(""),
            &draft.name,
            &draft.expected_version.to_string(),
            &draft.permissions.join(","),
            &draft.grantable_permissions.join(","),
            &draft.scopes.join(","),
            draft.reason.trim(),
        ],
    )
}

pub fn iam_role_save_note(access: &Access, scope_kind: &str) -> Option<String> {
    if !access.can_iam_roles_manage() {
        return Some(
            "Your role can view IAM roles but cannot save them. Saving a role needs the iam.roles.manage permission."
                .to_owned(),
        );
    }
    if scope_kind != "holding" {
        return Some(
            "Role saving runs only from a holding workspace. Open this holding again, then try again."
                .to_owned(),
        );
    }
    None
}

pub fn iam_review_note(access: &Access) -> Option<String> {
    if access.can_iam_review() {
        None
    } else {
        Some(
            "Your role can view IAM roles but cannot decide reviews. Deciding a review needs the iam.review permission and an independent reviewer."
                .to_owned(),
        )
    }
}

pub fn iam_review_ready(review_id: &str, version_text: &str, reason: &str) -> bool {
    iam_user_id_ready(review_id) && iam_user_version(version_text).is_some() && iam_reason_ready(reason)
}

pub fn iam_review_key(review_id: &str, draft: &IamReviewDraft) -> String {
    wire_command_key(
        "admin-iam-review-decide",
        &[
            review_id.trim(),
            draft.decision.as_str(),
            &draft.expected_version.to_string(),
            draft.reason.trim(),
        ],
    )
}

pub fn iam_role_save_line(receipt: &IamRoleSaveReceipt) -> String {
    format!(
        "Role {} revision {} submitted — review {} is pending independent review.",
        receipt.role_id, receipt.revision, receipt.review_id
    )
}

pub fn iam_review_line(receipt: &IamReviewReceipt) -> String {
    format!("Review {} {}.", receipt.id, receipt.status)
}

pub fn tech_id_list(
    text: &str,
    min: usize,
    max: usize,
    max_chars: usize,
) -> Option<Vec<String>> {
    if text.trim().is_empty() {
        return if min == 0 { Some(Vec::new()) } else { None };
    }
    let parts: Vec<&str> = text.split(',').collect();
    if parts.len() < min || parts.len() > max {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(parts.len());
    for part in parts {
        let item = part.trim();
        if item.is_empty()
            || item.chars().count() > max_chars
            || item
                .chars()
                .any(|c| matches!(c, '\u{0000}'..='\u{001f}' | '\u{007f}'))
            || !seen.insert(item.to_owned())
        {
            return None;
        }
        out.push(item.to_owned());
    }
    Some(out)
}

pub fn tech_reason_ready(reason: &str) -> bool {
    (3..=TECH_REASON_LIMIT).contains(&reason.trim().chars().count())
}

pub fn tech_draft(
    engagements: &str,
    source_kind: &str,
    package_id: &str,
    revision: &str,
    exclude: &str,
    valid_until: &str,
    restore_access: bool,
    revoke_only: bool,
    revoke_ids: &str,
    reason: &str,
) -> Option<ProvisioningDraft> {
    let engagement_ids = tech_id_list(engagements, 1, 100, 180)?;
    let source_kind = source_kind.trim();
    if !matches!(source_kind, "position" | "supplemental") {
        return None;
    }
    let package_id = package_id.trim();
    let package_id = if package_id.is_empty() {
        None
    } else if package_id.chars().count() <= 180
        && !package_id
            .chars()
            .any(|c| matches!(c, '\u{0000}'..='\u{001f}' | '\u{007f}'))
    {
        Some(package_id.to_owned())
    } else {
        return None;
    };
    let revision_text = revision.trim();
    let revision = if revision_text.is_empty() {
        None
    } else {
        let parsed: i64 = revision_text.parse().ok()?;
        if parsed < 1 {
            return None;
        }
        Some(parsed)
    };
    if source_kind == "supplemental" && (package_id.is_none() || revision.is_none()) {
        return None;
    }
    let exclude = tech_id_list(exclude, 0, 100, 500)?;
    let valid_until: i64 = valid_until.trim().parse().ok()?;
    if valid_until < 1 {
        return None;
    }
    let revoke_application_ids = tech_id_list(revoke_ids, 0, 100, 180)?;
    if revoke_only && revoke_application_ids.is_empty() {
        return None;
    }
    if !tech_reason_ready(reason) {
        return None;
    }
    Some(ProvisioningDraft {
        engagement_ids,
        source_kind: source_kind.to_owned(),
        package_id,
        revision,
        exclude,
        valid_until,
        restore_access,
        revoke_only,
        revoke_application_ids,
        reason: reason.trim().to_owned(),
    })
}

pub fn tech_draft_ready(
    engagements: &str,
    source_kind: &str,
    package_id: &str,
    revision: &str,
    exclude: &str,
    valid_until: &str,
    restore_access: bool,
    revoke_only: bool,
    revoke_ids: &str,
    reason: &str,
) -> bool {
    tech_draft(
        engagements,
        source_kind,
        package_id,
        revision,
        exclude,
        valid_until,
        restore_access,
        revoke_only,
        revoke_ids,
        reason,
    )
    .is_some()
}

fn tech_draft_key_parts(draft: &ProvisioningDraft) -> Vec<String> {
    vec![
        draft.engagement_ids.join(","),
        draft.source_kind.clone(),
        draft.package_id.clone().unwrap_or_default(),
        draft
            .revision
            .map(|value| value.to_string())
            .unwrap_or_default(),
        draft.exclude.join(","),
        draft.valid_until.to_string(),
        draft.restore_access.to_string(),
        draft.revoke_only.to_string(),
        draft.revoke_application_ids.join(","),
        draft.reason.trim().to_owned(),
    ]
}

pub fn tech_preview_key(draft: &ProvisioningDraft) -> String {
    let parts = tech_draft_key_parts(draft);
    let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
    wire_command_key("admin-technology-provisioning-preview", &refs)
}

pub fn tech_apply_key(draft: &ProvisioningDraft, token: &str) -> String {
    let mut parts = tech_draft_key_parts(draft);
    parts.push(token.to_owned());
    let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
    wire_command_key("admin-technology-provisioning-apply", &refs)
}

pub fn tech_retry_key(id: &str, expected_version: i64) -> String {
    wire_command_key(
        "admin-technology-provisioning-retry",
        &[id, &expected_version.to_string()],
    )
}

pub fn tech_provision_note(access: &Access) -> Option<String> {
    if access.can_directory_apply() {
        None
    } else {
        Some(
            "Your role can view Technology provisioning but cannot preview or apply changes. Provisioning needs the iam.directory.apply permission."
                .to_owned(),
        )
    }
}

pub fn tech_retry_note(access: &Access, row: &TechnologyOperation) -> Option<String> {
    if !access.can_directory_apply() {
        return Some(
            "Your role can view Technology provisioning but cannot resume operations. Resuming an operation needs the iam.directory.apply permission."
                .to_owned(),
        );
    }
    if !row.resumable() {
        return Some("This operation cannot be resumed.".to_owned());
    }
    None
}

pub fn tech_application_row(row: &TechnologyApplication) -> Row {
    let state = if row.active { "active" } else { "inactive" };
    Row {
        id: row.id.clone(),
        title: row.package_id.clone(),
        sub: join_bits(&[
            state,
            &row.source_kind,
            &format!("rev {}", row.package_revision),
            &row.person_id,
        ]),
        amount: String::new(),
    }
}

pub fn tech_operation_row(row: &TechnologyOperation) -> Row {
    Row {
        id: row.id.clone(),
        title: row.status.clone(),
        sub: join_bits(&[
            &format!("v{}", row.version),
            row.last_error.as_deref().unwrap_or(""),
            &row.id,
        ]),
        amount: String::new(),
    }
}

pub fn tech_workspace_rows(workspace: &TechnologyWorkspace) -> (Vec<Row>, Vec<Row>) {
    (
        workspace
            .applications
            .iter()
            .map(tech_application_row)
            .collect(),
        workspace.operations.iter().map(tech_operation_row).collect(),
    )
}

pub fn organization_position<'a>(
    workspace: &'a TechnologyOrganizationWorkspace,
    id: &str,
) -> Option<&'a TechnologyOrganizationPosition> {
    workspace.positions.iter().find(|row| row.id == id)
}

pub fn organization_team<'a>(
    workspace: &'a TechnologyOrganizationWorkspace,
    id: &str,
) -> Option<&'a TechnologyOrganizationNode> {
    workspace
        .nodes
        .iter()
        .find(|row| row.id == id && row.kind == "team")
}

pub fn organization_branch<'a>(
    workspace: &'a TechnologyOrganizationWorkspace,
    id: &str,
) -> Option<&'a TechnologyOrganizationNode> {
    workspace
        .nodes
        .iter()
        .find(|row| row.id == id && row.kind == "branch")
}

pub fn branch_people(workspace: &TechnologyOrganizationWorkspace, branch_id: &str) -> Vec<Row> {
    workspace
        .people
        .iter()
        .filter(|person| person.branch_id.as_deref() == Some(branch_id))
        .map(|person| Row {
            id: person.engagement_id.clone(),
            title: person.legal_name.clone(),
            sub: join_bits(&[&person.status, &person.job_title]),
            amount: person.level_name.clone().unwrap_or_default(),
        })
        .collect()
}

pub fn branch_record_section(section: &str) -> Option<&'static str> {
    CompanySection::parse(section).map(|section| section.screen_section())
}

pub fn branch_directory_note(access: &Access, section: &str) -> Option<String> {
    if section == "directory" && !access.iam_read {
        Some(
            "Your role can open this branch but cannot open its directory. The directory needs the iam.read permission."
                .to_owned(),
        )
    } else {
        None
    }
}

pub fn directory_people_note(access: &Access) -> Option<String> {
    if access.iam_read {
        None
    } else {
        Some("The people list needs the iam.read permission.".to_owned())
    }
}

pub fn organization_level<'a>(
    workspace: &'a TechnologyOrganizationWorkspace,
    id: &str,
) -> Option<&'a TechnologyOrganizationLevel> {
    workspace.levels.iter().find(|row| row.id == id)
}

pub fn level_people(workspace: &TechnologyOrganizationWorkspace, level_id: &str) -> Vec<Row> {
    workspace
        .people
        .iter()
        .filter(|person| person.level_id.as_deref() == Some(level_id))
        .map(|person| Row {
            id: person.engagement_id.clone(),
            title: person.legal_name.clone(),
            sub: join_bits(&[&person.status, &person.job_title]),
            amount: person.level_name.clone().unwrap_or_default(),
        })
        .collect()
}

pub fn level_record_section(section: &str) -> Option<&'static str> {
    CompanySection::parse(section).map(|section| section.screen_section())
}

pub fn level_directory_note(access: &Access, section: &str) -> Option<String> {
    if section == "directory" && !access.iam_read {
        Some(
            "Your role can open this level but cannot open its directory. The directory needs the iam.read permission."
                .to_owned(),
        )
    } else {
        None
    }
}

pub fn organization_person<'a>(
    workspace: &'a TechnologyOrganizationWorkspace,
    id: &str,
) -> Result<Option<&'a TechnologyOrganizationPerson>, AdminError> {
    let mut rows = workspace
        .people
        .iter()
        .filter(|row| row.person_id == id);
    match (rows.next(), rows.next()) {
        (None, _) => Ok(None),
        (Some(row), None) => Ok(Some(row)),
        _ => Err(AdminError::Unavailable(
            "multiple engagements for person".into(),
        )),
    }
}

pub fn person_record_section(section: &str) -> Option<&'static str> {
    CompanySection::parse(section).map(|section| section.screen_section())
}

pub fn person_directory_note(access: &Access, section: &str) -> Option<String> {
    if section == "directory" && !access.iam_read {
        Some(
            "Your role can open this person but cannot open its directory. The directory needs the iam.read permission."
                .to_owned(),
        )
    } else {
        None
    }
}

pub fn team_members(workspace: &TechnologyOrganizationWorkspace, team_id: &str) -> Vec<Row> {
    workspace
        .people
        .iter()
        .filter(|person| person.department_id.as_deref() == Some(team_id))
        .map(|person| Row {
            id: person.engagement_id.clone(),
            title: person.legal_name.clone(),
            sub: join_bits(&[&person.status, &person.job_title]),
            amount: person.level_name.clone().unwrap_or_default(),
        })
        .collect()
}

pub fn team_record_section(section: &str) -> Option<&'static str> {
    CompanySection::parse(section).map(|section| section.screen_section())
}

pub fn team_directory_note(access: &Access, section: &str) -> Option<String> {
    if section == "directory" && !access.iam_read {
        Some(
            "Your role can open this team but cannot open its directory. The directory needs the iam.read permission."
                .to_owned(),
        )
    } else {
        None
    }
}

pub fn team_manage_note(can_manage: bool) -> Option<String> {
    if can_manage {
        None
    } else {
        Some(
            "Your role can view this team but cannot change it in this workspace."
                .to_owned(),
        )
    }
}

pub fn position_holders(
    workspace: &TechnologyOrganizationWorkspace,
    position_id: &str,
) -> Vec<Row> {
    workspace
        .people
        .iter()
        .filter(|person| person.position_id.as_deref() == Some(position_id))
        .map(|person| Row {
            id: person.engagement_id.clone(),
            title: person.legal_name.clone(),
            sub: join_bits(&[&person.status, &person.job_title]),
            amount: person.level_name.clone().unwrap_or_default(),
        })
        .collect()
}

pub fn position_manage_note(can_manage: bool) -> Option<String> {
    if can_manage {
        None
    } else {
        Some(
            "Your role can view this position but cannot change it in this workspace."
                .to_owned(),
        )
    }
}

fn organization_node_name(
    workspace: &TechnologyOrganizationWorkspace,
    id: Option<&str>,
) -> String {
    match id {
        Some(id) => workspace
            .nodes
            .iter()
            .find(|node| node.id == id)
            .map_or_else(|| id.to_owned(), |node| node.display_name.clone()),
        None => String::new(),
    }
}

fn position_level_name(
    workspace: &TechnologyOrganizationWorkspace,
    row: &TechnologyOrganizationPosition,
) -> String {
    workspace
        .levels
        .iter()
        .find(|level| level.id == row.level_id)
        .map_or_else(|| row.level_id.clone(), |level| level.name.clone())
}

fn position_reports_to(
    workspace: &TechnologyOrganizationWorkspace,
    row: &TechnologyOrganizationPosition,
) -> String {
    match row.reports_to_position_id.as_deref() {
        Some(id) => organization_position(workspace, id).map_or_else(
            || id.to_owned(),
            |parent| parent.title.clone(),
        ),
        None => String::new(),
    }
}

pub fn tech_employee_row(row: &PreviewEmployee) -> Row {
    Row {
        id: row.id.clone(),
        title: if row.name.is_empty() {
            row.id.clone()
        } else {
            row.name.clone()
        },
        sub: join_bits(&[
            &row.package_name,
            &format!("rev {}", row.revision),
            &format!("{} reviews", row.reviews),
        ]),
        amount: String::new(),
    }
}

fn tech_single_id(value: &str) -> Option<String> {
    let item = value.trim();
    if item.is_empty()
        || item.chars().count() > TECH_ID_LIMIT
        || item
            .chars()
            .any(|c| matches!(c, '\u{0000}'..='\u{001f}' | '\u{007f}'))
    {
        return None;
    }
    Some(item.to_owned())
}

pub fn tech_field_draft(
    connection_id: &str,
    person_id: &str,
    direction: &str,
    reason: &str,
) -> Option<FieldSyncDraft> {
    let direction = FieldSyncDirection::parse(direction.trim())?;
    if !tech_reason_ready(reason) {
        return None;
    }
    Some(FieldSyncDraft {
        connection_id: tech_single_id(connection_id)?,
        person_id: tech_single_id(person_id)?,
        direction,
        reason: reason.trim().to_owned(),
    })
}

pub fn tech_field_draft_ready(
    connection_id: &str,
    person_id: &str,
    direction: &str,
    reason: &str,
) -> bool {
    tech_field_draft(connection_id, person_id, direction, reason).is_some()
}

fn tech_field_key_parts(draft: &FieldSyncDraft) -> Vec<String> {
    vec![
        draft.connection_id.clone(),
        draft.person_id.clone(),
        draft.direction.as_str().to_owned(),
        draft.reason.trim().to_owned(),
    ]
}

pub fn tech_field_preview_key(draft: &FieldSyncDraft) -> String {
    let parts = tech_field_key_parts(draft);
    let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
    wire_command_key("admin-technology-field-preview", &refs)
}

pub fn tech_field_sync_key(draft: &FieldSyncDraft, token: &str) -> String {
    let mut parts = tech_field_key_parts(draft);
    parts.push(token.to_owned());
    let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
    wire_command_key("admin-technology-field-sync", &refs)
}

pub fn tech_field_note(access: &Access) -> Option<String> {
    if access.directory_manage {
        None
    } else {
        Some(
            "Your role can view Technology provisioning but cannot preview or sync directory fields. Field sync needs the iam.directory.manage permission."
                .to_owned(),
        )
    }
}

pub fn tech_field_change_row(row: &FieldSyncChange) -> Row {
    let from = if row.from.is_empty() { "—" } else { &row.from };
    let to = if row.to.is_empty() { "—" } else { &row.to };
    Row {
        id: row.label.clone(),
        title: row.label.clone(),
        sub: format!("{from} → {to}"),
        amount: String::new(),
    }
}

pub fn tech_field_rows(preview: &FieldSyncPreview) -> Vec<Row> {
    preview.changes.iter().map(tech_field_change_row).collect()
}

pub fn dir_objects_read_note(access: &Access) -> Option<String> {
    if !access.iam_read {
        return Some(
            "Your role cannot view directory objects. Viewing directory objects needs the iam.read permission."
                .to_owned(),
        );
    }
    if access.scope_kind.as_deref() != Some("holding") {
        return Some(
            "Directory objects are available only from a holding workspace. Open this holding again, then try again."
                .to_owned(),
        );
    }
    None
}

pub fn dir_objects_manage_note(access: &Access) -> Option<String> {
    if access.directory_manage {
        None
    } else {
        Some(
            "Your role can view directory objects but cannot change them. Directory changes need the iam.directory.manage permission."
                .to_owned(),
        )
    }
}

pub fn directory_work_read_note(access: &Access) -> Option<String> {
    if !access.iam_read {
        return Some(
            "Your role cannot view directory work. Viewing directory work needs the iam.read permission."
                .to_owned(),
        );
    }
    if access.scope_kind.as_deref() != Some("holding") {
        return Some(
            "Directory work is available only from a holding workspace. Open this holding again, then try again."
                .to_owned(),
        );
    }
    None
}

pub fn directory_work_apply_note(work: &DirectoryWork) -> Option<String> {
    if work.can_apply {
        None
    } else {
        Some(
            "Your role can view directory work but cannot apply it. Applying directory changes needs the iam.directory.apply permission."
                .to_owned(),
        )
    }
}

pub fn directory_work_manage_note(work: &DirectoryWork) -> Option<String> {
    if work.can_manage {
        None
    } else {
        Some(
            "Your role can view directory work but cannot cancel it before execution. Cancelling directory changes needs the iam.directory.manage permission."
                .to_owned(),
        )
    }
}

pub fn directory_work_review_note(work: &DirectoryWork) -> Option<String> {
    if work.can_review {
        None
    } else {
        Some(
            "Your role can view directory work but cannot review it. Reviewing directory changes needs the iam.review permission."
                .to_owned(),
        )
    }
}

pub fn directory_work_row(job: &DirectoryWorkJob) -> Row {
    let status = job.status.replace('_', " ");
    let last_error = job.last_error.as_deref().unwrap_or("");
    let review = job
        .review_id
        .as_deref()
        .map(|id| format!("review {id}"))
        .unwrap_or_default();
    let steps = job
        .steps
        .iter()
        .map(|step| step.status.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    Row {
        id: job.id.clone(),
        title: job.action_kind.clone(),
        sub: join_bits(&[&status, &job.connection_id, &job.reason, last_error, &review, &steps]),
        amount: match job.steps.len() {
            0 => String::new(),
            1 => "1 step".to_owned(),
            count => format!("{count} steps"),
        },
    }
}

pub fn directory_work_rows(work: &DirectoryWork, connection_id: Option<&str>) -> Vec<Row> {
    work.jobs
        .iter()
        .filter(|job| connection_id.is_none_or(|want| job.connection_id == want))
        .map(directory_work_row)
        .collect()
}

pub fn settings_read_note(access: &Access) -> Option<String> {
    if access.iam_read {
        None
    } else {
        Some(
            "Your role cannot view access settings. Viewing access settings needs the iam.read permission."
                .to_owned(),
        )
    }
}

pub fn settings_link_rows(access: &Access) -> Vec<Row> {
    if settings_read_note(access).is_some() {
        return Vec::new();
    }
    [
        ("attributes", "Custom attributes"),
        ("roles", "Roles & permissions"),
        ("matrix", "Access matrix"),
        ("groups", "Group mappings"),
        ("reviews", "Reviews & audit"),
    ]
    .into_iter()
    .map(|(child, title)| Row {
        id: format!("administration/technology/settings/{child}"),
        title: title.to_owned(),
        sub: String::new(),
        amount: String::new(),
    })
    .collect()
}

pub fn approvals_templates_read_note(access: &Access) -> Option<String> {
    if access.scope_kind.as_deref() == Some("holding") {
        None
    } else {
        Some(
            "Your role cannot view approval routing templates in this workspace. Approval routing templates need the holding workspace."
                .to_owned(),
        )
    }
}

pub fn approvals_read_note(access: &Access) -> Option<String> {
    if approvals_templates_read_note(access).is_none() {
        None
    } else {
        Some(
            "Your role cannot view approval routing in this workspace. Approval routing needs the holding workspace."
                .to_owned(),
        )
    }
}

pub fn approvals_link_rows(access: &Access) -> Vec<Row> {
    if approvals_read_note(access).is_some() {
        return Vec::new();
    }
    [
        ("templates", "Routes"),
        ("issues", "Routing issues"),
        ("history", "Routing history"),
    ]
    .into_iter()
    .map(|(child, title)| Row {
        id: format!("administration/approvals/{child}"),
        title: title.to_owned(),
        sub: String::new(),
        amount: String::new(),
    })
    .collect()
}

pub fn access_policies_read_note(access: &Access) -> Option<String> {
    if access.iam_read {
        None
    } else {
        Some(
            "Your role cannot view access policies. Viewing access policies needs the iam.read permission."
                .to_owned(),
        )
    }
}

pub fn access_policy_rows(access: &Access, workspace: &IamWorkspace) -> Vec<Row> {
    if access_policies_read_note(access).is_some() {
        return Vec::new();
    }
    workspace
        .roles
        .iter()
        .map(|role| Row {
            id: role.id.clone(),
            title: role.name.clone(),
            sub: join_bits(&[&role.status, &role.id]),
            amount: format!("revision {}", role.revision),
        })
        .collect()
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

pub fn brand_media_note(can_manage: bool, holding_owner: bool) -> Option<String> {
    if !can_manage && !holding_owner {
        return Some(
            "Your role can view the Brand identity but cannot open brand media. Brand media needs the organization.manage permission."
                .to_owned(),
        );
    }
    None
}

pub fn brand_logo_options(
    workspace: &BrandWorkspace,
    holding_owner: bool,
) -> Vec<crate::port::BrandMedia> {
    if workspace.can_manage || holding_owner {
        workspace.media.clone()
    } else {
        Vec::new()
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

pub fn billing_plan_row(row: &BillingPlan) -> Row {
    Row {
        id: row.id.clone(),
        title: row.name.clone(),
        sub: join_bits(&[
            &row.id,
            &format!("revision {}", row.revision),
            &row.effective_month,
        ]),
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

pub fn usage_ready(month: &str) -> bool {
    crate::port::usage_month_ok(month.trim())
}

pub fn usage_note(access: &Access) -> Option<String> {
    if access.can_usage_read() {
        None
    } else {
        Some(
            "Platform usage needs the platform_admin or platform_auditor role with the billing.usage.read permission."
                .into(),
        )
    }
}

pub fn usage_row(row: &ExecutiveUsage) -> Row {
    Row {
        id: format!("{}:{}", row.company_id, row.month),
        title: row.month.clone(),
        sub: row.company_id.clone(),
        amount: row.generation_jobs.to_string(),
    }
}

pub fn usage_detail(kind: RecordKind, id: &str) -> Option<(RecordKind, String)> {
    match kind {
        RecordKind::UsageGroup | RecordKind::UsageItem => {
            section_detail(Some(kind), Some(id.to_owned()))
        }
        _ => None,
    }
}

pub fn usage_month_of(id: &str) -> Option<&str> {
    let (company, month) = id.rsplit_once(':')?;
    let month = month.trim();
    if company.trim().is_empty() || !usage_ready(month) {
        return None;
    }
    Some(month)
}

pub fn usage_group_row(row: &ExecutiveUsage) -> Row {
    Row {
        id: usage_row(row).id,
        title: row.company_id.clone(),
        sub: row.month.clone(),
        amount: row.generation_jobs.to_string(),
    }
}

pub fn usage_selected(row: &ExecutiveUsage, id: &str) -> Option<ExecutiveUsage> {
    if usage_month_of(id).is_some() && usage_row(row).id == id {
        Some(row.clone())
    } else {
        None
    }
}

pub fn usage_group_month(id: &str) -> Option<(String, String)> {
    let month = usage_month_of(id)?;
    let (group, _) = id.rsplit_once(':')?;
    if group.trim().is_empty() {
        return None;
    }
    Some((group.to_owned(), month.to_owned()))
}

pub fn usage_group_scope(group: &UsageGroup) -> &'static str {
    if group.unassigned {
        "Company-wide / unassigned Branch"
    } else if group.branch_id.is_some() {
        "Branch"
    } else if group.company_id.is_some() {
        "Company"
    } else {
        "Holding"
    }
}

pub fn notifications_unavailable_note() -> &'static str {
    "Browser notification settings are not available in this workspace."
}

pub fn pilot_features_unavailable_note() -> &'static str {
    "Pilot features are not available in this workspace. This page needs the organization.manage permission."
}

pub fn pkg_read_note(access: &Access) -> Option<String> {
    if access.can_operations_read() {
        None
    } else {
        Some(
            "Current Platform Commercial authority is required to review or change Company packages."
                .into(),
        )
    }
}

pub fn pkg_apply_note(can_apply: bool, reviewed: bool, confirmed: bool) -> Option<String> {
    if !can_apply {
        Some(
            "This role can preview. A management operator must review and apply from their own account."
                .into(),
        )
    } else if !reviewed {
        Some("Preview the change before applying it.".into())
    } else if !confirmed {
        Some("Confirm that you reviewed the Company, package, period and reason.".into())
    } else {
        None
    }
}

pub fn pkg_text_ready(text: &str) -> bool {
    (3..=1000).contains(&text.trim().encode_utf16().count())
}

pub fn pkg_state_note(current: Option<&str>, next: &str) -> Option<String> {
    match next {
        "active" => None,
        "draining" if current.is_none() => {
            Some("Only a recorded package grant can be draining.".into())
        }
        "inactive" if current.is_none() => {
            Some("Only a recorded package grant can be inactive.".into())
        }
        "inactive" if current == Some("active") => {
            Some("An active package grant cannot be inactive.".into())
        }
        "draining" | "inactive" => None,
        _ => Some("Choose a package state.".into()),
    }
}

fn pkg_stamp_ok(value: &str) -> bool {
    let bytes = value.as_bytes();
    if !matches!(bytes.len(), 16 | 19)
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || (bytes.len() == 19 && bytes[16] != b':')
    {
        return false;
    }
    let part = |from: usize, len: usize| {
        value
            .get(from..from + len)
            .and_then(|text| text.parse::<i64>().ok())
    };
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute)) = (
        part(0, 4),
        part(5, 2),
        part(8, 2),
        part(11, 2),
        part(14, 2),
    ) else {
        return false;
    };
    let second = if bytes.len() == 19 {
        match part(17, 2) {
            Some(second) => second,
            None => return false,
        }
    } else {
        0
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    year >= 1 && day >= 1 && day <= days && hour <= 23 && minute <= 59 && second <= 59
}

pub fn pkg_period_ready(starts: &str, ends: &str) -> bool {
    let starts = starts.trim();
    let ends = ends.trim();
    if !pkg_stamp_ok(starts) || (!ends.is_empty() && !pkg_stamp_ok(ends)) {
        return false;
    }
    if ends.is_empty() {
        return true;
    }
    let norm = |value: &str| {
        if value.len() == 16 {
            format!("{value}:00")
        } else {
            value.to_owned()
        }
    };
    norm(ends) >= norm(starts)
}

pub fn pkg_draft_ready(
    current: Option<&str>,
    next: &str,
    starts: &str,
    ends: &str,
    reason: &str,
    evidence: &str,
) -> bool {
    pkg_state_note(current, next).is_none()
        && pkg_period_ready(starts, ends)
        && pkg_text_ready(reason)
        && pkg_text_ready(evidence)
}

pub fn pkg_key(
    holding_id: &str,
    company_id: &str,
    package_id: &str,
    package_version: i64,
    state: &str,
    starts: &str,
    ends: &str,
    version: i64,
    reason: &str,
    evidence: &str,
) -> String {
    wire_command_key(
        "admin-provider-package",
        &[
            holding_id.trim(),
            company_id.trim(),
            package_id.trim(),
            &package_version.to_string(),
            state.trim(),
            starts.trim(),
            ends.trim(),
            &version.to_string(),
            reason.trim(),
            evidence.trim(),
        ],
    )
}

pub fn pkg_company_row(row: &CommercialCompany) -> Row {
    Row {
        id: format!("{}:{}", row.holding_id, row.id),
        title: row.name.clone(),
        sub: join_bits(&[&row.holding, &row.slug]),
        amount: row.slug.clone(),
    }
}

pub fn pkg_company_rows(list: &CommercialCompanies) -> Vec<Row> {
    list.companies.iter().map(pkg_company_row).collect()
}

pub fn pkg_can_apply_note(can_apply: bool) -> Option<String> {
    if can_apply {
        None
    } else {
        pkg_apply_note(false, true, true)
    }
}

pub fn ops_read_note(role: &str) -> Option<String> {
    if matches!(role, "platform_admin" | "platform_auditor") {
        None
    } else {
        Some(
            "Platform operations need a current platform_admin or platform_auditor assignment."
                .into(),
        )
    }
}

pub fn ops_manage_note(role: &str) -> Option<String> {
    if role == "platform_admin" {
        None
    } else {
        Some(
            "Your role can view Platform operations but cannot change them. Provisioning, job recovery and migration runs need the platform_admin role.".into(),
        )
    }
}

pub fn ops_reason_ready(reason: &str, minimum: usize) -> bool {
    let reason = reason.trim();
    (minimum..=1000).contains(&reason.chars().count())
        && reason.chars().count() <= 1000
        && !reason.chars().any(char::is_control)
}

pub fn ops_provision_draft(
    slots: &[PlatformSlot],
    slot_id: &str,
    slug: &str,
    display_name: &str,
    reason: &str,
) -> Option<ProvisionHoldingDraft> {
    let slot = slots.iter().find(|slot| slot.id == slot_id.trim())?;
    if slot.internal || !ops_holding_id_ok(&slot.id) || !ops_slug_ok(slug.trim()) {
        return None;
    }
    let display = display_name.trim();
    if !(2..=120).contains(&display.chars().count()) || display.chars().any(char::is_control) {
        return None;
    }
    if reason.chars().count() > 1000 || !ops_reason_ready(reason, 10) {
        return None;
    }
    Some(ProvisionHoldingDraft {
        holding_id: slot.id.clone(),
        slug: slug.trim().to_owned(),
        display_name: display.to_owned(),
        write_binding: slot.write_binding.clone(),
        read_binding: slot.read_binding.clone(),
        files_binding: slot.files_binding.clone(),
        reason: reason.trim().to_owned(),
    })
}

pub fn ops_provision_ready(
    slots: &[PlatformSlot],
    slot_id: &str,
    slug: &str,
    display_name: &str,
    reason: &str,
) -> bool {
    ops_provision_draft(slots, slot_id, slug, display_name, reason).is_some()
}

pub fn ops_recover_row<'a>(
    holdings: &'a [PlatformHoldingOp],
    holding_id: &str,
    event_id: &str,
) -> Option<(String, &'a PlatformDeadLetterRow)> {
    let holding = holdings
        .iter()
        .find(|row| row.id == holding_id.trim())?;
    if !ops_holding_id_ok(&holding.id) {
        return None;
    }
    let dead = holding
        .dead_letters
        .iter()
        .find(|row| row.id == event_id.trim())?;
    Some((holding.id.clone(), dead))
}

pub fn ops_recover_draft(
    holdings: &[PlatformHoldingOp],
    holding_id: &str,
    event_id: &str,
    reason: &str,
) -> Option<RecoverDeadLetterDraft> {
    let (holding_id, dead) = ops_recover_row(holdings, holding_id, event_id)?;
    let event = dead.id.as_str();
    let event_ok = (2..=181).contains(&event.chars().count())
        && event
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        && event.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || matches!(byte, b'.' | b'_' | b':' | b'-')
        });
    if !event_ok || dead.attempts < 1 {
        return None;
    }
    if dead
        .last_error
        .as_ref()
        .is_some_and(|error| error.chars().count() > 64)
    {
        return None;
    }
    if reason.chars().count() > 1000 || !ops_reason_ready(reason, 3) {
        return None;
    }
    Some(RecoverDeadLetterDraft {
        holding_id,
        event_id: dead.id.clone(),
        expected_attempts: dead.attempts,
        expected_last_error: dead
            .last_error
            .clone()
            .filter(|error| !error.trim().is_empty()),
        reason: reason.trim().to_owned(),
    })
}

pub fn ops_recover_ready(
    holdings: &[PlatformHoldingOp],
    holding_id: &str,
    event_id: &str,
    reason: &str,
) -> bool {
    ops_recover_draft(holdings, holding_id, event_id, reason).is_some()
}

pub fn ops_migration_draft(
    holdings: &[PlatformHoldingOp],
    holding_id: &str,
    reason: &str,
) -> Option<RunMigrationDraft> {
    let holding = holding_id.trim();
    if !ops_holding_id_ok(holding)
        || !holdings
            .iter()
            .any(|row| row.id == holding && row.status != "unavailable")
        || reason.chars().count() > 1000
        || !ops_reason_ready(reason, 3)
    {
        return None;
    }
    Some(RunMigrationDraft {
        holding_id: holding.to_owned(),
        reason: reason.trim().to_owned(),
    })
}

pub fn ops_migration_ready(
    holdings: &[PlatformHoldingOp],
    holding_id: &str,
    reason: &str,
) -> bool {
    ops_migration_draft(holdings, holding_id, reason).is_some()
}

pub fn ops_migration_can_run(
    role: &str,
    holdings: &[PlatformHoldingOp],
    holding_id: &str,
    reason: &str,
) -> bool {
    ops_manage_note(role).is_none() && ops_migration_ready(holdings, holding_id, reason)
}

pub fn ops_provision_key(draft: &ProvisionHoldingDraft) -> String {
    wire_command_key(
        "admin-platform-provision-holding",
        &[
            &draft.holding_id,
            &draft.slug,
            &draft.display_name,
            &draft.write_binding,
            &draft.read_binding,
            &draft.files_binding,
            &draft.reason,
        ],
    )
}

pub fn ops_recover_key(draft: &RecoverDeadLetterDraft) -> String {
    wire_command_key(
        "admin-platform-recover-dead-letter",
        &[
            &draft.holding_id,
            &draft.event_id,
            &draft.expected_attempts.to_string(),
            draft.expected_last_error.as_deref().unwrap_or(""),
            &draft.reason,
        ],
    )
}

pub fn ops_migration_key(draft: &RunMigrationDraft) -> String {
    wire_command_key(
        "admin-platform-run-holding-migration",
        &[&draft.holding_id, MIGRATION_TRACK, &draft.reason],
    )
}

pub fn migration_should_hold(error: &AdminError) -> bool {
    retryable(error)
}

pub fn ops_migration_recovery_line(draft: &RunMigrationDraft, key: &str) -> String {
    format!(
        "The migration response for {} may have been lost. Replay reuses the original idempotency key {}; the server returns the durable receipt instead of running the migration again.",
        draft.holding_id, key
    )
}

pub fn ops_provision_row(row: &PlatformProvisionRow) -> Row {
    Row {
        id: row.id.clone(),
        title: row.display_name.clone(),
        sub: join_bits(&[&row.slug, &row.status, &row.holding_id]),
        amount: format!("v{}", row.version),
    }
}

pub fn ops_slot_row(row: &PlatformSlot) -> Row {
    let kind = if row.beta { "beta" } else { "standard" };
    Row {
        id: row.id.clone(),
        title: row.id.clone(),
        sub: join_bits(&[kind, &row.write_binding]),
        amount: String::new(),
    }
}

pub fn ops_holding_row(row: &PlatformHoldingOp) -> Row {
    Row {
        id: row.id.clone(),
        title: row.display_name.clone(),
        sub: join_bits(&[&row.slug, &row.status, &row.id]),
        amount: format!("{} pending", row.pending_events),
    }
}

pub fn ops_dead_row(row: &PlatformDeadLetterRow) -> Row {
    Row {
        id: row.id.clone(),
        title: row.event_type.clone(),
        sub: row.aggregate_id.clone(),
        amount: format!("{} attempts", row.attempts),
    }
}

pub fn ops_provision_rows(workspace: &OperationsWorkspace) -> Vec<Row> {
    workspace.provision_rows.iter().map(ops_provision_row).collect()
}

pub fn ops_slot_rows(workspace: &OperationsWorkspace) -> Vec<Row> {
    workspace.slots.iter().map(ops_slot_row).collect()
}

pub fn ops_holding_rows(workspace: &OperationsWorkspace) -> Vec<Row> {
    workspace.holdings.iter().map(ops_holding_row).collect()
}

pub fn ops_control_row(row: &ControlHealthRow) -> Row {
    Row {
        id: row.service.clone(),
        title: row.service.clone(),
        sub: row.details.clone(),
        amount: format!("heartbeat {}", row.heartbeat_at),
    }
}

pub fn ops_control_rows(workspace: &OperationsWorkspace) -> Vec<Row> {
    workspace.control_health.iter().map(ops_control_row).collect()
}

pub fn ops_holding_infrastructure_line(row: &PlatformHoldingOp) -> String {
    let heartbeat = row
        .job_heartbeat_at
        .map(|value| value.to_string())
        .unwrap_or_else(|| "none recorded".to_owned());
    let oldest = row
        .oldest_pending_at
        .map(|value| value.to_string())
        .unwrap_or_else(|| "none recorded".to_owned());
    format!(
        "{} infrastructure: jobs heartbeat {heartbeat} · oldest pending {oldest}",
        row.display_name
    )
}

pub fn ops_dead_rows(holding: &PlatformHoldingOp) -> Vec<Row> {
    holding.dead_letters.iter().map(ops_dead_row).collect()
}

pub fn ops_provision_line(result: &ProvisionHoldingResult) -> String {
    format!(
        "{} ({}) is now active.",
        result.display_name, result.slug
    )
}

pub fn ops_recover_line(result: &RecoverDeadLetterResult) -> String {
    format!(
        "Failed job {} in {} was queued again after {} attempts.",
        result.event_id, result.holding_id, result.previous_attempts
    )
}

fn ops_pending_names(pending: &[String]) -> String {
    let shown = pending.iter().take(8).cloned().collect::<Vec<_>>().join(", ");
    if pending.len() > 8 {
        format!("{shown} (+{} more)", pending.len() - 8)
    } else {
        shown
    }
}

pub fn ops_migration_line(result: &RunMigrationResult) -> String {
    if result.status != "succeeded" {
        return format!(
            "Migration {} for {} did not succeed ({}). Refresh Platform operations to see the durable receipt.",
            result.run_id, result.holding_id, result.status
        );
    }
    let pending = if result.pending.is_empty() {
        "0 pending".to_owned()
    } else {
        format!(
            "{} pending: {}",
            result.pending.len(),
            ops_pending_names(&result.pending)
        )
    };
    format!(
        "Migration {} for {} {}: {} applied before, {} after, {pending}.",
        result.run_id, result.holding_id, result.status, result.applied_before, result.applied_after
    )
}

pub fn ops_migration_state_line(row: &PlatformHoldingOp) -> String {
    if let Some(error) = &row.migration_error {
        return format!("{}: migration receipt unavailable ({error})", row.display_name);
    }
    let latest = row.migration_latest.as_deref().unwrap_or("none");
    let pending = if row.migration_pending.is_empty() {
        "0 pending".to_owned()
    } else {
        format!(
            "{} pending: {}",
            row.migration_pending.len(),
            ops_pending_names(&row.migration_pending)
        )
    };
    format!(
        "{}: {} · {} applied · latest {latest} · {pending}",
        row.display_name, row.migration_track, row.migration_applied
    )
}

pub fn readiness_reason_ready(reason: &str) -> bool {
    let reason = reason.trim();
    (3..=READINESS_REASON_LIMIT).contains(&reason.chars().count())
        && !reason.chars().any(|c| matches!(c, '\u{0000}'..='\u{001f}' | '\u{007f}'))
}

pub fn readiness_submit_note(can_submit: bool) -> Option<String> {
    if can_submit {
        None
    } else {
        Some(
            "Release submission needs the organization.manage permission in this workspace."
                .to_owned(),
        )
    }
}

pub fn readiness_revoke_note(
    can_submit: bool,
    release: Option<&ReadinessRelease>,
) -> Option<String> {
    if !can_submit {
        return readiness_submit_note(false);
    }
    if release.is_none() {
        return Some("No release has been submitted for review yet.".to_owned());
    }
    None
}

pub fn readiness_review_note(
    workspace: &ReadinessWorkspace,
    gate: &ReadinessGate,
) -> Option<String> {
    let Some(release) = &workspace.release else {
        return Some("No release has been submitted for review yet.".to_owned());
    };
    if !workspace.permissions.iter().any(|value| value == &gate.permission) {
        return Some(format!(
            "Reviewing {} needs the {} permission.",
            gate.id, gate.permission
        ));
    }
    if workspace.current_user_id.as_deref() == Some(release.requested_by.as_str()) {
        return Some(
            "The person who submitted this release cannot review it. An independent reviewer is required."
                .to_owned(),
        );
    }
    None
}

pub fn readiness_gate_row(row: &ReadinessGate) -> Row {
    Row {
        id: row.id.clone(),
        title: row.label.clone(),
        sub: join_bits(&[&row.owner, &row.permission, row.reviewer_id.as_deref().unwrap_or("")]),
        amount: row.state.clone(),
    }
}

pub fn readiness_evidence_row(row: &ReadinessEvidenceEntry) -> Row {
    Row {
        id: row.criterion_id.clone(),
        title: row.criterion_id.clone(),
        sub: row.summary.clone(),
        amount: format!("{} files", row.files.len()),
    }
}

pub fn readiness_files_text(text: &str) -> Option<Vec<ReadinessEvidenceFile>> {
    let mut files = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (reference, sha256) = line.rsplit_once('|')?;
        let reference = reference.trim();
        let sha256 = sha256.trim();
        if reference.is_empty()
            || reference.chars().count() > 1_000
            || sha256.chars().count() != 64
            || !sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            return None;
        }
        files.push(ReadinessEvidenceFile {
            reference: reference.to_owned(),
            sha256: sha256.to_owned(),
        });
    }
    if files.is_empty() || files.len() > READINESS_FILES_LIMIT {
        return None;
    }
    Some(files)
}

pub fn readiness_files_render(files: &[ReadinessEvidenceFile]) -> String {
    files
        .iter()
        .map(|file| format!("{}|{}", file.reference, file.sha256))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn readiness_submit_draft(
    scope_text: &str,
    software_version: &str,
    configuration_revision: &str,
    setup_version: &str,
    reason: &str,
    summaries: &BTreeMap<String, String>,
    files: &BTreeMap<String, String>,
) -> Option<ReadinessSubmitDraft> {
    let scope = ReadinessScope::parse(scope_text.trim())?;
    let software_version = software_version.trim();
    if software_version.is_empty() || software_version.chars().count() > 100 {
        return None;
    }
    let expected_configuration_revision: i64 = configuration_revision.trim().parse().ok()?;
    let expected_setup_version: i64 = setup_version.trim().parse().ok()?;
    if expected_configuration_revision < 0 || expected_setup_version < 1 {
        return None;
    }
    if !readiness_reason_ready(reason) {
        return None;
    }
    let mut evidence = Vec::with_capacity(scope.criteria().len());
    for (criterion_id, _) in scope.criteria() {
        let summary = summaries.get(*criterion_id)?;
        if !readiness_reason_ready(summary) {
            return None;
        }
        let parsed_files = readiness_files_text(files.get(*criterion_id)?)?;
        evidence.push(ReadinessEvidenceEntry {
            criterion_id: (*criterion_id).to_owned(),
            summary: summary.trim().to_owned(),
            files: parsed_files,
        });
    }
    Some(ReadinessSubmitDraft {
        scope,
        software_version: software_version.to_owned(),
        expected_configuration_revision,
        expected_setup_version,
        reason: reason.trim().to_owned(),
        evidence,
    })
}

pub fn readiness_submit_ready(
    scope_text: &str,
    software_version: &str,
    configuration_revision: &str,
    setup_version: &str,
    reason: &str,
    summaries: &BTreeMap<String, String>,
    files: &BTreeMap<String, String>,
) -> bool {
    readiness_submit_draft(
        scope_text,
        software_version,
        configuration_revision,
        setup_version,
        reason,
        summaries,
        files,
    )
    .is_some()
}

pub fn readiness_review_draft(
    expected_version: i64,
    criterion_id: &str,
    state_text: &str,
    reason: &str,
) -> Option<ReadinessReviewDraft> {
    if expected_version < 1 || readiness_criterion_permission(criterion_id).is_none() {
        return None;
    }
    let state = ReadinessReviewState::parse(state_text.trim())?;
    if !readiness_reason_ready(reason) {
        return None;
    }
    Some(ReadinessReviewDraft {
        expected_version,
        criterion_id: criterion_id.to_owned(),
        state,
        reason: reason.trim().to_owned(),
    })
}

pub fn readiness_review_ready(
    expected_version: i64,
    criterion_id: &str,
    state_text: &str,
    reason: &str,
) -> bool {
    readiness_review_draft(expected_version, criterion_id, state_text, reason).is_some()
}

pub fn readiness_revoke_draft(
    expected_version: i64,
    reason: &str,
) -> Option<ReadinessRevokeDraft> {
    if expected_version < 1 || !readiness_reason_ready(reason) {
        return None;
    }
    Some(ReadinessRevokeDraft {
        expected_version,
        reason: reason.trim().to_owned(),
    })
}

pub fn readiness_revoke_ready(expected_version: i64, reason: &str) -> bool {
    readiness_revoke_draft(expected_version, reason).is_some()
}

pub fn readiness_submit_key(draft: &ReadinessSubmitDraft) -> String {
    let mut parts = vec![
        draft.scope.version().to_owned(),
        draft.software_version.trim().to_owned(),
        draft.expected_configuration_revision.to_string(),
        draft.expected_setup_version.to_string(),
        draft.reason.trim().to_owned(),
    ];
    for entry in &draft.evidence {
        let files = entry
            .files
            .iter()
            .map(|file| format!("{}|{}", file.reference, file.sha256))
            .collect::<Vec<_>>()
            .join(",");
        parts.push(format!("{}|{}|{}", entry.criterion_id, entry.summary.trim(), files));
    }
    let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
    wire_command_key("admin-readiness-submit", &refs)
}

pub fn readiness_review_key(id: &str, draft: &ReadinessReviewDraft) -> String {
    wire_command_key(
        "admin-readiness-review",
        &[
            id,
            &draft.expected_version.to_string(),
            &draft.criterion_id,
            draft.state.as_str(),
            draft.reason.trim(),
        ],
    )
}

pub fn readiness_revoke_key(id: &str, draft: &ReadinessRevokeDraft) -> String {
    wire_command_key(
        "admin-readiness-revoke",
        &[id, &draft.expected_version.to_string(), draft.reason.trim()],
    )
}

pub fn readiness_submit_line(receipt: &ReadinessSubmitReceipt) -> String {
    format!("Release {} submitted — version {}.", receipt.id, receipt.version)
}

pub fn readiness_review_line(receipt: &ReadinessReviewReceipt) -> String {
    format!(
        "Criterion {} marked {} on release {} — version {}.",
        receipt.criterion_id, receipt.state, receipt.id, receipt.version
    )
}

pub fn readiness_revoke_line(receipt: &ReadinessRevokeReceipt) -> String {
    format!("Release {} revoked — version {}.", receipt.id, receipt.version)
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

fn account_people_view(
    org: &TechnologyOrganizationWorkspace,
    iam: &IamWorkspace,
) -> Element {
    let rows = account_people_rows(org, iam);
    rsx! {
        h2 { class: "ad-h2", "People" }
        if rows.is_empty() {
            p { class: "ad-muted", "No people in this workspace." }
        } else {
            {row_list(&rows)}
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

fn tech_workspace_view(workspace: &TechnologyWorkspace) -> Element {
    let (applications, operations) = tech_workspace_rows(workspace);
    rsx! {
        div {
            h2 { class: "ad-h2", "Applied packages" }
            if applications.is_empty() {
                p { class: "ad-muted", "No applied packages in this workspace." }
            } else {
                {row_list(&applications)}
            }
            h2 { class: "ad-h2", "Provisioning operations" }
            if operations.is_empty() {
                p { class: "ad-muted", "No provisioning operations in this workspace." }
            } else {
                {row_list(&operations)}
            }
        }
    }
}

fn tech_preview_view(preview: &ProvisioningPreview) -> Element {
    let employees: Vec<Row> = preview.employees.iter().map(tech_employee_row).collect();
    rsx! {
        div {
            h2 { class: "ad-h2", "Preview" }
            for warning in &preview.warnings {
                p { class: "ad-muted", "{warning}" }
            }
            if employees.is_empty() {
                p { class: "ad-muted", "No employees in this preview." }
            } else {
                {row_list(&employees)}
            }
            for employee in &preview.employees {
                div {
                    if !employee.added.is_empty() {
                        p { class: "ad-muted", "Adds · {employee.added.join(\", \")}" }
                    }
                    if !employee.removed.is_empty() {
                        p { class: "ad-muted", "Removes · {employee.removed.join(\", \")}" }
                    }
                    if !employee.retained.is_empty() {
                        p { class: "ad-muted", "Retained · {employee.retained.join(\", \")}" }
                    }
                }
            }
        }
    }
}

fn tech_field_preview_view(preview: &FieldSyncPreview) -> Element {
    let rows = tech_field_rows(preview);
    let title = if preview.person_name.is_empty() {
        "Field changes".to_owned()
    } else {
        format!("Field changes for {}", preview.person_name)
    };
    rsx! {
        div {
            h2 { class: "ad-h2", "{title}" }
            {row_list(&rows)}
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

fn row_view_label(row: &Row) -> String {
    join_bits(&["View", &row.title, &row.sub, &row.amount])
}

fn evidence_row(
    row: &Row,
    kind: RecordKind,
    detail: Signal<Option<(RecordKind, String)>>,
) -> Element {
    let view_label = row_view_label(row);
    let id = row.id.clone();
    let open = {
        let id = id.clone();
        Callback::new(move |_: MouseEvent| {
            let mut detail = detail;
            detail.set(evidence_detail(kind, &id));
        })
    };
    rsx! {
        li { class: "ad-row",
            span { class: "ad-row-title", "{row.title}" }
            span { class: "ad-muted", "{row.sub}" }
            if !row.amount.is_empty() {
                span { class: "ad-row-amount", "{row.amount}" }
            }
            span { class: "ad-row-actions",
                button {
                    class: "ad-btn ad-btn-ghost",
                    aria_label: "{view_label}",
                    onclick: open,
                    "View"
                }
            }
        }
    }
}

fn workspace_view(
    workspace: &EvidenceWorkspace,
    detail: Signal<Option<(RecordKind, String)>>,
) -> Element {
    let (invocations, sessions) = workspace_rows(workspace);
    rsx! {
        div {
            h2 { class: "ad-h2", "Invocations" }
            if invocations.is_empty() {
                p { class: "ad-muted", "No invocations in this workspace." }
            } else {
                ul { class: "ad-list",
                    for row in invocations.iter() {
                        {evidence_row(row, RecordKind::AgentInvocation, detail)}
                    }
                }
            }
            h2 { class: "ad-h2", "Sessions" }
            if sessions.is_empty() {
                p { class: "ad-muted", "No sessions in this workspace." }
            } else {
                ul { class: "ad-list",
                    for row in sessions.iter() {
                        {evidence_row(row, RecordKind::AgentSession, detail)}
                    }
                }
            }
        }
    }
}

fn governance_row(
    row: &Row,
    kind: RecordKind,
    detail: Signal<Option<(RecordKind, String)>>,
) -> Element {
    let view_label = row_view_label(row);
    let id = row.id.clone();
    let open = {
        let id = id.clone();
        Callback::new(move |_: MouseEvent| {
            let mut detail = detail;
            detail.set(governance_detail(kind, &id));
        })
    };
    rsx! {
        li { class: "ad-row",
            span { class: "ad-row-title", "{row.title}" }
            span { class: "ad-muted", "{row.sub}" }
            if !row.amount.is_empty() {
                span { class: "ad-row-amount", "{row.amount}" }
            }
            span { class: "ad-row-actions",
                button {
                    class: "ad-btn ad-btn-ghost",
                    aria_label: "{view_label}",
                    onclick: open,
                    "View"
                }
            }
        }
    }
}

fn governance_view(
    workspace: &GovernanceWorkspace,
    detail: Signal<Option<(RecordKind, String)>>,
) -> Element {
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
                ul { class: "ad-list",
                    for row in pools.iter() {
                        {governance_row(row, RecordKind::AgentPool, detail)}
                    }
                }
            }
            h2 { class: "ad-h2", "Agent assignments" }
            if assignments.is_empty() {
                p { class: "ad-muted", "No agent assignments in this workspace." }
            } else {
                ul { class: "ad-list",
                    for row in assignments.iter() {
                        {governance_row(row, RecordKind::AgentAssignment, detail)}
                    }
                }
            }
            h2 { class: "ad-h2", "Agent versions" }
            if versions.is_empty() {
                p { class: "ad-muted", "No agent versions in this workspace." }
            } else {
                ul { class: "ad-list",
                    for row in versions.iter() {
                        {governance_row(row, RecordKind::AgentVersion, detail)}
                    }
                }
            }
        }
    }
}

#[derive(Clone)]
struct AdmPort(Arc<dyn AdminPort>);

impl PartialEq for AdmPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

static PORT_SCOPES: OnceLock<Mutex<HashMap<usize, (usize, Weak<dyn AdminPort>)>>> =
    OnceLock::new();
static NEXT_PORT_SCOPE: AtomicUsize = AtomicUsize::new(1);

pub fn port_scope(port: &Arc<dyn AdminPort>) -> usize {
    let key = Arc::as_ptr(port).cast::<()>() as usize;
    let mut scopes = PORT_SCOPES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    scopes.retain(|_, (_, weak)| weak.upgrade().is_some());
    if let Some((id, weak)) = scopes.get(&key) {
        if let Some(live) = weak.upgrade() {
            if Arc::ptr_eq(&live, port) {
                return *id;
            }
        }
    }
    let id = NEXT_PORT_SCOPE.fetch_add(1, Ordering::Relaxed);
    scopes.insert(key, (id, Arc::downgrade(port)));
    id
}

pub fn scope_key(holding_slug: &str, port: &Arc<dyn AdminPort>) -> String {
    format!("{}\u{1f}{}", holding_slug, port_scope(port))
}

#[allow(non_snake_case)]
pub fn InvocationRecordSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if !agent_invocation_record_section_ok(&section) {
        return not_found_page("Agent invocation not found", &holding_slug);
    }
    match evidence_detail(RecordKind::AgentInvocation, &id) {
        Some((_, id)) => InvocationRecord(port, holding_slug, id),
        None => not_found_page("Agent invocation not found", &holding_slug),
    }
}

#[allow(non_snake_case)]
pub fn InvocationRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let scope = format!(
        "{}\u{1f}invocation\u{1f}{id}",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        InvocationRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn InvocationRecordBodyView(port: AdmPort, holding_slug: String, id: String) -> Element {
    invocation_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn invocation_record_body(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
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
    let index = match (*got).as_ref() {
        Some(Ok(None)) => true,
        Some(Err(error)) => detail_index_fallback(error),
        _ => false,
    };
    if index {
        return EvidenceWorkspaceScreen(port.clone(), holding_slug.clone());
    }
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
    let scope = format!("{}\u{1f}session\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        SessionRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn SessionRecordBodyView(port: AdmPort, holding_slug: String, id: String) -> Element {
    session_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn session_record_body(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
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
    let retry = {
        let receipt = receipt;
        let failed = failed;
        let draft = draft;
        Callback::new(move |_: ()| {
            let clears = {
                let held = record.read();
                match (*held).as_ref() {
                    Some(Err(error)) => session_load_clears(error),
                    _ => false,
                }
            };
            if clears {
                let mut receipt = receipt;
                receipt.set(None);
                let mut failed = failed;
                failed.set(None);
                let mut draft = draft;
                draft.set(None);
            }
            let mut r = record;
            r.restart();
        })
    };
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
    let index = match (*got).as_ref() {
        Some(Ok((None, _))) => true,
        Some(Err(error)) => detail_index_fallback(error),
        _ => false,
    };
    if index {
        return EvidenceWorkspaceScreen(port.clone(), holding_slug.clone());
    }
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
    let scope = format!("{}\u{1f}evidence", scope_key(&holding_slug, &port));
    rsx! {
        EvidenceWorkspaceBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn EvidenceWorkspaceBodyView(port: AdmPort, holding_slug: String) -> Element {
    evidence_workspace_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn evidence_workspace_body(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move { p.get_evidence_workspace().await }
    });
    let detail = use_signal(|| None::<(RecordKind, String)>);
    let back = {
        Callback::new(move |_: MouseEvent| {
            let mut detail = detail;
            detail.set(None);
        })
    };
    let open_detail = detail.read().clone();
    let got = workspace.read();
    let retry = Callback::new(move |_: ()| {
        let mut w = workspace;
        w.restart();
    });
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            match open_detail {
                Some((RecordKind::AgentInvocation, id)) => rsx! {
                    div { class: "ad-actions",
                        button {
                            class: "ad-btn ad-btn-ghost",
                            onclick: back,
                            "Back to Agent evidence"
                        }
                    }
                    {InvocationRecord(port.clone(), holding_slug.clone(), id)}
                },
                Some((RecordKind::AgentSession, id)) => rsx! {
                    div { class: "ad-actions",
                        button {
                            class: "ad-btn ad-btn-ghost",
                            onclick: back,
                            "Back to Agent evidence"
                        }
                    }
                    {SessionRecord(port.clone(), holding_slug.clone(), id)}
                },
                Some(_) => rsx! {},
                None => rsx! {
                    {head("Agent evidence", &holding_slug)}
                    section { class: "ad-card", aria_label: "Agent evidence workspace",
                        match view((*got).as_ref()) {
                            View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                            View::Fail(error) => fail_block(error, retry),
                            View::Ready(page) => workspace_view(page, detail),
                        }
                    }
                },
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
pub fn PoolRecordSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if !agent_pool_record_section_ok(&section) {
        return not_found_page("Agent pool not found", &holding_slug);
    }
    match governance_detail(RecordKind::AgentPool, &id) {
        Some((_, id)) => PoolRecord(port, holding_slug, id),
        None => not_found_page("Agent pool not found", &holding_slug),
    }
}

#[allow(non_snake_case)]
pub fn PoolRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let scope = format!("{}\u{1f}pool\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        PoolRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn PoolRecordBodyView(port: AdmPort, holding_slug: String, id: String) -> Element {
    pool_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn pool_record_body(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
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
    let index = match (*got).as_ref() {
        Some(Ok((None, _))) => true,
        Some(Err(error)) => detail_index_fallback(error),
        _ => false,
    };
    if index {
        return GovernanceWorkspaceScreen(port.clone(), holding_slug.clone());
    }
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
    let scope = format!(
        "{}\u{1f}assignment\u{1f}{id}",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        AssignmentRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn AssignmentRecordBodyView(port: AdmPort, holding_slug: String, id: String) -> Element {
    assignment_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn assignment_record_body(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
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
    let index = match (*got).as_ref() {
        Some(Ok((None, _))) => true,
        Some(Err(error)) => detail_index_fallback(error),
        _ => false,
    };
    if index {
        return GovernanceWorkspaceScreen(port.clone(), holding_slug.clone());
    }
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

#[allow(non_snake_case)]
pub fn AssignmentRecordSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if !assignment_record_section_ok(&section) {
        return not_found_page("Agent assignment not found", &holding_slug);
    }
    match governance_detail(RecordKind::AgentAssignment, &id) {
        Some((_, id)) => AssignmentRecord(port, holding_slug, id),
        None => not_found_page("Agent assignment not found", &holding_slug),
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
pub fn VersionRecordSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if !agent_version_record_section_ok(&section) {
        return not_found_page("Agent version not found", &holding_slug);
    }
    match governance_detail(RecordKind::AgentVersion, &id) {
        Some((_, id)) => VersionRecord(port, holding_slug, id),
        None => not_found_page("Agent version not found", &holding_slug),
    }
}

#[allow(non_snake_case)]
pub fn VersionRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let scope = format!("{}\u{1f}version\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        VersionRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn VersionRecordBodyView(port: AdmPort, holding_slug: String, id: String) -> Element {
    version_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn version_record_body(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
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
    let index = match (*got).as_ref() {
        Some(Ok((None, _))) => true,
        Some(Err(error)) => detail_index_fallback(error),
        _ => false,
    };
    if index {
        return GovernanceWorkspaceScreen(port.clone(), holding_slug.clone());
    }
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
    let scope = format!("{}\u{1f}agent\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        AgentRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn AgentRecordBodyView(port: AdmPort, holding_slug: String, id: String) -> Element {
    agent_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn agent_record_body(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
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
    let index = match (*got).as_ref() {
        Some(Ok((None, _))) => true,
        Some(Err(error)) => detail_index_fallback(error),
        _ => false,
    };
    if index {
        return GovernanceWorkspaceScreen(port.clone(), holding_slug.clone());
    }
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

#[derive(Clone)]
struct PoolCreateDraft {
    name: String,
    user_ids: Vec<String>,
    key: String,
}

#[allow(non_snake_case)]
pub fn GovernanceWorkspaceScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}governance", scope_key(&holding_slug, &port));
    rsx! {
        GovernanceWorkspaceBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn GovernanceWorkspaceBodyView(port: AdmPort, holding_slug: String) -> Element {
    governance_workspace_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn governance_workspace_body(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move {
            let page = p.get_governance_workspace().await?;
            let access = p.access().await?;
            Ok((page, access))
        }
    });
    let detail = use_signal(|| None::<(RecordKind, String)>);
    let back = {
        Callback::new(move |_: MouseEvent| {
            let mut detail = detail;
            detail.set(None);
        })
    };
    let dismiss_assignment = {
        let detail = detail;
        let workspace = workspace;
        Callback::new(move |_: ()| {
            let mut detail = detail;
            detail.set(None);
            let mut w = workspace;
            w.restart();
        })
    };
    let close_assignment = {
        let dismiss_assignment = dismiss_assignment.clone();
        Callback::new(move |_: MouseEvent| dismiss_assignment.call(()))
    };
    let open_detail = detail.read().clone();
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
    let pool_name = use_signal(String::new);
    let pool_members_text = use_signal(String::new);
    let pool_draft = use_signal(|| None::<PoolCreateDraft>);
    let pool_receipt = use_signal(|| None::<PoolChange>);
    let pool_failed = use_signal(|| None::<AdminError>);
    let pool_applied = use_signal(|| None::<String>);
    let third = port.clone();
    let pool_write = use_resource(move || {
        let p = third.clone();
        async move {
            match pool_draft.read().clone() {
                Some(want) => {
                    p.create_pool(&want.name, &want.user_ids, &want.key)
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
    use_effect(move || {
        let mut pool_draft = pool_draft;
        let mut pool_receipt = pool_receipt;
        let mut pool_failed = pool_failed;
        let mut pool_applied = pool_applied;
        if pool_draft.read().is_none() {
            return;
        }
        let done = {
            let got = pool_write.read();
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
                if pool_applied.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                pool_applied.set(Some(fingerprint));
                pool_receipt.set(Some(change));
                pool_failed.set(None);
                pool_draft.set(None);
                let mut w = workspace;
                w.restart();
            }
            Ok(None) => {}
            Err(error) => {
                pool_failed.set(Some(error));
                pool_draft.set(None);
            }
        }
    });
    let on_pool_create = {
        let pool_draft = pool_draft;
        let pool_receipt = pool_receipt;
        let pool_failed = pool_failed;
        let pool_name = pool_name;
        let pool_members_text = pool_members_text;
        Callback::new(move |_: MouseEvent| {
            let mut pool_draft = pool_draft;
            let mut pool_receipt = pool_receipt;
            let mut pool_failed = pool_failed;
            let name_now = pool_name.read().clone();
            let members_now = pool_members_text.read().clone();
            if pool_draft.read().is_some() || !pool_create_ready(&name_now, &members_now) {
                return;
            }
            let held = {
                let got = workspace.read();
                match (*got).as_ref() {
                    Some(Ok((_, access))) if access.can_ai_manage() => Some(()),
                    _ => None,
                }
            };
            if held.is_none() {
                return;
            }
            let Some(user_ids) = pool_members(&members_now) else {
                return;
            };
            let key = pool_create_key(&name_now, &user_ids);
            pool_receipt.set(None);
            pool_failed.set(None);
            pool_draft.set(Some(PoolCreateDraft {
                name: name_now.trim().to_owned(),
                user_ids,
                key,
            }));
        })
    };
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
                    Some(Ok((_, access))) if access.can_ai_manage() => Some(()),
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
    let pool_name_now = pool_name.read().clone();
    let pool_members_now = pool_members_text.read().clone();
    let pool_busy = pool_draft.read().is_some();
    let pool_receipt_now = pool_receipt.read().clone();
    let pool_failed_now = pool_failed.read().clone();
    let pool_ready = pool_create_ready(&pool_name_now, &pool_members_now);
    let list_ready = matches!(view((*got).as_ref()), View::Ready(_));
    let listed: Vec<String> = match view((*got).as_ref()) {
        View::Ready((page, _)) => page
            .assignments
            .iter()
            .map(|row| row.id.clone())
            .collect(),
        _ => Vec::new(),
    };
    let assignment_overlay_id = assignment_overlay(&open_detail, list_ready, &listed);
    let assignment_open = assignment_overlay_id.is_some();
    let esc_assignment = dismiss_assignment;
    rsx! {
        div { class: "ad-root",
            onkeydown: move |evt| {
                if evt.key() == Key::Named(NamedKey::Escape) && assignment_open {
                    esc_assignment.call(());
                }
            },
            style { "{CSS}" }
            match open_detail {
                Some((RecordKind::AgentPool, id)) => rsx! {
                    div { class: "ad-actions",
                        button {
                            class: "ad-btn ad-btn-ghost",
                            onclick: back,
                            "Back to Agent governance"
                        }
                    }
                    {PoolRecord(port.clone(), holding_slug.clone(), id)}
                },
                Some((RecordKind::AgentAssignment, _)) => rsx! {
                    {head("Agent governance", &holding_slug)}
                    section { class: "ad-card", aria_label: "Agent governance workspace",
                        match view((*got).as_ref()) {
                            View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                            View::Fail(error) => fail_block(error, retry),
                            View::Ready((page, _access)) => rsx! { {governance_view(page, detail)} },
                        }
                    }
                    if let Some(overlay_id) = &assignment_overlay_id {
                        style { ".ad-overlay-backdrop{{position:fixed;inset:0;background:rgba(10,15,26,.45);z-index:40}}.ad-overlay{{position:fixed;top:0;right:0;height:100%;width:min(560px,100%);overflow:auto;z-index:41;margin:0;border-radius:0}}" }
                        div {
                            class: "ad-overlay-backdrop",
                            aria_hidden: "true",
                            onclick: close_assignment.clone(),
                        }
                        aside {
                            class: "ad-card ad-overlay",
                            role: "dialog",
                            aria_modal: "true",
                            aria_label: "Agent assignment",
                            div { class: "ad-actions",
                                button {
                                    class: "ad-btn ad-btn-ghost",
                                    aria_label: "Close agent assignment",
                                    onclick: close_assignment.clone(),
                                    "Close"
                                }
                                button {
                                    class: "ad-btn ad-btn-ghost",
                                    onclick: close_assignment.clone(),
                                    "Back to Agent governance"
                                }
                            }
                            {AssignmentRecord(port.clone(), holding_slug.clone(), overlay_id.clone())}
                            div { class: "ad-actions",
                                button {
                                    class: "ad-btn ad-btn-ghost",
                                    onclick: close_assignment,
                                    "Cancel"
                                }
                            }
                        }
                    }
                },
                Some((RecordKind::AgentVersion, id)) => rsx! {
                    div { class: "ad-actions",
                        button {
                            class: "ad-btn ad-btn-ghost",
                            onclick: back,
                            "Back to Agent governance"
                        }
                    }
                    {VersionRecord(port.clone(), holding_slug.clone(), id)}
                },
                Some(_) => rsx! {},
                None => rsx! {
                    {head("Agent governance", &holding_slug)}
                    section { class: "ad-card", aria_label: "Agent governance workspace",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready((page, access)) => {
                        let ready = agent_create_ready(&name_now, &purpose_now);
                        rsx! {
                            {governance_view(page, detail)}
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
                                if !access.can_ai_manage() {
                                    p { class: "ad-muted", "Your role can view agents but cannot create them. Agent creation needs the ai.manage permission." }
                                }
                                button {
                                    class: "ad-btn",
                                    disabled: busy || !ready || !access.can_ai_manage(),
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
                            div { class: "ad-actions",
                                h2 { class: "ad-h2", "New agent pool" }
                                label { class: "ad-label", for: "ad-pool-name", "Pool name" }
                                input {
                                    id: "ad-pool-name",
                                    class: "ad-input",
                                    value: "{pool_name_now}",
                                    disabled: pool_busy,
                                    oninput: move |event| {
                                        let mut value = pool_name;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-pool-members", "Member user ids" }
                                input {
                                    id: "ad-pool-members",
                                    class: "ad-input",
                                    value: "{pool_members_now}",
                                    disabled: pool_busy,
                                    oninput: move |event| {
                                        let mut value = pool_members_text;
                                        value.set(event.value());
                                    },
                                }
                                if let Some(note) = pool_create_note(access) {
                                    p { class: "ad-muted", "{note}" }
                                }
                                button {
                                    class: "ad-btn",
                                    disabled: pool_busy || !pool_ready || !access.can_ai_manage(),
                                    onclick: on_pool_create,
                                    "Create pool"
                                }
                                if pool_busy {
                                    p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                }
                                if let Some(error) = &pool_failed_now {
                                    {write_fail(error, refresh)}
                                }
                                if let Some(change) = &pool_receipt_now {
                                    p { class: "ad-muted", role: "status",
                                        "Pool {change.id} created as {change.status} — version {change.version}."
                                    }
                                }
                            }
                        }
                    },
                }
            }
                },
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
pub fn IamAssignmentRecordSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if !iam_assignment_record_section_ok(&section) {
        return not_found_page("IAM assignment not found", &holding_slug);
    }
    IamAssignmentRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn IamAssignmentRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let scope = format!(
        "{}\u{1f}iam-assignment\u{1f}{id}",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        IamAssignmentRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn IamAssignmentRecordBodyView(port: AdmPort, holding_slug: String, id: String) -> Element {
    iam_assignment_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn iam_assignment_record_body(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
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
    let index = match (*got).as_ref() {
        Some(Ok((None, _))) => true,
        Some(Err(error)) => detail_index_fallback(error),
        _ => false,
    };
    if index {
        return IamWorkspaceScreen(port.clone(), holding_slug.clone());
    }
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
pub fn IamGroupRecordSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if !iam_group_record_section_ok(&section) {
        return not_found_page("IAM group not found", &holding_slug);
    }
    IamGroupRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn IamGroupRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let scope = format!(
        "{}\u{1f}iam-group\u{1f}{id}",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        IamGroupRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn IamGroupRecordBodyView(port: AdmPort, holding_slug: String, id: String) -> Element {
    iam_group_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn iam_group_record_body(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if iam_group_id_parts(&want).is_none() {
                return Ok((None, Access::none()));
            }
            let detail = p.get_record(RecordKind::IamGroup, &want).await?;
            let access = p.access().await?;
            Ok((detail, access))
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let index = match (*got).as_ref() {
        Some(Ok((None, _))) => iam_group_id_parts(&id).is_some(),
        _ => false,
    };
    if index {
        return IamWorkspaceScreen(port.clone(), holding_slug.clone());
    }
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("IAM group", &holding_slug)}
            section { class: "ad-card", aria_label: "IAM group record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready((Some(RecordDetail::IamGroup(row)), access))
                        if row.id == id.as_str()
                            && iam_group_id_parts(&row.id).is_some_and(|(connection_id, external_id)| {
                                connection_id == row.connection_id.as_str()
                                    && external_id == row.external_id.as_str()
                            }) =>
                    {
                        match iam_group_read_note(access) {
                            Some(note) => rsx! { p { class: "ad-muted", role: "alert", "{note}" } },
                            None => rsx! {
                                dl { class: "ad-fields",
                                    {field("Group", &row.id)}
                                    {field("Name", &row.name)}
                                    {field("Connection", &row.connection_id)}
                                    {field("External ID", &row.external_id)}
                                }
                            },
                        }
                    },
                    View::Ready(_) => not_found("IAM group not found"),
                }
            }
        }
    }
}

#[derive(Clone)]
struct IamUserDraft {
    action: IamUserAction,
    user_id: String,
    expected_version: i64,
    reason: String,
    key: String,
}

#[derive(Clone)]
struct IamRoleWant {
    draft: IamRoleDraft,
    key: String,
}

#[derive(Clone)]
struct IamReviewWant {
    review_id: String,
    draft: IamReviewDraft,
    key: String,
}

fn iam_role_want(
    id: &str,
    name: &str,
    version_text: &str,
    permissions: &str,
    grantable_permissions: &str,
    scopes: &str,
    reason: &str,
) -> Option<IamRoleWant> {
    let draft = iam_role_save_draft(
        id,
        name,
        version_text,
        permissions,
        grantable_permissions,
        scopes,
        reason,
    )?;
    let key = iam_role_save_key(&draft);
    Some(IamRoleWant { draft, key })
}

fn iam_review_want(
    review_id: &str,
    version_text: &str,
    decision: IamReviewDecision,
    reason: &str,
) -> Option<IamReviewWant> {
    if !iam_user_id_ready(review_id) {
        return None;
    }
    let expected_version = iam_user_version(version_text)?;
    if !iam_reason_ready(reason) {
        return None;
    }
    let draft = IamReviewDraft {
        expected_version,
        decision,
        reason: reason.trim().to_owned(),
    };
    let key = iam_review_key(review_id, &draft);
    Some(IamReviewWant {
        review_id: review_id.trim().to_owned(),
        draft,
        key,
    })
}

#[derive(Clone)]
struct InviteWant {
    person_id: String,
    draft: InviteDraft,
    key: String,
}

#[derive(Clone)]
struct InvitationWant {
    person_id: String,
    invitation_id: String,
    retry: bool,
    key: String,
}

fn invite_send_want(
    person_id: &str,
    role: &str,
    scope: &str,
    expires_at: &str,
) -> Option<InviteWant> {
    if !invite_ready(person_id, role, scope, expires_at) {
        return None;
    }
    let draft = invite_draft(role, scope, expires_at)?;
    let person_id = person_id.trim().to_owned();
    let key = invite_key(&person_id, &draft);
    Some(InviteWant {
        person_id,
        draft,
        key,
    })
}

fn invitation_want(retry: bool, person_id: &str, invitation_id: &str) -> Option<InvitationWant> {
    if !iam_user_id_ready(person_id) || !iam_user_id_ready(invitation_id) {
        return None;
    }
    let person_id = person_id.trim().to_owned();
    let invitation_id = invitation_id.trim().to_owned();
    let key = if retry {
        invitation_retry_key(&person_id, &invitation_id)
    } else {
        invitation_revoke_key(&person_id, &invitation_id)
    };
    Some(InvitationWant {
        person_id,
        invitation_id,
        retry,
        key,
    })
}

fn iam_user_draft(
    action: IamUserAction,
    user_id: &str,
    version_text: &str,
    reason: &str,
) -> Option<IamUserDraft> {
    if !iam_user_id_ready(user_id) {
        return None;
    }
    let user_id = user_id.trim().to_owned();
    match action {
        IamUserAction::RevokeSessions => Some(IamUserDraft {
            action,
            key: iam_user_sessions_key(&user_id),
            user_id,
            expected_version: 0,
            reason: String::new(),
        }),
        IamUserAction::Suspend | IamUserAction::Restore => {
            let expected_version = iam_user_version(version_text)?;
            if !iam_reason_ready(reason) {
                return None;
            }
            let reason = reason.trim().to_owned();
            let key = match action {
                IamUserAction::Suspend => {
                    iam_user_suspend_key(&user_id, expected_version, &reason)
                }
                _ => iam_user_restore_key(&user_id, expected_version, &reason),
            };
            Some(IamUserDraft {
                action,
                user_id,
                expected_version,
                reason,
                key,
            })
        }
    }
}

fn invitation_row_actions(
    access: &Access,
    row: &AccountInvitation,
    want: Signal<Option<InvitationWant>>,
    receipt: Signal<Option<InvitationReceipt>>,
    failed: Signal<Option<AdminError>>,
    busy: bool,
) -> Element {
    let retry_note = invitation_retry_note(access, row);
    let revoke_note = invitation_revoke_note(access, row);
    let person_id = row.person_id.clone();
    let invitation_id = row.id.clone();
    let on_retry = {
        let person_id = person_id.clone();
        let invitation_id = invitation_id.clone();
        Callback::new(move |_: MouseEvent| {
            let mut want = want;
            let mut receipt = receipt;
            let mut failed = failed;
            if want.read().is_some() {
                return;
            }
            let Some(want_now) = invitation_want(true, &person_id, &invitation_id) else {
                return;
            };
            receipt.set(None);
            failed.set(None);
            want.set(Some(want_now));
        })
    };
    let on_revoke = {
        let person_id = person_id.clone();
        let invitation_id = invitation_id.clone();
        Callback::new(move |_: MouseEvent| {
            let mut want = want;
            let mut receipt = receipt;
            let mut failed = failed;
            if want.read().is_some() {
                return;
            }
            let Some(want_now) = invitation_want(false, &person_id, &invitation_id) else {
                return;
            };
            receipt.set(None);
            failed.set(None);
            want.set(Some(want_now));
        })
    };
    rsx! {
        span { class: "ad-row-actions",
            if retry_note.is_none() {
                button {
                    class: "ad-btn ad-btn-ghost",
                    disabled: busy,
                    onclick: on_retry,
                    "Retry delivery"
                }
            }
            if revoke_note.is_none() {
                button {
                    class: "ad-btn ad-btn-ghost",
                    disabled: busy,
                    onclick: on_revoke,
                    "Revoke invitation"
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn IamWorkspaceScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}iam", scope_key(&holding_slug, &port));
    rsx! {
        IamWorkspaceBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn IamWorkspaceBodyView(port: AdmPort, holding_slug: String) -> Element {
    iam_workspace_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn iam_workspace_body(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move {
            let page = p.get_iam_workspace().await?;
            let access = p.access().await?;
            Ok((page, access))
        }
    });
    let user_id = use_signal(String::new);
    let member_version = use_signal(String::new);
    let reason = use_signal(String::new);
    let draft = use_signal(|| None::<IamUserDraft>);
    let receipt = use_signal(|| None::<IamUserChange>);
    let failed = use_signal(|| None::<AdminError>);
    let applied = use_signal(|| None::<String>);
    let role_id = use_signal(String::new);
    let role_name = use_signal(String::new);
    let role_version = use_signal(String::new);
    let role_permissions = use_signal(String::new);
    let role_grantable = use_signal(String::new);
    let role_scopes = use_signal(String::new);
    let role_reason = use_signal(String::new);
    let role_want = use_signal(|| None::<IamRoleWant>);
    let role_receipt = use_signal(|| None::<IamRoleSaveReceipt>);
    let role_failed = use_signal(|| None::<AdminError>);
    let role_applied = use_signal(|| None::<String>);
    let review_id = use_signal(String::new);
    let review_version = use_signal(String::new);
    let review_reason = use_signal(String::new);
    let review_want = use_signal(|| None::<IamReviewWant>);
    let review_receipt = use_signal(|| None::<IamReviewReceipt>);
    let review_failed = use_signal(|| None::<AdminError>);
    let review_applied = use_signal(|| None::<String>);
    let invite_person = use_signal(String::new);
    let invite_role = use_signal(String::new);
    let invite_scope = use_signal(String::new);
    let invite_expires = use_signal(String::new);
    let invite_want = use_signal(|| None::<InviteWant>);
    let invite_receipt = use_signal(|| None::<InviteReceipt>);
    let invite_failed = use_signal(|| None::<AdminError>);
    let invite_applied = use_signal(|| None::<String>);
    let invitation_want = use_signal(|| None::<InvitationWant>);
    let invitation_receipt = use_signal(|| None::<InvitationReceipt>);
    let invitation_failed = use_signal(|| None::<AdminError>);
    let invitation_applied = use_signal(|| None::<String>);
    let invitations_asked = use_signal(|| false);
    let second = port.clone();
    let write = use_resource(move || {
        let p = second.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => {
                    let got = match want.action {
                        IamUserAction::Suspend => {
                            p.suspend_iam_user(
                                &want.user_id,
                                want.expected_version,
                                &want.reason,
                                &want.key,
                            )
                            .await
                        }
                        IamUserAction::Restore => {
                            p.restore_iam_user(
                                &want.user_id,
                                want.expected_version,
                                &want.reason,
                                &want.key,
                            )
                            .await
                        }
                        IamUserAction::RevokeSessions => {
                            p.revoke_iam_user_sessions(&want.user_id, &want.key).await
                        }
                    };
                    got.map(Some)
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
                    change.action().as_str(),
                    change.user_id(),
                    iam_user_change_line(&change)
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
    let third = port.clone();
    let role_write = use_resource(move || {
        let p = third.clone();
        async move {
            let current = role_want.read().clone();
            match current {
                Some(want) => p.save_iam_role(&want.draft, &want.key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut role_want = role_want;
        let mut role_receipt = role_receipt;
        let mut role_failed = role_failed;
        let mut role_applied = role_applied;
        if role_want.read().is_none() {
            return;
        }
        let done = {
            let got = role_write.read();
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
                let fingerprint = iam_role_save_line(&change);
                if role_applied.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                role_applied.set(Some(fingerprint));
                role_receipt.set(Some(change));
                role_failed.set(None);
                role_want.set(None);
                let mut w = workspace;
                w.restart();
            }
            Ok(None) => {}
            Err(error) => {
                role_failed.set(Some(error));
                role_want.set(None);
            }
        }
    });
    let fourth = port.clone();
    let review_write = use_resource(move || {
        let p = fourth.clone();
        async move {
            let current = review_want.read().clone();
            match current {
                Some(want) => {
                    p.decide_iam_review(&want.review_id, &want.draft, &want.key)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut review_want = review_want;
        let mut review_receipt = review_receipt;
        let mut review_failed = review_failed;
        let mut review_applied = review_applied;
        if review_want.read().is_none() {
            return;
        }
        let done = {
            let got = review_write.read();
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
                let fingerprint = iam_review_line(&change);
                if review_applied.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                review_applied.set(Some(fingerprint));
                review_receipt.set(Some(change));
                review_failed.set(None);
                review_want.set(None);
                let mut w = workspace;
                w.restart();
            }
            Ok(None) => {}
            Err(error) => {
                review_failed.set(Some(error));
                review_want.set(None);
            }
        }
    });
    let fifth = port.clone();
    let invitations = use_resource(move || {
        let p = fifth.clone();
        async move {
            if !*invitations_asked.read() {
                return Ok(None);
            }
            p.get_account_invitations().await.map(Some)
        }
    });
    use_effect(move || {
        let mut invitations_asked = invitations_asked;
        if *invitations_asked.read() {
            return;
        }
        let got = workspace.read();
        if let Some(Ok((_, access))) = (*got).as_ref() {
            if invitation_note(access).is_none() {
                invitations_asked.set(true);
            }
        }
    });
    let sixth = port.clone();
    let invite_write = use_resource(move || {
        let p = sixth.clone();
        async move {
            let current = invite_want.read().clone();
            match current {
                Some(want) => p
                    .invite_person(&want.person_id, &want.draft, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut invite_want = invite_want;
        let mut invite_receipt = invite_receipt;
        let mut invite_failed = invite_failed;
        let mut invite_applied = invite_applied;
        if invite_want.read().is_none() {
            return;
        }
        let done = {
            let got = invite_write.read();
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
                let fingerprint = invite_line(&change);
                if invite_applied.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                invite_applied.set(Some(fingerprint));
                invite_receipt.set(Some(change));
                invite_failed.set(None);
                invite_want.set(None);
                let mut invitations = invitations;
                invitations.restart();
            }
            Ok(None) => {}
            Err(error) => {
                invite_failed.set(Some(error));
                invite_want.set(None);
            }
        }
    });
    let seventh = port.clone();
    let invitation_write = use_resource(move || {
        let p = seventh.clone();
        async move {
            let current = invitation_want.read().clone();
            match current {
                Some(want) => {
                    let got = if want.retry {
                        p.retry_invitation(&want.person_id, &want.invitation_id, &want.key)
                            .await
                    } else {
                        p.revoke_invitation(&want.person_id, &want.invitation_id, &want.key)
                            .await
                    };
                    got.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut invitation_want = invitation_want;
        let mut invitation_receipt = invitation_receipt;
        let mut invitation_failed = invitation_failed;
        let mut invitation_applied = invitation_applied;
        if invitation_want.read().is_none() {
            return;
        }
        let done = {
            let got = invitation_write.read();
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
                let fingerprint = invitation_change_line(&change);
                if invitation_applied.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                invitation_applied.set(Some(fingerprint));
                invitation_receipt.set(Some(change));
                invitation_failed.set(None);
                invitation_want.set(None);
                let mut invitations = invitations;
                invitations.restart();
            }
            Ok(None) => {}
            Err(error) => {
                invitation_failed.set(Some(error));
                invitation_want.set(None);
            }
        }
    });
    let seventh = port.clone();
    let people = use_resource(move || {
        let p = seventh.clone();
        async move { p.get_technology_organization().await }
    });
    let on_role_save = {
        let role_id = role_id;
        let role_name = role_name;
        let role_version = role_version;
        let role_permissions = role_permissions;
        let role_grantable = role_grantable;
        let role_scopes = role_scopes;
        let role_reason = role_reason;
        let role_want = role_want;
        let role_receipt = role_receipt;
        let role_failed = role_failed;
        Callback::new(move |_: MouseEvent| {
            let mut role_want = role_want;
            let mut role_receipt = role_receipt;
            let mut role_failed = role_failed;
            if role_want.read().is_some() {
                return;
            }
            let Some(want) = iam_role_want(
                &role_id.read().clone(),
                &role_name.read().clone(),
                &role_version.read().clone(),
                &role_permissions.read().clone(),
                &role_grantable.read().clone(),
                &role_scopes.read().clone(),
                &role_reason.read().clone(),
            ) else {
                return;
            };
            role_receipt.set(None);
            role_failed.set(None);
            role_want.set(Some(want));
        })
    };
    let on_review_approve = {
        let review_id = review_id;
        let review_version = review_version;
        let review_reason = review_reason;
        let review_want = review_want;
        let review_receipt = review_receipt;
        let review_failed = review_failed;
        Callback::new(move |_: MouseEvent| {
            let mut review_want = review_want;
            let mut review_receipt = review_receipt;
            let mut review_failed = review_failed;
            if review_want.read().is_some() {
                return;
            }
            let Some(want) = iam_review_want(
                &review_id.read().clone(),
                &review_version.read().clone(),
                IamReviewDecision::Approve,
                &review_reason.read().clone(),
            ) else {
                return;
            };
            review_receipt.set(None);
            review_failed.set(None);
            review_want.set(Some(want));
        })
    };
    let on_review_reject = {
        let review_id = review_id;
        let review_version = review_version;
        let review_reason = review_reason;
        let review_want = review_want;
        let review_receipt = review_receipt;
        let review_failed = review_failed;
        Callback::new(move |_: MouseEvent| {
            let mut review_want = review_want;
            let mut review_receipt = review_receipt;
            let mut review_failed = review_failed;
            if review_want.read().is_some() {
                return;
            }
            let Some(want) = iam_review_want(
                &review_id.read().clone(),
                &review_version.read().clone(),
                IamReviewDecision::Reject,
                &review_reason.read().clone(),
            ) else {
                return;
            };
            review_receipt.set(None);
            review_failed.set(None);
            review_want.set(Some(want));
        })
    };
    let on_invite = {
        let invite_person = invite_person;
        let invite_role = invite_role;
        let invite_scope = invite_scope;
        let invite_expires = invite_expires;
        let invite_want = invite_want;
        let invite_receipt = invite_receipt;
        let invite_failed = invite_failed;
        Callback::new(move |_: MouseEvent| {
            let mut invite_want = invite_want;
            let mut invite_receipt = invite_receipt;
            let mut invite_failed = invite_failed;
            if invite_want.read().is_some() {
                return;
            }
            let Some(want) = invite_send_want(
                &invite_person.read().clone(),
                &invite_role.read().clone(),
                &invite_scope.read().clone(),
                &invite_expires.read().clone(),
            ) else {
                return;
            };
            invite_receipt.set(None);
            invite_failed.set(None);
            invite_want.set(Some(want));
        })
    };
    let on_suspend = {
        let user_id = user_id;
        let member_version = member_version;
        let reason = reason;
        let draft = draft;
        let receipt = receipt;
        let failed = failed;
        Callback::new(move |_: MouseEvent| {
            let mut draft = draft;
            let mut receipt = receipt;
            let mut failed = failed;
            if draft.read().is_some() {
                return;
            }
            let user_now = user_id.read().clone();
            let version_now = member_version.read().clone();
            let reason_now = reason.read().clone();
            let Some(want) = iam_user_draft(
                IamUserAction::Suspend,
                &user_now,
                &version_now,
                &reason_now,
            ) else {
                return;
            };
            receipt.set(None);
            failed.set(None);
            draft.set(Some(want));
        })
    };
    let on_restore = {
        let user_id = user_id;
        let member_version = member_version;
        let reason = reason;
        let draft = draft;
        let receipt = receipt;
        let failed = failed;
        Callback::new(move |_: MouseEvent| {
            let mut draft = draft;
            let mut receipt = receipt;
            let mut failed = failed;
            if draft.read().is_some() {
                return;
            }
            let user_now = user_id.read().clone();
            let version_now = member_version.read().clone();
            let reason_now = reason.read().clone();
            let Some(want) = iam_user_draft(
                IamUserAction::Restore,
                &user_now,
                &version_now,
                &reason_now,
            ) else {
                return;
            };
            receipt.set(None);
            failed.set(None);
            draft.set(Some(want));
        })
    };
    let on_sessions = {
        let user_id = user_id;
        let member_version = member_version;
        let reason = reason;
        let draft = draft;
        let receipt = receipt;
        let failed = failed;
        Callback::new(move |_: MouseEvent| {
            let mut draft = draft;
            let mut receipt = receipt;
            let mut failed = failed;
            if draft.read().is_some() {
                return;
            }
            let user_now = user_id.read().clone();
            let version_now = member_version.read().clone();
            let reason_now = reason.read().clone();
            let Some(want) = iam_user_draft(
                IamUserAction::RevokeSessions,
                &user_now,
                &version_now,
                &reason_now,
            ) else {
                return;
            };
            receipt.set(None);
            failed.set(None);
            draft.set(Some(want));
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
    let role_refresh = {
        let failed = role_failed;
        Callback::new(move |_: ()| {
            let mut failed = failed;
            failed.set(None);
            let mut w = workspace;
            w.restart();
        })
    };
    let review_refresh = {
        let failed = review_failed;
        Callback::new(move |_: ()| {
            let mut failed = failed;
            failed.set(None);
            let mut w = workspace;
            w.restart();
        })
    };
    let user_now = user_id.read().clone();
    let version_now = member_version.read().clone();
    let reason_now = reason.read().clone();
    let busy = draft.read().is_some();
    let receipt_now = receipt.read().clone();
    let failed_now = failed.read().clone();
    let role_id_now = role_id.read().clone();
    let role_name_now = role_name.read().clone();
    let role_version_now = role_version.read().clone();
    let role_permissions_now = role_permissions.read().clone();
    let role_grantable_now = role_grantable.read().clone();
    let role_scopes_now = role_scopes.read().clone();
    let role_reason_now = role_reason.read().clone();
    let role_busy = role_want.read().is_some();
    let role_receipt_now = role_receipt.read().clone();
    let role_failed_now = role_failed.read().clone();
    let review_id_now = review_id.read().clone();
    let review_version_now = review_version.read().clone();
    let review_reason_now = review_reason.read().clone();
    let review_busy = review_want.read().is_some();
    let review_receipt_now = review_receipt.read().clone();
    let review_failed_now = review_failed.read().clone();
    let invite_person_now = invite_person.read().clone();
    let invite_role_now = invite_role.read().clone();
    let invite_scope_now = invite_scope.read().clone();
    let invite_expires_now = invite_expires.read().clone();
    let invite_busy = invite_want.read().is_some();
    let invite_receipt_now = invite_receipt.read().clone();
    let invite_failed_now = invite_failed.read().clone();
    let invitation_busy = invitation_want.read().is_some();
    let invitation_receipt_now = invitation_receipt.read().clone();
    let invitation_failed_now = invitation_failed.read().clone();
    let invitations_now = invitations.read();
    let invitations_retry = Callback::new(move |_: ()| {
        let mut invitations = invitations;
        invitations.restart();
    });
    let people_now = people.read();
    let people_retry = Callback::new(move |_: ()| {
        let mut people = people;
        people.restart();
    });
    let invite_refresh = {
        let failed = invite_failed;
        Callback::new(move |_: ()| {
            let mut failed = failed;
            failed.set(None);
            let mut invitations = invitations;
            invitations.restart();
        })
    };
    let invitation_refresh = {
        let failed = invitation_failed;
        Callback::new(move |_: ()| {
            let mut failed = failed;
            failed.set(None);
            let mut invitations = invitations;
            invitations.restart();
        })
    };
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("IAM assignments", &holding_slug)}
            section { class: "ad-card", aria_label: "IAM assignment workspace",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready((page, access)) => {
                        let note = iam_user_note(access);
                        let denied = note.is_some();
                        let users = iam_user_rows(page);
                        let versioned_ready = iam_user_id_ready(&user_now)
                            && iam_user_version(&version_now).is_some()
                            && iam_reason_ready(&reason_now);
                        let sessions_ready = iam_user_id_ready(&user_now);
                        let role_note = iam_role_save_note(access, &page.scope_kind);
                        let role_denied = role_note.is_some();
                        let role_ready = iam_role_save_ready(
                            &role_id_now,
                            &role_name_now,
                            &role_version_now,
                            &role_permissions_now,
                            &role_grantable_now,
                            &role_scopes_now,
                            &role_reason_now,
                        );
                        let review_note = iam_review_note(access);
                        let review_denied = review_note.is_some();
                        let review_ready = iam_review_ready(
                            &review_id_now,
                            &review_version_now,
                            &review_reason_now,
                        );
                        let invitation_view_note = invitation_note(access);
                        let invitation_manage = invitation_manage_note(access);
                        let invitation_denied = invitation_manage.is_some();
                        let invite_ready_now = invite_ready(
                            &invite_person_now,
                            &invite_role_now,
                            &invite_scope_now,
                            &invite_expires_now,
                        );
                        rsx! {
                            {iam_workspace_view(page)}
                            match view((*people_now).as_ref()) {
                                View::Wait => rsx! { h2 { class: "ad-h2", "People" } p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                                View::Fail(error) => rsx! { h2 { class: "ad-h2", "People" } {fail_block(error, people_retry)} },
                                View::Ready(org) => rsx! { {account_people_view(org, page)} },
                            }
                            h2 { class: "ad-h2", "Cross-company automation" }
                            {row_list(&automation_boundary_rows(access))}
                            if let Some(note) = automation_manage_note(access) {
                                p { class: "ad-muted", role: "status", "{note}" }
                            } else {
                                p { class: "ad-muted", role: "status", "This role can manage automatic cross-company actions in this deployment." }
                            }
                            h2 { class: "ad-h2", "Users" }
                            if users.is_empty() {
                                p { class: "ad-muted", "No users in this workspace." }
                            } else {
                                {row_list(&users)}
                            }
                            div { class: "ad-actions",
                                label { class: "ad-label", for: "ad-iam-user-id", "User ID" }
                                input {
                                    id: "ad-iam-user-id",
                                    class: "ad-input",
                                    value: "{user_now}",
                                    disabled: busy || denied,
                                    oninput: move |event| {
                                        let mut value = user_id;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-iam-user-version", "Member version" }
                                input {
                                    id: "ad-iam-user-version",
                                    class: "ad-input",
                                    value: "{version_now}",
                                    disabled: busy || denied,
                                    oninput: move |event| {
                                        let mut value = member_version;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-iam-user-reason", "Reason" }
                                input {
                                    id: "ad-iam-user-reason",
                                    class: "ad-input",
                                    value: "{reason_now}",
                                    disabled: busy || denied,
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
                                        disabled: busy || denied || !versioned_ready,
                                        onclick: on_suspend,
                                        "Suspend user"
                                    }
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: busy || denied || !versioned_ready,
                                        onclick: on_restore,
                                        "Propose restore"
                                    }
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: busy || denied || !sessions_ready,
                                        onclick: on_sessions,
                                        "Revoke company sessions"
                                    }
                                }
                                if busy {
                                    p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                }
                                if let Some(error) = &failed_now {
                                    {write_fail(error, refresh)}
                                }
                                if let Some(change) = &receipt_now {
                                    p { class: "ad-muted", role: "status", "{iam_user_change_line(change)}" }
                                }
                                h2 { class: "ad-h2", "Save role" }
                                label { class: "ad-label", for: "ad-iam-role-id", "Role ID (blank for a new role)" }
                                input {
                                    id: "ad-iam-role-id",
                                    class: "ad-input",
                                    value: "{role_id_now}",
                                    disabled: role_busy || role_denied,
                                    oninput: move |event| {
                                        let mut value = role_id;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-iam-role-name", "Role name" }
                                input {
                                    id: "ad-iam-role-name",
                                    class: "ad-input",
                                    value: "{role_name_now}",
                                    disabled: role_busy || role_denied,
                                    oninput: move |event| {
                                        let mut value = role_name;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-iam-role-version", "Role version" }
                                input {
                                    id: "ad-iam-role-version",
                                    class: "ad-input",
                                    value: "{role_version_now}",
                                    disabled: role_busy || role_denied,
                                    oninput: move |event| {
                                        let mut value = role_version;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-iam-role-permissions", "Permissions (comma separated)" }
                                input {
                                    id: "ad-iam-role-permissions",
                                    class: "ad-input",
                                    value: "{role_permissions_now}",
                                    disabled: role_busy || role_denied,
                                    oninput: move |event| {
                                        let mut value = role_permissions;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-iam-role-grantable", "Grantable permissions (comma separated)" }
                                input {
                                    id: "ad-iam-role-grantable",
                                    class: "ad-input",
                                    value: "{role_grantable_now}",
                                    disabled: role_busy || role_denied,
                                    oninput: move |event| {
                                        let mut value = role_grantable;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-iam-role-scopes", "Scopes (holding, branch or department)" }
                                input {
                                    id: "ad-iam-role-scopes",
                                    class: "ad-input",
                                    value: "{role_scopes_now}",
                                    disabled: role_busy || role_denied,
                                    oninput: move |event| {
                                        let mut value = role_scopes;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-iam-role-reason", "Reason" }
                                input {
                                    id: "ad-iam-role-reason",
                                    class: "ad-input",
                                    value: "{role_reason_now}",
                                    disabled: role_busy || role_denied,
                                    oninput: move |event| {
                                        let mut value = role_reason;
                                        value.set(event.value());
                                    },
                                }
                                if let Some(note) = &role_note {
                                    p { class: "ad-muted", "{note}" }
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: role_busy || role_denied || !role_ready,
                                        onclick: on_role_save,
                                        "Save role for review"
                                    }
                                }
                                if role_busy {
                                    p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                }
                                if let Some(error) = &role_failed_now {
                                    {write_fail(error, role_refresh)}
                                }
                                if let Some(change) = &role_receipt_now {
                                    p { class: "ad-muted", role: "status", "{iam_role_save_line(change)}" }
                                }
                                h2 { class: "ad-h2", "Decide review" }
                                label { class: "ad-label", for: "ad-iam-review-id", "Review ID" }
                                input {
                                    id: "ad-iam-review-id",
                                    class: "ad-input",
                                    value: "{review_id_now}",
                                    disabled: review_busy || review_denied,
                                    oninput: move |event| {
                                        let mut value = review_id;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-iam-review-version", "Review version" }
                                input {
                                    id: "ad-iam-review-version",
                                    class: "ad-input",
                                    value: "{review_version_now}",
                                    disabled: review_busy || review_denied,
                                    oninput: move |event| {
                                        let mut value = review_version;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-iam-review-reason", "Reason" }
                                input {
                                    id: "ad-iam-review-reason",
                                    class: "ad-input",
                                    value: "{review_reason_now}",
                                    disabled: review_busy || review_denied,
                                    oninput: move |event| {
                                        let mut value = review_reason;
                                        value.set(event.value());
                                    },
                                }
                                if let Some(note) = &review_note {
                                    p { class: "ad-muted", "{note}" }
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: review_busy || review_denied || !review_ready,
                                        onclick: on_review_approve,
                                        "Approve review"
                                    }
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: review_busy || review_denied || !review_ready,
                                        onclick: on_review_reject,
                                        "Reject review"
                                    }
                                }
                                if review_busy {
                                    p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                }
                                if let Some(error) = &review_failed_now {
                                    {write_fail(error, review_refresh)}
                                }
                                if let Some(change) = &review_receipt_now {
                                    p { class: "ad-muted", role: "status", "{iam_review_line(change)}" }
                                }
                            }
                            h2 { class: "ad-h2", "Account invitations" }
                            if let Some(note) = &invitation_view_note {
                                p { class: "ad-muted", "{note}" }
                            } else {
                                if let Some(note) = &invitation_manage {
                                    p { class: "ad-muted", "{note}" }
                                }
                                match view((*invitations_now).as_ref()) {
                                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                                    View::Fail(error) => rsx! { {fail_block(error, invitations_retry)} },
                                    View::Ready(None) => rsx! {},
                                    View::Ready(Some(list)) => rsx! {
                                        if list.is_empty() {
                                            p { class: "ad-muted", "No account invitations yet." }
                                        } else {
                                            ul { class: "ad-list",
                                                for invitation in list.iter() {
                                                    li { class: "ad-row",
                                                        span { class: "ad-row-title", "{invitation.email}" }
                                                        span { class: "ad-muted", "{invitation_row(invitation).sub}" }
                                                        span { class: "ad-row-amount", "{invitation_row(invitation).amount}" }
                                                        {invitation_row_actions(access, invitation, invitation_want, invitation_receipt, invitation_failed, invitation_busy)}
                                                    }
                                                }
                                            }
                                        }
                                    },
                                }
                                div { class: "ad-actions",
                                    label { class: "ad-label", for: "ad-invite-person", "Person ID" }
                                    input {
                                        id: "ad-invite-person",
                                        class: "ad-input",
                                        value: "{invite_person_now}",
                                        disabled: invite_busy || invitation_denied,
                                        oninput: move |event| {
                                            let mut value = invite_person;
                                            value.set(event.value());
                                        },
                                    }
                                    label { class: "ad-label", for: "ad-invite-role", "Business role" }
                                    input {
                                        id: "ad-invite-role",
                                        class: "ad-input",
                                        value: "{invite_role_now}",
                                        disabled: invite_busy || invitation_denied,
                                        oninput: move |event| {
                                            let mut value = invite_role;
                                            value.set(event.value());
                                        },
                                    }
                                    label { class: "ad-label", for: "ad-invite-scope", "Scope (holding, branch or department)" }
                                    input {
                                        id: "ad-invite-scope",
                                        class: "ad-input",
                                        value: "{invite_scope_now}",
                                        disabled: invite_busy || invitation_denied,
                                        oninput: move |event| {
                                            let mut value = invite_scope;
                                            value.set(event.value());
                                        },
                                    }
                                    label { class: "ad-label", for: "ad-invite-expires", "Access expiry (YYYY-MM-DD)" }
                                    input {
                                        id: "ad-invite-expires",
                                        class: "ad-input",
                                        value: "{invite_expires_now}",
                                        disabled: invite_busy || invitation_denied,
                                        oninput: move |event| {
                                            let mut value = invite_expires;
                                            value.set(event.value());
                                        },
                                    }
                                    div { class: "ad-action-row",
                                        button {
                                            class: "ad-btn ad-btn-ghost",
                                            disabled: invite_busy || invitation_denied || !invite_ready_now,
                                            onclick: on_invite,
                                            "Send invitation"
                                        }
                                    }
                                    if invite_busy {
                                        p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                    }
                                    if let Some(error) = &invite_failed_now {
                                        {write_fail(error, invite_refresh)}
                                    }
                                    if let Some(change) = &invite_receipt_now {
                                        p { class: "ad-muted", role: "status", "{invite_line(change)}" }
                                    }
                                    if invitation_busy {
                                        p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                    }
                                    if let Some(error) = &invitation_failed_now {
                                        {write_fail(error, invitation_refresh)}
                                    }
                                    if let Some(change) = &invitation_receipt_now {
                                        p { class: "ad-muted", role: "status", "{invitation_change_line(change)}" }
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
struct TechPreviewDraft {
    draft: ProvisioningDraft,
    key: String,
}

#[derive(Clone)]
struct TechApplyDraft {
    draft: ProvisioningDraft,
    token: String,
    key: String,
}

#[derive(Clone)]
struct TechRetryDraft {
    id: String,
    expected_version: i64,
    key: String,
}

#[derive(Clone)]
struct TechFieldPreviewDraft {
    draft: FieldSyncDraft,
    key: String,
}

#[derive(Clone)]
struct TechFieldSyncDraft {
    draft: FieldSyncDraft,
    token: String,
    key: String,
}

#[allow(non_snake_case)]
pub fn TechnologyWorkspaceScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}technology", scope_key(&holding_slug, &port));
    rsx! {
        TechnologyWorkspaceBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn TechnologyWorkspaceBodyView(port: AdmPort, holding_slug: String) -> Element {
    technology_workspace_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn technology_workspace_body(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move {
            let page = p.get_technology_workspace().await?;
            let access = p.access().await?;
            Ok((page, access))
        }
    });
    let engagements = use_signal(String::new);
    let source_kind = use_signal(|| "position".to_owned());
    let package_id = use_signal(String::new);
    let revision = use_signal(String::new);
    let exclude = use_signal(String::new);
    let valid_until = use_signal(String::new);
    let restore_access = use_signal(|| false);
    let revoke_only = use_signal(|| false);
    let revoke_ids = use_signal(String::new);
    let reason = use_signal(String::new);
    let preview_draft = use_signal(|| None::<TechPreviewDraft>);
    let previewed_draft = use_signal(|| None::<ProvisioningDraft>);
    let held_preview = use_signal(|| None::<ProvisioningPreview>);
    let preview_failed = use_signal(|| None::<AdminError>);
    let preview_applied = use_signal(|| None::<String>);
    let apply_draft = use_signal(|| None::<TechApplyDraft>);
    let apply_receipt = use_signal(|| None::<ProvisioningChange>);
    let apply_failed = use_signal(|| None::<AdminError>);
    let apply_applied = use_signal(|| None::<String>);
    let retry_draft = use_signal(|| None::<TechRetryDraft>);
    let retry_receipt = use_signal(|| None::<ProvisioningChange>);
    let retry_failed = use_signal(|| None::<AdminError>);
    let retry_applied = use_signal(|| None::<String>);
    let field_connection = use_signal(String::new);
    let field_person = use_signal(String::new);
    let field_direction = use_signal(|| "read".to_owned());
    let field_reason = use_signal(String::new);
    let field_preview_draft = use_signal(|| None::<TechFieldPreviewDraft>);
    let field_previewed_draft = use_signal(|| None::<FieldSyncDraft>);
    let field_held_preview = use_signal(|| None::<FieldSyncPreview>);
    let field_preview_failed = use_signal(|| None::<AdminError>);
    let field_preview_applied = use_signal(|| None::<String>);
    let field_sync_draft = use_signal(|| None::<TechFieldSyncDraft>);
    let field_receipt = use_signal(|| None::<FieldSyncReceipt>);
    let field_sync_failed = use_signal(|| None::<AdminError>);
    let field_sync_applied = use_signal(|| None::<String>);
    let second = port.clone();
    let preview_write = use_resource(move || {
        let p = second.clone();
        async move {
            match preview_draft.read().clone() {
                Some(want) => p
                    .preview_provisioning(&want.draft, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let third = port.clone();
    let apply_write = use_resource(move || {
        let p = third.clone();
        async move {
            match apply_draft.read().clone() {
                Some(want) => {
                    p.apply_provisioning(&want.draft, &want.token, &want.key)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let fourth = port.clone();
    let retry_write = use_resource(move || {
        let p = fourth.clone();
        async move {
            match retry_draft.read().clone() {
                Some(want) => {
                    p.retry_provisioning(&want.id, want.expected_version, &want.key)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let fifth = port.clone();
    let field_preview_write = use_resource(move || {
        let p = fifth.clone();
        async move {
            match field_preview_draft.read().clone() {
                Some(want) => p
                    .preview_field_sync(&want.draft, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let sixth = port.clone();
    let field_sync_write = use_resource(move || {
        let p = sixth.clone();
        async move {
            match field_sync_draft.read().clone() {
                Some(want) => {
                    p.sync_fields(&want.draft, &want.token, &want.key)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut preview_draft = preview_draft;
        let mut previewed_draft = previewed_draft;
        let mut held_preview = held_preview;
        let mut preview_failed = preview_failed;
        let mut preview_applied = preview_applied;
        let Some(want) = preview_draft.read().clone() else {
            return;
        };
        let done = {
            let got = preview_write.read();
            match (*got).as_ref() {
                None => None,
                Some(Ok(preview)) => Some(Ok(preview.clone())),
                Some(Err(error)) => Some(Err(error.clone())),
            }
        };
        let Some(done) = done else { return };
        match done {
            Ok(Some(preview)) => {
                if preview_applied.read().as_deref() == Some(preview.token.as_str()) {
                    return;
                }
                preview_applied.set(Some(preview.token.clone()));
                previewed_draft.set(Some(want.draft));
                held_preview.set(Some(preview));
                preview_failed.set(None);
                preview_draft.set(None);
            }
            Ok(None) => {}
            Err(error) => {
                preview_failed.set(Some(error));
                preview_draft.set(None);
            }
        }
    });
    use_effect(move || {
        let mut apply_draft = apply_draft;
        let mut apply_receipt = apply_receipt;
        let mut apply_failed = apply_failed;
        let mut apply_applied = apply_applied;
        let mut held_preview = held_preview;
        let mut previewed_draft = previewed_draft;
        if apply_draft.read().is_none() {
            return;
        }
        let done = {
            let got = apply_write.read();
            match (*got).as_ref() {
                None => None,
                Some(Ok(change)) => Some(Ok(change.clone())),
                Some(Err(error)) => Some(Err(error.clone())),
            }
        };
        let Some(done) = done else { return };
        match done {
            Ok(Some(change)) => {
                let fingerprint = format!(
                    "{}:{}:{}",
                    change.id,
                    change.status,
                    change.reviews.len()
                );
                if apply_applied.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                apply_applied.set(Some(fingerprint));
                apply_receipt.set(Some(change));
                apply_failed.set(None);
                apply_draft.set(None);
                held_preview.set(None);
                previewed_draft.set(None);
                let mut w = workspace;
                w.restart();
            }
            Ok(None) => {}
            Err(error) => {
                apply_failed.set(Some(error));
                apply_draft.set(None);
            }
        }
    });
    use_effect(move || {
        let mut retry_draft = retry_draft;
        let mut retry_receipt = retry_receipt;
        let mut retry_failed = retry_failed;
        let mut retry_applied = retry_applied;
        if retry_draft.read().is_none() {
            return;
        }
        let done = {
            let got = retry_write.read();
            match (*got).as_ref() {
                None => None,
                Some(Ok(change)) => Some(Ok(change.clone())),
                Some(Err(error)) => Some(Err(error.clone())),
            }
        };
        let Some(done) = done else { return };
        match done {
            Ok(Some(change)) => {
                let fingerprint = format!("{}:{}", change.id, change.status);
                if retry_applied.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                retry_applied.set(Some(fingerprint));
                retry_receipt.set(Some(change));
                retry_failed.set(None);
                retry_draft.set(None);
                let mut w = workspace;
                w.restart();
            }
            Ok(None) => {}
            Err(error) => {
                retry_failed.set(Some(error));
                retry_draft.set(None);
            }
        }
    });
    use_effect(move || {
        let mut field_preview_draft = field_preview_draft;
        let mut field_previewed_draft = field_previewed_draft;
        let mut field_held_preview = field_held_preview;
        let mut field_preview_failed = field_preview_failed;
        let mut field_preview_applied = field_preview_applied;
        let Some(want) = field_preview_draft.read().clone() else {
            return;
        };
        let done = {
            let got = field_preview_write.read();
            match (*got).as_ref() {
                None => None,
                Some(Ok(preview)) => Some(Ok(preview.clone())),
                Some(Err(error)) => Some(Err(error.clone())),
            }
        };
        let Some(done) = done else { return };
        match done {
            Ok(Some(preview)) => {
                if field_preview_applied.read().as_deref() == Some(preview.token.as_str()) {
                    return;
                }
                field_preview_applied.set(Some(preview.token.clone()));
                field_previewed_draft.set(Some(want.draft));
                field_held_preview.set(Some(preview));
                field_preview_failed.set(None);
                field_preview_draft.set(None);
            }
            Ok(None) => {}
            Err(error) => {
                field_preview_failed.set(Some(error));
                field_preview_draft.set(None);
            }
        }
    });
    use_effect(move || {
        let mut field_sync_draft = field_sync_draft;
        let mut field_receipt = field_receipt;
        let mut field_sync_failed = field_sync_failed;
        let mut field_sync_applied = field_sync_applied;
        let mut field_held_preview = field_held_preview;
        let mut field_previewed_draft = field_previewed_draft;
        if field_sync_draft.read().is_none() {
            return;
        }
        let done = {
            let got = field_sync_write.read();
            match (*got).as_ref() {
                None => None,
                Some(Ok(receipt)) => Some(Ok(receipt.clone())),
                Some(Err(error)) => Some(Err(error.clone())),
            }
        };
        let Some(done) = done else { return };
        match done {
            Ok(Some(receipt)) => {
                let fingerprint = match &receipt {
                    FieldSyncReceipt::Read { id, token, .. } => {
                        format!("read:{id}:{token}")
                    }
                    FieldSyncReceipt::Write {
                        id,
                        review_id,
                        status,
                    } => format!("write:{id}:{review_id}:{status}"),
                };
                if field_sync_applied.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                field_sync_applied.set(Some(fingerprint));
                field_receipt.set(Some(receipt));
                field_sync_failed.set(None);
                field_sync_draft.set(None);
                field_held_preview.set(None);
                field_previewed_draft.set(None);
            }
            Ok(None) => {}
            Err(error) => {
                field_sync_failed.set(Some(error));
                field_sync_draft.set(None);
            }
        }
    });
    let on_preview = {
        let preview_draft = preview_draft;
        let preview_failed = preview_failed;
        Callback::new(move |_: MouseEvent| {
            let mut preview_draft = preview_draft;
            let mut preview_failed = preview_failed;
            if preview_draft.read().is_some() {
                return;
            }
            let held = {
                let got = workspace.read();
                match (*got).as_ref() {
                    Some(Ok((_, access))) => Some(access.clone()),
                    _ => None,
                }
            };
            let Some(access) = held else { return };
            if tech_provision_note(&access).is_some() {
                return;
            }
            let Some(draft) = tech_draft(
                &engagements.read().clone(),
                &source_kind.read().clone(),
                &package_id.read().clone(),
                &revision.read().clone(),
                &exclude.read().clone(),
                &valid_until.read().clone(),
                *restore_access.read(),
                *revoke_only.read(),
                &revoke_ids.read().clone(),
                &reason.read().clone(),
            ) else {
                return;
            };
            let key = tech_preview_key(&draft);
            preview_failed.set(None);
            preview_draft.set(Some(TechPreviewDraft { draft, key }));
        })
    };
    let on_apply = {
        let apply_draft = apply_draft;
        let apply_receipt = apply_receipt;
        let apply_failed = apply_failed;
        Callback::new(move |_: MouseEvent| {
            let mut apply_draft = apply_draft;
            let mut apply_receipt = apply_receipt;
            let mut apply_failed = apply_failed;
            if apply_draft.read().is_some() {
                return;
            }
            let held = {
                let got = workspace.read();
                match (*got).as_ref() {
                    Some(Ok((_, access))) => Some(access.clone()),
                    _ => None,
                }
            };
            let Some(access) = held else { return };
            if tech_provision_note(&access).is_some() {
                return;
            }
            let Some(draft) = previewed_draft.read().clone() else {
                return;
            };
            let Some(preview) = held_preview.read().clone() else {
                return;
            };
            let key = tech_apply_key(&draft, &preview.token);
            apply_receipt.set(None);
            apply_failed.set(None);
            apply_draft.set(Some(TechApplyDraft {
                draft,
                token: preview.token,
                key,
            }));
        })
    };
    let on_retry = {
        let retry_draft = retry_draft;
        let retry_receipt = retry_receipt;
        let retry_failed = retry_failed;
        Callback::new(move |(id, expected_version): (String, i64)| {
            let mut retry_draft = retry_draft;
            let mut retry_receipt = retry_receipt;
            let mut retry_failed = retry_failed;
            if retry_draft.read().is_some() {
                return;
            }
            let held = {
                let got = workspace.read();
                match (*got).as_ref() {
                    Some(Ok((page, access))) => {
                        let row = page
                            .operations
                            .iter()
                            .find(|row| row.id == id && row.version == expected_version)
                            .cloned();
                        row.map(|row| (row, access.clone()))
                    }
                    _ => None,
                }
            };
            let Some((row, access)) = held else {
                return;
            };
            if tech_retry_note(&access, &row).is_some() {
                return;
            }
            let key = tech_retry_key(&row.id, row.version);
            retry_receipt.set(None);
            retry_failed.set(None);
            retry_draft.set(Some(TechRetryDraft {
                id: row.id,
                expected_version: row.version,
                key,
            }));
        })
    };
    let on_field_preview = {
        let field_preview_draft = field_preview_draft;
        let field_preview_failed = field_preview_failed;
        let field_connection = field_connection;
        let field_person = field_person;
        let field_direction = field_direction;
        let field_reason = field_reason;
        Callback::new(move |_: MouseEvent| {
            let mut field_preview_draft = field_preview_draft;
            let mut field_preview_failed = field_preview_failed;
            if field_preview_draft.read().is_some() {
                return;
            }
            let held = {
                let got = workspace.read();
                match (*got).as_ref() {
                    Some(Ok((_, access))) => Some(access.clone()),
                    _ => None,
                }
            };
            let Some(access) = held else { return };
            if tech_field_note(&access).is_some() {
                return;
            }
            let Some(draft) = tech_field_draft(
                &field_connection.read().clone(),
                &field_person.read().clone(),
                &field_direction.read().clone(),
                &field_reason.read().clone(),
            ) else {
                return;
            };
            let key = tech_field_preview_key(&draft);
            field_preview_failed.set(None);
            field_preview_draft.set(Some(TechFieldPreviewDraft { draft, key }));
        })
    };
    let on_field_sync = {
        let field_sync_draft = field_sync_draft;
        let field_receipt = field_receipt;
        let field_sync_failed = field_sync_failed;
        Callback::new(move |_: MouseEvent| {
            let mut field_sync_draft = field_sync_draft;
            let mut field_receipt = field_receipt;
            let mut field_sync_failed = field_sync_failed;
            if field_sync_draft.read().is_some() {
                return;
            }
            let held = {
                let got = workspace.read();
                match (*got).as_ref() {
                    Some(Ok((_, access))) => Some(access.clone()),
                    _ => None,
                }
            };
            let Some(access) = held else { return };
            if tech_field_note(&access).is_some() {
                return;
            }
            let Some(draft) = field_previewed_draft.read().clone() else {
                return;
            };
            let Some(preview) = field_held_preview.read().clone() else {
                return;
            };
            let key = tech_field_sync_key(&draft, &preview.token);
            field_receipt.set(None);
            field_sync_failed.set(None);
            field_sync_draft.set(Some(TechFieldSyncDraft {
                draft,
                token: preview.token,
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
        let apply_failed = apply_failed;
        let preview_failed = preview_failed;
        let retry_failed = retry_failed;
        Callback::new(move |_: ()| {
            let mut apply_failed = apply_failed;
            let mut preview_failed = preview_failed;
            let mut retry_failed = retry_failed;
            apply_failed.set(None);
            preview_failed.set(None);
            retry_failed.set(None);
            let mut w = workspace;
            w.restart();
        })
    };
    let engagements_now = engagements.read().clone();
    let source_now = source_kind.read().clone();
    let package_now = package_id.read().clone();
    let revision_now = revision.read().clone();
    let exclude_now = exclude.read().clone();
    let valid_until_now = valid_until.read().clone();
    let restore_now = *restore_access.read();
    let revoke_only_now = *revoke_only.read();
    let revoke_ids_now = revoke_ids.read().clone();
    let reason_now = reason.read().clone();
    let busy = preview_draft.read().is_some()
        || apply_draft.read().is_some()
        || retry_draft.read().is_some();
    let held_preview_now = held_preview.read().clone();
    let apply_receipt_now = apply_receipt.read().clone();
    let apply_failed_now = apply_failed.read().clone();
    let preview_failed_now = preview_failed.read().clone();
    let retry_receipt_now = retry_receipt.read().clone();
    let retry_failed_now = retry_failed.read().clone();
    let field_connection_now = field_connection.read().clone();
    let field_person_now = field_person.read().clone();
    let field_direction_now = field_direction.read().clone();
    let field_reason_now = field_reason.read().clone();
    let busy_field = field_preview_draft.read().is_some() || field_sync_draft.read().is_some();
    let field_held_preview_now = field_held_preview.read().clone();
    let field_receipt_now = field_receipt.read().clone();
    let field_sync_failed_now = field_sync_failed.read().clone();
    let field_preview_failed_now = field_preview_failed.read().clone();
    let field_receipt_line = match &field_receipt_now {
        Some(FieldSyncReceipt::Read { id, impact, .. }) => Some(format!(
            "Person {id} synced from the directory — {} added, {} removed, {} access removed.",
            impact.members_added.len(),
            impact.members_removed.len(),
            impact.access_removed.len()
        )),
        Some(FieldSyncReceipt::Write {
            id,
            review_id,
            status,
        }) => Some(format!(
            "Directory operation {id} {status} — review {review_id}."
        )),
        None => None,
    };
    let field_refresh = {
        let field_preview_failed = field_preview_failed;
        let field_sync_failed = field_sync_failed;
        Callback::new(move |_: ()| {
            let mut field_preview_failed = field_preview_failed;
            let mut field_sync_failed = field_sync_failed;
            field_preview_failed.set(None);
            field_sync_failed.set(None);
            let mut w = workspace;
            w.restart();
        })
    };
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Technology provisioning", &holding_slug)}
            section { class: "ad-card", aria_label: "Technology provisioning workspace",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready((page, access)) => {
                        let ready = tech_draft_ready(
                            &engagements_now,
                            &source_now,
                            &package_now,
                            &revision_now,
                            &exclude_now,
                            &valid_until_now,
                            restore_now,
                            revoke_only_now,
                            &revoke_ids_now,
                            &reason_now,
                        );
                        let note = tech_provision_note(access);
                        let field_ready = tech_field_draft_ready(
                            &field_connection_now,
                            &field_person_now,
                            &field_direction_now,
                            &field_reason_now,
                        );
                        let field_note = tech_field_note(access);
                        let retry_rows: Vec<(String, i64, Option<String>)> = page
                            .operations
                            .iter()
                            .filter(|row| row.resumable())
                            .map(|row| (row.id.clone(), row.version, tech_retry_note(access, row)))
                            .collect();
                        rsx! {
                            {tech_workspace_view(page)}
                            if !retry_rows.is_empty() {
                                div { class: "ad-actions",
                                    h2 { class: "ad-h2", "Resume operations" }
                                    for (op_id, op_version, op_note) in retry_rows {
                                        div { class: "ad-action-row",
                                            span { class: "ad-row-title", "{op_id}" }
                                            if let Some(op_note) = &op_note {
                                                span { class: "ad-muted", "{op_note}" }
                                            }
                                            button {
                                                class: "ad-btn ad-btn-ghost",
                                                disabled: busy || op_note.is_some(),
                                                onclick: move |_| on_retry.call((op_id.clone(), op_version)),
                                                "Retry operation"
                                            }
                                        }
                                    }
                                    if busy {
                                        p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                    }
                                    if let Some(error) = &retry_failed_now {
                                        {write_fail(error, refresh)}
                                    }
                                    if let Some(change) = &retry_receipt_now {
                                        p { class: "ad-muted", role: "status",
                                            "Operation {change.id} {change.status} saved."
                                        }
                                    }
                                }
                            }
                            div { class: "ad-actions",
                                h2 { class: "ad-h2", "Preview provisioning" }
                                label { class: "ad-label", for: "ad-tech-engagements", "Engagement IDs" }
                                input {
                                    id: "ad-tech-engagements",
                                    class: "ad-input",
                                    value: "{engagements_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = engagements;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-tech-source", "Source" }
                                select {
                                    id: "ad-tech-source",
                                    class: "ad-input",
                                    disabled: busy,
                                    onchange: move |event| {
                                        let mut value = source_kind;
                                        value.set(event.value());
                                    },
                                    option { value: "position", selected: source_now == "position", "Position" }
                                    option { value: "supplemental", selected: source_now == "supplemental", "Supplemental package" }
                                }
                                label { class: "ad-label", for: "ad-tech-package", "Package ID" }
                                input {
                                    id: "ad-tech-package",
                                    class: "ad-input",
                                    value: "{package_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = package_id;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-tech-revision", "Package revision" }
                                input {
                                    id: "ad-tech-revision",
                                    class: "ad-input",
                                    value: "{revision_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = revision;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-tech-exclude", "Exclude resources" }
                                input {
                                    id: "ad-tech-exclude",
                                    class: "ad-input",
                                    value: "{exclude_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = exclude;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-tech-valid-until", "Access expiry (ms)" }
                                input {
                                    id: "ad-tech-valid-until",
                                    class: "ad-input",
                                    value: "{valid_until_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = valid_until;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-tech-restore", "Restore previous access" }
                                input {
                                    id: "ad-tech-restore",
                                    r#type: "checkbox",
                                    checked: restore_now,
                                    disabled: busy,
                                    onchange: move |event| {
                                        let mut value = restore_access;
                                        value.set(event.checked());
                                    },
                                }
                                label { class: "ad-label", for: "ad-tech-revoke-only", "Revoke only" }
                                input {
                                    id: "ad-tech-revoke-only",
                                    r#type: "checkbox",
                                    checked: revoke_only_now,
                                    disabled: busy,
                                    onchange: move |event| {
                                        let mut value = revoke_only;
                                        value.set(event.checked());
                                    },
                                }
                                label { class: "ad-label", for: "ad-tech-revoke-ids", "Revoke application IDs" }
                                input {
                                    id: "ad-tech-revoke-ids",
                                    class: "ad-input",
                                    value: "{revoke_ids_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = revoke_ids;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-tech-reason", "Reason" }
                                input {
                                    id: "ad-tech-reason",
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
                                        onclick: on_preview,
                                        "Preview provisioning"
                                    }
                                }
                                if busy {
                                    p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                }
                                if let Some(error) = &preview_failed_now {
                                    {write_fail(error, refresh)}
                                }
                                if let Some(preview) = &held_preview_now {
                                    {tech_preview_view(preview)}
                                    div { class: "ad-action-row",
                                        button {
                                            class: "ad-btn",
                                            disabled: busy || note.is_some(),
                                            onclick: on_apply,
                                            "Apply provisioning"
                                        }
                                    }
                                }
                                if let Some(error) = &apply_failed_now {
                                    {write_fail(error, refresh)}
                                }
                                if let Some(change) = &apply_receipt_now {
                                    p { class: "ad-muted", role: "status",
                                        "Provisioning operation {change.id} {change.status} — {change.reviews.len()} reviews queued."
                                    }
                                }
                            }
                            div { class: "ad-actions",
                                h2 { class: "ad-h2", "Sync directory fields" }
                                label { class: "ad-label", for: "ad-tech-field-connection", "Directory connection ID" }
                                input {
                                    id: "ad-tech-field-connection",
                                    class: "ad-input",
                                    value: "{field_connection_now}",
                                    disabled: busy_field,
                                    oninput: move |event| {
                                        let mut value = field_connection;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-tech-field-person", "Person ID" }
                                input {
                                    id: "ad-tech-field-person",
                                    class: "ad-input",
                                    value: "{field_person_now}",
                                    disabled: busy_field,
                                    oninput: move |event| {
                                        let mut value = field_person;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", for: "ad-tech-field-direction", "Direction" }
                                select {
                                    id: "ad-tech-field-direction",
                                    class: "ad-input",
                                    disabled: busy_field,
                                    onchange: move |event| {
                                        let mut value = field_direction;
                                        value.set(event.value());
                                    },
                                    option { value: "read", selected: field_direction_now == "read", "Read from directory" }
                                    option { value: "write", selected: field_direction_now == "write", "Write to directory" }
                                }
                                label { class: "ad-label", for: "ad-tech-field-reason", "Reason" }
                                input {
                                    id: "ad-tech-field-reason",
                                    class: "ad-input",
                                    value: "{field_reason_now}",
                                    disabled: busy_field,
                                    oninput: move |event| {
                                        let mut value = field_reason;
                                        value.set(event.value());
                                    },
                                }
                                if let Some(note) = &field_note {
                                    p { class: "ad-muted", "{note}" }
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: busy_field || !field_ready || field_note.is_some(),
                                        onclick: on_field_preview,
                                        "Preview field sync"
                                    }
                                }
                                if busy_field {
                                    p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                }
                                if let Some(error) = &field_preview_failed_now {
                                    {write_fail(error, field_refresh)}
                                }
                                if let Some(preview) = &field_held_preview_now {
                                    {tech_field_preview_view(preview)}
                                    div { class: "ad-action-row",
                                        button {
                                            class: "ad-btn",
                                            disabled: busy_field || field_note.is_some(),
                                            onclick: on_field_sync,
                                            "Sync fields"
                                        }
                                    }
                                }
                                if let Some(error) = &field_sync_failed_now {
                                    {write_fail(error, field_refresh)}
                                }
                                if let Some(line) = &field_receipt_line {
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

fn brand_workspace_view(workspace: &BrandWorkspace, holding_owner: bool, preview: bool) -> Element {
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
                if preview && (workspace.can_manage || holding_owner) {
                    for draft in &workspace.drafts {
                        h3 { class: "ad-h3", "Draft version {draft.version} preview" }
                        {brand_identity_view(&draft.identity)}
                    }
                }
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
            if let Some(note) = brand_media_note(workspace.can_manage, holding_owner) {
                p { class: "ad-muted", "{note}" }
            } else if media.is_empty() {
                p { class: "ad-muted", "No approved Brand logos in this workspace." }
            } else {
                {row_list(&media)}
            }
        }
    }
}

fn billing_workspace_view(workspace: &BillingWorkspace) -> Element {
    let (periods, costs, invoices, audit) = billing_rows(workspace);
    let plans: Vec<Row> = workspace.plans.iter().map(billing_plan_row).collect();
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
            h2 { class: "ad-h2", "Plans" }
            if plans.is_empty() {
                p { class: "ad-muted", "No billing plans in this workspace." }
            } else {
                {row_list(&plans)}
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

fn billing_source_view(row: &BillingSource) -> Element {
    let amount = row.amount_satang.map(billing_money).unwrap_or_default();
    let verified = row
        .verified_provider_cost_satang
        .map(billing_money)
        .unwrap_or_default();
    rsx! {
        dl { class: "ad-fields",
            {field("Kind", row.kind.as_deref().unwrap_or(""))}
            {field("Description", row.description.as_deref().unwrap_or(""))}
            {field("Provider", row.provider.as_deref().unwrap_or(""))}
            {field("Funding source", row.funding_source.as_deref().unwrap_or(""))}
            {field("Request status", row.request_status.as_deref().unwrap_or(""))}
            {field("Gateway status", row.gateway_status.as_deref().unwrap_or(""))}
            {field("Measured quantity", row.measured_quantity.as_deref().unwrap_or(""))}
            {field("Amount", &amount)}
            {field("Verified provider cost", &verified)}
            {field("Reconciliation status", row.reconciliation_status.as_deref().unwrap_or(""))}
            {field("Statement", row.statement_id.as_deref().unwrap_or(""))}
            {field("Evidence", row.evidence_id.as_deref().unwrap_or(""))}
        }
    }
}

fn billing_line_view(row: &BillingLine) -> Element {
    let cost = row.cost_id.as_deref().unwrap_or("");
    rsx! {
        dl { class: "ad-fields",
            {field("Invoice", &row.invoice_id)}
            {field("Description", &row.description)}
            {field("Amount", &billing_money(row.amount_satang))}
            {field("Service start", &row.service_start.to_string())}
            {field("Service end", &row.service_end.to_string())}
            {field("Cost", cost)}
            {field("Simulated", if row.simulated { "Yes" } else { "No" })}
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

#[allow(non_snake_case)]
pub fn AccessSettingsScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}access-settings", scope_key(&holding_slug, &port));
    rsx! {
        AccessSettingsBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn AccessSettingsBodyView(port: AdmPort, holding_slug: String) -> Element {
    access_settings_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn access_settings_body(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let access_r = use_resource(move || {
        let p = first.clone();
        async move {
            let _ = p.get_iam_workspace().await;
            p.access().await
        }
    });
    let got = access_r.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = access_r;
        r.restart();
    });
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Access & security", &holding_slug)}
            section { class: "ad-card", aria_label: "Access settings workspace",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(access) => {
                        let note = settings_read_note(access);
                        let links = settings_link_rows(access);
                        rsx! {
                            if let Some(note) = &note {
                                p { class: "ad-muted", role: "alert", "{note}" }
                            }
                            if links.is_empty() && note.is_none() {
                                p { class: "ad-muted", "No pages are available for your selected work role." }
                            }
                            ul { class: "ad-list",
                                for link in &links {
                                    li { class: "ad-row",
                                        a { href: "/holdings/{holding_slug}/{link.id}", "{link.title}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ApprovalsTemplatesScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let scope = format!(
        "{}\u{1f}approvals-templates",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        ApprovalsTemplatesBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn ApprovalsTemplatesBodyView(port: AdmPort, holding_slug: String) -> Element {
    approvals_templates_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn approvals_templates_body(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let access_r = use_resource(move || {
        let p = first.clone();
        async move {
            let _ = p.get_iam_workspace().await;
            p.access().await
        }
    });
    let got = access_r.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = access_r;
        r.restart();
    });
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Approval routing templates", &holding_slug)}
            section { class: "ad-card", aria_label: "Approval routing templates workspace",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(access) => {
                        let note = approvals_templates_read_note(access);
                        rsx! {
                            if let Some(note) = &note {
                                p { class: "ad-muted", role: "alert", "{note}" }
                            }
                            if note.is_none() {
                                p { class: "ad-muted", role: "alert", "The native approval routing service is unavailable." }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ApprovalsScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let scope = format!(
        "{}\u{1f}approvals",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        ApprovalsBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn ApprovalsBodyView(port: AdmPort, holding_slug: String) -> Element {
    approvals_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn approvals_body(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let access_r = use_resource(move || {
        let p = first.clone();
        async move {
            let _ = p.get_iam_workspace().await;
            p.access().await
        }
    });
    let got = access_r.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = access_r;
        r.restart();
    });
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Approval routing", &holding_slug)}
            section { class: "ad-card", aria_label: "Approval routing workspace",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(access) => {
                        let note = approvals_read_note(access);
                        let links = approvals_link_rows(access);
                        rsx! {
                            if let Some(note) = &note {
                                p { class: "ad-muted", role: "alert", "{note}" }
                            }
                            if links.is_empty() && note.is_none() {
                                p { class: "ad-muted", "No pages are available for your selected work role." }
                            }
                            ul { class: "ad-list",
                                for link in &links {
                                    li { class: "ad-row",
                                        a { href: "/holdings/{holding_slug}/{link.id}", "{link.title}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn NotificationsScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}notifications", scope_key(&holding_slug, &port));
    rsx! {
        NotificationsBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn NotificationsBodyView(port: AdmPort, holding_slug: String) -> Element {
    notifications_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn notifications_body(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let access_r = use_resource(move || {
        let p = first.clone();
        async move { p.access().await }
    });
    let got = access_r.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = access_r;
        r.restart();
    });
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Notification settings", &holding_slug)}
            section { class: "ad-card", aria_label: "Notification settings workspace",
                p { class: "ad-muted", "Choose when this browser should show work alerts." }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(_access) => rsx! {
                        p { class: "ad-muted", role: "alert", "{notifications_unavailable_note()}" }
                    },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PilotFeaturesScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}pilot-features", scope_key(&holding_slug, &port));
    rsx! {
        PilotFeaturesBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn PilotFeaturesBodyView(port: AdmPort, holding_slug: String) -> Element {
    pilot_features_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn pilot_features_body(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let access_r = use_resource(move || {
        let p = first.clone();
        async move { p.access().await }
    });
    let got = access_r.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = access_r;
        r.restart();
    });
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Pilot features", &holding_slug)}
            section { class: "ad-card", aria_label: "Pilot features workspace",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(_access) => rsx! {
                        p { class: "ad-muted", role: "alert", "{pilot_features_unavailable_note()}" }
                    },
                }
            }
        }
    }
}

pub fn feedback_ready(body: &str) -> bool {
    feedback_body_of(body).is_ok()
}

pub fn feedback_key(body: &str) -> String {
    wire_command_key("admin-beta-feedback", &[body.trim()])
}

pub fn feedback_saved_line() -> &'static str {
    "Saved. Thank you."
}

pub fn feedback_report_label(state: &str) -> &'static str {
    match state {
        "published" => "Reported conversation",
        "archived" => "Deleted by author",
        _ => "Hidden by moderator",
    }
}

pub fn feedback_report_href(holding_slug: &str, report: &BetaReportRow) -> Option<String> {
    (report.state == "published" && !holding_slug.is_empty() && !report.post_id.is_empty()).then(
        || format!("/holdings/{holding_slug}/posts/{}", report.post_id),
    )
}

#[derive(Clone)]
struct FeedbackDraft {
    body: String,
    key: String,
}

#[allow(non_snake_case)]
pub fn FeedbackSettingsScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}feedback-settings", scope_key(&holding_slug, &port));
    rsx! {
        FeedbackSettingsBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn FeedbackSettingsBodyView(port: AdmPort, holding_slug: String) -> Element {
    feedback_settings_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn feedback_settings_body(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move {
            let _ = p.get_iam_workspace().await;
            let access = p.access().await?;
            let (page, failure) = if can_read_feedback_reports(&access) {
                match p.get_feedback_workspace().await {
                    Ok(page) => (Some(page), None),
                    Err(error) => (None, Some(error)),
                }
            } else {
                (None, None)
            };
            Ok((access, page, failure))
        }
    });
    let mut body = use_signal(String::new);
    let mut draft = use_signal(|| None::<FeedbackDraft>);
    let mut failed = use_signal(|| None::<AdminError>);
    let mut saved = use_signal(|| false);
    let mut applied = use_signal(|| None::<String>);
    let second = port.clone();
    let write = use_resource(move || {
        let p = second.clone();
        async move {
            match draft.read().clone() {
                Some(want) => p.create_feedback(&want.body, &want.key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut draft = draft;
        let mut failed = failed;
        let mut saved = saved;
        let mut applied = applied;
        if draft.read().is_none() {
            return;
        }
        let done = {
            let got = write.read();
            match (*got).as_ref() {
                None => None,
                Some(Ok(id)) => Some(Ok(id.clone())),
                Some(Err(error)) => Some(Err(error.clone())),
            }
        };
        let Some(done) = done else {
            return;
        };
        match done {
            Ok(Some(id)) => {
                if applied.read().as_deref() == Some(id.as_str()) {
                    return;
                }
                applied.set(Some(id));
                saved.set(true);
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
    let on_send = {
        let body = body;
        let draft = draft;
        let failed = failed;
        let saved = saved;
        Callback::new(move |_: MouseEvent| {
            let mut draft = draft;
            let mut failed = failed;
            let mut saved = saved;
            if draft.read().is_some() {
                return;
            }
            let now = body.read().clone();
            if !feedback_ready(&now) {
                return;
            }
            let trimmed = now.trim().to_owned();
            failed.set(None);
            saved.set(false);
            draft.set(Some(FeedbackDraft {
                key: feedback_key(&trimmed),
                body: trimmed,
            }));
        })
    };
    let got = workspace.read();
    let retry = Callback::new(move |_: ()| {
        let mut w = workspace;
        w.restart();
    });
    let body_now = body.read().clone();
    let busy = draft.read().is_some();
    let ready = feedback_ready(&body_now) && !busy;
    let saved_now = *saved.read();
    let failed_now = failed.read().clone();
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Feedback & reports", &holding_slug)}
            section { class: "ad-card", aria_label: "Feedback settings workspace",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready((_, page, failure)) => rsx! {
                        if let Some(failure) = failure {
                            p { class: "ad-muted", role: "alert", "{error_line(failure)}" }
                        }
                        h2 { class: "ad-h2", "Tell us what needs to improve" }
                        div { class: "ad-field",
                            label { class: "ad-label", r#for: "ad-feedback-body", "Your feedback" }
                            textarea {
                                id: "ad-feedback-body",
                                class: "ad-input",
                                rows: "4",
                                maxlength: "3000",
                                placeholder: "What were you trying to do? What got in the way?",
                                value: "{body_now}",
                                disabled: busy,
                                oninput: move |event| body.set(event.value()),
                            }
                        }
                        div { class: "ad-action-row",
                            button {
                                class: "ad-btn ad-btn-ghost",
                                type: "button",
                                disabled: !ready,
                                onclick: on_send,
                                "Send feedback"
                            }
                        }
                        if saved_now {
                            p { class: "ad-muted", role: "status", aria_live: "polite", "{feedback_saved_line()}" }
                        }
                        if let Some(error) = &failed_now {
                            p { class: "ad-muted", role: "alert", "{error_line(error)}" }
                        }
                        if let Some(page) = page {
                            {feedback_reports_view(page, &holding_slug)}
                        }
                    },
                }
            }
        }
    }
}

fn feedback_reports_view(page: &FeedbackWorkspace, holding_slug: &str) -> Element {
    rsx! {
        h2 { class: "ad-h2", "Reports and feedback" }
        for report in &page.reports {
            p { class: "ad-muted",
                match feedback_report_href(holding_slug, report) {
                    Some(href) => rsx! {
                        a { href: "{href}", "{feedback_report_label(&report.state)}" }
                    },
                    None => rsx! {
                        span { "{feedback_report_label(&report.state)} · audit retained" }
                    },
                }
                " · {report.reason} · {report.state}"
            }
        }
        for row in &page.feedback {
            p { class: "ad-muted", key: "{row.id}", "{row.body}" }
        }
    }
}

#[allow(non_snake_case)]
pub fn AccessPoliciesScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}access-policies", scope_key(&holding_slug, &port));
    rsx! {
        AccessPoliciesBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn AccessPoliciesBodyView(port: AdmPort, holding_slug: String) -> Element {
    access_policies_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn access_policies_body(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move {
            let page = p.get_iam_workspace().await?;
            let access = p.access().await?;
            Ok((page, access))
        }
    });
    let got = workspace.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Access policies", &holding_slug)}
            section { class: "ad-card", aria_label: "Access policies workspace",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready((page, access)) => {
                        let note = access_policies_read_note(access);
                        let rows = access_policy_rows(access, page);
                        rsx! {
                            if let Some(note) = &note {
                                p { class: "ad-muted", role: "alert", "{note}" }
                            }
                            if rows.is_empty() && note.is_none() {
                                p { class: "ad-muted", "No access policies in this workspace." }
                            }
                            if !rows.is_empty() {
                                {row_list(&rows)}
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn DirectoryObjectsScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}directory-objects", scope_key(&holding_slug, &port));
    rsx! {
        DirectoryObjectsBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn DirectoryObjectsBodyView(port: AdmPort, holding_slug: String) -> Element {
    directory_objects_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn directory_objects_body(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let access_r = use_resource(move || {
        let p = first.clone();
        async move {
            let _ = p.get_iam_workspace().await;
            p.access().await
        }
    });
    let got = access_r.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = access_r;
        r.restart();
    });
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Directory objects", &holding_slug)}
            section { class: "ad-card", aria_label: "Directory objects workspace",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(access) => {
                        let read_note = dir_objects_read_note(access);
                        let manage_note = if read_note.is_none() {
                            dir_objects_manage_note(access)
                        } else {
                            None
                        };
                        rsx! {
                            if let Some(note) = &read_note {
                                p { class: "ad-muted", role: "alert", "{note}" }
                            }
                            if let Some(note) = &manage_note {
                                p { class: "ad-muted", "{note}" }
                            }
                            if read_note.is_none() {
                                p { class: "ad-muted", "No directory objects are available in this workspace yet." }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn DirectoryWorkScreen(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    connection_id: Option<String>,
) -> Element {
    let scope = format!("{}\u{1f}directory-work", scope_key(&holding_slug, &port));
    rsx! {
        DirectoryWorkBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, connection_id: connection_id }
    }
}

#[component]
fn DirectoryWorkBodyView(
    port: AdmPort,
    holding_slug: String,
    connection_id: Option<String>,
) -> Element {
    directory_work_body(port.0, holding_slug, connection_id)
}

#[allow(non_snake_case)]
fn directory_work_body(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    connection_id: Option<String>,
) -> Element {
    let first = port.clone();
    let work_r = use_resource(move || {
        let p = first.clone();
        async move {
            let _ = p.get_iam_workspace().await;
            let access = p.access().await?;
            if directory_work_read_note(&access).is_some() {
                return Ok((None, access));
            }
            let page = p.get_directory_work().await?;
            Ok((Some(page), access))
        }
    });
    let got = work_r.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = work_r;
        r.restart();
    });
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Directory work", &holding_slug)}
            section { class: "ad-card", aria_label: "Directory work workspace",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready((work, access)) => {
                        let read_note = directory_work_read_note(access);
                        let rows = if read_note.is_none() {
                            work.as_ref().map(|w| directory_work_rows(w, connection_id.as_deref())).unwrap_or_default()
                        } else {
                            Vec::new()
                        };
                        rsx! {
                            if let Some(note) = &read_note {
                                p { class: "ad-muted", role: "alert", "{note}" }
                            }
                            if read_note.is_none() {
                                if let Some(work) = work {
                                    if let Some(note) = directory_work_apply_note(work) {
                                        p { class: "ad-muted", "{note}" }
                                    }
                                    if let Some(note) = directory_work_manage_note(work) {
                                        p { class: "ad-muted", "{note}" }
                                    }
                                    if let Some(note) = directory_work_review_note(work) {
                                        p { class: "ad-muted", "{note}" }
                                    }
                                }
                                if rows.is_empty() {
                                    p { class: "ad-muted", "No directory work is available in this workspace yet." }
                                } else {
                                    {row_list(&rows)}
                                }
                            }
                        }
                    }
                }
            }
        }
    }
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
    let scope = format!("{}\u{1f}brand", scope_key(&holding_slug, &port));
    rsx! {
        BrandWorkspaceBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, preview: true }
    }
}

#[allow(non_snake_case)]
fn BrandWorkspaceIndexScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}brand-index", scope_key(&holding_slug, &port));
    rsx! {
        BrandWorkspaceBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, preview: false }
    }
}

#[component]
fn BrandWorkspaceBodyView(port: AdmPort, holding_slug: String, preview: bool) -> Element {
    brand_workspace_body(port.0, holding_slug, preview)
}

#[allow(non_snake_case)]
fn brand_workspace_body(port: Arc<dyn AdminPort>, holding_slug: String, preview: bool) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move { p.get_brand_workspace().await }
    });
    let access_port = port.clone();
    let access_r = use_resource(move || {
        let p = access_port.clone();
        async move {
            let _ = p.get_brand_workspace().await;
            p.access().await
        }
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
    let access_got = access_r.read();
    let holding_owner =
        matches!((*access_got).as_ref(), Some(Ok(access)) if access.is_holding_owner());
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
                        let logo_options = brand_logo_options(page, holding_owner);
                        let preview_identity = BrandIdentity {
                            short_name: short_now.trim().to_owned(),
                            tagline: tagline_now.trim().to_owned(),
                            accent_color: accent_now.trim().to_owned(),
                            logo_publication_id: if logo_now.trim().is_empty() {
                                None
                            } else {
                                Some(logo_now.trim().to_owned())
                            },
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
                            {brand_workspace_view(page, holding_owner, preview)}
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
                                    for item in &logo_options {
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
                                if preview && (page.can_manage || holding_owner) {
                                    h3 { class: "ad-h3", "Identity preview" }
                                    {brand_identity_view(&preview_identity)}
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
pub fn BrandDraftRecordSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if !brand_draft_record_section_ok(&section) {
        return not_found_page("Brand draft not found", &holding_slug);
    }
    BrandDraftRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn BrandDraftRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let scope = format!(
        "{}\u{1f}brand-draft\u{1f}{id}",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        BrandDraftRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn BrandDraftRecordBodyView(port: AdmPort, holding_slug: String, id: String) -> Element {
    brand_draft_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn brand_draft_record_body(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let page = p.get_brand_workspace().await?;
            let row = if want.is_empty() {
                None
            } else {
                page.drafts.iter().find(|row| row.id == want).cloned()
            };
            Ok((row, page))
        }
    });
    let access_port = port.clone();
    let access_r = use_resource(move || {
        let p = access_port.clone();
        async move {
            let _ = p.get_brand_workspace().await;
            p.access().await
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
    let access_got = access_r.read();
    let holding_owner =
        matches!((*access_got).as_ref(), Some(Ok(access)) if access.is_holding_owner());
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
    let index = match (*got).as_ref() {
        Some(Ok((None, _))) => true,
        Some(Err(error)) => detail_index_fallback(error),
        _ => false,
    };
    if index {
        return BrandWorkspaceIndexScreen(port.clone(), holding_slug.clone());
    }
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
                        let logo_options = brand_logo_options(page, holding_owner);
                        let preview_identity = BrandIdentity {
                            short_name: short_now.trim().to_owned(),
                            tagline: tagline_now.trim().to_owned(),
                            accent_color: accent_now.trim().to_owned(),
                            logo_publication_id: if logo_now.trim().is_empty() {
                                None
                            } else {
                                Some(logo_now.trim().to_owned())
                            },
                        };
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
                                    for item in &logo_options {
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
                                if page.can_manage || holding_owner {
                                    h3 { class: "ad-h3", "Identity preview" }
                                    {brand_identity_view(&preview_identity)}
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
pub fn BrandVersionRecordSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if !brand_version_record_section_ok(&section) {
        return not_found_page("Brand version not found", &holding_slug);
    }
    BrandVersionRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn BrandVersionRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let scope = format!(
        "{}\u{1f}brand-version\u{1f}{id}",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        BrandVersionRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn BrandVersionRecordBodyView(port: AdmPort, holding_slug: String, id: String) -> Element {
    brand_version_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn brand_version_record_body(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let page = p.get_brand_workspace().await?;
            let row = if want.is_empty() {
                None
            } else {
                page.versions.iter().find(|row| row.id == want).cloned()
            };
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
    let index = match (*got).as_ref() {
        Some(Ok((None, _))) => true,
        Some(Err(error)) => detail_index_fallback(error),
        _ => false,
    };
    if index {
        return BrandWorkspaceIndexScreen(port.clone(), holding_slug.clone());
    }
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
    let scope = format!("{}\u{1f}billing", scope_key(&holding_slug, &port));
    rsx! {
        BillingWorkspaceBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn BillingWorkspaceBodyView(port: AdmPort, holding_slug: String) -> Element {
    billing_workspace_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn billing_workspace_body(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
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
    let record_draft = use_signal(|| None::<BillingRecordDraft>);
    let complete_draft = use_signal(|| None::<BillingCompleteDraft>);
    let record_receipt = use_signal(|| None::<BillingChange>);
    let complete_receipt = use_signal(|| None::<BillingChange>);
    let failed_record = use_signal(|| None::<AdminError>);
    let failed_complete = use_signal(|| None::<AdminError>);
    let applied_record = use_signal(|| None::<String>);
    let applied_complete = use_signal(|| None::<String>);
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
        let record_draft = record_draft;
        let record_receipt = record_receipt;
        let failed_record = failed_record;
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
        let complete_draft = complete_draft;
        let complete_receipt = complete_receipt;
        let failed_complete = failed_complete;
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
pub fn BillingCostRecordSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if !billing_cost_record_section_ok(&section) {
        return not_found_page("Billing cost not found", &holding_slug);
    }
    BillingCostRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn BillingCostRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let scope = format!(
        "{}\u{1f}billing-cost\u{1f}{id}",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        BillingCostRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn BillingCostRecordBodyView(port: AdmPort, holding_slug: String, id: String) -> Element {
    billing_cost_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn billing_cost_record_body(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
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
    let draft = use_signal(|| None::<BillingDeleteDraft>);
    let receipt = use_signal(|| None::<BillingChange>);
    let failed = use_signal(|| None::<AdminError>);
    let applied = use_signal(|| None::<String>);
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
        let draft = draft;
        let receipt = receipt;
        let failed = failed;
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
                    View::Ready((None, _)) => {
                        if receipt_now.is_some() {
                            rsx! { p { class: "ad-muted", role: "status", "Billing cost removed." } }
                        } else {
                            not_found("Billing cost not found")
                        }
                    },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn BillingStatementRecordSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if !billing_statement_record_section_ok(&section) {
        return not_found_page("Billing statement not found", &holding_slug);
    }
    BillingStatementRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn BillingStatementRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let scope = format!(
        "{}\u{1f}billing-statement\u{1f}{id}",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        BillingStatementRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn BillingStatementRecordBodyView(port: AdmPort, holding_slug: String, id: String) -> Element {
    billing_statement_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn billing_statement_record_body(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_billing_statement(&want).await }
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
pub fn BillingLineRecordSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if !billing_line_record_section_ok(&section) {
        return not_found_page("Billing line not found", &holding_slug);
    }
    BillingLineRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn BillingLineRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let scope = format!(
        "{}\u{1f}billing-line\u{1f}{id}",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        BillingLineRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn BillingLineRecordBodyView(port: AdmPort, holding_slug: String, id: String) -> Element {
    billing_line_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn billing_line_record_body(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_billing_line(&want).await }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Billing line", &holding_slug)}
            section { class: "ad-card", aria_label: "Billing line record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(row)) => rsx! {
                        {billing_line_view(row)}
                    },
                    View::Ready(None) => not_found("Billing line not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn BillingSourceRecordSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if !billing_source_record_section_ok(&section) {
        return not_found_page("Billing source not found", &holding_slug);
    }
    BillingSourceRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn BillingSourceRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let scope = format!(
        "{}\u{1f}billing-source\u{1f}{id}",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        BillingSourceRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn BillingSourceRecordBodyView(port: AdmPort, holding_slug: String, id: String) -> Element {
    billing_source_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn billing_source_record_body(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_billing_source(&want).await }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Billing source", &holding_slug)}
            section { class: "ad-card", aria_label: "Billing source record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(row)) => rsx! {
                        {billing_source_view(row)}
                    },
                    View::Ready(None) => not_found("Billing source not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
fn readiness_detail_view(workspace: &ReadinessWorkspace) -> Element {
    let inputs = &workspace.inputs;
    let setup_accepted = if inputs.setup_accepted { "Accepted" } else { "Pending" };
    let currency = if inputs.currency_compatible { "Compatible" } else { "Incompatible" };
    rsx! {
        div { class: "ad-actions",
            h2 { class: "ad-h2", "Release acceptance · {workspace.state}" }
            {field("Scope", &inputs.scope_version)}
            {field("Build", &inputs.software_version)}
            {field("Configuration revision", &inputs.configuration_revision.to_string())}
            {field("Setup version", &inputs.setup_version.to_string())}
            {field("Company setup", setup_accepted)}
            {field("Establishments", &inputs.establishment_count.to_string())}
            {field("Currency and payroll jurisdiction", currency)}
            if let Some(release) = &workspace.release {
                {field("Release", &release.id)}
                {field("Release version", &release.version.to_string())}
                {field("Submitted by", &release.requested_by)}
                {field("Submission reason", &release.reason)}
                {field("Scope", &release.scope_version)}
                {field("Build", &release.software_version)}
                {field("Configuration revision", &release.configuration_revision.to_string())}
                {field("Setup version", &release.setup_version.to_string())}
                {field("Evidence SHA-256", &release.evidence_sha256)}
                {field("Revoked at", &release.revoked_at.map(|value| value.to_string()).unwrap_or_default())}
                {field("Created at", &release.created_at.to_string())}
                p { class: "ad-label", "Submitted evidence" }
                {row_list(&release.evidence.iter().map(readiness_evidence_row).collect::<Vec<_>>())}
            }
            p { class: "ad-label", "Independent review gates" }
            {row_list(&workspace.gates.iter().map(readiness_gate_row).collect::<Vec<_>>())}
        }
    }
}

#[derive(Clone)]
struct ReadinessSubmitAction {
    draft: ReadinessSubmitDraft,
    key: String,
}

#[derive(Clone)]
struct ReadinessReviewAction {
    id: String,
    draft: ReadinessReviewDraft,
    key: String,
}

#[derive(Clone)]
struct ReadinessRevokeAction {
    id: String,
    draft: ReadinessRevokeDraft,
    key: String,
}

fn readiness_evidence_input(
    criterion_id: &str,
    permission: &str,
    summary_value: String,
    files_value: String,
    mut summaries: Signal<BTreeMap<String, String>>,
    mut files: Signal<BTreeMap<String, String>>,
    busy: bool,
) -> Element {
    let summary_for = criterion_id.to_owned();
    let files_for = criterion_id.to_owned();
    let summary_id = format!("ad-readiness-summary-{criterion_id}");
    let files_id = format!("ad-readiness-files-{criterion_id}");
    rsx! {
        div { class: "ad-field",
            label { class: "ad-label", r#for: "{summary_id}", "{criterion_id} · {permission} evidence summary" }
            input {
                id: "{summary_id}",
                class: "ad-input",
                value: "{summary_value}",
                disabled: busy,
                oninput: move |event| {
                    let mut summaries = summaries;
                    summaries.write().insert(summary_for.clone(), event.value());
                },
            }
            label { class: "ad-label", r#for: "{files_id}", "Files, one per line as reference|sha256" }
            textarea {
                id: "{files_id}",
                class: "ad-input",
                rows: "3",
                value: "{files_value}",
                disabled: busy,
                oninput: move |event| {
                    let mut files = files;
                    files.write().insert(files_for.clone(), event.value());
                },
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ReadinessWorkspaceScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}readiness", scope_key(&holding_slug, &port));
    rsx! {
        ReadinessWorkspaceBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn ReadinessWorkspaceBodyView(port: AdmPort, holding_slug: String) -> Element {
    readiness_workspace_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn readiness_workspace_body(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move { p.get_readiness_workspace().await }
    });
    let scope_text = use_signal(String::new);
    let software_text = use_signal(String::new);
    let config_text = use_signal(String::new);
    let setup_text = use_signal(String::new);
    let submit_reason = use_signal(String::new);
    let summaries = use_signal(BTreeMap::<String, String>::new);
    let files = use_signal(BTreeMap::<String, String>::new);
    let review_criterion = use_signal(String::new);
    let review_state = use_signal(|| "passed".to_owned());
    let review_reason = use_signal(String::new);
    let revoke_reason = use_signal(String::new);
    let seeded = use_signal(|| false);
    let seeded_release = use_signal(|| None::<String>);
    let mut submit_action = use_signal(|| None::<ReadinessSubmitAction>);
    let mut review_action = use_signal(|| None::<ReadinessReviewAction>);
    let mut revoke_action = use_signal(|| None::<ReadinessRevokeAction>);
    let mut submit_receipt = use_signal(|| None::<ReadinessSubmitReceipt>);
    let mut review_receipt = use_signal(|| None::<ReadinessReviewReceipt>);
    let mut revoke_receipt = use_signal(|| None::<ReadinessRevokeReceipt>);
    let mut failed_submit = use_signal(|| None::<AdminError>);
    let mut failed_review = use_signal(|| None::<AdminError>);
    let mut failed_revoke = use_signal(|| None::<AdminError>);
    let mut applied_submit = use_signal(|| None::<String>);
    let mut applied_review = use_signal(|| None::<String>);
    let mut applied_revoke = use_signal(|| None::<String>);
    use_effect(move || {
        let mut scope_text = scope_text;
        let mut software_text = software_text;
        let mut config_text = config_text;
        let mut setup_text = setup_text;
        let mut review_criterion = review_criterion;
        let mut seeded = seeded;
        if *seeded.read() {
            return;
        }
        let got = workspace.read();
        if let Some(Ok(page)) = (*got).as_ref() {
            scope_text.set(page.inputs.scope_version.clone());
            software_text.set(page.inputs.software_version.clone());
            config_text.set(page.inputs.configuration_revision.to_string());
            setup_text.set(page.inputs.setup_version.to_string());
            if let Some(first_gate) = page.gates.first() {
                review_criterion.set(first_gate.id.clone());
            }
            seeded.set(true);
        }
    });
    use_effect(move || {
        let mut seeded_release = seeded_release;
        let mut summaries = summaries;
        let mut files = files;
        let got = workspace.read();
        let Some(Ok(page)) = (*got).as_ref() else {
            return;
        };
        let Some(release) = &page.release else {
            return;
        };
        if seeded_release.read().as_deref() == Some(release.id.as_str()) {
            return;
        }
        let mut next_summaries = BTreeMap::new();
        let mut next_files = BTreeMap::new();
        for entry in &release.evidence {
            next_summaries.insert(entry.criterion_id.clone(), entry.summary.clone());
            next_files.insert(entry.criterion_id.clone(), readiness_files_render(&entry.files));
        }
        summaries.set(next_summaries);
        files.set(next_files);
        seeded_release.set(Some(release.id.clone()));
    });
    let second = port.clone();
    let submit_write = use_resource(move || {
        let p = second.clone();
        async move {
            let current = submit_action.read().clone();
            match current {
                Some(want) => p.submit_readiness_release(&want.draft, &want.key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut submit_action = submit_action;
        let mut submit_receipt = submit_receipt;
        let mut failed_submit = failed_submit;
        let mut applied_submit = applied_submit;
        if submit_action.read().is_none() {
            return;
        }
        let done = {
            let got = submit_write.read();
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
                let fingerprint = format!("{}:{}:{}", change.id, change.state, change.version);
                if applied_submit.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                applied_submit.set(Some(fingerprint));
                submit_receipt.set(Some(change));
                failed_submit.set(None);
                submit_action.set(None);
                let mut w = workspace;
                w.restart();
            }
            Ok(None) => {}
            Err(error) => {
                failed_submit.set(Some(error));
                submit_action.set(None);
            }
        }
    });
    let third = port.clone();
    let review_write = use_resource(move || {
        let p = third.clone();
        async move {
            let current = review_action.read().clone();
            match current {
                Some(want) => {
                    p.review_readiness_release(&want.id, &want.draft, &want.key)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut review_action = review_action;
        let mut review_receipt = review_receipt;
        let mut failed_review = failed_review;
        let mut applied_review = applied_review;
        if review_action.read().is_none() {
            return;
        }
        let done = {
            let got = review_write.read();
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
                    "{}:{}:{}:{}",
                    change.id, change.criterion_id, change.state, change.version
                );
                if applied_review.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                applied_review.set(Some(fingerprint));
                review_receipt.set(Some(change));
                failed_review.set(None);
                review_action.set(None);
                let mut w = workspace;
                w.restart();
            }
            Ok(None) => {}
            Err(error) => {
                failed_review.set(Some(error));
                review_action.set(None);
            }
        }
    });
    let fourth = port.clone();
    let revoke_write = use_resource(move || {
        let p = fourth.clone();
        async move {
            let current = revoke_action.read().clone();
            match current {
                Some(want) => {
                    p.revoke_readiness_release(&want.id, &want.draft, &want.key)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut revoke_action = revoke_action;
        let mut revoke_receipt = revoke_receipt;
        let mut failed_revoke = failed_revoke;
        let mut applied_revoke = applied_revoke;
        if revoke_action.read().is_none() {
            return;
        }
        let done = {
            let got = revoke_write.read();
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
                let fingerprint = format!("{}:{}:{}", change.id, change.state, change.version);
                if applied_revoke.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                applied_revoke.set(Some(fingerprint));
                revoke_receipt.set(Some(change));
                failed_revoke.set(None);
                revoke_action.set(None);
                let mut w = workspace;
                w.restart();
            }
            Ok(None) => {}
            Err(error) => {
                failed_revoke.set(Some(error));
                revoke_action.set(None);
            }
        }
    });
    let on_submit = {
        let mut submit_action = submit_action;
        let mut submit_receipt = submit_receipt;
        let mut failed_submit = failed_submit;
        let review_action = review_action;
        let revoke_action = revoke_action;
        let workspace = workspace;
        Callback::new(move |_: MouseEvent| {
            let mut submit_action = submit_action;
            let mut submit_receipt = submit_receipt;
            let mut failed_submit = failed_submit;
            if submit_action.read().is_some()
                || review_action.read().is_some()
                || revoke_action.read().is_some()
            {
                return;
            }
            let can_submit = {
                let got = workspace.read();
                match (*got).as_ref() {
                    Some(Ok(page)) => page.can_submit,
                    _ => false,
                }
            };
            if !can_submit {
                return;
            }
            let Some(draft) = readiness_submit_draft(
                &scope_text.read().clone(),
                &software_text.read().clone(),
                &config_text.read().clone(),
                &setup_text.read().clone(),
                &submit_reason.read().clone(),
                &summaries.read().clone(),
                &files.read().clone(),
            ) else {
                return;
            };
            let key = readiness_submit_key(&draft);
            submit_receipt.set(None);
            failed_submit.set(None);
            submit_action.set(Some(ReadinessSubmitAction { draft, key }));
        })
    };
    let on_review = {
        let mut review_action = review_action;
        let mut review_receipt = review_receipt;
        let mut failed_review = failed_review;
        let submit_action = submit_action;
        let revoke_action = revoke_action;
        let workspace = workspace;
        Callback::new(move |_: MouseEvent| {
            let mut review_action = review_action;
            let mut review_receipt = review_receipt;
            let mut failed_review = failed_review;
            if submit_action.read().is_some()
                || review_action.read().is_some()
                || revoke_action.read().is_some()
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
            let Some(page) = held else {
                return;
            };
            let Some(release) = page.release.clone() else {
                return;
            };
            let criterion_now = {
                let chosen = review_criterion.read().clone();
                if chosen.is_empty() {
                    page.gates.first().map(|gate| gate.id.clone()).unwrap_or_default()
                } else {
                    chosen
                }
            };
            let gate = page.gates.iter().find(|gate| gate.id == criterion_now);
            let Some(gate) = gate else {
                return;
            };
            if readiness_review_note(&page, gate).is_some() {
                return;
            }
            let Some(draft) = readiness_review_draft(
                release.version,
                &criterion_now,
                &review_state.read().clone(),
                &review_reason.read().clone(),
            ) else {
                return;
            };
            let key = readiness_review_key(&release.id, &draft);
            review_receipt.set(None);
            failed_review.set(None);
            review_action.set(Some(ReadinessReviewAction {
                id: release.id,
                draft,
                key,
            }));
        })
    };
    let on_revoke = {
        let mut revoke_action = revoke_action;
        let mut revoke_receipt = revoke_receipt;
        let mut failed_revoke = failed_revoke;
        let submit_action = submit_action;
        let review_action = review_action;
        let workspace = workspace;
        Callback::new(move |_: MouseEvent| {
            let mut revoke_action = revoke_action;
            let mut revoke_receipt = revoke_receipt;
            let mut failed_revoke = failed_revoke;
            if submit_action.read().is_some()
                || review_action.read().is_some()
                || revoke_action.read().is_some()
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
            let Some(page) = held else {
                return;
            };
            if readiness_revoke_note(page.can_submit, page.release.as_ref()).is_some() {
                return;
            }
            let Some(release) = page.release.clone() else {
                return;
            };
            let Some(draft) =
                readiness_revoke_draft(release.version, &revoke_reason.read().clone())
            else {
                return;
            };
            let key = readiness_revoke_key(&release.id, &draft);
            revoke_receipt.set(None);
            failed_revoke.set(None);
            revoke_action.set(Some(ReadinessRevokeAction {
                id: release.id,
                draft,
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
        let failed_submit = failed_submit;
        let failed_review = failed_review;
        let failed_revoke = failed_revoke;
        Callback::new(move |_: ()| {
            let mut failed_submit = failed_submit;
            failed_submit.set(None);
            let mut failed_review = failed_review;
            failed_review.set(None);
            let mut failed_revoke = failed_revoke;
            failed_revoke.set(None);
            let mut w = workspace;
            w.restart();
        })
    };
    let scope_now = scope_text.read().clone();
    let software_now = software_text.read().clone();
    let config_now = config_text.read().clone();
    let setup_now = setup_text.read().clone();
    let submit_reason_now = submit_reason.read().clone();
    let summaries_now = summaries.read().clone();
    let files_now = files.read().clone();
    let review_criterion_now = review_criterion.read().clone();
    let review_state_now = review_state.read().clone();
    let review_reason_now = review_reason.read().clone();
    let revoke_reason_now = revoke_reason.read().clone();
    let busy = submit_action.read().is_some()
        || review_action.read().is_some()
        || revoke_action.read().is_some();
    let submit_receipt_now = submit_receipt.read().clone();
    let review_receipt_now = review_receipt.read().clone();
    let revoke_receipt_now = revoke_receipt.read().clone();
    let failed_submit_now = failed_submit.read().clone();
    let failed_review_now = failed_review.read().clone();
    let failed_revoke_now = failed_revoke.read().clone();
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Business readiness", &holding_slug)}
            section { class: "ad-card", aria_label: "Business readiness workspace",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(page) => {
                        let form_scope = ReadinessScope::parse(&scope_now)
                            .unwrap_or_else(|| ReadinessScope::parse(&page.inputs.scope_version).unwrap_or(ReadinessScope::Production));
                        let form_criteria: Vec<(String, String)> = form_scope
                            .criteria()
                            .iter()
                            .map(|(id, permission)| ((*id).to_owned(), (*permission).to_owned()))
                            .collect();
                        let submit_note = readiness_submit_note(page.can_submit);
                        let revoke_note = readiness_revoke_note(page.can_submit, page.release.as_ref());
                        let held_version = page.release.as_ref().map(|release| release.version).unwrap_or(0);
                        let effective_criterion = if review_criterion_now.is_empty() {
                            page.gates.first().map(|gate| gate.id.clone()).unwrap_or_default()
                        } else {
                            review_criterion_now.clone()
                        };
                        let selected_gate = page.gates.iter().find(|gate| gate.id == effective_criterion);
                        let review_note = selected_gate.and_then(|gate| readiness_review_note(page, gate));
                        let submit_ok = readiness_submit_ready(
                            &scope_now,
                            &software_now,
                            &config_now,
                            &setup_now,
                            &submit_reason_now,
                            &summaries_now,
                            &files_now,
                        );
                        let review_ok = readiness_review_ready(held_version, &effective_criterion, &review_state_now, &review_reason_now);
                        let revoke_ok = readiness_revoke_ready(held_version, &revoke_reason_now);
                        rsx! {
                            {readiness_detail_view(page)}
                            if !page.blockers.is_empty() {
                                div { class: "ad-actions",
                                    p { class: "ad-label", "Open blockers" }
                                    for blocker in &page.blockers {
                                        p { class: "ad-muted", "{blocker}" }
                                    }
                                }
                            }
                            div { class: "ad-actions",
                                h2 { class: "ad-h2", "Submit release for independent review" }
                                label { class: "ad-label", r#for: "ad-readiness-scope", "Release scope" }
                                select {
                                    id: "ad-readiness-scope",
                                    class: "ad-input",
                                    disabled: busy,
                                    onchange: move |event| {
                                        let mut value = scope_text;
                                        value.set(event.value());
                                    },
                                    option { value: "thai-hotel-v1-crm-analytics", selected: scope_now == "thai-hotel-v1-crm-analytics", "Thai hotel production scope" }
                                    option { value: "legal-th-operations-v1", selected: scope_now == "legal-th-operations-v1", "Legal operations scope" }
                                }
                                label { class: "ad-label", r#for: "ad-readiness-software", "Software version" }
                                input {
                                    id: "ad-readiness-software",
                                    class: "ad-input",
                                    value: "{software_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = software_text;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", r#for: "ad-readiness-config", "Expected configuration revision" }
                                input {
                                    id: "ad-readiness-config",
                                    class: "ad-input",
                                    value: "{config_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = config_text;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", r#for: "ad-readiness-setup", "Expected setup version" }
                                input {
                                    id: "ad-readiness-setup",
                                    class: "ad-input",
                                    value: "{setup_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = setup_text;
                                        value.set(event.value());
                                    },
                                }
                                for item in &form_criteria {
                                    {readiness_evidence_input(
                                        &item.0,
                                        &item.1,
                                        summaries_now.get(&item.0).cloned().unwrap_or_default(),
                                        files_now.get(&item.0).cloned().unwrap_or_default(),
                                        summaries,
                                        files,
                                        busy,
                                    )}
                                }
                                label { class: "ad-label", r#for: "ad-readiness-submit-reason", "Submission reason" }
                                input {
                                    id: "ad-readiness-submit-reason",
                                    class: "ad-input",
                                    value: "{submit_reason_now}",
                                    disabled: busy,
                                    oninput: move |event| {
                                        let mut value = submit_reason;
                                        value.set(event.value());
                                    },
                                }
                                if let Some(note) = &submit_note {
                                    p { class: "ad-muted", "{note}" }
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn",
                                        disabled: busy || !submit_ok || submit_note.is_some(),
                                        onclick: on_submit,
                                        "Submit release"
                                    }
                                }
                                if busy {
                                    p { class: "ad-muted", role: "status", aria_live: "polite", "Saving…" }
                                }
                                if let Some(error) = &failed_submit_now {
                                    {write_fail(error, refresh.clone())}
                                }
                                if let Some(change) = &submit_receipt_now {
                                    p { class: "ad-muted", role: "status", "{readiness_submit_line(change)}" }
                                }
                            }
                            if page.release.is_some() {
                                div { class: "ad-actions",
                                    h2 { class: "ad-h2", "Independent review" }
                                    label { class: "ad-label", r#for: "ad-readiness-criterion", "Criterion" }
                                    select {
                                        id: "ad-readiness-criterion",
                                        class: "ad-input",
                                        disabled: busy,
                                        onchange: move |event| {
                                            let mut value = review_criterion;
                                            value.set(event.value());
                                        },
                                        for gate in &page.gates {
                                            option { value: "{gate.id}", selected: effective_criterion == gate.id, "{gate.id} · {gate.permission}" }
                                        }
                                    }
                                    label { class: "ad-label", r#for: "ad-readiness-state", "Review state" }
                                    select {
                                        id: "ad-readiness-state",
                                        class: "ad-input",
                                        disabled: busy,
                                        onchange: move |event| {
                                            let mut value = review_state;
                                            value.set(event.value());
                                        },
                                        option { value: "passed", selected: review_state_now == "passed", "Passed" }
                                        option { value: "pending", selected: review_state_now == "pending", "Pending" }
                                    }
                                    label { class: "ad-label", r#for: "ad-readiness-review-reason", "Review reason" }
                                    input {
                                        id: "ad-readiness-review-reason",
                                        class: "ad-input",
                                        value: "{review_reason_now}",
                                        disabled: busy,
                                        oninput: move |event| {
                                            let mut value = review_reason;
                                            value.set(event.value());
                                        },
                                    }
                                    if let Some(note) = &review_note {
                                        p { class: "ad-muted", "{note}" }
                                    }
                                    div { class: "ad-action-row",
                                        button {
                                            class: "ad-btn",
                                            disabled: busy || !review_ok || review_note.is_some(),
                                            onclick: on_review,
                                            "Record review"
                                        }
                                    }
                                    if let Some(error) = &failed_review_now {
                                        {write_fail(error, refresh.clone())}
                                    }
                                    if let Some(change) = &review_receipt_now {
                                        p { class: "ad-muted", role: "status", "{readiness_review_line(change)}" }
                                    }
                                }
                                div { class: "ad-actions",
                                    h2 { class: "ad-h2", "Revoke release acceptance" }
                                    label { class: "ad-label", r#for: "ad-readiness-revoke-reason", "Revocation reason" }
                                    input {
                                        id: "ad-readiness-revoke-reason",
                                        class: "ad-input",
                                        value: "{revoke_reason_now}",
                                        disabled: busy,
                                        oninput: move |event| {
                                            let mut value = revoke_reason;
                                            value.set(event.value());
                                        },
                                    }
                                    if let Some(note) = &revoke_note {
                                        p { class: "ad-muted", "{note}" }
                                    }
                                    div { class: "ad-action-row",
                                        button {
                                            class: "ad-btn ad-btn-ghost",
                                            disabled: busy || !revoke_ok || revoke_note.is_some(),
                                            onclick: on_revoke,
                                            "Revoke release"
                                        }
                                    }
                                    if let Some(error) = &failed_revoke_now {
                                        {write_fail(error, refresh.clone())}
                                    }
                                    if let Some(change) = &revoke_receipt_now {
                                        p { class: "ad-muted", role: "status", "{readiness_revoke_line(change)}" }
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

fn usage_select_row(
    row: &Row,
    kind: RecordKind,
    detail: Signal<Option<(RecordKind, String)>>,
) -> Element {
    let view_label = row_view_label(row);
    let id = row.id.clone();
    let open = {
        let id = id.clone();
        Callback::new(move |_: MouseEvent| {
            let mut detail = detail;
            detail.set(usage_detail(kind, &id));
        })
    };
    rsx! {
        li { class: "ad-row",
            span { class: "ad-row-title", "{row.title}" }
            span { class: "ad-muted", "{row.sub}" }
            if !row.amount.is_empty() {
                span { class: "ad-row-amount", "{row.amount}" }
            }
            span { class: "ad-row-actions",
                button {
                    class: "ad-btn ad-btn-ghost",
                    aria_label: "{view_label}",
                    onclick: open,
                    "View"
                }
            }
        }
    }
}

fn usage_view(
    row: &ExecutiveUsage,
    detail: Signal<Option<(RecordKind, String)>>,
) -> Element {
    let group = usage_group_row(row);
    let item = usage_row(row);
    rsx! {
        div { class: "ad-actions",
            h2 { class: "ad-h2", "Company usage" }
            ul { class: "ad-list",
                {usage_select_row(&group, RecordKind::UsageGroup, detail)}
            }
            h2 { class: "ad-h2", "Generation jobs" }
            ul { class: "ad-list",
                {usage_select_row(&item, RecordKind::UsageItem, detail)}
            }
        }
    }
}

fn position_view(
    workspace: &TechnologyOrganizationWorkspace,
    access: &Access,
    row: &TechnologyOrganizationPosition,
) -> Element {
    let status = if row.active { "Active" } else { "Inactive" };
    let company = organization_node_name(workspace, Some(&row.company_id));
    let branch = organization_node_name(workspace, row.branch_id.as_deref());
    let department = organization_node_name(workspace, row.department_id.as_deref());
    let level = position_level_name(workspace, row);
    let reports_to = position_reports_to(workspace, row);
    let holders = position_holders(workspace, &row.id);
    let requirements = row.requirements.as_deref().unwrap_or("");
    rsx! {
        div {
            dl { class: "ad-fields",
                {field("Title", &row.title)}
                {field("Status", status)}
                {field("Company", &company)}
                {field("Branch", &branch)}
                {field("Department", &department)}
                {field("Level", &level)}
                {field("Reports to", &reports_to)}
                {field("Chief executive", if row.is_ceo { "Yes" } else { "No" })}
                {field("Roster required", if row.roster_required { "Yes" } else { "No" })}
                {field("Requirements", requirements)}
                {field("Version", &row.version.to_string())}
            }
            if let Some(note) = position_manage_note(workspace.can_manage) {
                p { class: "ad-muted", "{note}" }
            }
            if let Some(note) = directory_people_note(access) {
                p { class: "ad-muted", "{note}" }
            } else {
                h2 { class: "ad-h2", "People in this position" }
                if holders.is_empty() {
                    p { class: "ad-muted", "No people hold this position yet." }
                } else {
                    {row_list(&holders)}
                }
            }
        }
    }
}

fn team_view(
    workspace: &TechnologyOrganizationWorkspace,
    access: &Access,
    row: &TechnologyOrganizationNode,
) -> Element {
    let branch = organization_node_name(workspace, row.branch_id.as_deref());
    let members = team_members(workspace, &row.id);
    rsx! {
        div {
            dl { class: "ad-fields",
                {field("Name", &row.display_name)}
                {field("Slug", &row.slug)}
                {field("Status", &row.status)}
                {field("Branch", &branch)}
                {field("Hierarchy revision", &row.hierarchy_revision.to_string())}
            }
            if let Some(note) = team_manage_note(workspace.can_manage) {
                p { class: "ad-muted", "{note}" }
            }
            if let Some(note) = directory_people_note(access) {
                p { class: "ad-muted", "{note}" }
            } else {
                h2 { class: "ad-h2", "People in this team" }
                if members.is_empty() {
                    p { class: "ad-muted", "No people are in this team yet." }
                } else {
                    {row_list(&members)}
                }
            }
        }
    }
}

fn branch_view(
    workspace: &TechnologyOrganizationWorkspace,
    access: &Access,
    row: &TechnologyOrganizationNode,
) -> Element {
    let people = branch_people(workspace, &row.id);
    rsx! {
        div {
            dl { class: "ad-fields",
                {field("Name", &row.display_name)}
                {field("Slug", &row.slug)}
                {field("Status", &row.status)}
                {field("Hierarchy revision", &row.hierarchy_revision.to_string())}
            }
            if let Some(note) = directory_people_note(access) {
                p { class: "ad-muted", "{note}" }
            } else {
                h2 { class: "ad-h2", "People in this branch" }
                if people.is_empty() {
                    p { class: "ad-muted", "No people are in this branch yet." }
                } else {
                    {row_list(&people)}
                }
            }
        }
    }
}

fn level_view(
    workspace: &TechnologyOrganizationWorkspace,
    access: &Access,
    row: &TechnologyOrganizationLevel,
) -> Element {
    let people = level_people(workspace, &row.id);
    rsx! {
        div {
            dl { class: "ad-fields",
                {field("Name", &row.name)}
                {field("Level number", &row.level_number.to_string())}
            }
            if let Some(note) = directory_people_note(access) {
                p { class: "ad-muted", "{note}" }
            } else {
                h2 { class: "ad-h2", "People at this level" }
                if people.is_empty() {
                    p { class: "ad-muted", "No people are at this level yet." }
                } else {
                    {row_list(&people)}
                }
            }
        }
    }
}

fn person_view(
    workspace: &TechnologyOrganizationWorkspace,
    row: &TechnologyOrganizationPerson,
) -> Element {
    let company = organization_node_name(workspace, Some(&row.company_id));
    let branch = organization_node_name(workspace, row.branch_id.as_deref());
    let department = organization_node_name(workspace, row.department_id.as_deref());
    let position = match row.position_id.as_deref() {
        Some(id) => organization_position(workspace, id).map_or_else(
            || id.to_owned(),
            |position| position.title.clone(),
        ),
        None => String::new(),
    };
    let level = row
        .level_name
        .clone()
        .or_else(|| row.level_id.clone())
        .unwrap_or_default();
    let issues = row.issues.join("; ");
    rsx! {
        div {
            dl { class: "ad-fields",
                {field("Legal name", &row.legal_name)}
                {field("Email", row.email.as_deref().unwrap_or(""))}
                {field("Job title", &row.job_title)}
                {field("Status", &row.status)}
                {field("Person status", &row.person_status)}
                {field("Company", &company)}
                {field("Branch", &branch)}
                {field("Department", &department)}
                {field("Position", &position)}
                {field("Level", &level)}
                {field("Start date", &row.start_date)}
                {field("End date", row.end_date.as_deref().unwrap_or(""))}
                {field("Engagement", &row.engagement_id)}
                {field("Person version", &row.person_version.to_string())}
                {field("Engagement version", &row.engagement_version.to_string())}
            }
            if !issues.is_empty() {
                p { class: "ad-muted", role: "alert", "{issues}" }
            }
        }
    }
}

fn usage_record_view(row: &ExecutiveUsage) -> Element {
    rsx! {
        dl { class: "ad-fields",
            {field("Company", &row.company_id)}
            {field("Month", &row.month)}
            {field("Generation jobs", &row.generation_jobs.to_string())}
        }
    }
}

fn usage_group_view(group: &UsageGroup) -> Element {
    rsx! {
        dl { class: "ad-fields",
            {field("Name", &group.name)}
            {field("Period", &group.period)}
            {field("Scope", usage_group_scope(group))}
            {field("Holding", &group.holding_id)}
            {field("Company", group.company_id.as_deref().unwrap_or(""))}
            {field("Branch", group.branch_id.as_deref().unwrap_or(""))}
        }
    }
}

#[allow(non_snake_case)]
pub fn UsageWorkspaceScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}usage", scope_key(&holding_slug, &port));
    rsx! {
        UsageWorkspaceBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn UsageWorkspaceBodyView(port: AdmPort, holding_slug: String) -> Element {
    usage_workspace_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn usage_workspace_body(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let access = use_resource(move || {
        let p = first.clone();
        async move {
            let _ = p.get_governance_workspace().await;
            p.access().await
        }
    });
    let mut month = use_signal(String::new);
    let mut asked = use_signal(|| None::<String>);
    let detail = use_signal(|| None::<(RecordKind, String)>);
    let back = {
        Callback::new(move |_: MouseEvent| {
            let mut detail = detail;
            detail.set(None);
        })
    };
    let second = port.clone();
    let usage = use_resource(move || {
        let p = second.clone();
        async move {
            let want = asked.read().clone();
            match want {
                Some(want) => p.get_executive_usage(&want).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let load = {
        let month = month;
        let mut asked = asked;
        let detail = detail;
        Callback::new(move |_: MouseEvent| {
            let now = month.read().trim().to_owned();
            if !usage_ready(&now) {
                return;
            }
            let mut detail = detail;
            detail.set(None);
            asked.set(Some(now));
        })
    };
    let month_now = month.read().clone();
    let ready = usage_ready(&month_now);
    let got_access = access.read();
    let access_retry = Callback::new(move |_: ()| {
        let mut a = access;
        a.restart();
    });
    let got_usage = usage.read();
    let usage_retry = Callback::new(move |_: ()| {
        let mut u = usage;
        u.restart();
    });
    let asked_now = asked.read().clone();
    let open_detail = detail.read().clone();
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            match open_detail {
                Some((RecordKind::UsageGroup, id)) => rsx! {
                    div { class: "ad-actions",
                        button {
                            class: "ad-btn ad-btn-ghost",
                            onclick: back,
                            "Back to Platform usage"
                        }
                    }
                    {UsageGroupRecord(port.clone(), holding_slug.clone(), id)}
                },
                Some((RecordKind::UsageItem, id)) => rsx! {
                    div { class: "ad-actions",
                        button {
                            class: "ad-btn ad-btn-ghost",
                            onclick: back,
                            "Back to Platform usage"
                        }
                    }
                    {UsageItemRecord(port.clone(), holding_slug.clone(), id)}
                },
                Some(_) => rsx! {},
                None => rsx! {
                    {head("Platform usage", &holding_slug)}
                    section { class: "ad-card", aria_label: "Executive usage workspace",
                match view((*got_access).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, access_retry),
                    View::Ready(access) => {
                        let note = usage_note(access);
                        let denied = note.is_some();
                        rsx! {
                            div { class: "ad-actions",
                                label { class: "ad-label", for: "ad-usage-month", "UTC month (YYYY-MM)" }
                                input {
                                    id: "ad-usage-month",
                                    class: "ad-input",
                                    value: "{month_now}",
                                    disabled: denied,
                                    oninput: move |event| {
                                        let mut value = month;
                                        value.set(event.value());
                                    },
                                }
                                if let Some(note) = &note {
                                    p { class: "ad-muted", "{note}" }
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn",
                                        disabled: denied || !ready,
                                        onclick: load,
                                        "Load usage"
                                    }
                                }
                            }
                            match view((*got_usage).as_ref()) {
                                View::Wait => rsx! {
                                    if asked_now.is_some() {
                                        p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" }
                                    }
                                },
                                View::Fail(error) => rsx! { {fail_block(error, usage_retry)} },
                                View::Ready(None) => rsx! {
                                    p { class: "ad-muted", "Enter a month, then load the executive generation job count for this company." }
                                },
                                View::Ready(Some(row)) => rsx! { {usage_view(row, detail)} },
                            }
                        }
                    },
                }
            }
                },
            }
        }
    }
}

pub fn CommercialPackagesScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let scope = format!(
        "{}\u{1f}commercial-packages",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        CommercialPackagesBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn CommercialPackagesBodyView(port: AdmPort, holding_slug: String) -> Element {
    commercial_packages_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn commercial_packages_body(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let packages = use_resource(move || {
        let p = first.clone();
        async move {
            let _ = p.get_governance_workspace().await;
            let access = p.access().await?;
            if pkg_read_note(&access).is_some() {
                return Ok((access, None));
            }
            let list = p.get_commercial_companies().await?;
            Ok((access, Some(list)))
        }
    });
    let got_packages = packages.read();
    let packages_retry = Callback::new(move |_: ()| {
        let mut p = packages;
        p.restart();
    });
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Manage Company packages", &holding_slug)}
            section { class: "ad-card", aria_label: "Company packages workspace",
                match view((*got_packages).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, packages_retry),
                    View::Ready((access, list)) => {
                        match list {
                            None => rsx! {
                                p { class: "ad-muted", role: "alert", "{pkg_read_note(access).unwrap_or_default()}" }
                            },
                            Some(list) => {
                                let rows = pkg_company_rows(list);
                                rsx! {
                                    if let Some(note) = pkg_can_apply_note(list.can_apply) {
                                        p { class: "ad-muted", role: "alert", "{note}" }
                                    }
                                    if rows.is_empty() {
                                        p { class: "ad-muted", "No companies are available for review." }
                                    }
                                    {row_list(&rows)}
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
pub fn PositionRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let scope = format!(
        "{}\u{1f}technology-position\u{1f}{id}",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        PositionRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn PositionRecordBodyView(port: AdmPort, holding_slug: String, id: String) -> Element {
    position_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn position_record_body(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let record = use_resource(move || {
        let p = first.clone();
        async move {
            let workspace = p.get_technology_organization().await?;
            let access = p.access().await?;
            Ok((workspace, access))
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let body = match view((*got).as_ref()) {
        View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
        View::Fail(error) => fail_block(error, retry),
        View::Ready((workspace, access)) => match organization_position(workspace, &id) {
            Some(row) => position_view(workspace, access, row),
            None => not_found("Position"),
        },
    };
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Position", &holding_slug)}
            section { class: "ad-card", aria_label: "Position record",
                {body}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn TeamRecordSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    let Some(mapped) = team_record_section(&section) else {
        return not_found_page("Team not found", &holding_slug);
    };
    team_record_with_section(port, holding_slug, id, mapped.to_owned())
}

#[allow(non_snake_case)]
pub fn TeamRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    team_record_with_section(port, holding_slug, id, "policies".to_owned())
}

#[allow(non_snake_case)]
fn team_record_with_section(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    let scope = format!(
        "{}\u{1f}technology-team\u{1f}{id}\u{1f}{section}",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        TeamRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id, section: section }
    }
}

#[component]
fn TeamRecordBodyView(port: AdmPort, holding_slug: String, id: String, section: String) -> Element {
    team_record_body(port.0, holding_slug, id, section)
}

#[allow(non_snake_case)]
fn team_record_body(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    let first = port.clone();
    let record = use_resource(move || {
        let p = first.clone();
        async move {
            let workspace = p.get_technology_organization().await?;
            let access = p.access().await?;
            Ok((workspace, access))
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let body = match view((*got).as_ref()) {
        View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
        View::Fail(error) => fail_block(error, retry),
        View::Ready((workspace, access)) => {
            if let Some(note) = team_directory_note(access, &section) {
                rsx! { p { class: "ad-muted", role: "alert", "{note}" } }
            } else {
                match organization_team(workspace, &id) {
                    Some(row) => team_view(workspace, access, row),
                    None => not_found("Team"),
                }
            }
        }
    };
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Team", &holding_slug)}
            section { class: "ad-card", aria_label: "Team record",
                {body}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PersonRecordSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    let Some(mapped) = person_record_section(&section) else {
        return not_found_page("Person not found", &holding_slug);
    };
    person_record_with_section(port, holding_slug, id, mapped.to_owned())
}

#[allow(non_snake_case)]
pub fn PersonRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    person_record_with_section(port, holding_slug, id, "policies".to_owned())
}

#[allow(non_snake_case)]
fn person_record_with_section(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    let scope = format!(
        "{}\u{1f}technology-person\u{1f}{id}\u{1f}{section}",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        PersonRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id, section: section }
    }
}

#[component]
fn PersonRecordBodyView(port: AdmPort, holding_slug: String, id: String, section: String) -> Element {
    person_record_body(port.0, holding_slug, id, section)
}

#[allow(non_snake_case)]
fn person_record_body(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    let first = port.clone();
    let record = use_resource(move || {
        let p = first.clone();
        async move {
            let workspace = p.get_technology_organization().await?;
            let access = p.access().await?;
            Ok((workspace, access))
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let body = match view((*got).as_ref()) {
        View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
        View::Fail(error) => fail_block(error, retry),
        View::Ready((workspace, access)) => {
            if let Some(note) = person_directory_note(access, &section) {
                rsx! { p { class: "ad-muted", role: "alert", "{note}" } }
            } else {
                match organization_person(workspace, &id) {
                    Ok(Some(row)) => person_view(workspace, row),
                    Ok(None) => not_found("Person"),
                    Err(error) => fail_block(&error, retry),
                }
            }
        }
    };
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Person", &holding_slug)}
            section { class: "ad-card", aria_label: "Person record",
                {body}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn BranchRecordSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    let Some(mapped) = branch_record_section(&section) else {
        return not_found_page("Branch not found", &holding_slug);
    };
    branch_record_with_section(port, holding_slug, id, mapped.to_owned())
}

#[allow(non_snake_case)]
pub fn BranchRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    branch_record_with_section(port, holding_slug, id, "policies".to_owned())
}

#[allow(non_snake_case)]
fn branch_record_with_section(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    let scope = format!(
        "{}\u{1f}technology-branch\u{1f}{id}\u{1f}{section}",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        BranchRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id, section: section }
    }
}

#[component]
fn BranchRecordBodyView(port: AdmPort, holding_slug: String, id: String, section: String) -> Element {
    branch_record_body(port.0, holding_slug, id, section)
}

#[allow(non_snake_case)]
fn branch_record_body(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    let first = port.clone();
    let record = use_resource(move || {
        let p = first.clone();
        async move {
            let workspace = p.get_technology_organization().await?;
            let access = p.access().await?;
            Ok((workspace, access))
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let body = match view((*got).as_ref()) {
        View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
        View::Fail(error) => fail_block(error, retry),
        View::Ready((workspace, access)) => {
            if let Some(note) = branch_directory_note(access, &section) {
                rsx! { p { class: "ad-muted", role: "alert", "{note}" } }
            } else {
                match organization_branch(workspace, &id) {
                    Some(row) => branch_view(workspace, access, row),
                    None => not_found("Branch"),
                }
            }
        }
    };
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Branch", &holding_slug)}
            section { class: "ad-card", aria_label: "Branch record",
                {body}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn LevelRecordSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    let Some(mapped) = level_record_section(&section) else {
        return not_found_page("Level not found", &holding_slug);
    };
    level_record_with_section(port, holding_slug, id, mapped.to_owned())
}

#[allow(non_snake_case)]
pub fn LevelRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    level_record_with_section(port, holding_slug, id, "policies".to_owned())
}

#[allow(non_snake_case)]
fn level_record_with_section(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    let scope = format!(
        "{}\u{1f}technology-level\u{1f}{id}\u{1f}{section}",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        LevelRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id, section: section }
    }
}

#[component]
fn LevelRecordBodyView(port: AdmPort, holding_slug: String, id: String, section: String) -> Element {
    level_record_body(port.0, holding_slug, id, section)
}

#[allow(non_snake_case)]
fn level_record_body(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    let first = port.clone();
    let record = use_resource(move || {
        let p = first.clone();
        async move {
            let workspace = p.get_technology_organization().await?;
            let access = p.access().await?;
            Ok((workspace, access))
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let body = match view((*got).as_ref()) {
        View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
        View::Fail(error) => fail_block(error, retry),
        View::Ready((workspace, access)) => {
            if let Some(note) = level_directory_note(access, &section) {
                rsx! { p { class: "ad-muted", role: "alert", "{note}" } }
            } else {
                match organization_level(workspace, &id) {
                    Some(row) => level_view(workspace, access, row),
                    None => not_found("Level"),
                }
            }
        }
    };
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Level", &holding_slug)}
            section { class: "ad-card", aria_label: "Level record",
                {body}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CompanyRecordSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if CompanySection::parse(&section).is_none() {
        return not_found_page("Company not found", &holding_slug);
    }
    company_record_with_section(port, holding_slug, id, section)
}

#[allow(non_snake_case)]
pub fn CompanyRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    company_record_with_section(port, holding_slug, id, "policies".to_owned())
}

#[allow(non_snake_case)]
fn company_record_with_section(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    let scope = format!(
        "{}\u{1f}technology-company\u{1f}{id}\u{1f}{section}",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        CompanyRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id, section: section }
    }
}

#[component]
fn CompanyRecordBodyView(port: AdmPort, holding_slug: String, id: String, section: String) -> Element {
    company_record_body(port.0, holding_slug, id, section)
}

fn company_view(row: &CompanyRecord) -> Element {
    rsx! {
        dl { class: "ad-fields",
            {field("Name", &row.display_name)}
            {field("Slug", &row.slug)}
            {field("Status", &row.status)}
            {field("Hierarchy revision", &row.hierarchy_revision.to_string())}
            {field("Section", row.section.screen_section())}
        }
    }
}

#[allow(non_snake_case)]
fn company_record_body(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    let first = port.clone();
    let record = use_resource(move || {
        let p = first.clone();
        async move {
            let workspace = p.get_technology_organization().await?;
            let access = p.access().await?;
            Ok((workspace, access))
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let body = match view((*got).as_ref()) {
        View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
        View::Fail(error) => fail_block(error, retry),
        View::Ready((workspace, access)) => match company_record(workspace, access, &id, Some(&section)) {
            Ok(row) => company_view(&row),
            Err(AdminError::Forbidden) => rsx! { p { class: "ad-muted", role: "alert", "Your role can open this company but cannot open its directory. The directory needs the iam.read permission." } },
            Err(AdminError::NotFound) => not_found("Company"),
            Err(error) => fail_block(&error, retry),
        },
    };
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Company", &holding_slug)}
            section { class: "ad-card", aria_label: "Company record",
                {body}
            }
        }
    }
}

pub fn organization_directory_note(can_read_directory: bool) -> Option<String> {
    if can_read_directory {
        None
    } else {
        Some(
            "The organization directory needs the iam.read permission in a holding-level scope."
                .to_owned(),
        )
    }
}

pub fn organization_unit_rows(workspace: &TechnologyOrganizationWorkspace) -> Vec<Row> {
    workspace
        .nodes
        .iter()
        .map(|node| Row {
            id: node.id.clone(),
            title: node.display_name.clone(),
            sub: join_bits(&[&node.kind, &node.status]),
            amount: node.slug.clone(),
        })
        .collect()
}

pub fn organization_position_rows(workspace: &TechnologyOrganizationWorkspace) -> Vec<Row> {
    workspace
        .positions
        .iter()
        .map(|row| Row {
            id: row.id.clone(),
            title: row.title.clone(),
            sub: join_bits(&[
                &organization_node_name(workspace, Some(&row.company_id)),
                &organization_node_name(workspace, row.branch_id.as_deref()),
            ]),
            amount: if row.active {
                "Active".to_owned()
            } else {
                "Inactive".to_owned()
            },
        })
        .collect()
}

pub fn organization_level_rows(workspace: &TechnologyOrganizationWorkspace) -> Vec<Row> {
    workspace
        .levels
        .iter()
        .map(|level| Row {
            id: level.id.clone(),
            title: level.name.clone(),
            sub: level.level_number.to_string(),
            amount: String::new(),
        })
        .collect()
}

pub fn organization_people_rows(workspace: &TechnologyOrganizationWorkspace) -> Vec<Row> {
    workspace
        .people
        .iter()
        .map(|person| Row {
            id: person.engagement_id.clone(),
            title: person.legal_name.clone(),
            sub: join_bits(&[&person.status, &person.job_title]),
            amount: person.level_name.clone().unwrap_or_default(),
        })
        .collect()
}

fn organization_index_view(
    workspace: &TechnologyOrganizationWorkspace,
    index: &OrganizationIndexRecord,
) -> Element {
    let units = organization_unit_rows(workspace);
    let positions = organization_position_rows(workspace);
    let levels = organization_level_rows(workspace);
    let people = organization_people_rows(workspace);
    rsx! {
        div {
            dl { class: "ad-fields",
                {field("People", &index.engagement_ids.len().to_string())}
                {field("Positions", &index.position_ids.len().to_string())}
                {field("Organization units", &index.node_ids.len().to_string())}
                {field("Levels", &index.level_ids.len().to_string())}
            }
            if let Some(note) = organization_directory_note(index.can_read_directory) {
                p { class: "ad-muted", role: "alert", "{note}" }
            } else {
                h2 { class: "ad-h2", "Organization units" }
                if units.is_empty() {
                    p { class: "ad-muted", "No organization units are available in this workspace yet." }
                } else {
                    {row_list(&units)}
                }
                h2 { class: "ad-h2", "Positions" }
                if positions.is_empty() {
                    p { class: "ad-muted", "No positions are available in this workspace yet." }
                } else {
                    {row_list(&positions)}
                }
                h2 { class: "ad-h2", "Levels" }
                if levels.is_empty() {
                    p { class: "ad-muted", "No levels are available in this workspace yet." }
                } else {
                    {row_list(&levels)}
                }
                h2 { class: "ad-h2", "People" }
                if people.is_empty() {
                    p { class: "ad-muted", "No people are available in this workspace yet." }
                } else {
                    {row_list(&people)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn OrganizationWorkspaceScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let scope = format!(
        "{}\u{1f}organization",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        OrganizationWorkspaceBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn OrganizationWorkspaceBodyView(port: AdmPort, holding_slug: String) -> Element {
    organization_workspace_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn organization_workspace_body(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let record = use_resource(move || {
        let p = first.clone();
        async move {
            let workspace = p.get_technology_organization().await?;
            let access = p.access().await?;
            Ok((workspace, access))
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let body = match view((*got).as_ref()) {
        View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
        View::Fail(error) => fail_block(error, retry),
        View::Ready((workspace, access)) => {
            match organization_index_record(workspace, access, &workspace.company_id) {
                Ok(index) => organization_index_view(workspace, &index),
                Err(AdminError::NotFound) => not_found("Organization"),
                Err(AdminError::Forbidden) => rsx! { p { class: "ad-muted", role: "alert", "Your role cannot open this organization workspace." } },
                Err(error) => fail_block(&error, retry),
            }
        }
    };
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Organization", &holding_slug)}
            section { class: "ad-card", aria_label: "Organization workspace",
                {body}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn UsageGroupRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let scope = format!(
        "{}\u{1f}usage-group\u{1f}{id}",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        UsageGroupRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn UsageGroupRecordBodyView(port: AdmPort, holding_slug: String, id: String) -> Element {
    usage_group_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn UsageItemRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let scope = format!(
        "{}\u{1f}usage-item\u{1f}{id}",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        UsageItemRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn UsageItemRecordBodyView(port: AdmPort, holding_slug: String, id: String) -> Element {
    usage_record_body(port.0, holding_slug, id, "Usage")
}

#[allow(non_snake_case)]
fn usage_group_record_body(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scoped = usage_group_month(&id);
    let first = port.clone();
    let access = use_resource(move || {
        let p = first.clone();
        async move {
            let _ = p.get_governance_workspace().await;
            p.access().await
        }
    });
    let second = port.clone();
    let want = scoped.clone();
    let group = use_resource(move || {
        let p = second.clone();
        let want = want.clone();
        async move {
            match want {
                Some((group_id, month)) => p.get_usage_group(&month, &group_id).await,
                None => Ok(None),
            }
        }
    });
    let got_access = access.read();
    let got_group = group.read();
    let access_retry = Callback::new(move |_: ()| {
        let mut a = access;
        a.restart();
    });
    let group_retry = Callback::new(move |_: ()| {
        let mut g = group;
        g.restart();
    });
    let body = match view((*got_access).as_ref()) {
        View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
        View::Fail(error) => fail_block(error, access_retry),
        View::Ready(access) => match usage_note(access) {
            Some(note) => rsx! { p { class: "ad-muted", role: "alert", "{note}" } },
            None => match &scoped {
                None => rsx! {
                    div { class: "ad-empty",
                        p { class: "ad-empty-title", "Company usage" }
                        p { class: "ad-muted", "This usage group link does not carry its month, so the scoped record cannot be loaded. Open Platform usage, load the month, then open the group again." }
                    }
                },
                Some((group_id, month)) => match view((*got_group).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, group_retry),
                    View::Ready(Some(row)) if row.id == *group_id && row.period == *month => usage_group_view(row),
                    View::Ready(_) => not_found("Company usage"),
                },
            },
        },
    };
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Company usage", &holding_slug)}
            section { class: "ad-card", aria_label: "Usage group record",
                {body}
            }
        }
    }
}

#[allow(non_snake_case)]
fn usage_record_body(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
    title: &'static str,
) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            match usage_month_of(&want) {
                Some(month) => {
                    let row = p.get_executive_usage(month).await?;
                    Ok(usage_selected(&row, &want))
                }
                None => Ok(None),
            }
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
            {head(title, &holding_slug)}
            section { class: "ad-card", aria_label: "Usage record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(row)) => rsx! { {usage_record_view(row)} },
                    View::Ready(None) => not_found(title),
                }
            }
        }
    }
}

#[derive(Clone)]
struct OpsProvisionAction {
    draft: ProvisionHoldingDraft,
    key: String,
}

#[derive(Clone)]
struct OpsRecoverAction {
    draft: RecoverDeadLetterDraft,
    key: String,
}

#[derive(Clone)]
struct OpsMigrationAction {
    draft: RunMigrationDraft,
    key: String,
}

fn ops_detail_view(workspace: &OperationsWorkspace) -> Element {
    let control = ops_control_rows(workspace);
    let provision = ops_provision_rows(workspace);
    let slots = ops_slot_rows(workspace);
    let holdings = ops_holding_rows(workspace);
    let totals = format!(
        "{} holdings · {} pending · {} dead-letter · {} claimed",
        workspace.total_holdings,
        workspace.total_pending,
        workspace.total_dead,
        workspace.total_claimed
    );
    rsx! {
        div {
            p { class: "ad-muted", "{totals}" }
            h2 { class: "ad-h2", "Infrastructure" }
            if control.is_empty() {
                p { class: "ad-muted", "No control services reported infrastructure status." }
            } else {
                {row_list(&control)}
            }
            h2 { class: "ad-h2", "Provisioned holdings" }
            if provision.is_empty() {
                p { class: "ad-muted", "No holdings have been provisioned yet." }
            } else {
                {row_list(&provision)}
            }
            h2 { class: "ad-h2", "Available resource slots" }
            if slots.is_empty() {
                p { class: "ad-muted", "No resource slot is available for a new Holding." }
            } else {
                {row_list(&slots)}
            }
            h2 { class: "ad-h2", "Holdings" }
            if holdings.is_empty() {
                p { class: "ad-muted", "No holdings are registered." }
            } else {
                {row_list(&holdings)}
                for holding in &workspace.holdings {
                    p { class: "ad-muted", "{ops_holding_infrastructure_line(holding)}" }
                }
            }
            for holding in &workspace.holdings {
                p { class: "ad-muted", "{ops_migration_state_line(holding)}" }
            }
            for holding in &workspace.holdings {
                if !holding.dead_letters.is_empty() {
                    h2 { class: "ad-h2", "Failed jobs in {holding.display_name}" }
                    {row_list(&ops_dead_rows(holding))}
                }
            }
        }
    }
}

fn ops_provision_view(row: &PlatformProvisionRow) -> Element {
    rsx! {
        dl { class: "ad-fields",
            {field("Holding", &row.display_name)}
            {field("Slug", &row.slug)}
            {field("Status", &row.status)}
            {field("Holding ID", &row.holding_id)}
            {field("Version", &format!("v{}", row.version))}
            if let Some(error) = &row.error {
                {field("Error", error)}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PlatformProvisionRecord(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = format!(
        "{}\u{1f}platform-provision\u{1f}{id}",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        PlatformProvisionRecordBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn PlatformProvisionRecordBodyView(port: AdmPort, holding_slug: String, id: String) -> Element {
    platform_provision_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn platform_provision_record_body(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_platform_provision(&want).await }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Platform provision", &holding_slug)}
            section { class: "ad-card", aria_label: "Platform provision record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(row)) if row.id == id => rsx! { {ops_provision_view(row)} },
                    View::Ready(_) => not_found("Platform provision"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn OperationsWorkspaceScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}operations", scope_key(&holding_slug, &port));
    rsx! {
        OperationsWorkspaceBodyView { key: "{scope}", port: AdmPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn OperationsWorkspaceBodyView(port: AdmPort, holding_slug: String) -> Element {
    operations_workspace_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn operations_workspace_body(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move { p.get_operations_workspace().await }
    });
    let slot_text = use_signal(String::new);
    let slug_text = use_signal(String::new);
    let display_text = use_signal(String::new);
    let provision_reason = use_signal(String::new);
    let recover_holding = use_signal(String::new);
    let recover_event = use_signal(String::new);
    let recover_reason = use_signal(String::new);
    let migrate_holding = use_signal(String::new);
    let migrate_reason = use_signal(String::new);
    let seeded = use_signal(|| false);
    let mut provision_action = use_signal(|| None::<OpsProvisionAction>);
    let mut recover_action = use_signal(|| None::<OpsRecoverAction>);
    let mut migration_action = use_signal(|| None::<OpsMigrationAction>);
    let mut provision_receipt = use_signal(|| None::<ProvisionHoldingResult>);
    let mut recover_receipt = use_signal(|| None::<RecoverDeadLetterResult>);
    let mut migration_receipt = use_signal(|| None::<RunMigrationResult>);
    let mut failed_provision = use_signal(|| None::<AdminError>);
    let mut failed_recover = use_signal(|| None::<AdminError>);
    let mut failed_migration = use_signal(|| None::<AdminError>);
    let mut held_migration = use_signal(|| None::<OpsMigrationAction>);
    let mut applied_provision = use_signal(|| None::<String>);
    let mut applied_recover = use_signal(|| None::<String>);
    let mut applied_migration = use_signal(|| None::<String>);
    use_effect(move || {
        let mut slot_text = slot_text;
        let mut recover_holding = recover_holding;
        let mut recover_event = recover_event;
        let mut migrate_holding = migrate_holding;
        let mut seeded = seeded;
        if *seeded.read() {
            return;
        }
        let got = workspace.read();
        if let Some(Ok(page)) = (*got).as_ref() {
            if let Some(slot) = page.slots.first() {
                slot_text.set(slot.id.clone());
            }
            if let Some(holding) = page
                .holdings
                .iter()
                .find(|holding| holding.status != "unavailable")
            {
                migrate_holding.set(holding.id.clone());
            }
            for holding in &page.holdings {
                if let Some(dead) = holding.dead_letters.first() {
                    recover_holding.set(holding.id.clone());
                    recover_event.set(dead.id.clone());
                    break;
                }
            }
            seeded.set(true);
        }
    });
    let second = port.clone();
    let provision_write = use_resource(move || {
        let p = second.clone();
        async move {
            let current = provision_action.read().clone();
            match current {
                Some(want) => p.provision_holding(&want.draft, &want.key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut provision_action = provision_action;
        let mut provision_receipt = provision_receipt;
        let mut failed_provision = failed_provision;
        let mut applied_provision = applied_provision;
        if provision_action.read().is_none() {
            return;
        }
        let done = {
            let got = provision_write.read();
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
                let fingerprint = format!("{}:{}", change.id, change.version);
                if applied_provision.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                applied_provision.set(Some(fingerprint));
                provision_receipt.set(Some(change));
                failed_provision.set(None);
                provision_action.set(None);
                let mut w = workspace;
                w.restart();
            }
            Ok(None) => {}
            Err(error) => {
                failed_provision.set(Some(error));
                provision_action.set(None);
            }
        }
    });
    let third = port.clone();
    let recover_write = use_resource(move || {
        let p = third.clone();
        async move {
            let current = recover_action.read().clone();
            match current {
                Some(want) => p.recover_dead_letter(&want.draft, &want.key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut recover_action = recover_action;
        let mut recover_receipt = recover_receipt;
        let mut failed_recover = failed_recover;
        let mut applied_recover = applied_recover;
        if recover_action.read().is_none() {
            return;
        }
        let done = {
            let got = recover_write.read();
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
                let fingerprint = format!("{}:{}", change.event_id, change.recovered_at);
                if applied_recover.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                applied_recover.set(Some(fingerprint));
                recover_receipt.set(Some(change));
                failed_recover.set(None);
                recover_action.set(None);
                let mut w = workspace;
                w.restart();
            }
            Ok(None) => {}
            Err(error) => {
                failed_recover.set(Some(error));
                recover_action.set(None);
            }
        }
    });
    let fourth = port.clone();
    let migration_write = use_resource(move || {
        let p = fourth.clone();
        async move {
            let current = migration_action.read().clone();
            match current {
                Some(want) => p.run_holding_migration(&want.draft, &want.key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let mut migration_action = migration_action;
        let mut migration_receipt = migration_receipt;
        let mut failed_migration = failed_migration;
        let mut held_migration = held_migration;
        let mut applied_migration = applied_migration;
        if migration_action.read().is_none() {
            return;
        }
        let done = {
            let got = migration_write.read();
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
                let fingerprint = format!("{}:{}", change.run_id, change.finished_at);
                if applied_migration.read().as_deref() == Some(fingerprint.as_str()) {
                    return;
                }
                applied_migration.set(Some(fingerprint));
                migration_receipt.set(Some(change));
                failed_migration.set(None);
                held_migration.set(None);
                migration_action.set(None);
                let mut w = workspace;
                w.restart();
            }
            Ok(None) => {}
            Err(error) => {
                if migration_should_hold(&error) {
                    held_migration.set(migration_action.read().clone());
                } else {
                    held_migration.set(None);
                }
                failed_migration.set(Some(error));
                migration_action.set(None);
            }
        }
    });
    let on_provision = {
        let mut provision_action = provision_action;
        let mut provision_receipt = provision_receipt;
        let mut failed_provision = failed_provision;
        let recover_action = recover_action;
        let migration_action = migration_action;
        let workspace = workspace;
        Callback::new(move |_: MouseEvent| {
            let mut provision_action = provision_action;
            let mut provision_receipt = provision_receipt;
            let mut failed_provision = failed_provision;
            if provision_action.read().is_some()
                || recover_action.read().is_some()
                || migration_action.read().is_some()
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
            let Some(page) = held else {
                return;
            };
            if ops_manage_note(&page.actor_role).is_some() {
                return;
            }
            let Some(draft) = ops_provision_draft(
                &page.slots,
                &slot_text.read().clone(),
                &slug_text.read().clone(),
                &display_text.read().clone(),
                &provision_reason.read().clone(),
            ) else {
                return;
            };
            let key = ops_provision_key(&draft);
            provision_receipt.set(None);
            failed_provision.set(None);
            provision_action.set(Some(OpsProvisionAction { draft, key }));
        })
    };
    let on_recover = {
        let mut recover_action = recover_action;
        let mut recover_receipt = recover_receipt;
        let mut failed_recover = failed_recover;
        let provision_action = provision_action;
        let migration_action = migration_action;
        let workspace = workspace;
        Callback::new(move |_: MouseEvent| {
            let mut recover_action = recover_action;
            let mut recover_receipt = recover_receipt;
            let mut failed_recover = failed_recover;
            if provision_action.read().is_some()
                || recover_action.read().is_some()
                || migration_action.read().is_some()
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
            let Some(page) = held else {
                return;
            };
            if ops_manage_note(&page.actor_role).is_some() {
                return;
            }
            let Some(draft) = ops_recover_draft(
                &page.holdings,
                &recover_holding.read().clone(),
                &recover_event.read().clone(),
                &recover_reason.read().clone(),
            ) else {
                return;
            };
            let key = ops_recover_key(&draft);
            recover_receipt.set(None);
            failed_recover.set(None);
            recover_action.set(Some(OpsRecoverAction { draft, key }));
        })
    };
    let on_migrate = {
        let mut migration_action = migration_action;
        let mut migration_receipt = migration_receipt;
        let mut failed_migration = failed_migration;
        let provision_action = provision_action;
        let recover_action = recover_action;
        let held_migration = held_migration;
        let workspace = workspace;
        Callback::new(move |_: MouseEvent| {
            let mut migration_action = migration_action;
            let mut migration_receipt = migration_receipt;
            let mut failed_migration = failed_migration;
            if provision_action.read().is_some()
                || recover_action.read().is_some()
                || migration_action.read().is_some()
                || held_migration.read().is_some()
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
            let Some(page) = held else {
                return;
            };
            if ops_manage_note(&page.actor_role).is_some() {
                return;
            }
            let Some(draft) = ops_migration_draft(
                &page.holdings,
                &migrate_holding.read().clone(),
                &migrate_reason.read().clone(),
            ) else {
                return;
            };
            let key = ops_migration_key(&draft);
            migration_receipt.set(None);
            failed_migration.set(None);
            migration_action.set(Some(OpsMigrationAction { draft, key }));
        })
    };
    let on_migrate_replay = {
        let mut migration_action = migration_action;
        let mut failed_migration = failed_migration;
        let mut held_migration = held_migration;
        let provision_action = provision_action;
        let recover_action = recover_action;
        let workspace = workspace;
        Callback::new(move |_: MouseEvent| {
            let mut migration_action = migration_action;
            let mut failed_migration = failed_migration;
            let mut held_migration = held_migration;
            if provision_action.read().is_some()
                || recover_action.read().is_some()
                || migration_action.read().is_some()
            {
                return;
            }
            let held = held_migration.read().clone();
            let Some(held) = held else {
                return;
            };
            let page = {
                let got = workspace.read();
                match (*got).as_ref() {
                    Some(Ok(page)) => Some(page.clone()),
                    _ => None,
                }
            };
            let Some(page) = page else {
                return;
            };
            if ops_manage_note(&page.actor_role).is_some() {
                return;
            }
            {
                let mut selected = migrate_holding;
                selected.set(held.draft.holding_id.clone());
            }
            {
                let mut selected = migrate_reason;
                selected.set(held.draft.reason.clone());
            }
            failed_migration.set(None);
            migration_action.set(Some(held));
        })
    };
    let got = workspace.read();
    let retry = Callback::new(move |_: ()| {
        let mut w = workspace;
        w.restart();
    });
    let refresh = {
        let failed_provision = failed_provision;
        let failed_recover = failed_recover;
        let failed_migration = failed_migration;
        let held_migration = held_migration;
        Callback::new(move |_: ()| {
            let mut failed_provision = failed_provision;
            failed_provision.set(None);
            let mut failed_recover = failed_recover;
            failed_recover.set(None);
            let mut failed_migration = failed_migration;
            if held_migration.read().is_none() {
                failed_migration.set(None);
            }
            let mut w = workspace;
            w.restart();
        })
    };
    let slot_now = slot_text.read().clone();
    let slug_now = slug_text.read().clone();
    let display_now = display_text.read().clone();
    let provision_reason_now = provision_reason.read().clone();
    let recover_holding_now = recover_holding.read().clone();
    let recover_event_now = recover_event.read().clone();
    let recover_reason_now = recover_reason.read().clone();
    let migrate_holding_now = migrate_holding.read().clone();
    let migrate_reason_now = migrate_reason.read().clone();
    let busy = provision_action.read().is_some()
        || recover_action.read().is_some()
        || migration_action.read().is_some();
    let provision_receipt_now = provision_receipt.read().clone();
    let recover_receipt_now = recover_receipt.read().clone();
    let migration_receipt_now = migration_receipt.read().clone();
    let failed_provision_now = failed_provision.read().clone();
    let failed_recover_now = failed_recover.read().clone();
    let failed_migration_now = failed_migration.read().clone();
    let migration_held_now = held_migration.read().clone();
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Platform operations", &holding_slug)}
            section { class: "ad-card", aria_label: "Platform operations workspace",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(page) => {
                        let read_note = ops_read_note(&page.actor_role);
                        if let Some(note) = &read_note {
                            rsx! { p { class: "ad-muted", role: "alert", "{note}" } }
                        } else {
                        let manage_note = ops_manage_note(&page.actor_role);
                        let denied = manage_note.is_some();
                        let provision_ok = ops_provision_ready(&page.slots, &slot_now, &slug_now, &display_now, &provision_reason_now);
                        let recover_ok = ops_recover_ready(&page.holdings, &recover_holding_now, &recover_event_now, &recover_reason_now);
                        let recover_dead = ops_recover_row(&page.holdings, &recover_holding_now, &recover_event_now).map(|(_, dead)| dead.clone());
                        let recover_has_dead = page.holdings.iter().any(|holding| !holding.dead_letters.is_empty());
                        let migration_ok = ops_migration_can_run(&page.actor_role, &page.holdings, &migrate_holding_now, &migrate_reason_now);
                        rsx! {
                            {ops_detail_view(page)}
                            if let Some(note) = &manage_note {
                                p { class: "ad-muted", "{note}" }
                            }
                            div { class: "ad-actions",
                                h2 { class: "ad-h2", "Provision a Holding" }
                                label { class: "ad-label", r#for: "ad-ops-slot", "Resource slot" }
                                input {
                                    id: "ad-ops-slot",
                                    class: "ad-input",
                                    value: "{slot_now}",
                                    disabled: busy || denied,
                                    oninput: move |event| {
                                        let mut value = slot_text;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", r#for: "ad-ops-slug", "Company URL slug" }
                                input {
                                    id: "ad-ops-slug",
                                    class: "ad-input",
                                    value: "{slug_now}",
                                    disabled: busy || denied,
                                    oninput: move |event| {
                                        let mut value = slug_text;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", r#for: "ad-ops-display", "Display name" }
                                input {
                                    id: "ad-ops-display",
                                    class: "ad-input",
                                    value: "{display_now}",
                                    disabled: busy || denied,
                                    oninput: move |event| {
                                        let mut value = display_text;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", r#for: "ad-ops-provision-reason", "Reason" }
                                input {
                                    id: "ad-ops-provision-reason",
                                    class: "ad-input",
                                    value: "{provision_reason_now}",
                                    disabled: busy || denied,
                                    oninput: move |event| {
                                        let mut value = provision_reason;
                                        value.set(event.value());
                                    },
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn",
                                        disabled: busy || denied || !provision_ok,
                                        onclick: on_provision,
                                        "Provision holding"
                                    }
                                }
                                if let Some(error) = &failed_provision_now {
                                    {write_fail(error, refresh.clone())}
                                }
                                if let Some(change) = &provision_receipt_now {
                                    p { class: "ad-muted", role: "status", "{ops_provision_line(change)}" }
                                }
                            }
                            div { class: "ad-actions",
                                h2 { class: "ad-h2", "Recover a failed job" }
                                label { class: "ad-label", r#for: "ad-ops-recover-holding", "Holding" }
                                select {
                                    id: "ad-ops-recover-holding",
                                    class: "ad-input",
                                    disabled: busy || denied,
                                    onchange: move |event| {
                                        let mut value = recover_holding;
                                        value.set(event.value());
                                        let mut selected = recover_event;
                                        selected.set(String::new());
                                    },
                                option { value: "", selected: recover_holding_now.is_empty(), "Choose a holding" }
                                    for holding in page.holdings.iter().filter(|holding| !holding.dead_letters.is_empty()) {
                                        option {
                                            value: "{holding.id}",
                                            selected: recover_holding_now == holding.id,
                                            "{holding.display_name} · {holding.id.clone()}"
                                        }
                                    }
                                }
                                label { class: "ad-label", r#for: "ad-ops-recover-event", "Failed job" }
                                select {
                                    id: "ad-ops-recover-event",
                                    class: "ad-input",
                                    disabled: busy || denied || recover_holding_now.is_empty(),
                                    onchange: move |event| {
                                        let mut value = recover_event;
                                        value.set(event.value());
                                    },
                                option { value: "", selected: recover_event_now.is_empty(), "Choose a failed job" }
                                    for holding in &page.holdings {
                                        if holding.id == recover_holding_now {
                                            for dead in &holding.dead_letters {
                                                option {
                                                    value: "{dead.id}",
                                                    selected: recover_event_now == dead.id,
                                                    "{dead.event_type} · {dead.id.clone()} · {dead.attempts} attempts"
                                                }
                                            }
                                        }
                                    }
                                }
                                if let Some(dead) = &recover_dead {
                                    p { class: "ad-muted", "{dead.attempts} attempts · {dead.last_error.clone().unwrap_or_else(|| \"no error recorded\".to_owned())}" }
                                } else if recover_has_dead {
                                    p { class: "ad-muted", role: "status", "Choose a current failed job to recover." }
                                } else {
                                    p { class: "ad-muted", "No failed jobs are waiting to recover." }
                                }
                                label { class: "ad-label", r#for: "ad-ops-recover-reason", "Reason" }
                                input {
                                    id: "ad-ops-recover-reason",
                                    class: "ad-input",
                                    value: "{recover_reason_now}",
                                    disabled: busy || denied,
                                    oninput: move |event| {
                                        let mut value = recover_reason;
                                        value.set(event.value());
                                    },
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn",
                                        disabled: busy || denied || !recover_ok,
                                        onclick: on_recover,
                                        "Recover failed job"
                                    }
                                }
                                if let Some(error) = &failed_recover_now {
                                    {write_fail(error, refresh.clone())}
                                }
                                if let Some(change) = &recover_receipt_now {
                                    p { class: "ad-muted", role: "status", "{ops_recover_line(change)}" }
                                }
                            }
                            div { class: "ad-actions",
                                h2 { class: "ad-h2", "Run a Holding migration" }
                                p { class: "ad-muted", "Track {MIGRATION_TRACK}" }
                                label { class: "ad-label", r#for: "ad-ops-migrate-holding", "Holding ID" }
                                input {
                                    id: "ad-ops-migrate-holding",
                                    class: "ad-input",
                                    value: "{migrate_holding_now}",
                                    disabled: busy || denied || migration_held_now.is_some(),
                                    oninput: move |event| {
                                        let mut value = migrate_holding;
                                        value.set(event.value());
                                    },
                                }
                                label { class: "ad-label", r#for: "ad-ops-migrate-reason", "Reason" }
                                input {
                                    id: "ad-ops-migrate-reason",
                                    class: "ad-input",
                                    value: "{migrate_reason_now}",
                                    disabled: busy || denied || migration_held_now.is_some(),
                                    oninput: move |event| {
                                        let mut value = migrate_reason;
                                        value.set(event.value());
                                    },
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn",
                                        disabled: busy || denied || !migration_ok || migration_held_now.is_some(),
                                        onclick: on_migrate,
                                        "Run holding migration"
                                    }
                                }
                                if let Some(error) = &failed_migration_now {
                                    {write_fail(error, refresh.clone())}
                                }
                                if let Some(held) = &migration_held_now {
                                    p { class: "ad-muted", role: "status", "{ops_migration_recovery_line(&held.draft, &held.key)}" }
                                    div { class: "ad-action-row",
                                        button {
                                            class: "ad-btn",
                                            disabled: busy || denied,
                                            onclick: on_migrate_replay,
                                            "Replay with original key"
                                        }
                                    }
                                }
                                if let Some(change) = &migration_receipt_now {
                                    p { class: "ad-muted", role: "status", "{ops_migration_line(change)}" }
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

pub fn EvidenceSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<RecordKind>,
    detail_id: Option<String>,
) -> Element {
    if let Some((kind, id)) = section_detail(detail_kind, detail_id.clone()) {
        return match kind {
            RecordKind::AgentInvocation => {
                InvocationRecordSection(port, holding_slug, id, "overview".to_owned())
            }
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
            RecordKind::AgentPool => {
                PoolRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            RecordKind::AgentAssignment => {
                AssignmentRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            RecordKind::AgentVersion => {
                VersionRecordSection(port, holding_slug, id, "overview".to_owned())
            }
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
            RecordKind::IamAssignment => {
                IamAssignmentRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            RecordKind::IamGroup => {
                IamGroupRecordSection(port, holding_slug, id, "overview".to_owned())
            }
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
            RecordKind::BrandDraft => {
                BrandDraftRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            RecordKind::BrandVersion => {
                BrandVersionRecordSection(port, holding_slug, id, "overview".to_owned())
            }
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
            RecordKind::BillingCost => {
                BillingCostRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            RecordKind::BillingStatement => {
                BillingStatementRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            RecordKind::BillingLine => {
                BillingLineRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            RecordKind::BillingSource => {
                BillingSourceRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            _ => not_found_page("Billing record not found", &holding_slug),
        };
    }
    if detail_kind.is_some() || detail_id.is_some() {
        return not_found_page("Billing record not found", &holding_slug);
    }
    BillingWorkspaceScreen(port, holding_slug)
}

#[allow(non_snake_case)]
pub fn TechnologySection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<RecordKind>,
    detail_id: Option<String>,
) -> Element {
    if let Some((kind, id)) = section_detail(detail_kind, detail_id.clone()) {
        return match kind {
            RecordKind::Person => PersonRecord(port, holding_slug, id),
            RecordKind::Position => PositionRecord(port, holding_slug, id),
            RecordKind::Team => {
                TeamRecordSection(port, holding_slug, id, "policies".to_owned())
            }
            RecordKind::Branch => {
                BranchRecordSection(port, holding_slug, id, "policies".to_owned())
            }
            RecordKind::Company => {
                CompanyRecordSection(port, holding_slug, id, "policies".to_owned())
            }
            RecordKind::Level => {
                LevelRecordSection(port, holding_slug, id, "policies".to_owned())
            }
            _ => not_found_page("Technology record not found", &holding_slug),
        };
    }
    if detail_kind.is_some() || detail_id.is_some() {
        return not_found_page("Technology record not found", &holding_slug);
    }
    TechnologyWorkspaceScreen(port, holding_slug)
}

#[allow(non_snake_case)]
pub fn SettingsSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<RecordKind>,
    detail_id: Option<String>,
) -> Element {
    if let Some((kind, id)) = section_detail(detail_kind, detail_id.clone()) {
        return match kind {
            RecordKind::IamAssignment => {
                IamAssignmentRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            RecordKind::IamGroup => {
                IamGroupRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            _ => not_found_page("Access settings record not found", &holding_slug),
        };
    }
    if detail_kind.is_some() || detail_id.is_some() {
        return not_found_page("Access settings record not found", &holding_slug);
    }
    AccessSettingsScreen(port, holding_slug)
}

#[allow(non_snake_case)]
pub fn PoliciesSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<RecordKind>,
    detail_id: Option<String>,
) -> Element {
    if detail_kind.is_some() || detail_id.is_some() {
        return not_found_page("Access policy record not found", &holding_slug);
    }
    AccessPoliciesScreen(port, holding_slug)
}

#[allow(non_snake_case)]
pub fn DirectoryObjectsSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<RecordKind>,
    detail_id: Option<String>,
) -> Element {
    if detail_kind.is_some() || detail_id.is_some() {
        return not_found_page("Directory object not found", &holding_slug);
    }
    DirectoryObjectsScreen(port, holding_slug)
}

#[allow(non_snake_case)]
pub fn DirectoryWorkSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<RecordKind>,
    detail_id: Option<String>,
    connection_id: Option<String>,
) -> Element {
    if detail_kind.is_some() || detail_id.is_some() {
        return not_found_page("Directory work not found", &holding_slug);
    }
    DirectoryWorkScreen(port, holding_slug, connection_id)
}

#[allow(non_snake_case)]
pub fn UsageSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<RecordKind>,
    detail_id: Option<String>,
) -> Element {
    if let Some((kind, id)) = section_detail(detail_kind, detail_id.clone()) {
        return match kind {
            RecordKind::UsageGroup => UsageGroupRecord(port, holding_slug, id),
            RecordKind::UsageItem => UsageItemRecord(port, holding_slug, id),
            _ => not_found_page("Usage record not found", &holding_slug),
        };
    }
    if detail_kind.is_some() || detail_id.is_some() {
        return not_found_page("Usage record not found", &holding_slug);
    }
    UsageWorkspaceScreen(port, holding_slug)
}

#[allow(non_snake_case)]
pub fn ReadinessSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<RecordKind>,
    detail_id: Option<String>,
) -> Element {
    if detail_kind.is_some() || detail_id.is_some() {
        return not_found_page("Readiness record not found", &holding_slug);
    }
    ReadinessWorkspaceScreen(port, holding_slug)
}

#[allow(non_snake_case)]
pub fn NotificationsSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<RecordKind>,
    detail_id: Option<String>,
) -> Element {
    if detail_kind.is_some() || detail_id.is_some() {
        return not_found_page("Notification settings record not found", &holding_slug);
    }
    NotificationsScreen(port, holding_slug)
}

#[allow(non_snake_case)]
pub fn PilotFeaturesSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<RecordKind>,
    detail_id: Option<String>,
) -> Element {
    if detail_kind.is_some() || detail_id.is_some() {
        return not_found_page("Pilot feature record not found", &holding_slug);
    }
    PilotFeaturesScreen(port, holding_slug)
}

#[allow(non_snake_case)]
#[allow(non_snake_case)]
pub fn OperationsSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<RecordKind>,
    detail_id: Option<String>,
) -> Element {
    if let Some((kind, id)) = section_detail(detail_kind, detail_id.clone()) {
        if kind == RecordKind::PlatformProvision {
            return PlatformProvisionRecord(port, holding_slug, id);
        }
        return not_found_page("Platform operations record not found", &holding_slug);
    }
    if detail_kind.is_some() || detail_id.is_some() {
        return not_found_page("Platform operations record not found", &holding_slug);
    }
    OperationsWorkspaceScreen(port, holding_slug)
}

pub fn CommercialPackagesSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<RecordKind>,
    detail_id: Option<String>,
) -> Element {
    if detail_kind.is_some() || detail_id.is_some() {
        return not_found_page("Company package record not found", &holding_slug);
    }
    CommercialPackagesScreen(port, holding_slug)
}

#[allow(non_snake_case)]
pub fn ApprovalsSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<RecordKind>,
    detail_id: Option<String>,
) -> Element {
    if detail_kind.is_some() || detail_id.is_some() {
        return not_found_page("Approval routing not found", &holding_slug);
    }
    ApprovalsScreen(port, holding_slug)
}

#[allow(non_snake_case)]
pub fn ApprovalsTemplatesSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<RecordKind>,
    detail_id: Option<String>,
) -> Element {
    if detail_kind.is_some() || detail_id.is_some() {
        return not_found_page("Approval routing template not found", &holding_slug);
    }
    ApprovalsTemplatesScreen(port, holding_slug)
}

pub fn AdminSection(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<RecordKind>,
    detail_id: Option<String>,
) -> Element {
    if let Some((kind, id)) = section_detail(detail_kind, detail_id.clone()) {
        return match kind {
            RecordKind::AgentInvocation => {
                InvocationRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            RecordKind::AgentSession => SessionRecord(port, holding_slug, id),
            RecordKind::AgentPool => {
                PoolRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            RecordKind::AgentAssignment => {
                AssignmentRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            RecordKind::AgentVersion => {
                VersionRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            RecordKind::IamAssignment => {
                IamAssignmentRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            RecordKind::IamGroup => {
                IamGroupRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            RecordKind::BrandDraft => {
                BrandDraftRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            RecordKind::BrandVersion => {
                BrandVersionRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            RecordKind::BillingCost => {
                BillingCostRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            RecordKind::BillingStatement => {
                BillingStatementRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            RecordKind::BillingLine => {
                BillingLineRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            RecordKind::BillingSource => {
                BillingSourceRecordSection(port, holding_slug, id, "overview".to_owned())
            }
            RecordKind::UsageGroup => UsageGroupRecord(port, holding_slug, id),
            RecordKind::UsageItem => UsageItemRecord(port, holding_slug, id),
            RecordKind::Person => PersonRecord(port, holding_slug, id),
            RecordKind::Position => PositionRecord(port, holding_slug, id),
            RecordKind::Team => {
                TeamRecordSection(port, holding_slug, id, "policies".to_owned())
            }
            RecordKind::Branch => {
                BranchRecordSection(port, holding_slug, id, "policies".to_owned())
            }
            RecordKind::Company => {
                CompanyRecordSection(port, holding_slug, id, "policies".to_owned())
            }
            RecordKind::Level => {
                LevelRecordSection(port, holding_slug, id, "policies".to_owned())
            }
            RecordKind::PlatformProvision => PlatformProvisionRecord(port, holding_slug, id),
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

#[allow(non_snake_case)]
pub fn AdminWorkRoleScreen(
    target: AdminWorkRoleTarget,
    result: Result<AdminWorkRoleChoices, AdminError>,
    access_changed: bool,
) -> Element {
    let role_chosen = use_signal(|| false);
    let busy = *role_chosen.read();
    let step = admin_work_role_step(&target, &result, access_changed);
    let body = match step {
        AdminWorkRoleStep::SignIn => {
            let href = format!(
                "/sso/start?next={}",
                work_role_query_encode(&admin_launch_path(&target))
            );
            rsx! {
                div { class: "ad-signin",
                    p { class: "ad-signin-title", "{SIGN_IN_TEXT}" }
                    a { class: "ad-btn", href: "{href}", "Sign in" }
                }
            }
        }
        AdminWorkRoleStep::Denied => rsx! {
            p { class: "ad-muted", role: "alert", "{admin_work_role_denied_note()}" }
        },
        AdminWorkRoleStep::Fail(error) => rsx! {
            p { class: "ad-error", role: "alert", "{error_line(error)}" }
        },
        AdminWorkRoleStep::Launch(path) => rsx! {
            div {
                p { class: "ad-muted", "Your current role already opens this workspace." }
                a { class: "ad-btn", href: "{path}", "Continue" }
            }
        },
        AdminWorkRoleStep::Choices(choices) => {
            rsx! {
                div {
                    p {
                        "{choices.company_name} · {admin_work_role_kind_label(&target)}"
                    }
                    p { class: "ad-muted", "Choose a current role for this workspace." }
                    if access_changed {
                        p { class: "ad-muted", role: "alert", "{admin_work_role_changed_note()}" }
                    }
                    {choices.options.iter().map(|option| {
                        rsx! {
                            div { key: "{option.assignment_id}", class: "ad-card",
                                form { method: "post", action: "/admin/launch",
                                    onsubmit: move |_| {
                                        let mut chosen = role_chosen;
                                        chosen.set(true);
                                    },
                                    input { type: "hidden", name: "companyId", value: "{target.company_id}" }
                                    input { type: "hidden", name: "next", value: "{target.target}" }
                                    input { type: "hidden", name: "assignmentId", value: "{option.assignment_id}" }
                                    input { type: "hidden", name: "assignmentVersion", value: "{option.assignment_version}" }
                                    input { type: "hidden", name: "revision", value: "{choices.revision}" }
                                    strong { "{option.label}" }
                                    div {
                                        button { class: "ad-btn", type: "submit", disabled: busy, "Use this role" }
                                    }
                                }
                            }
                        }
                    })}
                }
            }
        },
    };
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Choose a work role", &target.slug)}
            section { class: "ad-card", aria_label: "Work role",
                {body}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manage() -> Access {
        Access {
            directory_manage: true,
            ..Access::none()
        }
    }

    struct ScopeStub;

    impl AdminPort for ScopeStub {
        fn get_record<'a>(
            &'a self,
            _kind: RecordKind,
            _id: &'a str,
        ) -> crate::port::Fut<'a, Option<crate::port::RecordDetail>> {
            Box::pin(async move { Ok(None) })
        }
    }

    #[test]
    fn scope_key_tracks_port_instance_and_slug() {
        let first: Arc<dyn AdminPort> = Arc::new(ScopeStub);
        let same = first.clone();
        let switched: Arc<dyn AdminPort> = Arc::new(ScopeStub);
        assert_eq!(scope_key("acme", &first), scope_key("acme", &same));
        assert_ne!(scope_key("acme", &first), scope_key("acme", &switched));
        assert_ne!(scope_key("acme", &first), scope_key("north", &first));
    }

    #[test]
    fn scope_key_differs_for_new_port_after_old_dropped() {
        let first: Arc<dyn AdminPort> = Arc::new(ScopeStub);
        let alias = Arc::clone(&first);
        let stale = scope_key("acme", &first);
        assert_eq!(stale, scope_key("acme", &alias));
        drop(first);
        drop(alias);
        let second: Arc<dyn AdminPort> = Arc::new(ScopeStub);
        let fresh = scope_key("acme", &second);
        assert_eq!(fresh, scope_key("acme", &second));
        assert_ne!(stale, fresh);
    }

    #[test]
    fn port_scope_does_not_retain_old_port() {
        use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};

        struct DropStub(Arc<AtomicBool>);

        impl Drop for DropStub {
            fn drop(&mut self) {
                self.0.store(true, AtomicOrdering::SeqCst);
            }
        }

        impl AdminPort for DropStub {
            fn get_record<'a>(
                &'a self,
                _kind: RecordKind,
                _id: &'a str,
            ) -> crate::port::Fut<'a, Option<crate::port::RecordDetail>> {
                Box::pin(async move { Ok(None) })
            }
        }

        let dropped = Arc::new(AtomicBool::new(false));
        let first: Arc<dyn AdminPort> = Arc::new(DropStub(Arc::clone(&dropped)));
        let alias = Arc::clone(&first);
        let stale = port_scope(&first);
        assert_eq!(stale, port_scope(&alias));
        assert!(!dropped.load(AtomicOrdering::SeqCst));
        drop(alias);
        assert!(!dropped.load(AtomicOrdering::SeqCst));
        drop(first);
        assert!(dropped.load(AtomicOrdering::SeqCst));
        let second: Arc<dyn AdminPort> = Arc::new(ScopeStub);
        let fresh = port_scope(&second);
        assert_ne!(stale, fresh);
        assert_eq!(fresh, port_scope(&second));
    }

    #[test]
    fn every_screen_entry_is_keyed_by_scope() {
        let source = include_str!("screens.rs");
        assert_eq!(source.matches(&format!("{} {{ key:", "BodyView")).count(), 44);
    }

    #[test]
    fn evidence_detail_accepts_only_evidence_kinds_with_id() {
        assert_eq!(
            evidence_detail(RecordKind::AgentInvocation, "ai-1"),
            Some((RecordKind::AgentInvocation, "ai-1".to_owned()))
        );
        assert_eq!(
            evidence_detail(RecordKind::AgentSession, "s-1"),
            Some((RecordKind::AgentSession, "s-1".to_owned()))
        );
        assert_eq!(evidence_detail(RecordKind::AgentPool, "p-1"), None);
        assert_eq!(evidence_detail(RecordKind::AgentSession, ""), None);
        assert_eq!(evidence_detail(RecordKind::AgentSession, "  "), None);
    }

    #[test]
    fn session_load_clears_denied_and_stale_only() {
        assert!(session_load_clears(&AdminError::Unauthorized));
        assert!(session_load_clears(&AdminError::Forbidden));
        assert!(session_load_clears(&AdminError::NotFound));
        assert!(session_load_clears(&AdminError::Conflict("stale".into())));
        assert!(session_load_clears(&AdminError::Unavailable(
            "company mismatch in Agent evidence response".into()
        )));
        assert!(!session_load_clears(&AdminError::Invalid(
            "record id is required".into()
        )));
    }

    #[test]
    fn detail_index_fallback_only_on_scoped_miss() {
        assert!(detail_index_fallback(&AdminError::Forbidden));
        assert!(!detail_index_fallback(&AdminError::Unavailable(
            "http 500".into()
        )));
        assert!(!detail_index_fallback(&AdminError::Unavailable(
            "company mismatch in Agent evidence response".into()
        )));
        assert!(!detail_index_fallback(&AdminError::Unauthorized));
        assert!(!detail_index_fallback(&AdminError::NotFound));
        assert!(!detail_index_fallback(&AdminError::Conflict(
            "stale".into()
        )));
        assert!(!detail_index_fallback(&AdminError::Invalid(
            "record id is required".into()
        )));
    }

    #[test]
    fn scoped_detail_miss_renders_owner_index() {
        let source = include_str!("screens.rs");
        let session = &source[source.find("fn session_record_body(").unwrap()
            ..source.find("pub fn EvidenceWorkspaceScreen(").unwrap()];
        assert!(session.contains("Some(Ok((None, _))) => true"));
        assert!(session.contains("detail_index_fallback(error)"));
        assert_eq!(
            session
                .matches("EvidenceWorkspaceScreen(port.clone(), holding_slug.clone())")
                .count(),
            1
        );
        let draft = &source[source.find("fn brand_draft_record_body(").unwrap()
            ..source.find("struct BrandRollbackDraft").unwrap()];
        assert!(draft.contains("Some(Ok((None, _))) => true"));
        assert!(draft.contains("detail_index_fallback(error)"));
        assert_eq!(
            draft
                .matches("BrandWorkspaceIndexScreen(port.clone(), holding_slug.clone())")
                .count(),
            1
        );
        let version = &source[source.find("fn brand_version_record_body(").unwrap()
            ..source.find("struct BillingRecordDraft").unwrap()];
        assert!(version.contains("Some(Ok((None, _))) => true"));
        assert!(version.contains("detail_index_fallback(error)"));
        assert_eq!(
            version
                .matches("BrandWorkspaceIndexScreen(port.clone(), holding_slug.clone())")
                .count(),
            1
        );
        let iam = &source[source.find("fn iam_assignment_record_body(").unwrap()
            ..source.find("struct IamUserDraft").unwrap()];
        assert!(iam.contains("Some(Ok((None, _))) => true"));
        assert!(iam.contains("detail_index_fallback(error)"));
        assert_eq!(
            iam.matches("IamWorkspaceScreen(port.clone(), holding_slug.clone())")
                .count(),
            2
        );
        assert_eq!(
            iam.matches("AccessSettingsScreen(port.clone(), holding_slug.clone())")
                .count(),
            0
        );
    }

    #[test]
    fn iam_submit_callbacks_guard_pending_want() {
        let source = include_str!("screens.rs");
        let row = &source[source.find("fn invitation_row_actions(").unwrap()
            ..source.find("pub fn IamWorkspaceScreen").unwrap()];
        assert_eq!(row.matches("want.read().is_some()").count(), 2);
        let start = source.find("let on_role_save").unwrap();
        let rest = &source[start..];
        let submits = &source[start..start + rest.find("let got = workspace.read();").unwrap()];
        assert_eq!(submits.matches("role_want.read().is_some()").count(), 1);
        assert_eq!(submits.matches("review_want.read().is_some()").count(), 2);
        assert_eq!(submits.matches("invite_want.read().is_some()").count(), 1);
        assert_eq!(submits.matches("draft.read().is_some()").count(), 3);
        let first = invitation_want(true, "user-1", "inv-1").unwrap();
        let retry = invitation_want(true, "user-1", "inv-1").unwrap();
        assert_eq!(first.key, retry.key);
    }

    #[test]
    fn assignment_submit_callbacks_guard_pending_draft() {
        let source = include_str!("screens.rs");
        let agent = &source[source.find("fn assignment_record_body(").unwrap()
            ..source.find("pub fn AssignmentRecordSection(").unwrap()];
        assert!(agent.contains("if draft.read().is_some()"));
        assert!(agent.contains("disabled: busy"));
        assert!(agent.contains("applied.read().as_deref()"));
        assert!(agent.contains("draft.set(None)"));
        let iam = &source[source.find("fn iam_assignment_record_body(").unwrap()
            ..source.find("struct IamUserDraft").unwrap()];
        assert!(iam.contains("if draft.read().is_some()"));
        assert!(iam.contains("disabled: busy"));
        assert!(iam.contains("applied.read().as_deref()"));
        assert!(iam.contains("draft.set(None)"));
        assert_eq!(
            assignment_action_key("asg-1", 1, "revoke reason"),
            assignment_action_key("asg-1", 1, " revoke reason ")
        );
        assert_ne!(
            assignment_action_key("asg-1", 1, "revoke reason"),
            assignment_action_key("asg-1", 2, "revoke reason")
        );
        assert_eq!(
            iam_revoke_key("iam-1", 3, "revoke reason"),
            iam_revoke_key("iam-1", 3, " revoke reason ")
        );
        assert_ne!(
            iam_revoke_key("iam-1", 3, "revoke reason"),
            iam_revoke_key("iam-1", 4, "revoke reason")
        );
        assert_ne!(
            assignment_action_key("asg-1", 1, "revoke reason"),
            iam_revoke_key("asg-1", 1, "revoke reason")
        );
    }

    #[test]
    fn governance_detail_accepts_only_governance_kinds_with_id() {
        assert_eq!(
            governance_detail(RecordKind::AgentPool, "p-1"),
            Some((RecordKind::AgentPool, "p-1".to_owned()))
        );
        assert_eq!(
            governance_detail(RecordKind::AgentAssignment, "a-1"),
            Some((RecordKind::AgentAssignment, "a-1".to_owned()))
        );
        assert_eq!(
            governance_detail(RecordKind::AgentVersion, "v-1"),
            Some((RecordKind::AgentVersion, "v-1".to_owned()))
        );
        assert_eq!(governance_detail(RecordKind::AgentInvocation, "ai-1"), None);
        assert_eq!(governance_detail(RecordKind::IamAssignment, "iam-1"), None);
        assert_eq!(governance_detail(RecordKind::AgentPool, ""), None);
        assert_eq!(governance_detail(RecordKind::AgentPool, "  "), None);
    }

    #[test]
    fn assignment_overlay_retains_authorized_list_and_denies_stale() {
        let open = Some((RecordKind::AgentAssignment, "asg-1".to_owned()));
        let listed = vec!["asg-1".to_owned()];
        assert_eq!(
            assignment_overlay(&open, true, &listed),
            Some("asg-1".to_owned())
        );
        assert_eq!(assignment_overlay(&open, false, &listed), None);
        assert_eq!(assignment_overlay(&open, true, &[]), None);
        assert_eq!(
            assignment_overlay(&open, true, &["asg-2".to_owned()]),
            None
        );
        assert_eq!(
            assignment_overlay(
                &Some((RecordKind::AgentPool, "pool-1".to_owned())),
                true,
                &["pool-1".to_owned()]
            ),
            None
        );
        assert_eq!(
            assignment_overlay(
                &Some((RecordKind::AgentAssignment, "  ".to_owned())),
                true,
                &["  ".to_owned()]
            ),
            None
        );
        assert_eq!(assignment_overlay(&None, true, &listed), None);
        assert!(session_load_clears(&AdminError::Unauthorized));
        assert!(session_load_clears(&AdminError::Forbidden));
        assert!(session_load_clears(&AdminError::Conflict("stale".into())));
        let row = Assignment {
            id: "asg-1".to_owned(),
            company_id: "co-1".to_owned(),
            agent_version_id: "av-1".to_owned(),
            version_number: 1,
            agent_name: "Agent One".to_owned(),
            pool_id: None,
            user_id: Some("u-1".to_owned()),
            scope_path: "holding".to_owned(),
            status: "active".to_owned(),
            created_by: "creator-1".to_owned(),
            revoked_by: None,
            version: 1,
            created_at: 0,
            updated_at: 0,
        };
        assert!(assignment_action_note(&Access::none(), &row).is_some());
        let granted = Access {
            ai_manage: true,
            ..Access::none()
        };
        assert_eq!(assignment_action_note(&granted, &row), None);
    }

    #[test]
    fn assignment_record_section_allows_overview_only() {
        assert!(assignment_record_section_ok(""));
        assert!(assignment_record_section_ok("overview"));
        assert!(!assignment_record_section_ok("history"));
        assert!(!assignment_record_section_ok("documents"));
        assert!(!assignment_record_section_ok("tasks"));
        assert!(!assignment_record_section_ok("Overview"));
        assert!(!assignment_record_section_ok(" overview"));
    }

    #[test]
    fn assignment_record_section_denies_unknown_before_record_render() {
        let source = include_str!("screens.rs");
        let section = &source[source.find("pub fn AssignmentRecordSection(").unwrap()
            ..source.find("struct VersionDraft").unwrap()];
        assert!(section.contains("assignment_record_section_ok(&section)"));
        assert!(section.contains("governance_detail(RecordKind::AgentAssignment, &id)"));
        let denied = section.find("not_found_page(\"Agent assignment not found\"").unwrap();
        let delegated = section.find("AssignmentRecord(port, holding_slug, id)").unwrap();
        assert!(denied < delegated);
        let governance = &source[source.find("pub fn GovernanceSection(").unwrap()
            ..source.find("pub fn IamSection(").unwrap()];
        assert_eq!(
            governance
                .matches("AssignmentRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
        let admin = &source[source.find("pub fn AdminSection(").unwrap()
            ..source.find("pub fn AdminEntry(").unwrap()];
        assert_eq!(
            admin
                .matches("AssignmentRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            2
        );
    }

    #[test]
    fn agent_pool_record_section_allows_overview_only() {
        assert!(agent_pool_record_section_ok("overview"));
        assert!(!agent_pool_record_section_ok(""));
        assert!(!agent_pool_record_section_ok("history"));
        assert!(!agent_pool_record_section_ok("documents"));
        assert!(!agent_pool_record_section_ok("tasks"));
        assert!(!agent_pool_record_section_ok("Overview"));
        assert!(!agent_pool_record_section_ok(" overview"));
        assert!(!agent_pool_record_section_ok("overview "));
    }

    #[test]
    fn agent_pool_record_section_denies_unknown_before_record_render() {
        let source = include_str!("screens.rs");
        let section = &source[source.find("pub fn PoolRecordSection(").unwrap()
            ..source.find("pub fn PoolRecord(").unwrap()];
        assert!(section.contains("agent_pool_record_section_ok(&section)"));
        assert!(section.contains("governance_detail(RecordKind::AgentPool, &id)"));
        let denied = section.find("not_found_page(\"Agent pool not found\"").unwrap();
        let delegated = section.find("PoolRecord(port, holding_slug, id)").unwrap();
        assert!(denied < delegated);
        let governance = &source[source.find("pub fn GovernanceSection(").unwrap()
            ..source.find("pub fn IamSection(").unwrap()];
        assert_eq!(
            governance
                .matches("PoolRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
        assert_eq!(
            governance.matches("AgentPool => PoolRecord(port").count(),
            0
        );
        let admin = &source[source.find("pub fn AdminSection(").unwrap()
            ..source.find("pub fn AdminEntry(").unwrap()];
        assert_eq!(
            admin
                .matches("PoolRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
        assert_eq!(admin.matches("AgentPool => PoolRecord(port").count(), 0);
    }

    #[test]
    fn agent_pool_record_scoped_miss_renders_governance_index() {
        let source = include_str!("screens.rs");
        let body = &source[source.find("fn pool_record_body(").unwrap()
            ..source.find("struct AssignmentDraft").unwrap()];
        assert!(body.contains("Some(Ok((None, _))) => true"));
        assert!(body.contains("detail_index_fallback(error)"));
        assert_eq!(
            body.matches("GovernanceWorkspaceScreen(port.clone(), holding_slug.clone())")
                .count(),
            1
        );
        let fallback = body.find("detail_index_fallback(error)").unwrap();
        let render = body.find("pool_view(row)").unwrap();
        assert!(fallback < render);
    }

    #[test]
    fn billing_statement_record_section_allows_overview_only() {
        assert!(billing_statement_record_section_ok("overview"));
        assert!(!billing_statement_record_section_ok(""));
        assert!(!billing_statement_record_section_ok("history"));
        assert!(!billing_statement_record_section_ok("documents"));
        assert!(!billing_statement_record_section_ok("Overview"));
        assert!(!billing_statement_record_section_ok(" overview"));
        assert!(!billing_statement_record_section_ok("overview "));
    }

    #[test]
    fn billing_statement_record_section_denies_unknown_before_record_render() {
        let source = include_str!("screens.rs");
        let section = &source[source.find("pub fn BillingStatementRecordSection(").unwrap()
            ..source.find("pub fn BillingStatementRecord(").unwrap()];
        assert!(section.contains("billing_statement_record_section_ok(&section)"));
        let denied = section
            .find("not_found_page(\"Billing statement not found\"")
            .unwrap();
        let delegated = section
            .find("BillingStatementRecord(port, holding_slug, id)")
            .unwrap();
        assert!(denied < delegated);
        let body = &source[source.find("fn billing_statement_record_body(").unwrap()
            ..source.find("pub fn BillingLineRecordSection(").unwrap()];
        assert!(body.contains("p.get_billing_statement(&want).await"));
        assert!(!body.contains("get_billing_workspace"));
        assert!(body.contains("fail_block(error, retry)"));
        assert!(body.contains("not_found(\"Billing statement not found\")"));
        let billing = &source[source.find("pub fn BillingSection(").unwrap()
            ..source.find("pub fn TechnologySection(").unwrap()];
        assert_eq!(
            billing
                .matches("BillingStatementRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
        let admin = &source[source.find("pub fn AdminSection(").unwrap()
            ..source.find("pub fn AdminEntry(").unwrap()];
        assert_eq!(
            admin
                .matches("BillingStatementRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
    }

    #[test]
    fn billing_line_record_section_allows_overview_only() {
        assert!(billing_line_record_section_ok("overview"));
        assert!(!billing_line_record_section_ok(""));
        assert!(!billing_line_record_section_ok("history"));
        assert!(!billing_line_record_section_ok("documents"));
        assert!(!billing_line_record_section_ok("Overview"));
        assert!(!billing_line_record_section_ok(" overview"));
        assert!(!billing_line_record_section_ok("overview "));
    }

    #[test]
    fn billing_line_record_section_denies_unknown_before_record_render() {
        let source = include_str!("screens.rs");
        let section = &source[source.find("pub fn BillingLineRecordSection(").unwrap()
            ..source.find("pub fn BillingLineRecord(").unwrap()];
        assert!(section.contains("billing_line_record_section_ok(&section)"));
        let denied = section
            .find("not_found_page(\"Billing line not found\"")
            .unwrap();
        let delegated = section
            .find("BillingLineRecord(port, holding_slug, id)")
            .unwrap();
        assert!(denied < delegated);
        let body = &source[source.find("fn billing_line_record_body(").unwrap()
            ..source.find("fn readiness_detail_view(").unwrap()];
        assert!(body.contains("p.get_billing_line(&want).await"));
        assert!(body.contains("fail_block(error, retry)"));
        assert!(body.contains("not_found(\"Billing line not found\")"));
        let billing = &source[source.find("pub fn BillingSection(").unwrap()
            ..source.find("pub fn TechnologySection(").unwrap()];
        assert_eq!(
            billing
                .matches("BillingLineRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
        let admin = &source[source.find("pub fn AdminSection(").unwrap()
            ..source.find("pub fn AdminEntry(").unwrap()];
        assert_eq!(
            admin
                .matches("BillingLineRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
    }

    #[test]
    fn billing_source_record_section_allows_overview_only() {
        assert!(billing_source_record_section_ok("overview"));
        assert!(!billing_source_record_section_ok(""));
        assert!(!billing_source_record_section_ok("history"));
        assert!(!billing_source_record_section_ok("documents"));
        assert!(!billing_source_record_section_ok("Overview"));
        assert!(!billing_source_record_section_ok(" overview"));
        assert!(!billing_source_record_section_ok("overview "));
    }

    #[test]
    fn billing_source_record_section_denies_unknown_before_record_render() {
        let source = include_str!("screens.rs");
        let section = &source[source.find("pub fn BillingSourceRecordSection(").unwrap()
            ..source.find("pub fn BillingSourceRecord(").unwrap()];
        assert!(section.contains("billing_source_record_section_ok(&section)"));
        let denied = section
            .find("not_found_page(\"Billing source not found\"")
            .unwrap();
        let delegated = section
            .find("BillingSourceRecord(port, holding_slug, id)")
            .unwrap();
        assert!(denied < delegated);
        let body = &source[source.find("fn billing_source_record_body(").unwrap()
            ..source.find("fn readiness_detail_view(").unwrap()];
        assert!(body.contains("p.get_billing_source(&want).await"));
        assert!(body.contains("fail_block(error, retry)"));
        assert!(body.contains("not_found(\"Billing source not found\")"));
        let billing = &source[source.find("pub fn BillingSection(").unwrap()
            ..source.find("pub fn TechnologySection(").unwrap()];
        assert_eq!(
            billing
                .matches("BillingSourceRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
        let admin = &source[source.find("pub fn AdminSection(").unwrap()
            ..source.find("pub fn AdminEntry(").unwrap()];
        assert_eq!(
            admin
                .matches("BillingSourceRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
    }

    #[test]
    fn billing_cost_record_section_allows_overview_only() {
        assert!(billing_cost_record_section_ok("overview"));
        assert!(!billing_cost_record_section_ok(""));
        assert!(!billing_cost_record_section_ok("history"));
        assert!(!billing_cost_record_section_ok("documents"));
        assert!(!billing_cost_record_section_ok("Overview"));
        assert!(!billing_cost_record_section_ok(" overview"));
        assert!(!billing_cost_record_section_ok("overview "));
    }

    #[test]
    fn billing_cost_record_section_denies_unknown_before_record_render() {
        let source = include_str!("screens.rs");
        let section = &source[source.find("pub fn BillingCostRecordSection(").unwrap()
            ..source.find("pub fn BillingCostRecord(").unwrap()];
        assert!(section.contains("billing_cost_record_section_ok(&section)"));
        let denied = section
            .find("not_found_page(\"Billing cost not found\"")
            .unwrap();
        let delegated = section
            .find("BillingCostRecord(port, holding_slug, id)")
            .unwrap();
        assert!(denied < delegated);
        let body = &source[source.find("fn billing_cost_record_body(").unwrap()
            ..source.find("pub fn BillingStatementRecordSection(").unwrap()];
        assert!(body.contains("p.get_billing_workspace().await?"));
        assert!(!body.contains("p.get_billing_cost(&want).await"));
        assert!(body.contains("fail_block(error, retry)"));
        assert!(body.contains("not_found(\"Billing cost not found\")"));
        let billing = &source[source.find("pub fn BillingSection(").unwrap()
            ..source.find("pub fn TechnologySection(").unwrap()];
        assert_eq!(
            billing
                .matches("BillingCostRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
        let admin = &source[source.find("pub fn AdminSection(").unwrap()
            ..source.find("pub fn AdminEntry(").unwrap()];
        assert_eq!(
            admin
                .matches("BillingCostRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
    }

    #[test]
    fn billing_cost_record_keeps_removed_receipt_after_refetch() {
        let source = include_str!("screens.rs");
        let body = &source[source.find("fn billing_cost_record_body(").unwrap()
            ..source.find("pub fn BillingStatementRecordSection(").unwrap()];
        let empty = body.find("View::Ready((None, _))").unwrap();
        let tail = &body[empty..];
        let receipt = tail.find("receipt_now.is_some()").unwrap();
        let missing = tail.find("not_found(\"Billing cost not found\")").unwrap();
        let removed = tail.find("\"Billing cost removed.\"").unwrap();
        assert!(receipt < missing);
        assert!(removed < missing);
    }

    #[test]
    fn billing_plan_row_maps_plan_fields() {
        let row = billing_plan_row(&BillingPlan {
            id: "plan-1".into(),
            revision: 2,
            name: "Growth".into(),
            support_satang: 125_000,
            effective_month: "2026-01".into(),
        });
        assert_eq!(row.id, "plan-1");
        assert_eq!(row.title, "Growth");
        assert_eq!(row.sub, "plan-1 · revision 2 · 2026-01");
        assert_eq!(row.amount, "1250.00");
        let superseded = billing_plan_row(&BillingPlan {
            id: "plan-1".into(),
            revision: 1,
            name: "Growth".into(),
            support_satang: 100_000,
            effective_month: "2026-01".into(),
        });
        assert_eq!(superseded.sub, "plan-1 · revision 1 · 2026-01");
        assert_ne!(superseded.sub, row.sub);
    }

    #[test]
    fn billing_workspace_view_renders_plans() {
        let source = include_str!("screens.rs");
        let body = &source[source.find("fn billing_workspace_view(").unwrap()
            ..source.find("fn billing_cost_view(").unwrap()];
        assert!(body.contains("workspace.plans.iter().map(billing_plan_row).collect()"));
        assert!(body.contains("row_list(&plans)"));
        assert!(body.contains("No billing plans in this workspace."));
        assert!(!body.contains("workspace.plans.is_empty()"));
    }

    #[test]
    fn iam_assignment_record_section_allows_overview_only() {
        assert!(iam_assignment_record_section_ok("overview"));
        assert!(!iam_assignment_record_section_ok(""));
        assert!(!iam_assignment_record_section_ok("history"));
        assert!(!iam_assignment_record_section_ok("documents"));
        assert!(!iam_assignment_record_section_ok("Overview"));
        assert!(!iam_assignment_record_section_ok(" overview"));
        assert!(!iam_assignment_record_section_ok("overview "));
    }

    #[test]
    fn iam_assignment_record_section_denies_unknown_before_record_render() {
        let source = include_str!("screens.rs");
        let section = &source[source.find("pub fn IamAssignmentRecordSection(").unwrap()
            ..source.find("pub fn IamAssignmentRecord(").unwrap()];
        assert!(section.contains("iam_assignment_record_section_ok(&section)"));
        let denied = section.find("not_found_page(\"IAM assignment not found\"").unwrap();
        let delegated = section.find("IamAssignmentRecord(port, holding_slug, id)").unwrap();
        assert!(denied < delegated);
        let settings = &source[source.find("pub fn SettingsSection(").unwrap()
            ..source.find("pub fn PoliciesSection(").unwrap()];
        assert_eq!(
            settings
                .matches("IamAssignmentRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
        let iam = &source[source.find("pub fn IamSection(").unwrap()
            ..source.find("pub fn BrandSection(").unwrap()];
        assert_eq!(
            iam.matches("IamAssignmentRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
        let admin = &source[source.find("pub fn AdminSection(").unwrap()
            ..source.find("pub fn AdminEntry(").unwrap()];
        assert_eq!(
            admin
                .matches("IamAssignmentRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
    }

    #[test]
    fn iam_assignment_record_loads_detail_by_id() {
        let source = include_str!("screens.rs");
        let body = &source[source.find("fn iam_assignment_record_body(").unwrap()
            ..source.find("struct IamUserDraft").unwrap()];
        assert!(body.contains("p.get_iam_assignment(&want).await?"));
        assert!(body.contains("Some(Ok((None, _))) => true"));
        assert!(body.contains("detail_index_fallback(error)"));
    }

    #[test]
    fn iam_group_record_section_allows_overview_only() {
        assert!(iam_group_record_section_ok("overview"));
        assert!(!iam_group_record_section_ok(""));
        assert!(!iam_group_record_section_ok("history"));
        assert!(!iam_group_record_section_ok("documents"));
        assert!(!iam_group_record_section_ok("Overview"));
        assert!(!iam_group_record_section_ok(" overview"));
        assert!(!iam_group_record_section_ok("overview "));
    }

    #[test]
    fn iam_group_record_section_denies_unknown_before_record_render() {
        let source = include_str!("screens.rs");
        let section = &source[source.find("pub fn IamGroupRecordSection(").unwrap()
            ..source.find("pub fn IamGroupRecord(").unwrap()];
        assert!(section.contains("iam_group_record_section_ok(&section)"));
        let denied = section.find("not_found_page(\"IAM group not found\"").unwrap();
        let delegated = section.find("IamGroupRecord(port, holding_slug, id)").unwrap();
        assert!(denied < delegated);
        let iam = &source[source.find("pub fn IamSection(").unwrap()
            ..source.find("pub fn BrandSection(").unwrap()];
        assert_eq!(
            iam.matches("IamGroupRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
        let admin = &source[source.find("pub fn AdminSection(").unwrap()
            ..source.find("pub fn AdminEntry(").unwrap()];
        assert_eq!(
            admin
                .matches("IamGroupRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
    }

    #[test]
    fn settings_section_delegates_iam_group_overview_only() {
        let source = include_str!("screens.rs");
        let settings = &source[source.find("pub fn SettingsSection(").unwrap()
            ..source.find("pub fn PoliciesSection(").unwrap()];
        assert_eq!(
            settings
                .matches("IamGroupRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
        let delegated = settings
            .find("IamGroupRecordSection(port, holding_slug, id, \"overview\".to_owned())")
            .unwrap();
        let denied = settings
            .find("not_found_page(\"Access settings record not found\"")
            .unwrap();
        assert!(delegated < denied);
        assert!(iam_group_record_section_ok("overview"));
        assert!(!iam_group_record_section_ok("history"));
        assert!(!iam_group_record_section_ok("Overview"));
    }

    #[test]
    fn iam_group_read_note_gates_on_manage_permissions() {
        let read_only = Access {
            iam_read: true,
            ..Access::none()
        };
        let note = iam_group_read_note(&read_only).expect("manage permission required");
        assert!(note.contains("iam.manage"), "{note}");
        let manager = Access {
            iam_manage: true,
            ..Access::none()
        };
        assert_eq!(iam_group_read_note(&manager), None);
        let directory_manager = Access {
            directory_manage: true,
            scope_kind: Some("holding".to_owned()),
            ..Access::none()
        };
        assert_eq!(iam_group_read_note(&directory_manager), None);
        let branch_directory_manager = Access {
            directory_manage: true,
            scope_kind: Some("branch".to_owned()),
            ..Access::none()
        };
        assert!(iam_group_read_note(&branch_directory_manager).is_some());
        let department_directory_manager = Access {
            directory_manage: true,
            scope_kind: Some("department".to_owned()),
            ..Access::none()
        };
        assert!(iam_group_read_note(&department_directory_manager).is_some());
        let company_directory_manager = Access {
            directory_manage: true,
            scope_kind: Some("company".to_owned()),
            ..Access::none()
        };
        assert_eq!(iam_group_read_note(&company_directory_manager), None);
        assert!(iam_group_read_note(&Access::none()).is_some());
    }

    #[test]
    fn iam_group_id_parts_splits_connection_and_external() {
        assert_eq!(
            iam_group_id_parts("conn-1:ext-9"),
            Some(("conn-1", "ext-9"))
        );
        assert_eq!(
            iam_group_id_parts("conn-1:dn=CN=Ops,OU=Groups"),
            Some(("conn-1", "dn=CN=Ops,OU=Groups"))
        );
        assert_eq!(iam_group_id_parts("ext-9"), None);
        assert_eq!(iam_group_id_parts(":ext-9"), None);
        assert_eq!(iam_group_id_parts("conn-1:"), None);
        assert_eq!(iam_group_id_parts(""), None);
    }

    #[test]
    fn iam_group_record_rejects_malformed_id_before_read() {
        let source = include_str!("screens.rs");
        let body = &source[source.find("fn iam_group_record_body(").unwrap()
            ..source.find("struct IamUserDraft").unwrap()];
        let guarded = body.find("iam_group_id_parts(&want).is_none()").unwrap();
        let read = body
            .find("p.get_record(RecordKind::IamGroup, &want).await?")
            .unwrap();
        assert!(guarded < read);
        assert!(body.contains("return Ok((None, Access::none()));"));
        let short_circuit = body.find("Access::none()").unwrap();
        let access_read = body.find("p.access().await?").unwrap();
        assert!(short_circuit < access_read);
    }

    #[test]
    fn iam_group_index_fallback_only_on_forbidden() {
        assert!(detail_index_fallback(&AdminError::Forbidden));
        assert!(!detail_index_fallback(&AdminError::Unavailable(
            "iam_group record read is not available in this workspace.".into()
        )));
        assert!(!detail_index_fallback(&AdminError::Unavailable(
            "http 500".into()
        )));
        assert!(!detail_index_fallback(&AdminError::Unauthorized));
        assert!(!detail_index_fallback(&AdminError::NotFound));
        assert!(!detail_index_fallback(&AdminError::Conflict(
            "stale".into()
        )));
        assert!(!detail_index_fallback(&AdminError::Invalid(
            "record id is required".into()
        )));
    }

    #[test]
    fn iam_group_denied_stays_fail_closed_without_index_refetch() {
        let source = include_str!("screens.rs");
        let body = &source[source.find("fn iam_group_record_body(").unwrap()
            ..source.find("struct IamUserDraft").unwrap()];
        assert!(!body.contains("detail_index_fallback(error)"));
        assert!(body.contains("Some(Ok((None, _))) => iam_group_id_parts(&id).is_some()"));
        assert!(body.contains("RecordDetail::IamGroup(row)"));
        assert!(body.contains("field(\"Name\", &row.name)"));
        assert!(body.contains("field(\"Connection\", &row.connection_id)"));
        assert!(body.contains("field(\"External ID\", &row.external_id)"));
        assert_eq!(
            body.matches("IamWorkspaceScreen(port.clone(), holding_slug.clone())")
                .count(),
            1
        );
        let recovered = body
            .find("IamWorkspaceScreen(port.clone(), holding_slug.clone())")
            .unwrap();
        let fail = body.find("View::Fail(error) => fail_block(error, retry)").unwrap();
        assert!(recovered < fail);
    }

    #[test]
    fn agent_version_record_section_allows_overview_only() {
        assert!(agent_version_record_section_ok("overview"));
        assert!(!agent_version_record_section_ok(""));
        assert!(!agent_version_record_section_ok("history"));
        assert!(!agent_version_record_section_ok("documents"));
        assert!(!agent_version_record_section_ok("tasks"));
        assert!(!agent_version_record_section_ok("Overview"));
        assert!(!agent_version_record_section_ok(" overview"));
        assert!(!agent_version_record_section_ok("overview "));
    }

    #[test]
    fn agent_version_record_section_denies_unknown_before_record_render() {
        let source = include_str!("screens.rs");
        let section = &source[source.find("pub fn VersionRecordSection(").unwrap()
            ..source.find("pub fn VersionRecord(").unwrap()];
        assert!(section.contains("agent_version_record_section_ok(&section)"));
        assert!(section.contains("governance_detail(RecordKind::AgentVersion, &id)"));
        let denied = section.find("not_found_page(\"Agent version not found\"").unwrap();
        let delegated = section.find("VersionRecord(port, holding_slug, id)").unwrap();
        assert!(denied < delegated);
        let governance = &source[source.find("pub fn GovernanceSection(").unwrap()
            ..source.find("pub fn IamSection(").unwrap()];
        assert_eq!(
            governance
                .matches("VersionRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
        let admin = &source[source.find("pub fn AdminSection(").unwrap()
            ..source.find("pub fn AdminEntry(").unwrap()];
        assert_eq!(
            admin
                .matches("VersionRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            2
        );
    }

    #[test]
    fn agent_assignment_record_scoped_miss_renders_governance_index() {
        let source = include_str!("screens.rs");
        let body = &source[source.find("fn assignment_record_body(").unwrap()
            ..source.find("pub fn AssignmentRecordSection(").unwrap()];
        assert!(body.contains("Some(Ok((None, _))) => true"));
        assert!(body.contains("detail_index_fallback(error)"));
        assert_eq!(
            body.matches("GovernanceWorkspaceScreen(port.clone(), holding_slug.clone())")
                .count(),
            1
        );
        let fallback = body.find("detail_index_fallback(error)").unwrap();
        let render = body.find("assignment_view(row)").unwrap();
        assert!(fallback < render);
    }

    #[test]
    fn agent_version_record_scoped_miss_renders_governance_index() {
        let source = include_str!("screens.rs");
        let body = &source[source.find("fn version_record_body(").unwrap()
            ..source.find("struct AgentDraft").unwrap()];
        assert!(body.contains("Some(Ok((None, _))) => true"));
        assert!(body.contains("detail_index_fallback(error)"));
        assert_eq!(
            body.matches("GovernanceWorkspaceScreen(port.clone(), holding_slug.clone())")
                .count(),
            1
        );
        let fallback = body.find("detail_index_fallback(error)").unwrap();
        let render = body.find("version_view(row)").unwrap();
        assert!(fallback < render);
    }

    #[test]
    fn agent_record_scoped_miss_renders_governance_index() {
        let source = include_str!("screens.rs");
        let body = &source[source.find("fn agent_record_body(").unwrap()
            ..source.find("pub fn GovernanceWorkspaceScreen(").unwrap()];
        assert!(body.contains("Some(Ok((None, _))) => true"));
        assert!(body.contains("detail_index_fallback(error)"));
        assert_eq!(
            body.matches("GovernanceWorkspaceScreen(port.clone(), holding_slug.clone())")
                .count(),
            1
        );
        let fallback = body.find("detail_index_fallback(error)").unwrap();
        let render = body.find("agent_view(row)").unwrap();
        assert!(fallback < render);
    }

    #[test]
    fn agent_invocation_record_scoped_miss_renders_evidence_index() {
        let source = include_str!("screens.rs");
        let body = &source[source.find("fn invocation_record_body(").unwrap()
            ..source.find("struct SessionDraft").unwrap()];
        assert!(body.contains("Some(Ok(None)) => true"));
        assert!(body.contains("detail_index_fallback(error)"));
        assert_eq!(
            body.matches("EvidenceWorkspaceScreen(port.clone(), holding_slug.clone())")
                .count(),
            1
        );
        let fallback = body.find("detail_index_fallback(error)").unwrap();
        let render = body.find("invocation_view(row)").unwrap();
        assert!(fallback < render);
    }

    #[test]
    fn agent_invocation_record_section_allows_overview_only() {
        assert!(agent_invocation_record_section_ok("overview"));
        assert!(!agent_invocation_record_section_ok(""));
        assert!(!agent_invocation_record_section_ok("history"));
        assert!(!agent_invocation_record_section_ok("documents"));
        assert!(!agent_invocation_record_section_ok("tasks"));
        assert!(!agent_invocation_record_section_ok("Overview"));
        assert!(!agent_invocation_record_section_ok(" overview"));
        assert!(!agent_invocation_record_section_ok("overview "));
    }

    #[test]
    fn agent_invocation_record_section_denies_unknown_before_record_render() {
        let source = include_str!("screens.rs");
        let section = &source[source.find("pub fn InvocationRecordSection(").unwrap()
            ..source.find("pub fn InvocationRecord(").unwrap()];
        assert!(section.contains("agent_invocation_record_section_ok(&section)"));
        assert!(section.contains("evidence_detail(RecordKind::AgentInvocation, &id)"));
        let denied = section
            .find("not_found_page(\"Agent invocation not found\"")
            .unwrap();
        let delegated = section
            .find("InvocationRecord(port, holding_slug, id)")
            .unwrap();
        assert!(denied < delegated);
        let evidence = &source[source.find("pub fn EvidenceSection(").unwrap()
            ..source.find("pub fn GovernanceSection(").unwrap()];
        assert_eq!(
            evidence
                .matches("InvocationRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
        let admin = &source[source.find("pub fn AdminSection(").unwrap()
            ..source.find("pub fn AdminEntry(").unwrap()];
        assert_eq!(
            admin
                .matches("InvocationRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
    }

    #[test]
    fn brand_draft_record_section_allows_overview_only() {
        assert!(brand_draft_record_section_ok("overview"));
        assert!(!brand_draft_record_section_ok(""));
        assert!(!brand_draft_record_section_ok("history"));
        assert!(!brand_draft_record_section_ok("documents"));
        assert!(!brand_draft_record_section_ok("tasks"));
        assert!(!brand_draft_record_section_ok("Overview"));
        assert!(!brand_draft_record_section_ok(" overview"));
        assert!(!brand_draft_record_section_ok("overview "));
    }

    #[test]
    fn brand_draft_record_section_denies_unknown_before_record_render() {
        let source = include_str!("screens.rs");
        let section = &source[source.find("pub fn BrandDraftRecordSection(").unwrap()
            ..source.find("pub fn BrandDraftRecord(").unwrap()];
        assert!(section.contains("brand_draft_record_section_ok(&section)"));
        let denied = section
            .find("not_found_page(\"Brand draft not found\"")
            .unwrap();
        let delegated = section
            .find("BrandDraftRecord(port, holding_slug, id)")
            .unwrap();
        assert!(denied < delegated);
        let brand = &source[source.find("pub fn BrandSection(").unwrap()
            ..source.find("pub fn BillingSection(").unwrap()];
        assert_eq!(
            brand
                .matches("BrandDraftRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
        let admin = &source[source.find("pub fn AdminSection(").unwrap()
            ..source.find("pub fn AdminEntry(").unwrap()];
        assert_eq!(
            admin
                .matches("BrandDraftRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
    }

    #[test]
    fn brand_draft_record_loads_from_workspace_snapshot() {
        let source = include_str!("screens.rs");
        let draft = &source[source.find("fn brand_draft_record_body(").unwrap()
            ..source.find("struct BrandRollbackDraft").unwrap()];
        assert!(draft.contains("page.drafts.iter().find(|row| row.id == want).cloned()"));
        assert!(draft.contains("want.is_empty()"));
        assert!(!draft.contains("p.get_brand_draft(&want).await?"));
        assert_eq!(draft.matches("p.get_brand_workspace().await?").count(), 1);
    }

    #[test]
    fn brand_version_record_section_allows_overview_only() {
        assert!(brand_version_record_section_ok("overview"));
        assert!(!brand_version_record_section_ok(""));
        assert!(!brand_version_record_section_ok("history"));
        assert!(!brand_version_record_section_ok("documents"));
        assert!(!brand_version_record_section_ok("tasks"));
        assert!(!brand_version_record_section_ok("Overview"));
        assert!(!brand_version_record_section_ok(" overview"));
        assert!(!brand_version_record_section_ok("overview "));
    }

    #[test]
    fn brand_version_record_section_denies_unknown_before_record_render() {
        let source = include_str!("screens.rs");
        let section = &source[source.find("pub fn BrandVersionRecordSection(").unwrap()
            ..source.find("pub fn BrandVersionRecord(").unwrap()];
        assert!(section.contains("brand_version_record_section_ok(&section)"));
        let denied = section
            .find("not_found_page(\"Brand version not found\"")
            .unwrap();
        let delegated = section
            .find("BrandVersionRecord(port, holding_slug, id)")
            .unwrap();
        assert!(denied < delegated);
        let brand = &source[source.find("pub fn BrandSection(").unwrap()
            ..source.find("pub fn BillingSection(").unwrap()];
        assert_eq!(
            brand
                .matches("BrandVersionRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
        let admin = &source[source.find("pub fn AdminSection(").unwrap()
            ..source.find("pub fn AdminEntry(").unwrap()];
        assert_eq!(
            admin
                .matches("BrandVersionRecordSection(port, holding_slug, id, \"overview\".to_owned())")
                .count(),
            1
        );
    }

    #[test]
    fn brand_version_record_loads_from_workspace_snapshot() {
        let source = include_str!("screens.rs");
        let body = &source[source.find("fn brand_version_record_body(").unwrap()
            ..source.find("struct BillingRecordDraft").unwrap()];
        assert!(body.contains("page.versions.iter().find(|row| row.id == want).cloned()"));
        assert!(body.contains("want.is_empty()"));
        assert!(!body.contains("p.get_brand_version(&want).await?"));
        assert_eq!(body.matches("p.get_brand_workspace().await?").count(), 1);
        assert!(body.contains("Some(Ok((None, _))) => true"));
        assert!(body.contains("detail_index_fallback(error)"));
    }

    #[test]
    fn assignment_overlay_escape_dismisses_and_refreshes_workspace() {
        let source = include_str!("screens.rs");
        let dismiss = &source[source.find("let dismiss_assignment").unwrap()
            ..source.find("let close_assignment").unwrap()];
        assert!(dismiss.contains("detail.set(None)"));
        assert!(dismiss.contains("w.restart()"));
        let branch_start = source
            .find("Some((RecordKind::AgentAssignment, _))")
            .unwrap();
        let overlay_pos = source.find("let assignment_overlay_id").unwrap();
        assert!(overlay_pos < branch_start);
        let lead = &source[overlay_pos..branch_start];
        let root_pos = lead.find("div { class: \"ad-root\",").unwrap();
        let handler = &lead[root_pos..];
        assert!(handler.contains("onkeydown:"));
        assert!(handler.contains("esc_assignment.call(())"));
        assert!(handler.contains("assignment_open"));
        let rest = &source[branch_start..];
        let branch =
            &rest[..rest.find("Some((RecordKind::AgentVersion, id))").unwrap()];
        assert!(!branch.contains("onkeydown:"));
        assert!(!branch.contains("esc_assignment.call(())"));
        assert!(branch.contains("assignment_overlay_id"));
    }

    #[test]
    fn row_view_label_distinguishes_assignments_by_target() {
        let assignment = |id: &str, pool_id: &str| Assignment {
            id: id.to_owned(),
            company_id: "co-1".to_owned(),
            agent_version_id: "av-1".to_owned(),
            version_number: 1,
            agent_name: "Agent One".to_owned(),
            pool_id: Some(pool_id.to_owned()),
            user_id: None,
            scope_path: "holding".to_owned(),
            status: "active".to_owned(),
            created_by: "creator-1".to_owned(),
            revoked_by: None,
            version: 1,
            created_at: 0,
            updated_at: 0,
        };
        let first = assignment_row(&assignment("a-1", "pool-1"));
        let second = assignment_row(&assignment("a-2", "pool-2"));
        assert_eq!(first.title, second.title);
        assert_eq!(first.sub, second.sub);
        assert_ne!(row_view_label(&first), row_view_label(&second));
        assert_eq!(row_view_label(&first), "View · Agent One · active · holding · pool-1");
        assert_eq!(row_view_label(&second), "View · Agent One · active · holding · pool-2");
        let bare = Row {
            id: "p-1".to_owned(),
            title: "Pool One".to_owned(),
            sub: "active · p-1".to_owned(),
            amount: String::new(),
        };
        assert_eq!(row_view_label(&bare), "View · Pool One · active · p-1");
    }

    #[test]
    fn tech_field_helpers_gate_by_manage_permission() {
        let apply_only = Access {
            directory_apply: true,
            ..Access::none()
        };
        assert_eq!(tech_field_note(&manage()), None);
        let note = tech_field_note(&apply_only).expect("apply alone must not sync fields");
        assert!(note.contains("iam.directory.manage"), "{note}");
        assert!(tech_field_note(&Access::none()).is_some());
    }

    #[test]
    fn tech_field_draft_trims_and_validates() {
        let draft = tech_field_draft(" conn-1 ", " person-1 ", " write ", "  Sync reviewed fields  ")
            .expect("draft");
        assert_eq!(draft.connection_id, "conn-1");
        assert_eq!(draft.person_id, "person-1");
        assert_eq!(draft.direction, FieldSyncDirection::Write);
        assert_eq!(draft.reason, "Sync reviewed fields");
        assert!(tech_field_draft_ready("conn-1", "person-1", "read", "Sync reviewed fields"));
        assert!(!tech_field_draft_ready("", "person-1", "read", "Sync reviewed fields"));
        assert!(!tech_field_draft_ready("conn-1", "person-1", "sideways", "Sync reviewed fields"));
        assert!(!tech_field_draft_ready("conn-1", "person-1", "read", "no"));
    }

    #[test]
    fn tech_field_keys_are_deterministic_and_token_bound() {
        let draft = tech_field_draft("conn-1", "person-1", "read", "Sync reviewed fields")
            .expect("draft");
        assert_eq!(tech_field_preview_key(&draft), tech_field_preview_key(&draft));
        let sync = tech_field_sync_key(&draft, "token-a");
        assert_eq!(sync, tech_field_sync_key(&draft, "token-a"));
        assert_ne!(sync, tech_field_sync_key(&draft, "token-b"));
        assert_ne!(sync, tech_field_preview_key(&draft));
    }

    #[test]
    fn tech_field_rows_render_from_and_to() {
        let preview = FieldSyncPreview {
            token: "t".into(),
            person_name: "Ada".into(),
            changes: vec![
                FieldSyncChange {
                    label: "Title".into(),
                    from: "Engineer".into(),
                    to: "Director".into(),
                },
                FieldSyncChange {
                    label: "Phone".into(),
                    from: String::new(),
                    to: "555-1".into(),
                },
            ],
        };
        let rows = tech_field_rows(&preview);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, "Title");
        assert_eq!(rows[0].sub, "Engineer → Director");
        assert_eq!(rows[1].sub, "— → 555-1");
    }

    #[test]
    fn dir_objects_notes_gate_read_scope_and_manage() {
        let allowed = Access {
            iam_read: true,
            directory_manage: true,
            scope_kind: Some("holding".to_owned()),
            ..Access::none()
        };
        assert_eq!(dir_objects_read_note(&allowed), None);
        assert_eq!(dir_objects_manage_note(&allowed), None);
        let note = dir_objects_read_note(&Access::none()).expect("iam.read required");
        assert!(note.contains("iam.read"), "{note}");
        for scope in ["branch", "department"] {
            let scoped = Access {
                iam_read: true,
                scope_kind: Some(scope.to_owned()),
                ..Access::none()
            };
            let note = dir_objects_read_note(&scoped).expect("holding scope required");
            assert!(note.contains("holding workspace"), "{note}");
        }
        let unreported = Access {
            iam_read: true,
            ..Access::none()
        };
        assert!(dir_objects_read_note(&unreported).is_some());
        let view_note = dir_objects_manage_note(&Access {
            iam_read: true,
            scope_kind: Some("holding".to_owned()),
            ..Access::none()
        })
        .expect("manage required");
        assert!(view_note.contains("iam.directory.manage"), "{view_note}");
    }

    #[test]
    fn directory_work_gates_read_scope_flags_and_connection_rows() {
        let allowed = Access {
            iam_read: true,
            scope_kind: Some("holding".to_owned()),
            ..Access::none()
        };
        assert_eq!(directory_work_read_note(&allowed), None);
        let note = directory_work_read_note(&Access::none()).expect("iam.read required");
        assert!(note.contains("iam.read"), "{note}");
        for scope in ["branch", "department"] {
            let scoped = Access {
                iam_read: true,
                scope_kind: Some(scope.to_owned()),
                ..Access::none()
            };
            let note = directory_work_read_note(&scoped).expect("holding scope required");
            assert!(note.contains("holding workspace"), "{note}");
        }
        let unreported = Access {
            iam_read: true,
            ..Access::none()
        };
        assert!(directory_work_read_note(&unreported).is_some());
        let job = |id: &str,
                   connection_id: &str,
                   status: &str,
                   steps: Vec<crate::port::DirectoryWorkStep>| {
                DirectoryWorkJob {
                    id: id.to_owned(),
                    connection_id: connection_id.to_owned(),
                    status: status.to_owned(),
                    version: 2,
                    action_kind: "account.create".to_owned(),
                    reason: "needs access".to_owned(),
                    last_error: None,
                    review_id: None,
                    approval_mode: Some("direct".to_owned()),
                    created_at: 950,
                    steps,
                }
            };
        let mut blocked = job("op-3", "conn-1", "blocked", Vec::new());
        blocked.last_error = Some("FRESH_MFA_REQUIRED".to_owned());
        let mut pending = job(
            "op-1",
            "conn-1",
            "pending_review",
            vec![crate::port::DirectoryWorkStep {
                index: 0,
                status: "completed".to_owned(),
            }],
        );
        pending.review_id = Some("rev-1".to_owned());
        let work = DirectoryWork {
            jobs: vec![pending, job("op-2", "conn-2", "queued", Vec::new()), blocked],
            can_apply: false,
            can_manage: false,
            can_review: true,
        };
        let rows = directory_work_rows(&work, None);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].id, "op-1");
        assert_eq!(rows[0].title, "account.create");
        assert!(rows[0].sub.contains("pending review"), "{}", rows[0].sub);
        assert!(rows[0].sub.contains("needs access"), "{}", rows[0].sub);
        assert!(rows[0].sub.contains("conn-1"), "{}", rows[0].sub);
        assert!(rows[0].sub.contains("review rev-1"), "{}", rows[0].sub);
        assert!(rows[0].sub.contains("completed"), "{}", rows[0].sub);
        assert!(rows[2].sub.contains("blocked"), "{}", rows[2].sub);
        assert!(rows[2].sub.contains("FRESH_MFA_REQUIRED"), "{}", rows[2].sub);
        assert_eq!(directory_work_review_note(&work), None);
        assert_eq!(rows[0].amount, "1 step");
        assert_eq!(rows[1].amount, "");
        let filtered = directory_work_rows(&work, Some("conn-2"));
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, "op-2");
        assert!(directory_work_rows(&work, Some("conn-9")).is_empty());
        let apply_note = directory_work_apply_note(&work).expect("apply required");
        assert!(apply_note.contains("iam.directory.apply"), "{apply_note}");
        let manage_note = directory_work_manage_note(&work).expect("manage required");
        assert!(manage_note.contains("iam.directory.manage"), "{manage_note}");
        let privileged = DirectoryWork {
            can_apply: true,
            can_manage: true,
            can_review: false,
            ..work.clone()
        };
        assert_eq!(directory_work_apply_note(&privileged), None);
        assert_eq!(directory_work_manage_note(&privileged), None);
        let review_note = directory_work_review_note(&privileged).expect("review required");
        assert!(review_note.contains("iam.review"), "{review_note}");
        let source = include_str!("screens.rs");
        let body = &source[source.find("fn directory_work_body(").unwrap()
            ..source.find("struct BrandLockDraft").unwrap()];
        let fetch = &body[body.find("let work_r").unwrap()..body.find("let got").unwrap()];
        let gate = fetch.find("directory_work_read_note(&access)").unwrap();
        assert!(
            fetch.find("p.get_iam_workspace().await").unwrap() < fetch.find("p.access()").unwrap(),
            "{fetch}"
        );
        assert!(fetch.find("p.access()").unwrap() < gate, "{fetch}");
        assert!(gate < fetch.find("p.get_directory_work()").unwrap(), "{fetch}");
        assert!(fetch.contains("return Ok((None, access))"), "{fetch}");
        assert!(body.contains("directory_work_read_note(access)"), "{body}");
        assert!(body.contains("directory_work_rows(w, connection_id.as_deref())"), "{body}");
        assert!(body.contains("directory_work_review_note(work)"), "{body}");
        let section = &source[source.find("pub fn DirectoryWorkSection(").unwrap()
            ..source.find("pub fn UsageSection(").unwrap()];
        assert!(section.contains("DirectoryWorkScreen(port, holding_slug, connection_id)"), "{section}");
        assert!(section.contains("not_found_page(\"Directory work not found\""), "{section}");
    }

    #[test]
    fn settings_links_gate_on_iam_read() {
        let allowed = Access {
            iam_read: true,
            ..Access::none()
        };
        assert_eq!(settings_read_note(&allowed), None);
        let rows = settings_link_rows(&allowed);
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0].id, "administration/technology/settings/attributes");
        assert_eq!(rows[0].title, "Custom attributes");
        assert_eq!(rows[1].id, "administration/technology/settings/roles");
        assert_eq!(rows[1].title, "Roles & permissions");
        assert_eq!(rows[4].id, "administration/technology/settings/reviews");
        assert_eq!(rows[4].title, "Reviews & audit");
        let denied = Access::none();
        let note = settings_read_note(&denied).expect("iam.read required");
        assert!(note.contains("iam.read"), "{note}");
        assert!(settings_link_rows(&denied).is_empty());
        let source = include_str!("screens.rs");
        let body = &source[source.find("fn access_settings_body(").unwrap()
            ..source.find("pub fn DirectoryObjectsScreen").unwrap()];
        assert!(body.contains("settings_link_rows(access)"), "{body}");
        assert!(body.contains("settings_read_note(access)"), "{body}");
    }

    #[test]
    fn approvals_templates_gate_matches_holding_scope() {
        let allowed = Access {
            scope_kind: Some("holding".into()),
            ..Access::none()
        };
        assert_eq!(approvals_templates_read_note(&allowed), None);
        for scope in [None, Some("branch".into()), Some("department".into())] {
            let denied = Access {
                scope_kind: scope,
                ..Access::none()
            };
            let note = approvals_templates_read_note(&denied).expect("holding scope required");
            assert!(note.contains("holding workspace"), "{note}");
        }
    }

    #[test]
    fn approvals_templates_section_denies_detail_before_render() {
        let source = include_str!("screens.rs");
        let section = &source[source.find("pub fn ApprovalsTemplatesSection(").unwrap()
            ..source.find("pub fn AdminSection(").unwrap()];
        assert!(section.contains("detail_kind.is_some() || detail_id.is_some()"));
        let denied = section
            .find("not_found_page(\"Approval routing template not found\"")
            .unwrap();
        let delegated = section.find("ApprovalsTemplatesScreen(port, holding_slug)").unwrap();
        assert!(denied < delegated, "{section}");
    }

    #[test]
    fn approvals_templates_body_recovers_on_failure() {
        let source = include_str!("screens.rs");
        let body = &source[source.find("fn approvals_templates_body(").unwrap()
            ..source.find("pub fn AccessPoliciesScreen").unwrap()];
        assert!(body.contains("View::Fail(error) => fail_block(error, retry)"), "{body}");
        assert!(body.contains("approvals_templates_read_note(access)"), "{body}");
        assert!(
            body.contains("The native approval routing service is unavailable."),
            "{body}"
        );
        assert!(error_line(&AdminError::Forbidden).contains("don't have permission"));
        assert!(retryable(&AdminError::Forbidden));
        assert!(retryable(&AdminError::Unavailable("down".into())));
    }

    #[test]
    fn notifications_and_pilot_features_sections_fail_closed() {
        assert!(notifications_unavailable_note().contains("not available"));
        assert!(pilot_features_unavailable_note().contains("organization.manage"));
        let source = include_str!("screens.rs");
        let notifications = &source[source.find("pub fn NotificationsSection(").unwrap()
            ..source.find("pub fn PilotFeaturesSection(").unwrap()];
        assert!(notifications.contains("detail_kind.is_some() || detail_id.is_some()"));
        let denied = notifications
            .find("not_found_page(\"Notification settings record not found\"")
            .unwrap();
        let delegated = notifications.find("NotificationsScreen(port, holding_slug)").unwrap();
        assert!(denied < delegated, "{notifications}");
        let pilot = &source[source.find("pub fn PilotFeaturesSection(").unwrap()
            ..source.find("pub fn OperationsSection(").unwrap()];
        let denied = pilot
            .find("not_found_page(\"Pilot feature record not found\"")
            .unwrap();
        let delegated = pilot.find("PilotFeaturesScreen(port, holding_slug)").unwrap();
        assert!(denied < delegated, "{pilot}");
        let body = &source[source.find("fn notifications_body(").unwrap()
            ..source.find("pub fn AccessPoliciesScreen").unwrap()];
        assert!(body.contains("View::Fail(error) => fail_block(error, retry)"), "{body}");
        assert!(body.contains("notifications_unavailable_note()"), "{body}");
        assert!(body.contains("pilot_features_unavailable_note()"), "{body}");
        assert!(!body.contains("get_record"), "{body}");
    }

    #[test]
    fn feedback_settings_gate_labels_and_hrefs_match_beta_settings() {
        assert!(feedback_ready("Needs a retry button"));
        assert!(!feedback_ready("   "));
        assert!(!feedback_ready(&"x".repeat(3001)));
        assert_eq!(feedback_key("  hello  "), feedback_key("hello"));
        assert_ne!(feedback_key("hello"), feedback_key("other"));
        assert_eq!(feedback_saved_line(), "Saved. Thank you.");
        assert_eq!(feedback_report_label("published"), "Reported conversation");
        assert_eq!(feedback_report_label("archived"), "Deleted by author");
        assert_eq!(feedback_report_label("hidden"), "Hidden by moderator");
        let published = BetaReportRow {
            id: "r1".into(),
            post_id: "p1".into(),
            reason: "spam".into(),
            state: "published".into(),
        };
        assert_eq!(
            feedback_report_href("acme", &published).as_deref(),
            Some("/holdings/acme/posts/p1")
        );
        let hidden = BetaReportRow {
            state: "hidden".into(),
            ..published.clone()
        };
        assert_eq!(feedback_report_href("acme", &hidden), None);
        assert_eq!(feedback_report_href("", &published), None);
        let owner = Access {
            role: Some("holding_owner".into()),
            ..Access::none()
        };
        assert!(can_read_feedback_reports(&owner));
        assert!(!can_read_feedback_reports(&Access::none()));
    }

    #[test]
    fn feedback_settings_body_fails_closed_and_gates_reports_on_owner() {
        let source = include_str!("screens.rs");
        let body = &source[source.find("fn feedback_settings_body(").unwrap()
            ..source.find("fn feedback_reports_view(").unwrap()];
        assert!(body.contains("View::Fail(error) => fail_block(error, retry)"), "{body}");
        assert!(body.contains("p.get_iam_workspace().await"), "{body}");
        assert!(body.contains("can_read_feedback_reports(&access)"), "{body}");
        assert!(body.contains("p.get_feedback_workspace().await"), "{body}");
        assert!(body.contains("p.create_feedback(&want.body, &want.key)"), "{body}");
        assert!(body.contains("Tell us what needs to improve"), "{body}");
        assert!(body.contains("Send feedback"), "{body}");
        let denied = body.find("View::Fail(error)").unwrap();
        let form = body.find("Tell us what needs to improve").unwrap();
        assert!(denied < form, "{body}");
        let reports = &source[source.find("fn feedback_reports_view(").unwrap()
            ..source.find("pub fn AccessPoliciesScreen").unwrap()];
        assert!(reports.contains("Reports and feedback"), "{reports}");
        assert!(reports.contains("audit retained"), "{reports}");
        assert!(reports.contains("feedback_report_href(holding_slug, report)"), "{reports}");
    }

    #[test]
    fn approvals_gate_matches_holding_scope() {
        let allowed = Access {
            scope_kind: Some("holding".into()),
            ..Access::none()
        };
        assert_eq!(approvals_read_note(&allowed), None);
        let rows = approvals_link_rows(&allowed);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].id, "administration/approvals/templates");
        assert_eq!(rows[0].title, "Routes");
        assert_eq!(rows[1].id, "administration/approvals/issues");
        assert_eq!(rows[1].title, "Routing issues");
        assert_eq!(rows[2].id, "administration/approvals/history");
        assert_eq!(rows[2].title, "Routing history");
        for scope in [None, Some("branch".into()), Some("department".into())] {
            let denied = Access {
                scope_kind: scope,
                ..Access::none()
            };
            let note = approvals_read_note(&denied).expect("holding scope required");
            assert!(note.contains("holding workspace"), "{note}");
            assert!(approvals_link_rows(&denied).is_empty());
        }
    }

    #[test]
    fn approvals_section_denies_detail_before_render() {
        let source = include_str!("screens.rs");
        let section = &source[source.find("pub fn ApprovalsSection(").unwrap()
            ..source.find("pub fn ApprovalsTemplatesSection(").unwrap()];
        assert!(section.contains("detail_kind.is_some() || detail_id.is_some()"));
        let denied = section
            .find("not_found_page(\"Approval routing not found\"")
            .unwrap();
        let delegated = section.find("ApprovalsScreen(port, holding_slug)").unwrap();
        assert!(denied < delegated, "{section}");
    }

    #[test]
    fn approvals_body_recovers_on_failure() {
        let source = include_str!("screens.rs");
        let body = &source[source.find("fn approvals_body(").unwrap()
            ..source.find("pub fn AccessPoliciesScreen").unwrap()];
        assert!(body.contains("View::Fail(error) => fail_block(error, retry)"), "{body}");
        assert!(body.contains("get_iam_workspace()"), "{body}");
        assert!(body.contains("approvals_read_note(access)"), "{body}");
        assert!(body.contains("approvals_link_rows(access)"), "{body}");
        assert!(
            body.contains("No pages are available for your selected work role."),
            "{body}"
        );
        assert!(error_line(&AdminError::Forbidden).contains("don't have permission"));
        assert!(retryable(&AdminError::Forbidden));
        assert!(retryable(&AdminError::Unavailable("down".into())));
    }

    #[test]
    fn access_only_screens_prime_context_before_access_read() {
        let source = include_str!("screens.rs");
        let cases = [
            (
                "fn access_settings_body(",
                "pub fn DirectoryObjectsScreen",
                "get_iam_workspace()",
            ),
            (
                "fn directory_objects_body(",
                "pub fn BrandWorkspaceScreen",
                "get_iam_workspace()",
            ),
            (
                "fn directory_work_body(",
                "pub fn BrandWorkspaceScreen",
                "get_iam_workspace()",
            ),
            (
                "fn usage_workspace_body(",
                "pub fn CommercialPackagesScreen",
                "get_governance_workspace()",
            ),
            (
                "fn commercial_packages_body(",
                "pub fn PositionRecord",
                "get_governance_workspace()",
            ),
            (
                "fn approvals_templates_body(",
                "pub fn AccessPoliciesScreen",
                "get_iam_workspace()",
            ),
        ];
        for (start, end, prime) in cases {
            let body = &source[source.find(start).unwrap()..source.find(end).unwrap()];
            let primed = body.find(prime).expect("prime read required");
            let read = body.find("p.access().await").expect("access read required");
            assert!(primed < read, "{body}");
        }
    }

    #[test]
    fn usage_gate_matches_platform_roles() {
        for role in ["platform_admin", "platform_auditor"] {
            let access = Access {
                role: Some(role.to_owned()),
                ..Access::none()
            };
            assert!(access.can_usage_read(), "{role}");
            assert_eq!(usage_note(&access), None, "{role}");
        }
        for role in ["platform_owner", "holding_owner", "admin", "viewer"] {
            let access = Access {
                role: Some(role.to_owned()),
                ..Access::none()
            };
            assert!(!access.can_usage_read(), "{role}");
            let note = usage_note(&access).expect("denied role needs a note");
            assert!(note.contains("billing.usage.read"), "{note}");
        }
        assert!(!Access::none().can_usage_read());
        assert!(usage_note(&Access::none()).is_some());
    }

    #[test]
    fn usage_ready_validates_utc_month() {
        assert!(usage_ready("2026-06"));
        assert!(usage_ready(" 2026-06 "));
        assert!(!usage_ready(""));
        assert!(!usage_ready("2026-13"));
        assert!(!usage_ready("2026-6"));
        assert!(!usage_ready("0000-06"));
    }

    #[test]
    fn usage_row_maps_company_month_and_jobs() {
        let row = ExecutiveUsage {
            company_id: "co1".into(),
            month: "2026-06".into(),
            generation_jobs: 42,
        };
        let mapped = usage_row(&row);
        assert_eq!(mapped.id, "co1:2026-06");
        assert_eq!(mapped.title, "2026-06");
        assert_eq!(mapped.sub, "co1");
        assert_eq!(mapped.amount, "42");
    }

    #[test]
    fn usage_detail_accepts_only_usage_kinds_with_id() {
        assert_eq!(
            usage_detail(RecordKind::UsageGroup, "co1:2026-06"),
            Some((RecordKind::UsageGroup, "co1:2026-06".to_owned()))
        );
        assert_eq!(
            usage_detail(RecordKind::UsageItem, "co1:2026-06"),
            Some((RecordKind::UsageItem, "co1:2026-06".to_owned()))
        );
        assert_eq!(usage_detail(RecordKind::BillingCost, "co1:2026-06"), None);
        assert_eq!(usage_detail(RecordKind::UsageItem, ""), None);
        assert_eq!(usage_detail(RecordKind::UsageGroup, "  "), None);
    }

    #[test]
    fn usage_group_and_item_selection_stays_scoped() {
        let row = ExecutiveUsage {
            company_id: "co1".into(),
            month: "2026-06".into(),
            generation_jobs: 42,
        };
        let group = usage_group_row(&row);
        let item = usage_row(&row);
        assert_eq!(group.id, "co1:2026-06");
        assert_eq!(group.title, "co1");
        assert_eq!(group.sub, "2026-06");
        assert_eq!(group.amount, item.amount);
        assert_eq!(usage_month_of("co1:2026-06"), Some("2026-06"));
        assert_eq!(usage_month_of("co1"), None);
        assert_eq!(usage_month_of(":2026-06"), None);
        assert_eq!(usage_month_of("co1:2026-13"), None);
        assert_eq!(usage_selected(&row, "co1:2026-06"), Some(row.clone()));
        assert_eq!(usage_selected(&row, "co2:2026-06"), None);
        assert_eq!(usage_selected(&row, "co1:2026-07"), None);
    }

    #[test]
    fn usage_month_trims_and_splits_on_last_colon() {
        let row = ExecutiveUsage {
            company_id: "a:b".into(),
            month: "2026-06".into(),
            generation_jobs: 7,
        };
        assert_eq!(usage_month_of("co1: 2026-06 "), Some("2026-06"));
        assert_eq!(usage_month_of("a:b:2026-06"), Some("2026-06"));
        assert_eq!(usage_month_of("a:b:2026-13"), None);
        assert_eq!(usage_month_of("a:b:"), None);
        assert_eq!(usage_selected(&row, "a:b:2026-06"), Some(row.clone()));
        assert_eq!(usage_selected(&row, "a:b: 2026-06 "), None);
    }

    #[test]
    fn usage_group_month_splits_scoped_composite_id() {
        assert_eq!(
            usage_group_month("co1:2026-06"),
            Some(("co1".to_owned(), "2026-06".to_owned()))
        );
        assert_eq!(
            usage_group_month("a:b:2026-06"),
            Some(("a:b".to_owned(), "2026-06".to_owned()))
        );
        assert_eq!(usage_group_month("h001"), None);
        assert_eq!(usage_group_month("c1:unassigned"), None);
        assert_eq!(usage_group_month("co1:2026-13"), None);
        assert_eq!(usage_group_month(":2026-06"), None);
        assert_eq!(usage_group_month(""), None);
    }

    #[test]
    fn usage_group_scope_labels_typed_scope() {
        let group = |company: Option<&str>, branch: Option<&str>, unassigned: bool| UsageGroup {
            id: "g1".into(),
            name: "G".into(),
            period: "2026-06".into(),
            holding_id: "h1".into(),
            company_id: company.map(ToOwned::to_owned),
            branch_id: branch.map(ToOwned::to_owned),
            unassigned,
        };
        assert_eq!(usage_group_scope(&group(None, None, false)), "Holding");
        assert_eq!(usage_group_scope(&group(Some("c1"), None, false)), "Company");
        assert_eq!(usage_group_scope(&group(Some("c1"), Some("b1"), false)), "Branch");
        assert_eq!(
            usage_group_scope(&group(Some("c1"), None, true)),
            "Company-wide / unassigned Branch"
        );
    }

    #[test]
    fn usage_group_record_body_uses_scoped_read_and_gate() {
        let source = include_str!("screens.rs");
        let body = &source[source.find("fn usage_group_record_body(").unwrap()
            ..source.find("fn usage_record_body(").unwrap()];
        let primed = body.find("get_governance_workspace()").expect("prime read required");
        let read = body.find("p.access().await").expect("access read required");
        assert!(primed < read, "{body}");
        assert!(body.contains("p.get_usage_group(&month, &group_id).await"), "{body}");
        assert!(body.contains("usage_note(access)"), "{body}");
        assert!(body.contains("fail_block(error, group_retry)"), "{body}");
        assert!(body.contains("not_found(\"Company usage\")"), "{body}");
        assert!(body.contains("does not carry its month"), "{body}");
        assert!(!body.contains("get_executive_usage"), "{body}");
        let group_body = &source[source.find("fn UsageGroupRecordBodyView(").unwrap()
            ..source.find("pub fn UsageItemRecord(").unwrap()];
        assert!(
            group_body.contains("usage_group_record_body(port.0, holding_slug, id)"),
            "{group_body}"
        );
    }

    #[test]
    fn usage_deep_links_and_workspace_replacement_are_structured() {
        let source = include_str!("screens.rs");
        let admin = &source[source.find("pub fn AdminSection(").unwrap()
            ..source.find("pub fn AdminEntry(").unwrap()];
        assert_eq!(
            admin.matches("RecordKind::UsageGroup => UsageGroupRecord").count(),
            1
        );
        assert_eq!(
            admin.matches("RecordKind::UsageItem => UsageItemRecord").count(),
            1
        );
        let body = &source[source.find("fn usage_workspace_body(").unwrap()
            ..source.find("pub fn UsageGroupRecord(").unwrap()];
        assert!(body.contains("None => rsx! {\n"));
        assert_eq!(body.matches("head(\"Platform usage\"").count(), 1);
        assert!(
            body.find("None => rsx! {").unwrap()
                < body.find("head(\"Platform usage\"").unwrap()
        );
    }

    #[test]
    fn position_record_selects_exact_position_and_holders() {
        let person = |person_id: &str, position_id: Option<&str>| crate::port::TechnologyOrganizationPerson {
            person_id: person_id.into(),
            user_id: None,
            legal_name: format!("Person {person_id}"),
            email: None,
            engagement_id: format!("eng-{person_id}"),
            engagement_version: 1,
            person_version: 1,
            company_id: "co1".into(),
            branch_id: None,
            department_id: None,
            position_id: position_id.map(ToOwned::to_owned),
            manager_person_id: None,
            level_id: Some("lvl-6".into()),
            level_number: Some(6),
            level_name: Some("Staff".into()),
            status: "active".into(),
            person_status: "active".into(),
            start_date: "2026-01-05".into(),
            end_date: None,
            job_title: "Clerk".into(),
            issues: Vec::new(),
        };
        let position = |id: &str, title: &str, reports_to: Option<&str>| crate::port::TechnologyOrganizationPosition {
            id: id.into(),
            company_id: "co1".into(),
            branch_id: None,
            department_id: Some("dept-1".into()),
            title: title.into(),
            level_id: "lvl-6".into(),
            level_number: 6,
            reports_to_position_id: reports_to.map(ToOwned::to_owned),
            requirements: None,
            is_ceo: false,
            roster_required: true,
            active: true,
            version: 3,
        };
        let workspace = TechnologyOrganizationWorkspace {
            company_id: "co1".into(),
            actor_id: "actor-1".into(),
            can_manage: false,
            can_move_people: false,
            people: vec![person("p-1", Some("pos-1")), person("p-2", Some("pos-2")), person("p-3", None)],
            positions: vec![position("pos-1", "Clerk", Some("pos-2")), position("pos-2", "Lead", None)],
            nodes: vec![crate::port::TechnologyOrganizationNode {
                id: "dept-1".into(),
                kind: "department".into(),
                slug: "ops".into(),
                display_name: "Operations".into(),
                branch_id: None,
                status: "active".into(),
                hierarchy_revision: 1,
            }],
            levels: vec![crate::port::TechnologyOrganizationLevel {
                id: "lvl-6".into(),
                name: "Staff".into(),
                level_number: 6,
            }],
        };
        let row = organization_position(&workspace, "pos-1").expect("position");
        assert_eq!(row.title, "Clerk");
        assert_eq!(organization_position(&workspace, "pos-1 "), None);
        assert_eq!(organization_position(&workspace, "missing"), None);
        assert_eq!(position_reports_to(&workspace, row), "Lead");
        assert_eq!(position_level_name(&workspace, row), "Staff");
        assert_eq!(organization_node_name(&workspace, row.department_id.as_deref()), "Operations");
        let holders = position_holders(&workspace, "pos-1");
        assert_eq!(holders.len(), 1);
        assert_eq!(holders[0].title, "Person p-1");
        assert!(position_holders(&workspace, "pos-2")[0].title == "Person p-2");
        assert!(position_holders(&workspace, "unassigned").is_empty());
        assert!(position_manage_note(false).expect("denied note").contains("cannot change"));
        assert_eq!(position_manage_note(true), None);
        let allowed = Access {
            iam_read: true,
            ..Access::none()
        };
        assert_eq!(directory_people_note(&allowed), None);
        assert!(
            directory_people_note(&Access::none())
                .expect("iam.read required")
                .contains("iam.read")
        );
        let source = include_str!("screens.rs");
        let technology = &source[source.find("pub fn TechnologySection(").unwrap()
            ..source.find("pub fn DirectoryObjectsSection(").unwrap()];
        assert_eq!(technology.matches("RecordKind::Position => PositionRecord").count(), 1);
        let body = &source[source.find("fn position_record_body(").unwrap()
            ..source.find("pub fn UsageGroupRecord(").unwrap()];
        assert!(body.contains("p.get_technology_organization().await"));
        assert!(body.contains("p.access().await"));
        assert!(body.contains("position_view(workspace, access, row)"));
        assert!(body.contains("fail_block(error, retry)"));
        assert!(body.contains("not_found(\"Position\")"));
        let view = &source[source.find("fn position_view(").unwrap()
            ..source.find("fn team_view(").unwrap()];
        assert!(view.contains("directory_people_note(access)"));
    }

    #[test]
    fn team_record_selects_exact_team_node_and_members() {
        let person = |person_id: &str, department_id: Option<&str>| crate::port::TechnologyOrganizationPerson {
            person_id: person_id.into(),
            user_id: None,
            legal_name: format!("Person {person_id}"),
            email: None,
            engagement_id: format!("eng-{person_id}"),
            engagement_version: 1,
            person_version: 1,
            company_id: "co1".into(),
            branch_id: None,
            department_id: department_id.map(ToOwned::to_owned),
            position_id: None,
            manager_person_id: None,
            level_id: None,
            level_number: None,
            level_name: None,
            status: "active".into(),
            person_status: "active".into(),
            start_date: "2026-01-05".into(),
            end_date: None,
            job_title: "Clerk".into(),
            issues: Vec::new(),
        };
        let node = |id: &str, kind: &str, name: &str| crate::port::TechnologyOrganizationNode {
            id: id.into(),
            kind: kind.into(),
            slug: id.into(),
            display_name: name.into(),
            branch_id: Some("branch-1".into()),
            status: "active".into(),
            hierarchy_revision: 1,
        };
        let workspace = TechnologyOrganizationWorkspace {
            company_id: "co1".into(),
            actor_id: "actor-1".into(),
            can_manage: false,
            can_move_people: false,
            people: vec![
                person("p-1", Some("team-1")),
                person("p-2", Some("dept-1")),
                person("p-3", None),
            ],
            positions: Vec::new(),
            nodes: vec![
                node("team-1", "team", "Alpha Team"),
                node("dept-1", "department", "Operations"),
            ],
            levels: Vec::new(),
        };
        let row = organization_team(&workspace, "team-1").expect("team");
        assert_eq!(row.display_name, "Alpha Team");
        assert_eq!(organization_team(&workspace, "team-1 "), None);
        assert_eq!(organization_team(&workspace, "dept-1"), None);
        assert_eq!(organization_team(&workspace, "missing"), None);
        let members = team_members(&workspace, "team-1");
        assert_eq!(members.len(), 1);
        assert_eq!(members[0].title, "Person p-1");
        assert!(team_members(&workspace, "dept-1")[0].title == "Person p-2");
        assert!(team_members(&workspace, "missing").is_empty());
        assert!(team_manage_note(false).expect("denied note").contains("cannot change"));
        assert_eq!(team_manage_note(true), None);
        assert_eq!(team_record_section("policies"), Some("policies"));
        assert_eq!(team_record_section("directory"), Some("directory"));
        assert_eq!(team_record_section("delivery"), Some("operations"));
        assert_eq!(team_record_section(""), None);
        assert_eq!(team_record_section("overview"), None);
        assert_eq!(team_record_section("Policies"), None);
        assert_eq!(team_record_section("delivery "), None);
        let allowed = Access {
            iam_read: true,
            ..Access::none()
        };
        assert_eq!(team_directory_note(&allowed, "directory"), None);
        let note = team_directory_note(&Access::none(), "directory").expect("iam.read required");
        assert!(note.contains("iam.read"), "{note}");
        assert_eq!(team_directory_note(&Access::none(), "policies"), None);
        assert_eq!(team_directory_note(&Access::none(), "operations"), None);
        assert_eq!(directory_people_note(&allowed), None);
        assert!(
            directory_people_note(&Access::none())
                .expect("iam.read required")
                .contains("iam.read")
        );
        let source = include_str!("screens.rs");
        let section = &source[source.find("pub fn TeamRecordSection(").unwrap()
            ..source.find("pub fn TeamRecord(").unwrap()];
        assert!(section.contains("team_record_section(&section)"));
        let denied = section.find("not_found_page(\"Team not found\"").unwrap();
        let delegated = section.find("team_record_with_section(port, holding_slug, id, mapped.to_owned())").unwrap();
        assert!(denied < delegated);
        let technology = &source[source.find("pub fn TechnologySection(").unwrap()
            ..source.find("pub fn DirectoryObjectsSection(").unwrap()];
        assert_eq!(
            technology.matches("TeamRecordSection(port, holding_slug, id, \"policies\".to_owned())").count(),
            1
        );
        let admin = &source[source.find("pub fn AdminSection(").unwrap()
            ..source.find("pub fn AdminEntry(").unwrap()];
        assert_eq!(
            admin.matches("TeamRecordSection(port, holding_slug, id, \"policies\".to_owned())").count(),
            1
        );
        let body = &source[source.find("fn team_record_body(").unwrap()
            ..source.find("pub fn UsageGroupRecord(").unwrap()];
        assert!(body.contains("p.get_technology_organization().await"));
        assert!(body.contains("p.access().await"));
        assert!(body.contains("team_directory_note(access, &section)"));
        assert!(body.contains("team_view(workspace, access, row)"));
        assert!(body.contains("organization_team(workspace, &id)"));
        let view = &source[source.find("fn team_view(").unwrap()
            ..source.find("fn branch_view(").unwrap()];
        assert!(view.contains("directory_people_note(access)"));
        assert!(body.contains("fail_block(error, retry)"));
        assert!(body.contains("not_found(\"Team\")"));
    }

    #[test]
    fn branch_record_selects_exact_branch_and_gates_directory() {
        let person = |person_id: &str, branch_id: Option<&str>| crate::port::TechnologyOrganizationPerson {
            person_id: person_id.into(),
            user_id: None,
            legal_name: format!("Person {person_id}"),
            email: None,
            engagement_id: format!("eng-{person_id}"),
            engagement_version: 1,
            person_version: 1,
            company_id: "co1".into(),
            branch_id: branch_id.map(ToOwned::to_owned),
            department_id: None,
            position_id: None,
            manager_person_id: None,
            level_id: None,
            level_number: None,
            level_name: None,
            status: "active".into(),
            person_status: "active".into(),
            start_date: "2026-01-05".into(),
            end_date: None,
            job_title: "Clerk".into(),
            issues: Vec::new(),
        };
        let node = |id: &str, kind: &str, name: &str| crate::port::TechnologyOrganizationNode {
            id: id.into(),
            kind: kind.into(),
            slug: id.into(),
            display_name: name.into(),
            branch_id: None,
            status: "active".into(),
            hierarchy_revision: 1,
        };
        let workspace = TechnologyOrganizationWorkspace {
            company_id: "co1".into(),
            actor_id: "actor-1".into(),
            can_manage: false,
            can_move_people: false,
            people: vec![
                person("p-1", Some("branch-1")),
                person("p-2", Some("branch-2")),
                person("p-3", None),
            ],
            positions: Vec::new(),
            nodes: vec![
                node("branch-1", "branch", "Bangkok"),
                node("branch-2", "branch", "Chiang Mai"),
                node("dept-1", "department", "Operations"),
            ],
            levels: Vec::new(),
        };
        let row = organization_branch(&workspace, "branch-1").expect("branch");
        assert_eq!(row.display_name, "Bangkok");
        assert_eq!(organization_branch(&workspace, "branch-1 "), None);
        assert_eq!(organization_branch(&workspace, "dept-1"), None);
        assert_eq!(organization_branch(&workspace, "missing"), None);
        let people = branch_people(&workspace, "branch-1");
        assert_eq!(people.len(), 1);
        assert_eq!(people[0].title, "Person p-1");
        assert!(branch_people(&workspace, "missing").is_empty());
        assert_eq!(branch_record_section("policies"), Some("policies"));
        assert_eq!(branch_record_section("directory"), Some("directory"));
        assert_eq!(branch_record_section("delivery"), Some("operations"));
        assert_eq!(branch_record_section(""), None);
        assert_eq!(branch_record_section("overview"), None);
        assert_eq!(branch_record_section("history"), None);
        assert_eq!(branch_record_section("Policies"), None);
        assert_eq!(branch_record_section(" policies"), None);
        assert_eq!(branch_record_section("delivery "), None);
        let allowed = Access {
            iam_read: true,
            ..Access::none()
        };
        assert_eq!(branch_directory_note(&allowed, "directory"), None);
        let note = branch_directory_note(&Access::none(), "directory").expect("iam.read required");
        assert!(note.contains("iam.read"), "{note}");
        assert_eq!(branch_directory_note(&Access::none(), "policies"), None);
        assert_eq!(branch_directory_note(&Access::none(), "operations"), None);
        assert_eq!(directory_people_note(&allowed), None);
        assert!(
            directory_people_note(&Access::none())
                .expect("iam.read required")
                .contains("iam.read")
        );
        let source = include_str!("screens.rs");
        let section = &source[source.find("pub fn BranchRecordSection(").unwrap()
            ..source.find("pub fn BranchRecord(").unwrap()];
        assert!(section.contains("branch_record_section(&section)"));
        let denied = section.find("not_found_page(\"Branch not found\"").unwrap();
        let delegated = section.find("branch_record_with_section(port, holding_slug, id, mapped.to_owned())").unwrap();
        assert!(denied < delegated);
        let body = &source[source.find("fn branch_record_body(").unwrap()
            ..source.find("pub fn UsageGroupRecord(").unwrap()];
        assert!(body.contains("p.get_technology_organization().await"));
        assert!(body.contains("p.access().await"));
        assert!(body.contains("branch_directory_note(access, &section)"));
        assert!(body.contains("branch_view(workspace, access, row)"));
        assert!(body.contains("fail_block(error, retry)"));
        let view = &source[source.find("fn branch_view(").unwrap()
            ..source.find("fn level_view(").unwrap()];
        assert!(view.contains("directory_people_note(access)"));
        assert!(body.contains("not_found(\"Branch\")"));
        let technology = &source[source.find("pub fn TechnologySection(").unwrap()
            ..source.find("pub fn DirectoryObjectsSection(").unwrap()];
        assert_eq!(
            technology.matches("BranchRecordSection(port, holding_slug, id, \"policies\".to_owned())").count(),
            1
        );
        let admin = &source[source.find("pub fn AdminSection(").unwrap()
            ..source.find("pub fn AdminEntry(").unwrap()];
        assert_eq!(
            admin.matches("BranchRecordSection(port, holding_slug, id, \"policies\".to_owned())").count(),
            1
        );
    }

    #[test]
    fn level_record_selects_exact_level_and_maps_explorer_sections() {
        let person = |person_id: &str, level_id: Option<&str>| crate::port::TechnologyOrganizationPerson {
            person_id: person_id.into(),
            user_id: None,
            legal_name: format!("Person {person_id}"),
            email: None,
            engagement_id: format!("eng-{person_id}"),
            engagement_version: 1,
            person_version: 1,
            company_id: "co1".into(),
            branch_id: None,
            department_id: None,
            position_id: None,
            manager_person_id: None,
            level_id: level_id.map(ToOwned::to_owned),
            level_number: None,
            level_name: None,
            status: "active".into(),
            person_status: "active".into(),
            start_date: "2026-01-05".into(),
            end_date: None,
            job_title: "Clerk".into(),
            issues: Vec::new(),
        };
        let workspace = TechnologyOrganizationWorkspace {
            company_id: "co1".into(),
            actor_id: "actor-1".into(),
            can_manage: false,
            can_move_people: false,
            people: vec![
                person("p-1", Some("lvl-1")),
                person("p-2", Some("lvl-2")),
                person("p-3", None),
            ],
            positions: Vec::new(),
            nodes: Vec::new(),
            levels: vec![crate::port::TechnologyOrganizationLevel {
                id: "lvl-1".into(),
                name: "Senior".into(),
                level_number: 5,
            }],
        };
        let row = organization_level(&workspace, "lvl-1").expect("level");
        assert_eq!(row.name, "Senior");
        assert_eq!(row.level_number, 5);
        assert_eq!(organization_level(&workspace, "lvl-1 "), None);
        assert_eq!(organization_level(&workspace, "missing"), None);
        let people = level_people(&workspace, "lvl-1");
        assert_eq!(people.len(), 1);
        assert_eq!(people[0].title, "Person p-1");
        assert!(level_people(&workspace, "missing").is_empty());
        assert_eq!(level_record_section("policies"), Some("policies"));
        assert_eq!(level_record_section("directory"), Some("directory"));
        assert_eq!(level_record_section("delivery"), Some("operations"));
        assert_eq!(level_record_section(""), None);
        assert_eq!(level_record_section("overview"), None);
        assert_eq!(level_record_section("Policies"), None);
        assert_eq!(level_record_section("delivery "), None);
        let allowed = Access {
            iam_read: true,
            ..Access::none()
        };
        assert_eq!(level_directory_note(&allowed, "directory"), None);
        let note = level_directory_note(&Access::none(), "directory").expect("iam.read required");
        assert!(note.contains("iam.read"), "{note}");
        assert_eq!(level_directory_note(&Access::none(), "policies"), None);
        assert_eq!(level_directory_note(&Access::none(), "operations"), None);
        assert_eq!(directory_people_note(&allowed), None);
        assert!(
            directory_people_note(&Access::none())
                .expect("iam.read required")
                .contains("iam.read")
        );
        let source = include_str!("screens.rs");
        let section = &source[source.find("pub fn LevelRecordSection(").unwrap()
            ..source.find("pub fn LevelRecord(").unwrap()];
        assert!(section.contains("level_record_section(&section)"));
        let denied = section.find("not_found_page(\"Level not found\"").unwrap();
        let delegated = section.find("level_record_with_section(port, holding_slug, id, mapped.to_owned())").unwrap();
        assert!(denied < delegated);
        let body = &source[source.find("fn level_record_body(").unwrap()
            ..source.find("pub fn CompanyRecordSection(").unwrap()];
        assert!(body.contains("p.get_technology_organization().await"));
        assert!(body.contains("p.access().await"));
        assert!(body.contains("level_directory_note(access, &section)"));
        assert!(body.contains("level_view(workspace, access, row)"));
        assert!(body.contains("organization_level(workspace, &id)"));
        let view = &source[source.find("fn level_view(").unwrap()
            ..source.find("fn person_view(").unwrap()];
        assert!(view.contains("directory_people_note(access)"));
        assert!(body.contains("fail_block(error, retry)"));
        assert!(body.contains("not_found(\"Level\")"));
        let technology = &source[source.find("pub fn TechnologySection(").unwrap()
            ..source.find("pub fn DirectoryObjectsSection(").unwrap()];
        assert_eq!(
            technology.matches("LevelRecordSection(port, holding_slug, id, \"policies\".to_owned())").count(),
            1
        );
        let admin = &source[source.find("pub fn AdminSection(").unwrap()
            ..source.find("pub fn AdminEntry(").unwrap()];
        assert_eq!(
            admin.matches("LevelRecordSection(port, holding_slug, id, \"policies\".to_owned())").count(),
            1
        );
    }

    #[test]
    fn company_record_binds_scoped_company_and_maps_delivery_to_operations() {
        let node = |id: &str, kind: &str, name: &str| crate::port::TechnologyOrganizationNode {
            id: id.into(),
            kind: kind.into(),
            slug: id.into(),
            display_name: name.into(),
            branch_id: None,
            status: "active".into(),
            hierarchy_revision: 1,
        };
        let workspace = TechnologyOrganizationWorkspace {
            company_id: "co1".into(),
            actor_id: "actor-1".into(),
            can_manage: false,
            can_move_people: false,
            people: Vec::new(),
            positions: Vec::new(),
            nodes: vec![
                node("co1", "company", "Acme Co"),
                node("branch-1", "branch", "Bangkok"),
            ],
            levels: Vec::new(),
        };
        let read = Access {
            iam_read: true,
            ..Access::none()
        };
        let got = company_record(&workspace, &read, "co1", None).expect("default section");
        assert_eq!(got.display_name, "Acme Co");
        assert_eq!(got.section, CompanySection::Policies);
        let got = company_record(&workspace, &read, "co1", Some("delivery")).expect("delivery");
        assert_eq!(got.section.screen_section(), "operations");
        assert_eq!(branch_record_section("delivery"), Some("operations"));
        assert_eq!(CompanySection::parse("delivery"), Some(CompanySection::Delivery));
        assert_eq!(CompanySection::parse("unknown"), None);
        assert_eq!(
            company_record(&workspace, &Access::none(), "co1", Some("directory"))
                .expect_err("directory without iam.read must fail"),
            AdminError::Forbidden
        );
        assert_eq!(
            company_record(&workspace, &read, "co2", None).expect_err("foreign must fail"),
            AdminError::NotFound
        );
        assert_eq!(
            company_record(&workspace, &read, "branch-1", None).expect_err("branch must fail"),
            AdminError::NotFound
        );
        let source = include_str!("screens.rs");
        let section = &source[source.find("pub fn CompanyRecordSection(").unwrap()
            ..source.find("pub fn CompanyRecord(").unwrap()];
        assert!(section.contains("CompanySection::parse(&section)"));
        let denied = section.find("not_found_page(\"Company not found\"").unwrap();
        let delegated = section
            .find("company_record_with_section(port, holding_slug, id, section)")
            .unwrap();
        assert!(denied < delegated);
        let body = &source[source.find("fn company_record_body(").unwrap()
            ..source.find("pub fn UsageGroupRecord(").unwrap()];
        assert!(body.contains("p.get_technology_organization().await"));
        assert!(body.contains("p.access().await"));
        assert!(body.contains("company_record(workspace, access, &id, Some(&section))"));
        assert!(body.contains("fail_block(error, retry)"));
        assert!(body.contains("not_found(\"Company\")"));
        let technology = &source[source.find("pub fn TechnologySection(").unwrap()
            ..source.find("pub fn DirectoryObjectsSection(").unwrap()];
        assert_eq!(
            technology
                .matches("CompanyRecordSection(port, holding_slug, id, \"policies\".to_owned())")
                .count(),
            1
        );
        let admin = &source[source.find("pub fn AdminSection(").unwrap()
            ..source.find("pub fn AdminEntry(").unwrap()];
        assert_eq!(
            admin
                .matches("CompanyRecordSection(port, holding_slug, id, \"policies\".to_owned())")
                .count(),
            1
        );
    }

    #[test]
    fn organization_workspace_binds_company_index_and_gates_directory() {
        let mut workspace = TechnologyOrganizationWorkspace {
            company_id: "co1".into(),
            actor_id: "actor-1".into(),
            can_manage: false,
            can_move_people: false,
            people: vec![crate::port::TechnologyOrganizationPerson {
                person_id: "p1".into(),
                user_id: None,
                legal_name: "Person One".into(),
                email: None,
                engagement_id: "e1".into(),
                engagement_version: 1,
                person_version: 1,
                company_id: "co1".into(),
                branch_id: None,
                department_id: None,
                position_id: Some("pos1".into()),
                manager_person_id: None,
                level_id: Some("lv1".into()),
                level_number: Some(2),
                level_name: Some("Level Two".into()),
                status: "active".into(),
                person_status: "active".into(),
                start_date: "2026-01-01".into(),
                end_date: None,
                job_title: "Engineer".into(),
                issues: Vec::new(),
            }],
            positions: vec![crate::port::TechnologyOrganizationPosition {
                id: "pos1".into(),
                company_id: "co1".into(),
                branch_id: None,
                department_id: None,
                title: "Engineer".into(),
                level_id: "lv1".into(),
                level_number: 2,
                reports_to_position_id: None,
                requirements: None,
                is_ceo: false,
                roster_required: false,
                active: true,
                version: 1,
            }],
            nodes: vec![crate::port::TechnologyOrganizationNode {
                id: "co1".into(),
                kind: "company".into(),
                slug: "acme".into(),
                display_name: "Acme".into(),
                branch_id: None,
                status: "active".into(),
                hierarchy_revision: 1,
            }],
            levels: vec![crate::port::TechnologyOrganizationLevel {
                id: "lv1".into(),
                name: "Level Two".into(),
                level_number: 2,
            }],
        };
        let read = Access {
            iam_read: true,
            ..Access::none()
        };
        let index = organization_index_record(&workspace, &read, &workspace.company_id)
            .expect("bound company index");
        assert_eq!(index.company_id, "co1");
        assert!(index.can_read_directory);
        assert_eq!(index.engagement_ids, vec!["e1".to_owned()]);
        assert_eq!(index.position_ids, vec!["pos1".to_owned()]);
        assert_eq!(index.node_ids, vec!["co1".to_owned()]);
        assert_eq!(index.level_ids, vec!["lv1".to_owned()]);
        assert_eq!(
            organization_index_record(&workspace, &read, "co2"),
            Err(AdminError::NotFound)
        );
        assert_eq!(
            organization_index_record(&workspace, &read, ""),
            Err(AdminError::NotFound)
        );
        let branched = Access {
            iam_read: true,
            scope_kind: Some("branch".into()),
            ..Access::none()
        };
        let scoped = organization_index_record(&workspace, &branched, "co1")
            .expect("branch scoped index");
        assert!(!scoped.can_read_directory);
        assert!(organization_directory_note(false).is_some());
        assert_eq!(organization_directory_note(true), None);
        workspace.people[0].company_id = "co2".into();
        assert!(organization_index_record(&workspace, &read, "co1").is_err());
        workspace.people[0].company_id = "co1".into();
        let units = organization_unit_rows(&workspace);
        assert_eq!(units.len(), 1);
        assert_eq!(units[0].title, "Acme");
        let positions = organization_position_rows(&workspace);
        assert_eq!(positions.len(), 1);
        assert_eq!(positions[0].title, "Engineer");
        assert_eq!(positions[0].amount, "Active");
        let levels = organization_level_rows(&workspace);
        assert_eq!(levels.len(), 1);
        assert_eq!(levels[0].sub, "2");
        let people = organization_people_rows(&workspace);
        assert_eq!(people.len(), 1);
        assert_eq!(people[0].title, "Person One");
        let source = include_str!("screens.rs");
        let body = &source[source.find("fn organization_workspace_body(").unwrap()
            ..source.find("pub fn UsageGroupRecord(").unwrap()];
        assert!(body.contains("p.get_technology_organization().await"));
        assert!(body.contains("p.access().await"));
        assert!(body.contains("organization_index_record(workspace, access, &workspace.company_id)"));
        assert!(body.contains("organization_index_view(workspace, &index)"));
        assert!(body.contains("fail_block(error, retry)"));
        let view = &source[source.find("fn organization_index_view(").unwrap()
            ..source.find("pub fn OrganizationWorkspaceScreen(").unwrap()];
        assert!(view.contains("organization_directory_note(index.can_read_directory)"));
        assert!(view.contains("organization_people_rows(workspace)"));
    }

    #[test]
    fn person_record_selects_exact_person_and_rejects_multi_engagement() {
        let person = |engagement_id: &str| crate::port::TechnologyOrganizationPerson {
            person_id: "p-1".into(),
            user_id: None,
            legal_name: "Person p-1".into(),
            email: None,
            engagement_id: engagement_id.into(),
            engagement_version: 1,
            person_version: 1,
            company_id: "co1".into(),
            branch_id: None,
            department_id: None,
            position_id: None,
            manager_person_id: None,
            level_id: None,
            level_number: None,
            level_name: None,
            status: "active".into(),
            person_status: "active".into(),
            start_date: "2026-01-05".into(),
            end_date: None,
            job_title: "Clerk".into(),
            issues: Vec::new(),
        };
        let mut workspace = TechnologyOrganizationWorkspace {
            company_id: "co1".into(),
            actor_id: "actor-1".into(),
            can_manage: false,
            can_move_people: false,
            people: vec![person("eng-1")],
            positions: Vec::new(),
            nodes: Vec::new(),
            levels: Vec::new(),
        };
        let row = organization_person(&workspace, "p-1")
            .expect("single engagement")
            .expect("person");
        assert_eq!(row.engagement_id, "eng-1");
        assert_eq!(organization_person(&workspace, "p-1 "), Ok(None));
        assert_eq!(organization_person(&workspace, "missing"), Ok(None));
        workspace.people.push(person("eng-2"));
        assert_eq!(
            organization_person(&workspace, "p-1"),
            Err(AdminError::Unavailable(
                "multiple engagements for person".into()
            ))
        );
        assert_eq!(person_record_section("policies"), Some("policies"));
        assert_eq!(person_record_section("directory"), Some("directory"));
        assert_eq!(person_record_section("delivery"), Some("operations"));
        assert_eq!(person_record_section("operations"), None);
        assert_eq!(person_record_section(""), None);
        assert_eq!(person_record_section("overview"), None);
        assert_eq!(person_record_section("Policies"), None);
        assert_eq!(person_record_section("delivery "), None);
        let allowed = Access {
            iam_read: true,
            ..Access::none()
        };
        assert_eq!(person_directory_note(&allowed, "directory"), None);
        let note = person_directory_note(&Access::none(), "directory").expect("iam.read required");
        assert!(note.contains("iam.read"), "{note}");
        assert_eq!(person_directory_note(&Access::none(), "policies"), None);
        assert_eq!(person_directory_note(&Access::none(), "operations"), None);
        let source = include_str!("screens.rs");
        let section = &source[source.find("pub fn PersonRecordSection(").unwrap()
            ..source.find("pub fn PersonRecord(").unwrap()];
        assert!(section.contains("person_record_section(&section)"));
        let denied = section.find("not_found_page(\"Person not found\"").unwrap();
        let delegated = section
            .find("person_record_with_section(port, holding_slug, id, mapped.to_owned())")
            .unwrap();
        assert!(denied < delegated);
        let technology = &source[source.find("pub fn TechnologySection(").unwrap()
            ..source.find("pub fn DirectoryObjectsSection(").unwrap()];
        assert_eq!(technology.matches("RecordKind::Person => PersonRecord").count(), 1);
        let admin = &source[source.find("pub fn AdminSection(").unwrap()
            ..source.find("pub fn AdminEntry(").unwrap()];
        assert_eq!(admin.matches("RecordKind::Person => PersonRecord").count(), 1);
        let body = &source[source.find("fn person_record_body(").unwrap()
            ..source.find("pub fn UsageGroupRecord(").unwrap()];
        assert!(body.contains("p.get_technology_organization().await"));
        assert!(body.contains("p.access().await"));
        assert!(body.contains("person_directory_note(access, &section)"));
        assert!(body.contains("fail_block(error, retry)"));
        assert!(body.contains("fail_block(&error, retry)"));
        assert!(body.contains("not_found(\"Person\")"));
    }

    fn readiness_workspace(user_id: &str, permissions: &[&str]) -> ReadinessWorkspace {
        ReadinessWorkspace {
            state: "pending".into(),
            inputs: crate::port::ReadinessInputs {
                scope_version: "legal-th-operations-v1".into(),
                software_version: "rel-1".into(),
                configuration_revision: 3,
                setup_version: 2,
                setup_accepted: true,
                establishment_count: 1,
                currency_compatible: true,
            },
            release: Some(ReadinessRelease {
                id: "rel-1".into(),
                version: 2,
                requested_by: "requester-1".into(),
                reason: "Submit legal release for review".into(),
                scope_version: "legal-th-operations-v1".into(),
                software_version: "rel-1".into(),
                configuration_revision: 3,
                setup_version: 2,
                evidence_sha256: "a".repeat(64),
                evidence: Vec::new(),
                revoked_at: None,
                created_at: 1730000000000,
            }),
            gates: vec![ReadinessGate {
                id: "legal_workflows".into(),
                label: "Legal workflows".into(),
                owner: "Legal".into(),
                permission: "legal.manage".into(),
                state: "pending".into(),
                reviewer_id: None,
                reason: None,
                reviewed_at: None,
            }],
            blockers: Vec::new(),
            can_submit: permissions.contains(&"organization.manage"),
            permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
            current_user_id: Some(user_id.to_owned()),
        }
    }

    #[test]
    fn readiness_notes_match_server_authorization() {
        assert_eq!(readiness_submit_note(true), None);
        let denied = readiness_submit_note(false).expect("submit note");
        assert!(denied.contains("organization.manage"), "{denied}");
        let workspace = readiness_workspace("reviewer-1", &["legal.manage"]);
        let gate = &workspace.gates[0];
        assert_eq!(readiness_review_note(&workspace, gate), None);
        let lacking = readiness_workspace("reviewer-1", &["organization.manage"]);
        let note = readiness_review_note(&lacking, &lacking.gates[0]).expect("permission note");
        assert!(note.contains("legal.manage"), "{note}");
        let own = readiness_workspace("requester-1", &["legal.manage"]);
        let note = readiness_review_note(&own, &own.gates[0]).expect("independent note");
        assert!(note.contains("independent"), "{note}");
        assert!(readiness_revoke_note(false, None).is_some());
        let no_release = readiness_workspace("reviewer-1", &["organization.manage"]);
        let mut no_release = no_release;
        no_release.release = None;
        assert!(readiness_revoke_note(true, no_release.release.as_ref()).is_some());
        assert_eq!(readiness_revoke_note(true, workspace.release.as_ref()), None);
    }

    #[test]
    fn readiness_files_text_parses_reference_and_sha_lines() {
        let sha = "b".repeat(64);
        let parsed = readiness_files_text(&format!("evidence/runbook.pdf|{sha}\n")).expect("files");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].reference, "evidence/runbook.pdf");
        assert_eq!(parsed[0].sha256, sha);
        assert!(readiness_files_text("").is_none());
        assert!(readiness_files_text("missing-separator").is_none());
        assert!(readiness_files_text(&format!("ref|{}", "B".repeat(64))).is_none());
        assert_eq!(readiness_files_render(&parsed), format!("evidence/runbook.pdf|{sha}"));
    }

    #[test]
    fn readiness_drafts_validate_like_the_server() {
        let sha = "c".repeat(64);
        let mut summaries = BTreeMap::new();
        let mut files = BTreeMap::new();
        for (id, _) in ReadinessScope::Legal.criteria() {
            summaries.insert((*id).to_owned(), "Reviewed evidence for this criterion".to_owned());
            files.insert((*id).to_owned(), format!("files/{id}.pdf|{sha}"));
        }
        let draft = readiness_submit_draft(
            "legal-th-operations-v1",
            "rel-1",
            "3",
            "2",
            "Submit legal release for review",
            &summaries,
            &files,
        )
        .expect("submit draft");
        assert_eq!(draft.scope, ReadinessScope::Legal);
        assert_eq!(draft.evidence.len(), ReadinessScope::Legal.criteria().len());
        assert!(readiness_submit_ready(
            "legal-th-operations-v1",
            "rel-1",
            "3",
            "2",
            "Submit legal release for review",
            &summaries,
            &files,
        ));
        assert!(!readiness_submit_ready(
            "legal-th-operations-v1",
            "rel-1",
            "3",
            "0",
            "Submit legal release for review",
            &summaries,
            &files,
        ));
        summaries.insert("legal_ai".to_owned(), "no".to_owned());
        assert!(readiness_submit_draft(
            "legal-th-operations-v1",
            "rel-1",
            "3",
            "2",
            "Submit legal release for review",
            &summaries,
            &files,
        )
        .is_none());
        let review = readiness_review_draft(2, "legal_ai", "passed", "Independently reviewed and passed")
            .expect("review draft");
        assert_eq!(review.state, ReadinessReviewState::Passed);
        assert!(readiness_review_draft(2, "legal_ai", "sideways", "Independently reviewed and passed").is_none());
        assert!(readiness_review_draft(0, "legal_ai", "passed", "Independently reviewed and passed").is_none());
        assert!(readiness_revoke_draft(2, "Release withdrawn after change").is_some());
        assert!(!readiness_revoke_ready(2, "no"));
    }

    #[test]
    fn readiness_keys_are_deterministic_and_distinct() {
        let workspace = readiness_workspace("reviewer-1", &["legal.manage"]);
        let release = workspace.release.as_ref().expect("release");
        let review = readiness_review_draft(2, "legal_workflows", "passed", "Independently reviewed")
            .expect("review");
        assert_eq!(
            readiness_review_key(&release.id, &review),
            readiness_review_key(&release.id, &review)
        );
        let revoke = readiness_revoke_draft(2, "Release withdrawn after change").expect("revoke");
        assert_ne!(
            readiness_review_key(&release.id, &review),
            readiness_revoke_key(&release.id, &revoke)
        );
        let row = readiness_gate_row(&workspace.gates[0]);
        assert_eq!(row.id, "legal_workflows");
        assert_eq!(row.amount, "pending");
        assert!(row.sub.contains("legal.manage"), "{}", row.sub);
    }

    fn ops_slot() -> PlatformSlot {
        PlatformSlot {
            id: "h004".into(),
            write_binding: "H004_DB".into(),
            read_binding: "H004_READ_DB".into(),
            files_binding: "H004_FILES".into(),
            beta: false,
            internal: false,
        }
    }

    fn ops_holding() -> PlatformHoldingOp {
        PlatformHoldingOp {
            id: "h004".into(),
            slug: "northstar".into(),
            display_name: "Northstar".into(),
            status: "attention".into(),
            pending_events: 2,
            dead_letter_events: 1,
            claimed_events: 0,
            oldest_pending_at: Some(5),
            job_heartbeat_at: None,
            error: None,
            dead_letters: vec![PlatformDeadLetterRow {
                id: "evt-1".into(),
                event_type: "job.retry".into(),
                aggregate_id: "agg-1".into(),
                aggregate_version: 3,
                attempts: 4,
                last_error: Some("boom".into()),
            }],
            migration_track: MIGRATION_TRACK.to_owned(),
            migration_applied: 7,
            migration_pending: vec!["0007_x".into()],
            migration_latest: Some("0006_y".into()),
            migration_error: None,
        }
    }

    #[test]
    fn ops_notes_match_platform_roles() {
        for role in ["platform_admin", "platform_auditor"] {
            assert_eq!(ops_read_note(role), None, "{role}");
        }
        for role in ["platform_owner", "holding_owner", "admin", "viewer", ""] {
            let note = ops_read_note(role).expect("read note");
            assert!(note.contains("platform_admin"), "{note}");
        }
        assert_eq!(ops_manage_note("platform_admin"), None);
        let note = ops_manage_note("platform_auditor").expect("manage note");
        assert!(note.contains("platform_admin"), "{note}");
        assert!(ops_manage_note("").is_some());
    }

    #[test]
    fn ops_drafts_validate_like_the_server() {
        let slots = vec![ops_slot()];
        let draft = ops_provision_draft(
            &slots,
            " h004 ",
            "northstar",
            " Northstar ",
            "Reviewed onboarding and verified resource health.",
        )
        .expect("provision draft");
        assert_eq!(draft.holding_id, "h004");
        assert_eq!(draft.display_name, "Northstar");
        assert_eq!(draft.write_binding, "H004_DB");
        assert!(ops_provision_ready(
            &slots,
            "h004",
            "northstar",
            "Northstar",
            "Reviewed onboarding and verified resource health."
        ));
        assert!(!ops_provision_ready(
            &slots,
            "h999",
            "northstar",
            "Northstar",
            "Reviewed onboarding and verified resource health."
        ));
        assert!(!ops_provision_ready(
            &slots,
            "h004",
            "Northstar",
            "Northstar",
            "Reviewed onboarding and verified resource health."
        ));
        assert!(!ops_provision_ready(
            &slots,
            "h004",
            "northstar",
            "N",
            "Reviewed onboarding and verified resource health."
        ));
        assert!(!ops_provision_ready(&slots, "h004", "northstar", "Northstar", "too short"));
        let holdings = vec![ops_holding()];
        let recover =
            ops_recover_draft(&holdings, "h004", "evt-1", "Retry after fixing the worker")
                .expect("recover draft");
        assert_eq!(recover.expected_attempts, 4);
        assert_eq!(recover.expected_last_error.as_deref(), Some("boom"));
        assert!(!ops_recover_ready(&holdings, "h004", "evt-1", "no"));
        assert!(ops_migration_ready(&holdings, "h004", "Apply reviewed write migrations"));
        assert!(!ops_migration_ready(&holdings, "h999", "Apply reviewed write migrations"));
        assert!(!ops_migration_ready(&holdings, "h004", "no"));
    }

    #[test]
    fn ops_migration_denies_unavailable_holding_and_failed_receipt_line() {
        let reason = "Apply reviewed write migrations";
        let mut down = ops_holding();
        down.id = "h005".into();
        down.status = "unavailable".into();
        let holdings = vec![down.clone(), ops_holding()];
        assert!(ops_migration_draft(&[down], "h005", reason).is_none());
        assert!(!ops_migration_ready(&holdings, "h005", reason));
        assert!(ops_migration_draft(&holdings, "h004", reason)
            .is_some_and(|draft| draft.holding_id == "h004"));
        for status in ["running", "failed"] {
            let line = ops_migration_line(&RunMigrationResult {
                run_id: "run-1".into(),
                holding_id: "h004".into(),
                track: MIGRATION_TRACK.to_owned(),
                status: status.into(),
                applied_before: 7,
                applied_after: 8,
                pending: Vec::new(),
                finished_at: 9,
            });
            assert!(line.contains("did not succeed"), "{status}: {line}");
            assert!(line.contains(status), "{status}: {line}");
            assert!(!line.contains("applied before"), "{status}: {line}");
        }
    }

    #[test]
    fn ops_migration_state_binds_receipt_pending_and_latest_for_authorized_readers() {
        let line = ops_migration_state_line(&ops_holding());
        assert!(line.contains("Northstar"), "{line}");
        assert!(line.contains(MIGRATION_TRACK), "{line}");
        assert!(line.contains("7 applied"), "{line}");
        assert!(line.contains("latest 0006_y"), "{line}");
        assert!(line.contains("1 pending: 0007_x"), "{line}");
        let mut down = ops_holding();
        down.migration_error = Some("Migration receipts are unavailable for this Holding.".into());
        let line = ops_migration_state_line(&down);
        assert!(line.contains("migration receipt unavailable"), "{line}");
        assert!(line.contains("Migration receipts are unavailable"), "{line}");
        assert!(!line.contains("applied"), "{line}");
        let receipt = ops_migration_line(&RunMigrationResult {
            run_id: "run-1".into(),
            holding_id: "h004".into(),
            track: MIGRATION_TRACK.to_owned(),
            status: "succeeded".into(),
            applied_before: 7,
            applied_after: 8,
            pending: vec!["0007_x".into(), "0008_z".into()],
            finished_at: 9,
        });
        assert!(receipt.contains("8 after"), "{receipt}");
        assert!(receipt.contains("2 pending: 0007_x, 0008_z"), "{receipt}");
        for role in ["platform_admin", "platform_auditor"] {
            assert_eq!(ops_read_note(role), None, "{role}");
        }
        assert!(!ops_migration_can_run(
            "platform_auditor",
            &[ops_holding()],
            "h004",
            "Apply reviewed write migrations"
        ));
        assert!(ops_migration_can_run(
            "platform_admin",
            &[ops_holding()],
            "h004",
            "Apply reviewed write migrations"
        ));
    }

    #[test]
    fn ops_migration_recovery_holds_original_key_after_lost_response() {
        let draft = ops_migration_draft(&[ops_holding()], "h004", "Apply reviewed migrations")
            .expect("migration draft");
        let key = ops_migration_key(&draft);
        assert!(migration_should_hold(&AdminError::Unavailable(
            "transport".into()
        )));
        assert!(migration_should_hold(&AdminError::Conflict(
            "MIGRATION_IN_PROGRESS".into()
        )));
        assert!(!migration_should_hold(&AdminError::Invalid(
            "bad request".into()
        )));
        assert!(!migration_should_hold(&AdminError::NotFound));
        let line = ops_migration_recovery_line(&draft, &key);
        assert!(line.contains("h004"), "{line}");
        assert!(line.contains(&key), "{line}");
        assert!(line.contains("durable receipt"), "{line}");
        let edited =
            ops_migration_draft(&[ops_holding()], "h004", "Apply reviewed migrations again")
                .expect("edited draft");
        assert_ne!(ops_migration_key(&edited), key);
        let other_holding =
            ops_migration_draft(&[ops_holding()], "h004", "Apply reviewed migrations")
                .expect("other draft");
        assert_eq!(other_holding.holding_id, draft.holding_id);
        assert_eq!(ops_migration_key(&other_holding), key);
    }

    #[test]
    fn ops_migration_can_run_denies_auditor_and_unavailable_holding() {
        let reason = "Apply reviewed write migrations";
        let holdings = vec![ops_holding()];
        assert!(ops_migration_can_run(
            "platform_admin",
            &holdings,
            "h004",
            reason
        ));
        for role in ["platform_auditor", "platform_owner", "holding_owner", "", "admin"] {
            assert!(
                !ops_migration_can_run(role, &holdings, "h004", reason),
                "{role}"
            );
        }
        let mut down = ops_holding();
        down.id = "h005".into();
        down.status = "unavailable".into();
        assert!(!ops_migration_can_run(
            "platform_admin",
            &[down],
            "h005",
            reason
        ));
        assert!(!ops_migration_can_run(
            "platform_admin",
            &holdings,
            "h004",
            "no"
        ));
    }

    #[test]
    fn ops_keys_are_deterministic_and_distinct() {
        let slots = vec![ops_slot()];
        let provision = ops_provision_draft(
            &slots,
            "h004",
            "northstar",
            "Northstar",
            "Reviewed onboarding and verified resource health.",
        )
        .expect("provision draft");
        assert_eq!(ops_provision_key(&provision), ops_provision_key(&provision));
        let recover =
            ops_recover_draft(&[ops_holding()], "h004", "evt-1", "Retry after fixing the worker")
                .expect("recover draft");
        assert_eq!(ops_recover_key(&recover), ops_recover_key(&recover));
        assert_ne!(ops_provision_key(&provision), ops_recover_key(&recover));
        let migration = ops_migration_draft(&[ops_holding()], "h004", "Apply reviewed migrations")
            .expect("migration draft");
        assert_ne!(ops_recover_key(&recover), ops_migration_key(&migration));
    }

    #[test]
    fn ops_recover_derives_from_live_row_and_denies_stale() {
        let reason = "Retry after fixing the worker";
        let base = ops_recover_draft(&[ops_holding()], "h004", "evt-1", reason)
            .expect("base recover draft");
        let mut fresh = ops_holding();
        fresh.dead_letters[0].attempts = 7;
        fresh.dead_letters[0].last_error = Some("changed".into());
        let derived = ops_recover_draft(&[fresh], " h004 ", " evt-1 ", reason)
            .expect("live row recover draft");
        assert_eq!(derived.holding_id, "h004");
        assert_eq!(derived.event_id, "evt-1");
        assert_eq!(derived.expected_attempts, 7);
        assert_eq!(derived.expected_last_error.as_deref(), Some("changed"));
        assert_eq!(derived.reason, reason);
        assert_ne!(ops_recover_key(&base), ops_recover_key(&derived));
        let holdings = vec![ops_holding()];
        assert!(ops_recover_draft(&holdings, "h004", "evt-gone", reason).is_none());
        assert!(ops_recover_draft(&holdings, "h999", "evt-1", reason).is_none());
        assert!(ops_recover_draft(&holdings, "", "evt-1", reason).is_none());
        assert!(!ops_recover_ready(&holdings, "h004", "", reason));
        let mut blank = ops_holding();
        blank.dead_letters[0].last_error = Some(" ".into());
        assert_eq!(
            ops_recover_draft(&[blank], "h004", "evt-1", reason)
                .expect("blank error draft")
                .expected_last_error,
            None
        );
        let mut invalid = ops_holding();
        invalid.dead_letters[0].attempts = 0;
        assert!(ops_recover_draft(&[invalid], "h004", "evt-1", reason).is_none());
    }

    #[test]
    fn ops_rows_and_lines_render_from_port_rows() {
        let slot = ops_slot();
        let slot_row = ops_slot_row(&slot);
        assert_eq!(slot_row.id, "h004");
        assert!(slot_row.sub.contains("H004_DB"), "{}", slot_row.sub);
        let holding = ops_holding();
        let holding_row = ops_holding_row(&holding);
        assert_eq!(holding_row.title, "Northstar");
        assert_eq!(holding_row.amount, "2 pending");
        let dead = ops_dead_row(&holding.dead_letters[0]);
        assert_eq!(dead.title, "job.retry");
        assert_eq!(dead.amount, "4 attempts");
        let provision = PlatformProvisionRow {
            id: "prov-1".into(),
            holding_id: "h004".into(),
            slug: "northstar".into(),
            display_name: "Northstar".into(),
            status: "active".into(),
            version: 2,
            error: None,
        };
        let row = ops_provision_row(&provision);
        assert_eq!(row.amount, "v2");
        assert!(row.sub.contains("active"), "{}", row.sub);
        let line = ops_provision_line(&ProvisionHoldingResult {
            id: "prov-1".into(),
            holding_id: "h004".into(),
            slug: "northstar".into(),
            display_name: "Northstar".into(),
            status: "active".into(),
            version: 2,
            activated_at: 9,
        });
        assert!(line.contains("Northstar") && line.contains("active"), "{line}");
        let line = ops_recover_line(&RecoverDeadLetterResult {
            event_id: "evt-1".into(),
            holding_id: "h004".into(),
            status: "queued".into(),
            previous_attempts: 4,
            previous_error: Some("boom".into()),
            recovered_at: 9,
        });
        assert!(line.contains("evt-1") && line.contains("4 attempts"), "{line}");
        let line = ops_migration_line(&RunMigrationResult {
            run_id: "run-1".into(),
            holding_id: "h004".into(),
            track: MIGRATION_TRACK.to_owned(),
            status: "succeeded".into(),
            applied_before: 7,
            applied_after: 8,
            pending: Vec::new(),
            finished_at: 9,
        });
        assert!(line.contains("run-1") && line.contains("8 after"), "{line}");
        let workspace = OperationsWorkspace {
            actor_role: "platform_admin".into(),
            generated_at: 1,
            control_health: vec![ControlHealthRow {
                service: "jobs".into(),
                heartbeat_at: 9,
                details: "workers running".into(),
            }],
            provision_rows: vec![provision],
            slots: vec![ops_slot()],
            holdings: vec![ops_holding()],
            total_holdings: 1,
            total_pending: 2,
            total_dead: 1,
            total_claimed: 0,
        };
        let control_row = ops_control_row(&workspace.control_health[0]);
        assert_eq!(control_row.title, "jobs");
        assert_eq!(control_row.amount, "heartbeat 9");
        assert!(control_row.sub.contains("workers running"), "{}", control_row.sub);
        let infra = ops_holding_infrastructure_line(&holding);
        assert!(infra.contains("Northstar"), "{infra}");
        assert!(infra.contains("oldest pending 5"), "{infra}");
        assert!(infra.contains("none recorded"), "{infra}");
        let mut heartbeated = holding.clone();
        heartbeated.oldest_pending_at = None;
        heartbeated.job_heartbeat_at = Some(11);
        let infra = ops_holding_infrastructure_line(&heartbeated);
        assert!(infra.contains("jobs heartbeat 11"), "{infra}");
        assert_eq!(ops_control_rows(&workspace).len(), 1);
        assert_eq!(ops_provision_rows(&workspace).len(), 1);
        assert_eq!(ops_slot_rows(&workspace).len(), 1);
        assert_eq!(ops_holding_rows(&workspace).len(), 1);
        assert_eq!(ops_dead_rows(&workspace.holdings[0]).len(), 1);
    }

    #[test]
    fn pkg_read_note_denies_without_platform_authority() {
        assert_eq!(
            pkg_read_note(&Access::none()),
            Some(
                "Current Platform Commercial authority is required to review or change Company packages."
                    .into()
            )
        );
        let auditor = Access {
            role: Some("platform_auditor".into()),
            ..Access::none()
        };
        assert_eq!(pkg_read_note(&auditor), None);
        let admin = Access {
            role: Some("platform_admin".into()),
            ..Access::none()
        };
        assert_eq!(pkg_read_note(&admin), None);
        let owner = Access {
            role: Some("holding_owner".into()),
            ..Access::none()
        };
        assert!(pkg_read_note(&owner).is_some());
    }

    #[test]
    fn pkg_text_and_period_ready_match_manager_bounds() {
        assert!(!pkg_text_ready("ab"));
        assert!(pkg_text_ready("abc"));
        assert!(pkg_text_ready(&"x".repeat(1000)));
        assert!(!pkg_text_ready(&"x".repeat(1001)));
        assert!(!pkg_text_ready("  ab  "));
        assert!(pkg_period_ready("2026-01-01T08:00", ""));
        assert!(pkg_period_ready("2026-01-01T08:00", "2026-01-01T08:00"));
        assert!(!pkg_period_ready("2026-01-01T08:00", "2026-01-01T07:59"));
        assert!(pkg_period_ready("2024-02-29T23:59:59", "2024-03-01T00:00"));
        assert!(!pkg_period_ready("2023-02-29T00:00", ""));
        assert!(!pkg_period_ready("2026-13-01T00:00", ""));
        assert!(!pkg_period_ready("2026-01-01T24:00", ""));
        assert!(!pkg_period_ready("2026-01-01 08:00", ""));
        assert!(!pkg_period_ready("", ""));
    }

    #[test]
    fn pkg_state_and_draft_ready_match_manager_rules() {
        assert_eq!(pkg_state_note(None, "active"), None);
        assert!(pkg_state_note(None, "draining").is_some());
        assert!(pkg_state_note(None, "inactive").is_some());
        assert!(pkg_state_note(Some("active"), "inactive").is_some());
        assert_eq!(pkg_state_note(Some("active"), "draining"), None);
        assert_eq!(pkg_state_note(Some("draining"), "inactive"), None);
        assert!(pkg_state_note(Some("active"), "retired").is_some());
        assert!(pkg_draft_ready(
            Some("active"),
            "draining",
            "2026-01-01T08:00",
            "",
            "reason",
            "evidence"
        ));
        assert!(!pkg_draft_ready(
            None,
            "draining",
            "2026-01-01T08:00",
            "",
            "reason",
            "evidence"
        ));
        assert!(!pkg_draft_ready(
            None,
            "active",
            "2026-01-01T08:00",
            "",
            "ab",
            "evidence"
        ));
        assert!(!pkg_draft_ready(
            None,
            "active",
            "2026-01-01T08:00",
            "2025-12-31T08:00",
            "reason",
            "evidence"
        ));
    }

    #[test]
    fn pkg_apply_and_key_bind_the_reviewed_draft() {
        assert!(pkg_apply_note(false, true, true).is_some());
        assert!(pkg_apply_note(true, false, true).is_some());
        assert!(pkg_apply_note(true, true, false).is_some());
        assert_eq!(pkg_apply_note(true, true, true), None);
        let key = pkg_key(
            "h001",
            "c1",
            "pkg-a",
            2,
            "active",
            "2026-01-01T08:00",
            "",
            3,
            "reason",
            "evidence",
        );
        assert_eq!(
            key,
            pkg_key(
                "h001",
                "c1",
                "pkg-a",
                2,
                "active",
                "2026-01-01T08:00",
                "",
                3,
                "reason",
                "evidence"
            )
        );
        assert_ne!(
            key,
            pkg_key(
                "h001",
                "c2",
                "pkg-a",
                2,
                "active",
                "2026-01-01T08:00",
                "",
                3,
                "reason",
                "evidence"
            )
        );
        assert_ne!(
            key,
            pkg_key(
                "h001",
                "c1",
                "pkg-a",
                2,
                "active",
                "2026-01-01T08:00",
                "",
                4,
                "reason",
                "evidence"
            )
        );
    }

    #[test]
    fn pkg_company_rows_and_can_apply_note_match_overview() {
        let list = CommercialCompanies {
            companies: vec![
                CommercialCompany {
                    id: "company-1".into(),
                    slug: "acme-ops".into(),
                    name: "Acme Ops".into(),
                    holding_id: "h001".into(),
                    holding: "Acme".into(),
                },
                CommercialCompany {
                    id: "company-2".into(),
                    slug: "north-ops".into(),
                    name: "North Ops".into(),
                    holding_id: "h002".into(),
                    holding: "North".into(),
                },
            ],
            can_apply: true,
        };
        let rows = pkg_company_rows(&list);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "h001:company-1");
        assert_eq!(rows[0].title, "Acme Ops");
        assert_eq!(rows[0].sub, "Acme · acme-ops");
        assert_eq!(rows[0].amount, "acme-ops");
        assert_eq!(rows[1].id, "h002:company-2");
        assert_eq!(pkg_can_apply_note(true), None);
        assert_eq!(
            pkg_can_apply_note(false),
            Some(
                "This role can preview. A management operator must review and apply from their own account."
                    .into()
            )
        );
        let empty = CommercialCompanies {
            companies: vec![],
            can_apply: false,
        };
        assert!(pkg_company_rows(&empty).is_empty());
    }

    #[test]
    fn commercial_packages_body_gates_companies_behind_platform_authority() {
        let source = include_str!("screens.rs");
        let body = &source[source.find("fn commercial_packages_body(").unwrap()
            ..source.find("pub fn PositionRecord").unwrap()];
        let prime = body.find("get_governance_workspace()").expect("prime read");
        let read = body.find("p.access().await").expect("access read");
        let gate = body
            .find("pkg_read_note(&access).is_some()")
            .expect("authority gate");
        let fetch = body
            .find("get_commercial_companies()")
            .expect("companies fetch");
        assert!(prime < read && read < gate && gate < fetch, "{body}");
        assert!(body.contains("View::Fail(error) => fail_block(error, packages_retry)"), "{body}");
        assert!(body.contains("pkg_company_rows(list)"), "{body}");
        assert!(body.contains("pkg_can_apply_note(list.can_apply)"), "{body}");
        assert!(!body.contains("native Commercial package service is unavailable"), "{body}");
    }

    #[test]
    fn account_people_rows_dedup_person_and_join_assignment_count() {
        let person = |person_id: &str,
                      user_id: Option<&str>,
                      email: Option<&str>,
                      person_status: &str|
         -> crate::port::TechnologyOrganizationPerson {
            crate::port::TechnologyOrganizationPerson {
                person_id: person_id.into(),
                user_id: user_id.map(ToOwned::to_owned),
                legal_name: format!("Person {person_id}"),
                email: email.map(ToOwned::to_owned),
                engagement_id: format!("eng-{person_id}"),
                engagement_version: 1,
                person_version: 1,
                company_id: "co1".into(),
                branch_id: None,
                department_id: None,
                position_id: None,
                manager_person_id: None,
                level_id: None,
                level_number: None,
                level_name: None,
                status: "active".into(),
                person_status: person_status.into(),
                start_date: "2026-01-05".into(),
                end_date: None,
                job_title: "Clerk".into(),
                issues: Vec::new(),
            }
        };
        let assignment = |id: &str, user_id: &str| IamAssignment {
            id: id.into(),
            user_id: user_id.into(),
            role: "employee".into(),
            company_id: "co1".into(),
            branch_id: None,
            valid_from: 1,
            valid_until: 2,
            revoked_at: None,
            version: 1,
            scope_kind: "holding".into(),
            scope_node_id: None,
            source: "manual".into(),
            active: true,
        };
        let org = TechnologyOrganizationWorkspace {
            company_id: "co1".into(),
            actor_id: "actor-1".into(),
            can_manage: false,
            can_move_people: false,
            people: vec![
                person("p-1", Some("u-1"), Some("ada@example.test"), "active"),
                person("p-1", Some("u-1"), Some("ada@example.test"), "active"),
                person("p-2", None, None, "suspended"),
            ],
            positions: Vec::new(),
            nodes: Vec::new(),
            levels: Vec::new(),
        };
        let iam = IamWorkspace {
            assignments: vec![
                assignment("asg-1", "u-1"),
                assignment("asg-2", "u-1"),
                assignment("asg-3", "u-other"),
            ],
            roles: Vec::new(),
            groups: Vec::new(),
            evaluated_at: 0,
            current_assignment_id: "asg-9".into(),
            current_user_id: "actor-1".into(),
            scope_kind: "holding".into(),
            scope_node_id: None,
        };
        let rows = account_people_rows(&org, &iam);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "p-1");
        assert_eq!(rows[0].title, "Person p-1");
        assert_eq!(rows[0].sub, "ada@example.test · Employee · active · u-1");
        assert_eq!(rows[0].amount, "2");
        assert_eq!(rows[1].id, "p-2");
        assert_eq!(rows[1].sub, "No email · Employee · suspended · No account");
        assert_eq!(rows[1].amount, "");
    }

    #[test]
    fn brand_media_denied_without_manage() {
        assert!(brand_media_note(false, false)
            .expect("denied note")
            .contains("cannot open brand media"));
        assert_eq!(brand_media_note(true, false), None);
        assert_eq!(brand_media_note(false, true), None);
        assert_eq!(brand_media_note(true, true), None);
        let owner = Access {
            role: Some("holding_owner".into()),
            ..Access::none()
        };
        assert!(owner.is_holding_owner());
        assert_eq!(brand_media_note(false, owner.is_holding_owner()), None);
        let row = brand_media_row(&crate::port::BrandMedia {
            id: "pub-1".into(),
            name: Some("Logo".into()),
        });
        assert_eq!(row.id, "pub-1");
        assert_eq!(row.sub, "Logo");
    }

    #[test]
    fn brand_logo_options_denied_without_manage() {
        let workspace = |can_manage: bool| BrandWorkspace {
            drafts: Vec::new(),
            versions: Vec::new(),
            locks: Vec::new(),
            history: Vec::new(),
            active: None,
            initial: BrandIdentity {
                short_name: "Acme".into(),
                tagline: String::new(),
                accent_color: "#112233".into(),
                logo_publication_id: None,
            },
            media: vec![crate::port::BrandMedia {
                id: "pub-1".into(),
                name: Some("Logo".into()),
            }],
            actor_id: "actor-1".into(),
            can_manage,
            can_lock: false,
        };
        assert!(brand_logo_options(&workspace(false), false).is_empty());
        assert_eq!(brand_logo_options(&workspace(true), false).len(), 1);
        assert_eq!(brand_logo_options(&workspace(false), true).len(), 1);
        assert_eq!(brand_logo_options(&workspace(true), true).len(), 1);
    }

    #[test]
    fn ops_denied_shows_no_permission_without_rows() {
        let source = include_str!("screens.rs");
        let body = &source[source.find("fn operations_workspace_body(").unwrap()
            ..source.find("pub fn EvidenceSection(").unwrap()];
        let fail = body.find("View::Fail(error) => fail_block(error, retry)").expect("fail arm");
        let ready = body.find("View::Ready(page)").expect("ready arm");
        let detail = body.find("{ops_detail_view(page)}").expect("detail view");
        assert!(fail < ready && ready < detail, "{body}");
        let start = source.find("fn fail_block(").unwrap();
        let block = &source[start..start + source[start..].find("fn not_found(").unwrap()];
        assert!(block.contains("\"No permission\""), "{block}");
        let read = body.find("ops_read_note(&page.actor_role)").expect("read gate");
        assert!(read < detail, "{body}");
        assert!(error_line(&AdminError::Forbidden).contains("don't have permission"));
        assert!(retryable(&AdminError::Forbidden));
    }

    #[test]
    fn access_policies_gate_on_iam_read() {
        let workspace = IamWorkspace {
            assignments: Vec::new(),
            roles: vec![
                IamRole {
                    id: "role-1".into(),
                    name: "Directory readers".into(),
                    status: "active".into(),
                    revision: 3,
                },
                IamRole {
                    id: "role-2".into(),
                    name: "Legacy editors".into(),
                    status: "archived".into(),
                    revision: 7,
                },
            ],
            groups: Vec::new(),
            evaluated_at: 0,
            current_assignment_id: "asg-9".into(),
            current_user_id: "actor-1".into(),
            scope_kind: "holding".into(),
            scope_node_id: None,
        };
        let allowed = Access {
            iam_read: true,
            ..Access::none()
        };
        assert_eq!(access_policies_read_note(&allowed), None);
        let rows = access_policy_rows(&allowed, &workspace);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "role-1");
        assert_eq!(rows[0].title, "Directory readers");
        assert_eq!(rows[0].sub, "active · role-1");
        assert_eq!(rows[0].amount, "revision 3");
        assert_eq!(rows[1].title, "Legacy editors");
        assert_eq!(rows[1].amount, "revision 7");
        let denied = Access::none();
        let note = access_policies_read_note(&denied).expect("iam.read required");
        assert!(note.contains("iam.read"), "{note}");
        assert!(access_policy_rows(&denied, &workspace).is_empty());
        let source = include_str!("screens.rs");
        let body = &source[source.find("fn access_policies_body(").unwrap()
            ..source.find("pub fn DirectoryObjectsScreen").unwrap()];
        assert!(body.contains("access_policies_read_note(access)"), "{body}");
        assert!(body.contains("access_policy_rows(access, page)"), "{body}");
        let primed = body.find("get_iam_workspace()").expect("prime read required");
        let read = body.find("p.access().await").expect("access read required");
        assert!(primed < read, "{body}");
        let fail = body.find("View::Fail(error) => fail_block(error, retry)").expect("fail arm");
        let ready = body.find("View::Ready((page, access))").expect("ready arm");
        assert!(fail < ready, "{body}");
    }

    #[test]
    fn admin_work_role_target_allows_administration_and_erpx_management() {
        let company = admin_work_role_target(
            Some("co1"),
            Some("/holdings/acme/administration/technology/settings?tab=roles"),
        )
        .expect("administration deep link");
        assert_eq!(company.slug, "acme");
        assert!(!company.management);
        assert_eq!(admin_work_role_kind_label(&company), "Company Admin");
        assert_eq!(
            admin_launch_path(&company),
            "/admin/launch?companyId=co1&next=%2Fholdings%2Facme%2Fadministration%2Ftechnology%2Fsettings%3Ftab%3Droles"
        );
        assert_eq!(
            admin_work_role_path(&company, true),
            "/admin/choose-work-role?companyId=co1&next=%2Fholdings%2Facme%2Fadministration%2Ftechnology%2Fsettings%3Ftab%3Droles&notice=access-changed"
        );
        let management = admin_work_role_target(
            Some("co1"),
            Some("/holdings/erpx/erpx-management/iam/roles"),
        )
        .expect("erpx management deep link");
        assert!(management.management);
        assert_eq!(
            admin_work_role_kind_label(&management),
            "ERPX Management"
        );
        for next in [
            "/holdings/acme/branches/main/administration",
            "/holdings/acme/branches/main/administration/technology/settings?tab=roles",
            "/holdings/acme/branches/main/departments/eng/administration",
            "/holdings/acme/departments/eng/administration/iam/roles#top",
        ] {
            let scoped = admin_work_role_target(Some("co1"), Some(next))
                .unwrap_or_else(|| panic!("scoped administration target {next}"));
            assert!(!scoped.management, "{next}");
            assert_eq!(scoped.slug, "acme", "{next}");
            assert_eq!(scoped.target, next, "{next}");
        }
    }

    #[test]
    fn admin_work_role_target_denies_foreign_or_unsafe_targets() {
        for (company, next) in [
            (None, Some("/holdings/acme/administration")),
            (Some(""), Some("/holdings/acme/administration")),
            (Some("co 1"), Some("/holdings/acme/administration")),
            (Some("co1"), None),
            (Some("co1"), Some("https://evil.example/holdings/acme/administration")),
            (Some("co1"), Some("/holdings/acme/sales")),
            (Some("co1"), Some("/holdings/acme/erpx-management")),
            (Some("co1"), Some("/platform/acme/administration")),
            (Some("co1"), Some("/holdings/acme/administration%2fsecret")),
            (Some("co1"), Some("/holdings/acme/%2e%2e/administration")),
            (Some("co1"), Some("/holdings/acme\\administration")),
            (Some("co1"), Some("/holdings/acme/administration x")),
            (Some("co1"), Some("/holdings//administration")),
            (Some("co1"), Some("/holdings/erpx/branches/main/erpx-management")),
            (Some("co1"), Some("/holdings/erpx/departments/eng/erpx-management")),
            (Some("co1"), Some("/holdings/erpx/branches/main/departments/eng/erpx-management")),
            (Some("co1"), Some("/holdings/acme/branches/main/sales")),
            (Some("co1"), Some("/holdings/acme/departments/administration")),
        ] {
            assert_eq!(
                admin_work_role_target(company, next),
                None,
                "{company:?} {next:?}"
            );
        }
    }

    #[test]
    fn admin_work_role_step_allows_current_or_choices_and_denies_closed() {
        let target = admin_work_role_target(Some("co1"), Some("/holdings/acme/administration"))
            .expect("target");
        let option = AdminWorkRoleOption {
            assignment_id: "asg-1".to_owned(),
            assignment_version: 2,
            label: "Holding owner".to_owned(),
        };
        let choices = AdminWorkRoleChoices {
            company_name: "Acme".to_owned(),
            options: vec![option],
            revision: 4,
            current_target: true,
        };
        let ready = Ok(choices);
        assert!(matches!(
            admin_work_role_step(&target, &ready, false),
            AdminWorkRoleStep::Launch(path) if path == "/admin/launch?companyId=co1&next=%2Fholdings%2Facme%2Fadministration"
        ));
        assert!(matches!(
            admin_work_role_step(&target, &ready, true),
            AdminWorkRoleStep::Choices(_)
        ));
        let mut empty = ready.clone().expect("choices");
        empty.options.clear();
        assert!(matches!(
            admin_work_role_step(&target, &Ok(empty), false),
            AdminWorkRoleStep::Denied
        ));
        assert!(matches!(
            admin_work_role_step(&target, &Err(AdminError::Forbidden), false),
            AdminWorkRoleStep::Denied
        ));
        assert!(matches!(
            admin_work_role_step(&target, &Err(AdminError::NotFound), false),
            AdminWorkRoleStep::Denied
        ));
        assert!(matches!(
            admin_work_role_step(&target, &Err(AdminError::Unauthorized), false),
            AdminWorkRoleStep::SignIn
        ));
        assert!(matches!(
            admin_work_role_step(
                &target,
                &Err(AdminError::Unavailable("http 500".into())),
                false
            ),
            AdminWorkRoleStep::Fail(_)
        ));
        assert!(admin_work_role_choice_ok(&ready.expect("choices"), "asg-1", 2, 4));
        let ready = Ok::<AdminWorkRoleChoices, AdminError>(AdminWorkRoleChoices {
            company_name: "Acme".to_owned(),
            options: vec![AdminWorkRoleOption {
                assignment_id: "asg-1".to_owned(),
                assignment_version: 2,
                label: "Holding owner".to_owned(),
            }],
            revision: 4,
            current_target: false,
        })
        .expect("choices");
        assert!(!admin_work_role_choice_ok(&ready, "asg-1", 1, 4));
        assert!(!admin_work_role_choice_ok(&ready, "asg-1", 2, 3));
        assert!(!admin_work_role_choice_ok(&ready, "asg-2", 2, 4));
        assert!(!admin_work_role_choice_ok(&ready, "asg-1", 0, 4));
        let source = include_str!("screens.rs");
        let screen = &source[source.find("pub fn AdminWorkRoleScreen(").unwrap()
            ..source.find("#[cfg(test)]").unwrap()];
        assert!(screen.contains("admin_work_role_step"));
        assert_eq!(screen.matches("action: \"/admin/launch\"").count(), 1);
        for name in ["companyId", "next", "assignmentId", "assignmentVersion", "revision"] {
            assert!(screen.contains(&format!("name: \"{name}\"")), "{name}");
        }
        let denied = screen.find("AdminWorkRoleStep::Denied").unwrap();
        let choices_at = screen.find("AdminWorkRoleStep::Choices").unwrap();
        assert!(denied < choices_at, "{screen}");
        assert!(screen.contains("admin_work_role_denied_note()"));
    }

    #[test]
    fn admin_work_role_form_posts_natively_without_intercepted_submit() {
        let target = admin_work_role_target(Some("co1"), Some("/holdings/acme/administration"))
            .expect("target");
        assert_eq!(
            admin_launch_path(&target),
            "/admin/launch?companyId=co1&next=%2Fholdings%2Facme%2Fadministration"
        );
        let source = include_str!("screens.rs");
        let screen = &source[source.find("pub fn AdminWorkRoleScreen(").unwrap()
            ..source.find("#[cfg(test)]").unwrap()];
        assert!(screen.contains("method: \"post\""), "{screen}");
        assert_eq!(screen.matches("action: \"/admin/launch\"").count(), 1);
        assert_eq!(screen.matches("onsubmit:").count(), 1, "{screen}");
        assert!(screen.contains("chosen.set(true)"), "{screen}");
        assert!(screen.contains("disabled: busy"), "{screen}");
        for name in ["companyId", "next", "assignmentId", "assignmentVersion", "revision"] {
            assert!(screen.contains(&format!("name: \"{name}\"")), "{name}");
        }
        for blocked in [
            "prevent_default",
            "work_role_submit",
            "work_role_go",
            "launch_busy",
            "launch_failed",
            "admin_launch_submit",
            "admin_launch_status_ok",
        ] {
            assert!(!screen.contains(blocked), "{blocked}");
        }
    }
}
