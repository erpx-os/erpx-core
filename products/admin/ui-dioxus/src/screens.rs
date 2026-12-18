use std::sync::Arc;

use dioxus::prelude::*;

use erpx_client::wire::command_key as wire_command_key;

use crate::port::{
    Access, AdminError, AdminPort, Agent, AgentAction, AgentChange, AgentVersion, Assignment,
    AssignmentChange, EvidenceWorkspace, GovernanceWorkspace, IAM_REASON_LIMIT, IamAssignment,
    IamChange, IamRole, IamWorkspace, Invocation, Pool, PoolAction, PoolChange, Session,
    SessionAction, SessionChange, VersionAction, VersionChange,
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

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        header { class: "ad-head",
            p { class: "ad-eyebrow", "{slug}" }
            h1 { class: "ad-title", "{title}" }
        }
    }
}

fn fail_block(error: &AdminError, retry: Callback<()>) -> Element {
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
    let mut failed = use_signal(|| None::<String>);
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
                Some(Err(error)) => Some(Err(error_line(error))),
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
            Err(line) => {
                failed.set(Some(line));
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
                                if let Some(line) = &failed_now {
                                    p { class: "ad-error", role: "alert", "{line}" }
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
    let mut failed = use_signal(|| None::<String>);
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
                Some(Err(error)) => Some(Err(error_line(error))),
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
            Err(line) => {
                failed.set(Some(line));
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
                                if let Some(line) = &failed_now {
                                    p { class: "ad-error", role: "alert", "{line}" }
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
    let mut failed = use_signal(|| None::<String>);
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
                Some(Err(error)) => Some(Err(error_line(error))),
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
            Err(line) => {
                failed.set(Some(line));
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
                                if let Some(line) = &failed_now {
                                    p { class: "ad-error", role: "alert", "{line}" }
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
    let failed = use_signal(|| None::<String>);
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
                Some(Err(error)) => Some(Err(error_line(error))),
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
            Err(line) => {
                failed.set(Some(line));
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
                                if let Some(line) = &failed_now {
                                    p { class: "ad-error", role: "alert", "{line}" }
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
    let failed = use_signal(|| None::<String>);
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
                Some(Err(error)) => Some(Err(error_line(error))),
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
            Err(line) => {
                failed.set(Some(line));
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
                                if let Some(line) = &failed_now {
                                    p { class: "ad-error", role: "alert", "{line}" }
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
    let failed = use_signal(|| None::<String>);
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
                Some(Err(error)) => Some(Err(error_line(error))),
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
            Err(line) => {
                failed.set(Some(line));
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
                                if let Some(line) = &failed_now {
                                    p { class: "ad-error", role: "alert", "{line}" }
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
    let failed = use_signal(|| None::<String>);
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
                Some(Err(error)) => Some(Err(error_line(error))),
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
            Err(line) => {
                failed.set(Some(line));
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
                                if let Some(line) = &failed_now {
                                    p { class: "ad-error", role: "alert", "{line}" }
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
