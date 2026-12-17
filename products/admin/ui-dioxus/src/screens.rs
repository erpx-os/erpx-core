use std::sync::Arc;

use dioxus::prelude::*;

use erpx_client::wire::command_key as wire_command_key;

use crate::port::{
    Access, AdminError, AdminPort, AgentVersion, Assignment, AssignmentChange, EvidenceWorkspace,
    GovernanceWorkspace, Invocation, Pool, PoolAction, PoolChange, Session, SessionAction,
    SessionChange,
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
) -> String {
    wire_command_key(
        "admin-agent-pool",
        &[
            id,
            action.as_str(),
            &expected_version.to_string(),
            reason.trim(),
        ],
    )
}

pub fn assignment_action_key(id: &str, expected_version: i64, reason: &str) -> String {
    wire_command_key(
        "admin-agent-assignment",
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
    rsx! {
        div {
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
            let access = p.access().await;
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
    expected_version: i64,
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
            let access = p.access().await;
            Ok((row, access))
        }
    });
    let mut reason = use_signal(String::new);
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
                        PoolAction::Retire,
                        want.expected_version,
                        &[],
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
    let on_retire = {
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
            if pool_action_note(&access, &row, PoolAction::Retire).is_some() {
                return;
            }
            let key = pool_action_key(&row.id, PoolAction::Retire, row.version, &reason_now);
            receipt.set(None);
            failed.set(None);
            draft.set(Some(PoolDraft {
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
            {head("Agent pool", &holding_slug)}
            section { class: "ad-card", aria_label: "Agent pool record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready((Some(row), access)) => {
                        let ready = session_reason_ready(&reason_now);
                        let note = pool_action_note(access, row, PoolAction::Retire);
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
                                if let Some(note) = &note {
                                    p { class: "ad-muted", "{note}" }
                                }
                                div { class: "ad-action-row",
                                    button {
                                        class: "ad-btn ad-btn-ghost",
                                        disabled: busy || !ready || note.is_some(),
                                        onclick: on_retire,
                                        "Retire pool"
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
            let access = p.access().await;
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

#[allow(non_snake_case)]
pub fn VersionRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_version(&want).await }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Agent version", &holding_slug)}
            section { class: "ad-card", aria_label: "Agent version record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(row)) => version_view(row),
                    View::Ready(None) => not_found("Agent version not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn GovernanceWorkspaceScreen(port: Arc<dyn AdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move { p.get_governance_workspace().await }
    });
    let got = workspace.read();
    let retry = Callback::new(move |_: ()| {
        let mut w = workspace;
        w.restart();
    });
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Agent governance", &holding_slug)}
            section { class: "ad-card", aria_label: "Agent governance workspace",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(page) => governance_view(page),
                }
            }
        }
    }
}
