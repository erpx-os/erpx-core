use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    AccountError, AccountPort, Assignment, Decision, Family, Invitation, Profile, Security,
};

const CSS: &str = include_str!("account.css");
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
    Fail(&'a AccountError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, AccountError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(data)) => View::Ready(data),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn error_line(error: &AccountError) -> String {
    match error {
        AccountError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        AccountError::NotFound => "That record was not found.".to_owned(),
        AccountError::Unavailable(message) => message.clone(),
        AccountError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &AccountError) -> bool {
    matches!(
        error,
        AccountError::Unauthorized | AccountError::Unavailable(_)
    )
}

fn join_bits(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join(" · ")
}

pub fn family_row(family: &Family) -> Row {
    Row {
        id: family.handle.clone(),
        title: if family.current {
            "Current session".to_owned()
        } else {
            "Session".to_owned()
        },
        sub: family
            .user_agent
            .clone()
            .unwrap_or_else(|| "Unknown device".to_owned()),
        amount: family.expires_at.to_string(),
    }
}

pub fn security_rows(security: &Security) -> Vec<Row> {
    security.families.iter().map(family_row).collect()
}

pub fn assignment_row(assignment: &Assignment) -> Row {
    Row {
        id: assignment.id.clone(),
        title: assignment.role.clone(),
        sub: join_bits(&[
            &assignment.company,
            &assignment.scope,
            if assignment.active {
                "Active"
            } else {
                "Unavailable"
            },
            &assignment.identity,
        ]),
        amount: assignment.expires_at.to_string(),
    }
}

pub fn assignment_rows(assignments: &[Assignment]) -> Vec<Row> {
    assignments.iter().map(assignment_row).collect()
}

pub fn visible_decisions(assignment: &Assignment) -> Vec<&Decision> {
    assignment
        .decisions
        .iter()
        .filter(|decision| decision.result != "unavailable")
        .collect()
}

pub fn decision_line(decision: &Decision) -> String {
    let mut line = format!("{}: {}.", decision.permission, decision.result);
    let reasons = decision.reasons.join(" ");
    if !reasons.trim().is_empty() {
        line = format!("{line} {reasons}");
    }
    let conditions = decision.conditions.join("; ");
    if !conditions.trim().is_empty() {
        line = format!("{line} {conditions}");
    }
    line
}

fn head(title: &str) -> Element {
    rsx! {
        header { class: "acc-head",
            p { class: "acc-eyebrow", "Account" }
            h1 { class: "acc-title", "{title}" }
        }
    }
}

fn fail_block(error: &AccountError, retry: Callback<()>) -> Element {
    let line = error_line(error);
    rsx! {
        div { class: "acc-load-error",
            p { class: "acc-error", role: "alert", "{line}" }
            if retryable(error) {
                div { class: "acc-tools",
                    button {
                        class: "acc-btn",
                        onclick: move |_| retry.call(()),
                        "Retry"
                    }
                }
            }
        }
    }
}

fn field(label: &str, value: &str) -> Element {
    rsx! {
        div { class: "acc-field",
            dt { "{label}" }
            dd { "{value}" }
        }
    }
}

fn profile_block(profile: &Profile) -> Element {
    let version = profile.version.to_string();
    rsx! {
        dl { class: "acc-fields",
            {field("Name", &profile.name)}
            {field("Email", &profile.email)}
            {field("Language", &profile.language)}
            {field("Appearance", &profile.appearance)}
            {field("Preferences version", &version)}
        }
    }
}

fn invitation_block(invitation: &Invitation) -> Element {
    let existing = if invitation.existing_account {
        "Existing account"
    } else {
        "New account"
    };
    rsx! {
        p { class: "acc-muted", "{invitation.name} · {invitation.email}" }
        p { "{existing}" }
    }
}

#[allow(non_snake_case)]
pub fn ProfileRecord(port: Arc<dyn AccountPort>) -> Element {
    let first = port.clone();
    let profile = use_resource(move || {
        let p = first.clone();
        async move { p.get_profile().await }
    });
    let got = profile.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = profile;
        r.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("My profile")}
            section { class: "acc-card", aria_label: "Account profile",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(profile) => profile_block(profile),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SecurityRecord(port: Arc<dyn AccountPort>) -> Element {
    let first = port.clone();
    let security = use_resource(move || {
        let p = first.clone();
        async move { p.get_security().await }
    });
    let got = security.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = security;
        r.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Account security")}
            section { class: "acc-card", aria_label: "Account security",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(security) => {
                        let mfa = if security.mfa_enabled { "Enabled" } else { "Disabled" };
                        let legacy = security.legacy_sessions.to_string();
                        let rows = security_rows(security);
                        rsx! {
                            dl { class: "acc-fields",
                                {field("Authenticator", mfa)}
                                {field("Legacy sessions", &legacy)}
                            }
                            div { class: "acc-rows",
                                for row in &rows {
                                    div { class: "acc-row", key: "{row.id}",
                                        span { class: "acc-row-title", "{row.title}" }
                                        span { class: "acc-row-sub", "{row.sub}" }
                                        span { class: "acc-row-amount", "{row.amount}" }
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
pub fn MyAccess(port: Arc<dyn AccountPort>) -> Element {
    let first = port.clone();
    let access = use_resource(move || {
        let p = first.clone();
        async move { p.list_assignments().await }
    });
    let got = access.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = access;
        r.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("My access")}
            section { class: "acc-card", aria_label: "My access",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(assignments) => {
                        if assignments.is_empty() {
                            rsx! {
                                div { class: "acc-empty",
                                    p { class: "acc-empty-title", "No assignments yet" }
                                    p { class: "acc-muted",
                                        "Your account is signed in. Ask your company administrator to arrange reviewed access."
                                    }
                                }
                            }
                        } else {
                            let rows = assignment_rows(assignments);
                            rsx! {
                                div { class: "acc-rows",
                                    for (index, row) in rows.iter().enumerate() {
                                        div { class: "acc-row", key: "{row.id}",
                                            span { class: "acc-row-title", "{row.title}" }
                                            span { class: "acc-row-sub", "{row.sub}" }
                                            span { class: "acc-row-amount", "{row.amount}" }
                                            ul { class: "acc-decisions",
                                                for decision in visible_decisions(&assignments[index]) {
                                                    li { "{decision_line(decision)}" }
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
        }
    }
}

#[allow(non_snake_case)]
pub fn ActivateRecord(port: Arc<dyn AccountPort>, token: String) -> Element {
    let first = port.clone();
    let want = token.clone();
    let invitation = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.inspect_invitation(&want).await }
    });
    let got = invitation.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = invitation;
        r.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Activate your ERPX account")}
            section { class: "acc-card", aria_label: "Invitation",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(invitation) => invitation_block(invitation),
                }
            }
        }
    }
}
