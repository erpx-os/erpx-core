use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{AdminError, AdminPort, EvidenceWorkspace, Invocation, Session};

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
        AdminError::Unavailable(message) => message.clone(),
        AdminError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &AdminError) -> bool {
    matches!(
        error,
        AdminError::Unauthorized | AdminError::Forbidden | AdminError::Unavailable(_)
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

#[allow(non_snake_case)]
pub fn SessionRecord(port: Arc<dyn AdminPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_session(&want).await }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "ad-root",
            style { "{CSS}" }
            {head("Agent session", &holding_slug)}
            section { class: "ad-card", aria_label: "Agent session record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ad-muted", role: "status", aria_live: "polite", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(row)) => session_view(row),
                    View::Ready(None) => not_found("Agent session not found"),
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
