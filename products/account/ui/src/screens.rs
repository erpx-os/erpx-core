use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    AccountError, AccountPort, Assignment, CreatedFirstAdmin, Decision, Family,
    Invitation, Profile, ProfileSave, ProviderChoice, ProviderContext, QuickAccess,
    QuickArea, QuickSave, RevokeInput, RevokeScope, Revoked, RoleSelected, RoleSelection,
    RoleVersion, Security, SwitcherRole, SwitcherWorkspace, quick_from_ok, reason_chars,
};

const CSS: &str = include_str!("account.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";
const SECURE_KEY_TEXT: &str = "Secure request key is unavailable. Reload the page, then try again.";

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
        AccountError::Conflict(message) => {
            if message.trim().is_empty() {
                "This record changed. Refresh and review again.".to_owned()
            } else {
                message.clone()
            }
        }
        AccountError::Unavailable(message) => message.clone(),
        AccountError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &AccountError) -> bool {
    matches!(
        error,
        AccountError::Unauthorized | AccountError::Conflict(_) | AccountError::Unavailable(_)
    )
}

pub fn password_issue(existing_account: bool, password: &str, confirm: &str) -> Option<String> {
    if !existing_account && password != confirm {
        return Some("Passwords must match.".to_owned());
    }
    let len = password.chars().count();
    let min = if existing_account { 1 } else { 12 };
    if len < min || len > 128 {
        return Some(format!("Use a password of {min} to 128 characters."));
    }
    None
}

pub fn reason_issue(reason: &str) -> Option<String> {
    if (3..=1000).contains(&reason_chars(reason)) {
        None
    } else {
        Some("Give a security review reason of at least 3 characters.".to_owned())
    }
}

pub fn profile_issue(name: &str, language: &str, appearance: &str) -> Option<String> {
    let trimmed = name.trim();
    let name_ok = !trimmed.is_empty()
        && trimmed.chars().count() <= 160
        && !trimmed
            .chars()
            .any(|character| character <= '\u{1f}' || character == '\u{7f}');
    if !name_ok
        || !matches!(language, "en" | "th")
        || !matches!(appearance, "system" | "light" | "dark")
    {
        return Some("Review your name, language and theme.".to_owned());
    }
    None
}

pub fn profile_saved_line(profile: &Profile) -> String {
    format!("Profile saved. Preferences version {}.", profile.version)
}

pub fn can_revoke(security: &Security) -> bool {
    security.mfa_enabled
}

pub fn revoked_line(revoked: &Revoked) -> String {
    let mut line = format!(
        "{} session{} signed out.",
        revoked.count,
        if revoked.count == 1 { "" } else { "s" }
    );
    if revoked.reauthenticate {
        line.push_str(" Sign in again to continue.");
    }
    line
}

pub fn mint_key(namespace: &str, parts: &[&str]) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut parts: Vec<&str> = parts.to_vec();
    parts.push(&nonce);
    let key = erpx_client::wire::command_key(namespace, &parts);
    erpx_client::wire::valid_command_key(&key).then_some(key)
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

pub fn workspace_row(workspace: &SwitcherWorkspace) -> Row {
    Row {
        id: workspace.key.clone(),
        title: workspace.label.clone(),
        sub: join_bits(&[
            &workspace.kind,
            &workspace.holding,
            &workspace.company,
            &workspace.workspace,
            workspace.branch.as_deref().unwrap_or(""),
            &workspace.product_id,
        ]),
        amount: workspace.target.clone(),
    }
}

pub fn role_row(role: &SwitcherRole) -> Row {
    Row {
        id: role.id.clone(),
        title: role.label.clone(),
        sub: if role.selected {
            "Selected".to_owned()
        } else {
            "Available".to_owned()
        },
        amount: role.version.line(),
    }
}

pub fn provider_row(provider: &ProviderContext, choice: &ProviderChoice) -> Row {
    Row {
        id: choice.id.clone(),
        title: choice.label.clone(),
        sub: if choice.id == provider.selected_id {
            "Selected".to_owned()
        } else {
            "Available".to_owned()
        },
        amount: choice.version.clone(),
    }
}

pub fn provider_selection(provider: &ProviderContext, choice: &ProviderChoice) -> RoleSelection {
    RoleSelection {
        workspace_key: "provider".to_owned(),
        assignment_id: choice.id.clone(),
        revision: provider.revision,
        version: RoleVersion::Text(choice.version.clone()),
        account_key: provider.account_key.clone(),
        key: String::new(),
    }
}

pub fn role_selected_line(selected: &RoleSelected) -> String {
    match &selected.href {
        Some(href) => format!("Role selected. Continue: {href}"),
        None => "Role selected. Return to your workspace to continue.".to_owned(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuickItem {
    pub id: &'static str,
    pub title: &'static str,
    pub desc: Option<&'static str>,
    pub href: &'static str,
}

pub fn quick_items(area: QuickArea, has_workspace: bool, has_roles: bool) -> Vec<QuickItem> {
    match area {
        QuickArea::MyAccess => {
            let mut items = vec![
                QuickItem {
                    id: "roles",
                    title: "Roles & permissions",
                    desc: Some("Review your current assignments"),
                    href: "/my-access?widget=account-roles",
                },
                QuickItem {
                    id: "security",
                    title: "Account security",
                    desc: Some("Authenticator and sessions"),
                    href: "/security",
                },
            ];
            if has_workspace {
                items.push(QuickItem {
                    id: "workspace",
                    title: "Open workspace",
                    desc: None,
                    href: "/",
                });
            }
            items
        }
        QuickArea::Security => {
            let mut items = vec![
                QuickItem {
                    id: "authenticator",
                    title: "Authenticator & sessions",
                    desc: Some("Manage sign-in protection"),
                    href: "/security?widget=account-security-controls",
                },
                QuickItem {
                    id: "access",
                    title: "My access",
                    desc: Some("Roles and permissions"),
                    href: "/my-access",
                },
            ];
            if has_workspace {
                items.push(QuickItem {
                    id: "workspace",
                    title: "Open workspace",
                    desc: None,
                    href: "/",
                });
            }
            items
        }
        QuickArea::WorkRole => {
            let mut items = Vec::new();
            if has_roles {
                items.push(QuickItem {
                    id: "choose-role",
                    title: "Choose a role",
                    desc: Some("Select an active work assignment"),
                    href: "#role-picker",
                });
            }
            if has_workspace {
                items.push(QuickItem {
                    id: "workspaces",
                    title: "Available workspaces",
                    desc: None,
                    href: "#available-workspaces",
                });
            }
            items.push(QuickItem {
                id: "access",
                title: "My access",
                desc: Some("Review your assignments"),
                href: "/my-access",
            });
            items.push(QuickItem {
                id: "security",
                title: "Account security",
                desc: None,
                href: "/security",
            });
            items
        }
    }
}

pub fn quick_pins(pref: &QuickAccess) -> Vec<String> {
    pref.pinned_ids.clone().unwrap_or_default()
}

pub fn quick_row(item: &QuickItem) -> Row {
    Row {
        id: item.id.to_owned(),
        title: item.title.to_owned(),
        sub: item.desc.unwrap_or(item.href).to_owned(),
        amount: item.href.to_owned(),
    }
}

pub fn toggle_pin(selected: &[String], pin: &str) -> Vec<String> {
    let mut next = selected.to_vec();
    if let Some(pos) = next.iter().position(|seen| seen == pin) {
        next.remove(pos);
    } else if next.len() < 6 {
        next.push(pin.to_owned());
    }
    next
}

pub fn quick_issue(pins: &[String], items: &[QuickItem]) -> Option<String> {
    if pins.len() > 6 {
        return Some("Choose at most 6 shortcuts.".to_owned());
    }
    let mut seen: Vec<&String> = Vec::with_capacity(pins.len());
    for pin in pins {
        let length = pin.encode_utf16().count();
        if length == 0
            || length > 200
            || seen.contains(&pin)
            || !items.iter().any(|item| item.id == pin.as_str())
        {
            return Some("Review your selected shortcuts.".to_owned());
        }
        seen.push(pin);
    }
    None
}

pub fn quick_dirty(saved: &[String], selected: &[String]) -> bool {
    saved != selected
}

pub fn quick_saved_line(pref: &QuickAccess) -> String {
    format!("Shortcuts saved. Version {}.", pref.version)
}

pub fn first_admin_created_line(created: &CreatedFirstAdmin) -> String {
    format!(
        "First administrator created for assignment {}.",
        created.assignment_id
    )
}

fn email_ok(email: &str) -> bool {
    if !email.is_ascii() {
        return false;
    }
    let value = email.trim().to_lowercase();
    let mut pieces = value.split('@');
    let local = pieces.next().unwrap_or_default();
    let domain = pieces.next().unwrap_or_default();
    if value.len() > 320
        || local.is_empty()
        || local.len() > 64
        || domain.is_empty()
        || !domain.contains('.')
        || pieces.next().is_some()
        || value.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return false;
    }
    let local_allowed =
        |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'\'' | b'+' | b'-');
    let local_valid = local
        .split('.')
        .all(|piece| !piece.is_empty() && piece.bytes().all(local_allowed))
        && local
            .as_bytes()
            .last()
            .is_some_and(|byte| local_allowed(*byte) && *byte != b'\'');
    let mut labels = domain.rsplit('.');
    let top = labels.next().unwrap_or_default();
    let tail = labels.collect::<Vec<_>>();
    local_valid
        && top.len() >= 2
        && top.bytes().all(|byte| byte.is_ascii_alphabetic())
        && !tail.is_empty()
        && tail.iter().all(|label| {
            !label.is_empty()
                && label.as_bytes()[0].is_ascii_alphanumeric()
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

pub fn first_admin_issue(
    name: &str,
    email: &str,
    password: &str,
    confirm: &str,
) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 100 || trimmed.chars().any(char::is_control) {
        return Some("Enter a name of at most 100 characters.".to_owned());
    }
    if !email_ok(email) {
        return Some("Enter a valid email address.".to_owned());
    }
    if password != confirm {
        return Some("Passwords must match.".to_owned());
    }
    if password.encode_utf16().count() < 12 {
        return Some("Use at least 12 characters.".to_owned());
    }
    if password.encode_utf16().count() > 128 {
        return Some("Use a password of at most 128 characters.".to_owned());
    }
    None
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

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProfileSaveAttempt {
    input: ProfileSave,
}

#[allow(non_snake_case)]
pub fn ProfileRecord(port: Arc<dyn AccountPort>, account_key: String) -> Element {
    let first = port.clone();
    let profile = use_resource(move || {
        let p = first.clone();
        async move { p.get_profile().await }
    });
    let attempt = use_signal(|| None::<ProfileSaveAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let notice = use_signal(|| None::<String>);
    let draft_name = use_signal(String::new);
    let draft_language = use_signal(String::new);
    let draft_appearance = use_signal(String::new);
    let dirty = use_signal(|| false);
    let write_port = port.clone();
    let save_write = use_resource(move || {
        let p = write_port.clone();
        async move {
            let current = attempt.read().clone();
            match current {
                Some(current) => Some((current.input.clone(), p.save_profile(&current.input).await)),
                None => None,
            }
        }
    });
    use_effect(move || {
        if attempt.read().is_some() || dirty.read().clone() {
            return;
        }
        let got = profile.read();
        if let View::Ready(current) = view((*got).as_ref()) {
            if draft_name.read().clone() != current.name {
                let mut n = draft_name;
                n.set(current.name.clone());
            }
            if draft_language.read().clone() != current.language {
                let mut l = draft_language;
                l.set(current.language.clone());
            }
            if draft_appearance.read().clone() != current.appearance {
                let mut a = draft_appearance;
                a.set(current.appearance.clone());
            }
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*save_write.read()).clone();
        let Some(Some((came, result))) = outcome else {
            return;
        };
        if came != current.input {
            return;
        }
        match result {
            Ok(saved) => {
                let mut a = attempt;
                a.set(None);
                let mut n = notice;
                n.set(Some(profile_saved_line(&saved)));
                let mut f = failed;
                f.set(None);
                let mut d = dirty;
                d.set(false);
                let mut r = profile;
                r.restart();
            }
            Err(error) => {
                let conflict = matches!(error, AccountError::Conflict(_));
                if !retryable(&error) || conflict {
                    let mut a = attempt;
                    a.set(None);
                }
                if conflict {
                    let mut r = profile;
                    r.restart();
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let got = profile.read();
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let notice_now = notice.read().clone();
    let dirty_now = dirty.read().clone();
    let retry_write = Callback::new(move |_: ()| {
        let mut w = save_write;
        w.restart();
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = profile;
        r.restart();
    });
    let locked = busy || held;
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("My profile")}
            section { class: "acc-card", aria_label: "Account profile",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(current) => {
                        let version = current.version.to_string();
                        let baseline_name = current.name.clone();
                        let baseline_version = current.version;
                        let eff_name = if dirty_now {
                            draft_name.read().clone()
                        } else {
                            baseline_name.clone()
                        };
                        let eff_language = if dirty_now {
                            draft_language.read().clone()
                        } else {
                            current.language.clone()
                        };
                        let eff_appearance = if dirty_now {
                            draft_appearance.read().clone()
                        } else {
                            current.appearance.clone()
                        };
                        let submit = {
                            let account_key = account_key.clone();
                            let submit_language = eff_language.clone();
                            let submit_appearance = eff_appearance.clone();
                            Callback::new(move |_: ()| {
                                if attempt.read().is_some() {
                                    return;
                                }
                                let name = if dirty.read().clone() {
                                    draft_name.read().clone()
                                } else {
                                    baseline_name.clone()
                                };
                                let language = if dirty.read().clone() {
                                    draft_language.read().clone()
                                } else {
                                    submit_language.clone()
                                };
                                let appearance = if dirty.read().clone() {
                                    draft_appearance.read().clone()
                                } else {
                                    submit_appearance.clone()
                                };
                                if let Some(message) = profile_issue(&name, &language, &appearance) {
                                    let mut f = failed;
                                    f.set(Some(AccountError::Invalid(message)));
                                    return;
                                }
                                let mut a = attempt;
                                a.set(Some(ProfileSaveAttempt {
                                    input: ProfileSave {
                                        account_key: account_key.clone(),
                                        name,
                                        expected_name: baseline_name.clone(),
                                        language,
                                        appearance,
                                        expected_version: baseline_version,
                                    },
                                }));
                                let mut f = failed;
                                f.set(None);
                                let mut n = notice;
                                n.set(None);
                            })
                        };
                        rsx! {
                            dl { class: "acc-fields",
                                {field("Email", &current.email)}
                                {field("Preferences version", &version)}
                            }
                            label { class: "acc-label", r#for: "acc-profile-name", "Name" }
                            input {
                                id: "acc-profile-name",
                                class: "acc-input",
                                r#type: "text",
                                autocomplete: "name",
                                maxlength: "160",
                                required: true,
                                disabled: locked,
                                value: "{eff_name}",
                                aria_label: "Name",
                                oninput: move |e| {
                                    let mut n = draft_name;
                                    n.set(e.value());
                                    let mut d = dirty;
                                    d.set(true);
                                    let mut f = failed;
                                    f.set(None);
                                    let mut s = notice;
                                    s.set(None);
                                },
                            }
                            label { class: "acc-label", r#for: "acc-profile-language", "Language" }
                            select {
                                id: "acc-profile-language",
                                class: "acc-input",
                                disabled: locked,
                                aria_label: "Language",
                                onchange: move |e| {
                                    let mut l = draft_language;
                                    l.set(e.value());
                                    let mut d = dirty;
                                    d.set(true);
                                    let mut f = failed;
                                    f.set(None);
                                    let mut s = notice;
                                    s.set(None);
                                },
                                option { value: "en", selected: eff_language == "en", "en" }
                                option { value: "th", selected: eff_language == "th", "th" }
                            }
                            label { class: "acc-label", r#for: "acc-profile-appearance", "Appearance" }
                            select {
                                id: "acc-profile-appearance",
                                class: "acc-input",
                                disabled: locked,
                                aria_label: "Appearance",
                                onchange: move |e| {
                                    let mut a = draft_appearance;
                                    a.set(e.value());
                                    let mut d = dirty;
                                    d.set(true);
                                    let mut f = failed;
                                    f.set(None);
                                    let mut s = notice;
                                    s.set(None);
                                },
                                option { value: "system", selected: eff_appearance == "system", "system" }
                                option { value: "light", selected: eff_appearance == "light", "light" }
                                option { value: "dark", selected: eff_appearance == "dark", "dark" }
                            }
                            div { class: "acc-tools",
                                button {
                                    class: "acc-btn",
                                    disabled: locked || !dirty_now,
                                    onclick: move |_| submit.call(()),
                                    "Save profile"
                                }
                                if held {
                                    button {
                                        class: "acc-btn acc-btn-ghost",
                                        onclick: move |_| retry_write.call(()),
                                        "Retry original profile save"
                                    }
                                }
                            }
                            if busy {
                                p { class: "acc-muted", role: "status", "Working…" }
                            }
                            if let Some(error) = &failed_now {
                                p { class: "acc-error", role: "alert", "{error_line(error)}" }
                            }
                            if let Some(message) = &notice_now {
                                p { class: "acc-muted", role: "status", "{message}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RevokeAttempt {
    input: RevokeInput,
}

fn revoke_cb(
    attempt: Signal<Option<RevokeAttempt>>,
    failed: Signal<Option<AccountError>>,
    notice: Signal<Option<String>>,
    reason: Signal<String>,
    security: &Security,
    family: Option<String>,
) -> Callback<()> {
    let account_key = security.account_key.clone();
    let revision = security.revision.clone();
    Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let text = reason.read().clone();
        if let Some(message) = reason_issue(&text) {
            let mut f = failed;
            f.set(Some(AccountError::Invalid(message)));
            return;
        }
        let scope = if family.is_some() {
            RevokeScope::Family
        } else {
            RevokeScope::All
        };
        let Some(key) = mint_key(
            "account-security-revoke",
            &[
                &account_key,
                &revision,
                scope.wire(),
                family.as_deref().unwrap_or(""),
            ],
        ) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(RevokeAttempt {
            input: RevokeInput {
                account_key: account_key.clone(),
                expected_revision: revision.clone(),
                scope,
                family: family.clone(),
                reason: text,
                key,
            },
        }));
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
    })
}

#[allow(non_snake_case)]
pub fn SecurityRecord(port: Arc<dyn AccountPort>) -> Element {
    let first = port.clone();
    let security = use_resource(move || {
        let p = first.clone();
        async move { p.get_security().await }
    });
    let attempt = use_signal(|| None::<RevokeAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let notice = use_signal(|| None::<String>);
    let reason = use_signal(String::new);
    let write_port = port.clone();
    let revoke_write = use_resource(move || {
        let p = write_port.clone();
        async move {
            let current = attempt.read().clone();
            match current {
                Some(current) => Some((
                    current.input.key.clone(),
                    p.revoke_security(&current.input).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*revoke_write.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.input.key {
            return;
        }
        match result {
            Ok(revoked) => {
                let mut a = attempt;
                a.set(None);
                let mut n = notice;
                n.set(Some(revoked_line(&revoked)));
                let mut r = reason;
                r.set(String::new());
                let mut f = failed;
                f.set(None);
                let mut s = security;
                s.restart();
            }
            Err(error) => {
                if !retryable(&error) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let got = security.read();
    let ready = match view((*got).as_ref()) {
        View::Ready(data) => Some(data.clone()),
        View::Wait | View::Fail(_) => None,
    };
    let can = ready.as_ref().is_some_and(can_revoke);
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some()
        && failed_now.as_ref().is_some_and(retryable);
    let reason_now = reason.read().clone();
    let reason_ok = reason_issue(&reason_now).is_none();
    let notice_now = notice.read().clone();
    let retry_write = Callback::new(move |_: ()| {
        let mut w = revoke_write;
        w.restart();
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = security;
        r.restart();
    });
    let locked = !can || busy || held || !reason_ok;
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
                        let actions: Vec<(Row, Callback<()>)> = security
                            .families
                            .iter()
                            .zip(security_rows(security))
                            .map(|(family, row)| {
                                (
                                    row,
                                    revoke_cb(
                                        attempt,
                                        failed,
                                        notice,
                                        reason,
                                        security,
                                        Some(family.handle.clone()),
                                    ),
                                )
                            })
                            .collect();
                        let revoke_all =
                            revoke_cb(attempt, failed, notice, reason, security, None);
                        rsx! {
                            dl { class: "acc-fields",
                                {field("Authenticator", mfa)}
                                {field("Legacy sessions", &legacy)}
                            }
                            if !can {
                                p { class: "acc-muted", "Verify an authenticator code before revoking sessions." }
                            }
                            div { class: "acc-rows",
                                for (row, on_sign_out) in actions {
                                    div { class: "acc-row", key: "{row.id}",
                                        span { class: "acc-row-title", "{row.title}" }
                                        span { class: "acc-row-sub", "{row.sub}" }
                                        span { class: "acc-row-amount", "{row.amount}" }
                                        div { class: "acc-tools",
                                            button {
                                                class: "acc-btn acc-btn-ghost",
                                                disabled: locked,
                                                aria_label: "Sign out this sign-in",
                                                onclick: move |_| on_sign_out.call(()),
                                                "Sign out this sign-in"
                                            }
                                        }
                                    }
                                }
                            }
                            label { class: "acc-label", r#for: "acc-revoke-reason", "Security review reason" }
                            textarea {
                                id: "acc-revoke-reason",
                                class: "acc-input",
                                value: "{reason_now}",
                                rows: "2",
                                minlength: "3",
                                maxlength: "1000",
                                required: true,
                                disabled: busy || held,
                                aria_label: "Security review reason",
                                oninput: move |e| {
                                    let mut r = reason;
                                    r.set(e.value());
                                    let mut f = failed;
                                    f.set(None);
                                    let mut n = notice;
                                    n.set(None);
                                },
                            }
                            div { class: "acc-tools",
                                button {
                                    class: "acc-btn acc-btn-danger",
                                    disabled: locked,
                                    onclick: move |_| revoke_all.call(()),
                                    "Sign out all devices"
                                }
                                if held {
                                    button {
                                        class: "acc-btn",
                                        onclick: move |_| retry_write.call(()),
                                        "Retry original security request"
                                    }
                                }
                            }
                            if busy {
                                p { class: "acc-muted", role: "status", "Working…" }
                            }
                            if let Some(error) = &failed_now {
                                p { class: "acc-error", role: "alert", "{error_line(error)}" }
                            }
                            if let Some(message) = &notice_now {
                                p { class: "acc-muted", role: "status", "{message}" }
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

#[derive(Clone, Debug, PartialEq, Eq)]
struct ActivateAttempt {
    password: String,
    key: String,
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
    let attempt = use_signal(|| None::<ActivateAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let done = use_signal(|| false);
    let password = use_signal(String::new);
    let confirm = use_signal(String::new);
    let write_port = port.clone();
    let accept_token = token.clone();
    let accept_write = use_resource(move || {
        let p = write_port.clone();
        let token = accept_token.clone();
        async move {
            let current = attempt.read().clone();
            match current {
                Some(current) => Some((
                    current.key.clone(),
                    p.accept_invitation(&token, &current.password).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*accept_write.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(()) => {
                let mut a = attempt;
                a.set(None);
                let mut d = done;
                d.set(true);
                let mut f = failed;
                f.set(None);
            }
            Err(error) => {
                if !retryable(&error) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let got = invitation.read();
    let existing_now = match view((*got).as_ref()) {
        View::Ready(data) => Some(data.existing_account),
        View::Wait | View::Fail(_) => None,
    };
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let done_now = done.read().clone();
    let password_now = password.read().clone();
    let confirm_now = confirm.read().clone();
    let submit = {
        let token = token.clone();
        Callback::new(move |_: ()| {
            if done.read().clone() || attempt.read().is_some() {
                return;
            }
            let Some(existing) = existing_now else {
                return;
            };
            let current_password = password.read().clone();
            let current_confirm = confirm.read().clone();
            if let Some(message) =
                password_issue(existing, &current_password, &current_confirm)
            {
                let mut f = failed;
                f.set(Some(AccountError::Invalid(message)));
                return;
            }
            let Some(key) = mint_key("account-invitation-accept", &[&token]) else {
                let mut f = failed;
                f.set(Some(AccountError::Unavailable(
                    SECURE_KEY_TEXT.to_owned(),
                )));
                return;
            };
            let mut a = attempt;
            a.set(Some(ActivateAttempt {
                password: current_password,
                key,
            }));
            let mut f = failed;
            f.set(None);
        })
    };
    let retry_write = Callback::new(move |_: ()| {
        let mut w = accept_write;
        w.restart();
    });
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
                    View::Ready(invitation) => {
                        let existing = invitation.existing_account;
                        let password_label = if existing {
                            "Existing account password"
                        } else {
                            "Password"
                        };
                        let password_min = if existing { "1" } else { "12" };
                        let password_auto = if existing {
                            "current-password"
                        } else {
                            "new-password"
                        };
                        rsx! {
                            {invitation_block(invitation)}
                            if done_now {
                                p { class: "acc-muted", role: "status", "Account activated. Sign in to continue." }
                            } else {
                                label { class: "acc-label", r#for: "acc-password", "{password_label}" }
                                input {
                                    id: "acc-password",
                                    class: "acc-input",
                                    r#type: "password",
                                    autocomplete: "{password_auto}",
                                    minlength: "{password_min}",
                                    maxlength: "128",
                                    required: true,
                                    disabled: busy || held,
                                    value: "{password_now}",
                                    aria_label: "{password_label}",
                                    oninput: move |e| {
                                        let mut p = password;
                                        p.set(e.value());
                                        let mut f = failed;
                                        f.set(None);
                                    },
                                    onkeydown: move |e| {
                                        if e.key() == Key::Named(NamedKey::Enter) {
                                            e.prevent_default();
                                            submit.call(());
                                        }
                                    },
                                }
                                if !existing {
                                    label { class: "acc-label", r#for: "acc-confirm", "Confirm password" }
                                    input {
                                        id: "acc-confirm",
                                        class: "acc-input",
                                        r#type: "password",
                                        autocomplete: "new-password",
                                        minlength: "12",
                                        maxlength: "128",
                                        required: true,
                                        disabled: busy || held,
                                        value: "{confirm_now}",
                                        aria_label: "Confirm password",
                                        oninput: move |e| {
                                            let mut c = confirm;
                                            c.set(e.value());
                                            let mut f = failed;
                                            f.set(None);
                                        },
                                        onkeydown: move |e| {
                                            if e.key() == Key::Named(NamedKey::Enter) {
                                                e.prevent_default();
                                                submit.call(());
                                            }
                                        },
                                    }
                                }
                                div { class: "acc-tools",
                                    button {
                                        class: "acc-btn",
                                        disabled: busy || held,
                                        onclick: move |_| submit.call(()),
                                        "Activate account"
                                    }
                                    if held {
                                        button {
                                            class: "acc-btn acc-btn-ghost",
                                            onclick: move |_| retry_write.call(()),
                                            "Retry activation"
                                        }
                                    }
                                }
                                if busy {
                                    p { class: "acc-muted", role: "status", "Working…" }
                                }
                                if let Some(error) = &failed_now {
                                    p { class: "acc-error", role: "alert", "{error_line(error)}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RoleAttempt {
    input: RoleSelection,
}

fn select_cb(
    attempt: Signal<Option<RoleAttempt>>,
    failed: Signal<Option<AccountError>>,
    notice: Signal<Option<String>>,
    input: RoleSelection,
) -> Callback<()> {
    Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(key) = mint_key(
            "account-role-selection",
            &[
                &input.workspace_key,
                &input.assignment_id,
                &input.account_key,
            ],
        ) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(RoleAttempt {
            input: RoleSelection {
                key,
                ..input.clone()
            },
        }));
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
    })
}

#[allow(non_snake_case)]
pub fn RoleContext(port: Arc<dyn AccountPort>) -> Element {
    let first = port.clone();
    let ctx = use_resource(move || {
        let p = first.clone();
        async move { p.get_switcher_context(None).await }
    });
    let picked = use_signal(|| None::<String>);
    let roles_port = port.clone();
    let roles = use_resource(move || {
        let p = roles_port.clone();
        let key = picked.read().clone();
        async move {
            match key {
                Some(key) => Some(p.get_switcher_context(Some(&key)).await),
                None => None,
            }
        }
    });
    let attempt = use_signal(|| None::<RoleAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let notice = use_signal(|| None::<String>);
    let write_port = port.clone();
    let select_write = use_resource(move || {
        let p = write_port.clone();
        async move {
            let current = attempt.read().clone();
            match current {
                Some(current) => Some((
                    current.input.key.clone(),
                    p.select_role(&current.input).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*select_write.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.input.key {
            return;
        }
        match result {
            Ok(selected) => {
                let mut a = attempt;
                a.set(None);
                let mut n = notice;
                n.set(Some(role_selected_line(&selected)));
                let mut f = failed;
                f.set(None);
                let mut c = ctx;
                c.restart();
                let mut r = roles;
                r.restart();
            }
            Err(error) => {
                if !retryable(&error) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let notice_now = notice.read().clone();
    let retry_ctx = Callback::new(move |_: ()| {
        let mut r = ctx;
        r.restart();
    });
    let retry_roles = Callback::new(move |_: ()| {
        let mut r = roles;
        r.restart();
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = select_write;
        w.restart();
    });
    let locked = busy || held;
    let picked_now = picked.read().clone();
    let got = ctx.read();
    let got_roles = roles.read();
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Work role")}
            section { class: "acc-card", aria_label: "Work role",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_ctx),
                    View::Ready(ctx_data) => {
                        let provider_block = match &ctx_data.provider {
                            Some(provider) => {
                                let rev = provider.revision.to_string();
                                rsx! {
                                    {field("Platform role", &provider.selected_id)}
                                    {field("Platform revision", &rev)}
                                }
                            }
                            None => rsx! {},
                        };
                        let provider_picks: Vec<(Row, Callback<()>, bool)> =
                            match &ctx_data.provider {
                                Some(provider) => provider
                                    .choices
                                    .iter()
                                    .map(|choice| {
                                        (
                                            provider_row(provider, choice),
                                            select_cb(
                                                attempt,
                                                failed,
                                                notice,
                                                provider_selection(provider, choice),
                                            ),
                                            choice.id == provider.selected_id,
                                        )
                                    })
                                    .collect(),
                                None => Vec::new(),
                            };
                        let picks: Vec<(Row, Callback<()>)> = ctx_data
                            .workspaces
                            .iter()
                            .map(|workspace| {
                                let key = workspace.key.clone();
                                let cb = Callback::new(move |_: ()| {
                                    let mut pk = picked;
                                    pk.set(Some(key.clone()));
                                    let mut a = attempt;
                                    a.set(None);
                                    let mut f = failed;
                                    f.set(None);
                                    let mut n = notice;
                                    n.set(None);
                                    let mut r = roles;
                                    r.restart();
                                });
                                (workspace_row(workspace), cb)
                            })
                            .collect();
                        rsx! {
                            dl { class: "acc-fields",
                                {field("Name", &ctx_data.user.name)}
                                {field("Email", &ctx_data.user.email)}
                                {provider_block}
                            }
                            if !provider_picks.is_empty() {
                                div { class: "acc-rows",
                                    for (row, on_select, selected) in provider_picks {
                                        div { class: "acc-row", key: "{row.id}",
                                            span { class: "acc-row-title", "{row.title}" }
                                            span { class: "acc-row-sub", "{row.sub}" }
                                            span { class: "acc-row-amount", "{row.amount}" }
                                            div { class: "acc-tools",
                                                button {
                                                    class: "acc-btn",
                                                    disabled: locked || selected,
                                                    aria_label: "Use this Platform role",
                                                    onclick: move |_| on_select.call(()),
                                                    "Use this role"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            p { class: "acc-muted",
                                "Each role is evaluated separately. Choose a workspace, then use one of its roles."
                            }
                            if ctx_data.workspaces.is_empty() {
                                div { class: "acc-empty",
                                    p { class: "acc-empty-title", "No workspaces yet" }
                                    p { class: "acc-muted",
                                        "Your account is signed in. Ask your company administrator to arrange reviewed access."
                                    }
                                }
                            } else {
                                div { class: "acc-rows",
                                    for (row, on_pick) in picks {
                                        div { class: "acc-row", key: "{row.id}",
                                            span { class: "acc-row-title", "{row.title}" }
                                            span { class: "acc-row-sub", "{row.sub}" }
                                            span { class: "acc-row-amount", "{row.amount}" }
                                            div { class: "acc-tools",
                                                button {
                                                    class: "acc-btn acc-btn-ghost",
                                                    disabled: locked,
                                                    aria_label: "Show roles for this workspace",
                                                    onclick: move |_| on_pick.call(()),
                                                    "Show roles"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            if picked_now.is_some() {
                                match view((*got_roles).as_ref().and_then(|inner| inner.as_ref())) {
                                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                                    View::Fail(error) => fail_block(error, retry_roles),
                                    View::Ready(rc) => {
                                        match &rc.workspace {
                                            None => rsx! {
                                                p { class: "acc-muted", role: "status",
                                                    "This workspace is no longer available. Choose another workspace."
                                                }
                                            },
                                            Some(workspace) => {
                                                let selects: Vec<(Row, Callback<()>, bool)> = rc
                                                    .roles
                                                    .iter()
                                                    .map(|role| {
                                                        let input = RoleSelection {
                                                            workspace_key: workspace.key.clone(),
                                                            assignment_id: role.id.clone(),
                                                            revision: rc.revision,
                                                            version: role.version.clone(),
                                                            account_key: rc.user.id.clone(),
                                                            key: String::new(),
                                                        };
                                                        (
                                                            role_row(role),
                                                            select_cb(attempt, failed, notice, input),
                                                            role.selected,
                                                        )
                                                    })
                                                    .collect();
                                                rsx! {
                                                    div { class: "acc-rows",
                                                        for (row, on_select, selected) in selects {
                                                            div { class: "acc-row", key: "{row.id}",
                                                                span { class: "acc-row-title", "{row.title}" }
                                                                span { class: "acc-row-sub", "{row.sub}" }
                                                                span { class: "acc-row-amount", "{row.amount}" }
                                                                div { class: "acc-tools",
                                                                    button {
                                                                        class: "acc-btn",
                                                                        disabled: locked || selected,
                                                                        aria_label: "Use this role",
                                                                        onclick: move |_| on_select.call(()),
                                                                        "Use this role"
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
                }
                if busy {
                    p { class: "acc-muted", role: "status", "Working…" }
                }
                if let Some(error) = &failed_now {
                    p { class: "acc-error", role: "alert", "{error_line(error)}" }
                }
                if let Some(message) = &notice_now {
                    p { class: "acc-muted", role: "status", "{message}" }
                }
                if held {
                    div { class: "acc-tools",
                        button {
                            class: "acc-btn acc-btn-ghost",
                            onclick: move |_| retry_write.call(()),
                            "Retry role selection"
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct QuickAttempt {
    input: QuickSave,
}

#[allow(non_snake_case)]
pub fn QuickAccessShelf(
    port: Arc<dyn AccountPort>,
    area: QuickArea,
    from: Option<String>,
    has_workspace: bool,
    has_roles: bool,
) -> Element {
    let items = quick_items(area, has_workspace, has_roles);
    let gated = !quick_from_ok(area, from.as_deref());
    let first = port.clone();
    let load_from = from.clone();
    let load = use_resource(move || {
        let p = first.clone();
        let f = load_from.clone();
        async move { p.get_quick_access(area, f.as_deref()).await }
    });
    let attempt = use_signal(|| None::<QuickAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let notice = use_signal(|| None::<String>);
    let selected = use_signal(|| None::<Vec<String>>);
    let write_port = port.clone();
    let save_write = use_resource(move || {
        let p = write_port.clone();
        async move {
            let current = attempt.read().clone();
            match current {
                Some(current) => Some((
                    current.input.key.clone(),
                    p.save_quick_access(&current.input).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*save_write.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.input.key {
            return;
        }
        match result {
            Ok(saved) => {
                let mut a = attempt;
                a.set(None);
                let mut n = notice;
                n.set(Some(quick_saved_line(&saved)));
                let mut f = failed;
                f.set(None);
                let mut s = selected;
                s.set(None);
                let mut r = load;
                r.restart();
            }
            Err(error) => {
                let conflict = matches!(error, AccountError::Conflict(_));
                if !retryable(&error) || conflict {
                    let mut a = attempt;
                    a.set(None);
                }
                if conflict {
                    let mut s = selected;
                    s.set(None);
                    let mut r = load;
                    r.restart();
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let got = load.read();
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let notice_now = notice.read().clone();
    let selected_now = selected.read().clone();
    let retry_load = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = save_write;
        w.restart();
    });
    rsx! {
        section { class: "acc-card", aria_label: "Quick access",
            p { class: "acc-empty-title", "Quick access" }
            if gated {
                p { class: "acc-muted", "Select a current workspace to save your shortcuts." }
            }
            if !gated {
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_load),
                    View::Ready(current) => {
                        let saved_pins: Vec<String> = quick_pins(current)
                            .into_iter()
                            .filter(|pin| items.iter().any(|item| item.id == pin.as_str()))
                            .collect();
                        let eff = selected_now.clone().unwrap_or_else(|| saved_pins.clone());
                        let dirty_now = quick_dirty(&saved_pins, &eff);
                        let issue_now = quick_issue(&eff, &items);
                        let toggles: Vec<(Row, bool, Callback<()>)> = items
                            .iter()
                            .map(|item| {
                                let on = eff.iter().any(|pin| pin == item.id);
                                let base = eff.clone();
                                let id = item.id.to_owned();
                                let cb = Callback::new(move |_: ()| {
                                    let mut s = selected;
                                    s.set(Some(toggle_pin(&base, &id)));
                                    let mut f = failed;
                                    f.set(None);
                                    let mut n = notice;
                                    n.set(None);
                                });
                                (quick_row(item), on, cb)
                            })
                            .collect();
                        let submit = {
                            let version = current.version;
                            let submit_from = from.clone();
                            Callback::new(move |_: ()| {
                                if attempt.read().is_some() {
                                    return;
                                }
                                let pins = selected.read().clone().unwrap_or_default();
                                let catalogue = quick_items(area, has_workspace, has_roles);
                                if let Some(message) = quick_issue(&pins, &catalogue) {
                                    let mut f = failed;
                                    f.set(Some(AccountError::Invalid(message)));
                                    return;
                                }
                                let Some(key) = mint_key(
                                    "account-quick-access",
                                    &[area.wire(), submit_from.as_deref().unwrap_or("")],
                                ) else {
                                    let mut f = failed;
                                    f.set(Some(AccountError::Unavailable(
                                        SECURE_KEY_TEXT.to_owned(),
                                    )));
                                    return;
                                };
                                let mut a = attempt;
                                a.set(Some(QuickAttempt {
                                    input: QuickSave {
                                        area,
                                        from: submit_from.clone(),
                                        pinned_ids: Some(pins),
                                        expected_version: version,
                                        key,
                                    },
                                }));
                                let mut f = failed;
                                f.set(None);
                                let mut n = notice;
                                n.set(None);
                            })
                        };
                        rsx! {
                            div { class: "acc-rows",
                                for (row, on, on_toggle) in toggles {
                                    div { class: "acc-row", key: "{row.id}",
                                        input {
                                            class: "acc-check",
                                            r#type: "checkbox",
                                            checked: on,
                                            disabled: busy || held,
                                            aria_label: "{row.title}",
                                            onchange: move |_| on_toggle.call(()),
                                        }
                                        span { class: "acc-row-title", "{row.title}" }
                                        span { class: "acc-row-sub", "{row.sub}" }
                                        span { class: "acc-row-amount", "{row.amount}" }
                                    }
                                }
                            }
                            div { class: "acc-tools",
                                button {
                                    class: "acc-btn",
                                    disabled: busy || held || !dirty_now || issue_now.is_some(),
                                    onclick: move |_| submit.call(()),
                                    "Save shortcuts"
                                }
                            }
                            if dirty_now {
                                if let Some(message) = &issue_now {
                                    p { class: "acc-error", role: "alert", "{message}" }
                                }
                            }
                        }
                    }
                }
            }
            if busy {
                p { class: "acc-muted", role: "status", "Working…" }
            }
            if let Some(error) = &failed_now {
                p { class: "acc-error", role: "alert", "{error_line(error)}" }
            }
            if let Some(message) = &notice_now {
                p { class: "acc-muted", role: "status", "{message}" }
            }
            if held {
                div { class: "acc-tools",
                    button {
                        class: "acc-btn acc-btn-ghost",
                        onclick: move |_| retry_write.call(()),
                        "Retry original shortcut save"
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn FirstAdministratorRecord(_port: Arc<dyn AccountPort>) -> Element {
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("First administrator")}
            section { class: "acc-card", aria_label: "First administrator",
                p { class: "acc-muted",
                    "Bootstrap runs from the operator host with "
                    code { "erpx-server first-admin" }
                    ". The browser never creates the first administrator."
                }
                p { class: "acc-muted",
                    "After bootstrap, sign in with the created administrator account."
                }
            }
        }
    }
}
