use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    AccountError, AccountPort, Assignment, CreatedFirstAdmin, Decision, DeviceAccount,
    DeviceAccounts, DeviceSelection, EmergencyAccessRow, EmergencyActivated, EmergencyInput,
    EmergencyRevoked, EmergencyStatus, Family, Invitation, ListedSession, MfaEnrollment,
    MfaVerified, Profile, ProfileSave, ProviderChoice, ProviderContext, QuickAccess, QuickArea,
    QuickSave, RevokeInput, RevokeScope, Revoked, RoleSelected, RoleSelection, RoleVersion,
    Security, SessionReceipt, SessionRevoke, SwitcherRole, SwitcherWorkspace, TimePreference,
    TimePreferenceSave, quick_from_ok, reason_chars,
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

pub fn code_issue(code: &str) -> Option<String> {
    if code.chars().count() == 6 && code.bytes().all(|byte| byte.is_ascii_digit()) {
        None
    } else {
        Some("Enter a six-digit authenticator code.".to_owned())
    }
}

pub fn enrolled_line(_enrollment: &MfaEnrollment) -> String {
    "Add the setup key to your authenticator, then verify a code.".to_owned()
}

pub fn verified_line(verified: &MfaVerified) -> String {
    format!(
        "Authenticator verified until {}. Sensitive actions are available for five minutes.",
        verified.verified_until
    )
}

pub fn emergency_issue(company_id: &str, reason: &str) -> Option<String> {
    if company_id.trim().is_empty() || company_id.chars().count() > 160 {
        return Some("Choose the Company and Holding for emergency access.".to_owned());
    }
    if !(10..=1000).contains(&reason_chars(reason)) {
        return Some("Describe the reviewed emergency reason.".to_owned());
    }
    None
}

pub fn emergency_row(row: &EmergencyAccessRow) -> Row {
    Row {
        id: match &row.holding_slug {
            Some(slug) => format!("{}:{}", slug, row.company_id),
            None => format!("platform:{}", row.company_id),
        },
        title: row.scope_label.clone(),
        sub: row.reason.clone(),
        amount: row.expires_at.to_string(),
    }
}

pub fn emergency_activated_line(activated: &EmergencyActivated) -> String {
    activated.message.clone()
}

pub fn emergency_revoked_line(revoked: &EmergencyRevoked) -> String {
    revoked.message.clone()
}

pub fn emergency_unavailable_line(status: &EmergencyStatus) -> Option<String> {
    if status.unavailable_scopes.is_empty() {
        None
    } else {
        Some(format!(
            "Status could not be checked for: {}",
            status.unavailable_scopes.join(", ")
        ))
    }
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

pub fn device_row(account: &DeviceAccount) -> Row {
    Row {
        id: account.handle.clone(),
        title: account.name.clone(),
        sub: account.email.clone(),
        amount: if account.current {
            "Current account".to_owned()
        } else {
            "Saved account".to_owned()
        },
    }
}

pub fn device_rows(devices: &DeviceAccounts) -> Vec<Row> {
    devices.accounts.iter().map(device_row).collect()
}

pub fn can_select_device(account: &DeviceAccount) -> bool {
    !account.current
}

pub fn device_selection(account: &DeviceAccount, revision: i64) -> DeviceSelection {
    DeviceSelection {
        handle: account.handle.clone(),
        revision,
    }
}

pub fn device_selected_line(_devices: &DeviceAccounts) -> String {
    "This device now uses the selected saved account.".to_owned()
}

pub fn session_row(session: &ListedSession) -> Row {
    Row {
        id: session.id.clone(),
        title: session
            .user_agent
            .clone()
            .unwrap_or_else(|| "Unknown device".to_owned()),
        sub: session
            .ip_address
            .clone()
            .unwrap_or_else(|| "Unknown network".to_owned()),
        amount: session.expires_at.clone(),
    }
}

pub fn session_rows(sessions: &[ListedSession]) -> Vec<Row> {
    sessions.iter().map(session_row).collect()
}

pub fn can_revoke_others(sessions: &[ListedSession]) -> bool {
    sessions.len() > 1
}

pub fn can_revoke_all(sessions: &[ListedSession]) -> bool {
    !sessions.is_empty()
}

pub fn others_signed_out_line(_receipt: &SessionReceipt) -> String {
    "Other sign-ins signed out. This sign-in stays signed in.".to_owned()
}

pub fn all_signed_out_line(_receipt: &SessionReceipt) -> String {
    "All sign-ins signed out. Sign in again to continue.".to_owned()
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

fn time_zone_ok(value: &str) -> bool {
    if value.is_empty() || value.chars().count() > 80 {
        return false;
    }
    let chars_ok = value.bytes().all(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'_' | b'-' | b'+' | b'.')
    });
    (value == "UTC" || value.contains('/')) && chars_ok
}

pub fn time_issue(mode: &str, time_zone: Option<&str>, hour_cycle: &str) -> Option<String> {
    if !matches!(mode, "system" | "manual") || !matches!(hour_cycle, "h12" | "h23") {
        return Some("Review your time settings.".to_owned());
    }
    let zone_msg = "Choose a valid IANA timezone for Manual mode.".to_owned();
    match mode {
        "system" => time_zone.is_some().then_some(zone_msg),
        _ => match time_zone {
            Some(zone) if time_zone_ok(zone) => None,
            _ => Some(zone_msg),
        },
    }
}

pub fn time_saved_line(preference: &TimePreference) -> String {
    format!("Time settings saved. Version {}.", preference.version)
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

pub fn first_admin_issue(name: &str, email: &str, password: &str, confirm: &str) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 100 || trimmed.chars().any(char::is_control)
    {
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
                Some(current) => {
                    Some((current.input.clone(), p.save_profile(&current.input).await))
                }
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
struct TimeSaveAttempt {
    input: TimePreferenceSave,
}

#[allow(non_snake_case)]
pub fn TimePreferenceRecord(port: Arc<dyn AccountPort>, user_id: String) -> Element {
    let first = port.clone();
    let first_user = user_id.clone();
    let preference = use_resource(move || {
        let p = first.clone();
        let u = first_user.clone();
        async move { p.get_time_preference(&u).await }
    });
    let attempt = use_signal(|| None::<TimeSaveAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let notice = use_signal(|| None::<String>);
    let draft_mode = use_signal(String::new);
    let draft_zone = use_signal(String::new);
    let draft_hour = use_signal(String::new);
    let dirty = use_signal(|| false);
    let write_port = port.clone();
    let save_write = use_resource(move || {
        let p = write_port.clone();
        async move {
            let current = attempt.read().clone();
            match current {
                Some(current) => Some((
                    current.input.clone(),
                    p.save_time_preference(&current.input).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        if attempt.read().is_some() || dirty.read().clone() {
            return;
        }
        let got = preference.read();
        if let View::Ready(current) = view((*got).as_ref()) {
            if draft_mode.read().clone() != current.mode {
                let mut m = draft_mode;
                m.set(current.mode.clone());
            }
            let zone = current.time_zone.clone().unwrap_or_default();
            if draft_zone.read().clone() != zone {
                let mut z = draft_zone;
                z.set(zone);
            }
            if draft_hour.read().clone() != current.hour_cycle {
                let mut h = draft_hour;
                h.set(current.hour_cycle.clone());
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
                n.set(Some(time_saved_line(&saved)));
                let mut f = failed;
                f.set(None);
                let mut d = dirty;
                d.set(false);
                let mut r = preference;
                r.restart();
            }
            Err(error) => {
                let conflict = matches!(error, AccountError::Conflict(_));
                if !retryable(&error) || conflict {
                    let mut a = attempt;
                    a.set(None);
                }
                if conflict {
                    let mut r = preference;
                    r.restart();
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let got = preference.read();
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
        let mut r = preference;
        r.restart();
    });
    let locked = busy || held;
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Time settings")}
            section { class: "acc-card", aria_label: "Time settings",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(current) => {
                        let version = current.version.to_string();
                        let baseline_mode = current.mode.clone();
                        let baseline_zone = current.time_zone.clone().unwrap_or_default();
                        let baseline_hour = current.hour_cycle.clone();
                        let baseline_version = current.version;
                        let eff_mode = if dirty_now {
                            draft_mode.read().clone()
                        } else {
                            baseline_mode.clone()
                        };
                        let eff_zone = if dirty_now {
                            draft_zone.read().clone()
                        } else {
                            baseline_zone.clone()
                        };
                        let eff_hour = if dirty_now {
                            draft_hour.read().clone()
                        } else {
                            baseline_hour.clone()
                        };
                        let submit = {
                            let submit_user = user_id.clone();
                            let submit_mode = eff_mode.clone();
                            let submit_zone = eff_zone.clone();
                            let submit_hour = eff_hour.clone();
                            Callback::new(move |_: ()| {
                                if attempt.read().is_some() {
                                    return;
                                }
                                let mode = if dirty.read().clone() {
                                    draft_mode.read().clone()
                                } else {
                                    submit_mode.clone()
                                };
                                let zone_text = if dirty.read().clone() {
                                    draft_zone.read().clone()
                                } else {
                                    submit_zone.clone()
                                };
                                let hour = if dirty.read().clone() {
                                    draft_hour.read().clone()
                                } else {
                                    submit_hour.clone()
                                };
                                let zone_opt = if mode == "manual" {
                                    Some(zone_text)
                                } else {
                                    None
                                };
                                if let Some(message) =
                                    time_issue(&mode, zone_opt.as_deref(), &hour)
                                {
                                    let mut f = failed;
                                    f.set(Some(AccountError::Invalid(message)));
                                    return;
                                }
                                let Some(key) = mint_key(
                                    "account-time-preference",
                                    &[
                                        &submit_user,
                                        &mode,
                                        zone_opt.as_deref().unwrap_or(""),
                                        &hour,
                                        &baseline_version.to_string(),
                                    ],
                                ) else {
                                    let mut f = failed;
                                    f.set(Some(AccountError::Unavailable(
                                        SECURE_KEY_TEXT.to_owned(),
                                    )));
                                    return;
                                };
                                let mut a = attempt;
                                a.set(Some(TimeSaveAttempt {
                                    input: TimePreferenceSave {
                                        user_id: submit_user.clone(),
                                        mode,
                                        time_zone: zone_opt,
                                        hour_cycle: hour,
                                        expected_version: baseline_version,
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
                            dl { class: "acc-fields",
                                {field("Time settings version", &version)}
                            }
                            label { class: "acc-label", r#for: "acc-time-mode", "Mode" }
                            select {
                                id: "acc-time-mode",
                                class: "acc-input",
                                disabled: locked,
                                aria_label: "Mode",
                                onchange: move |e| {
                                    let mut m = draft_mode;
                                    m.set(e.value());
                                    let mut d = dirty;
                                    d.set(true);
                                    let mut f = failed;
                                    f.set(None);
                                    let mut s = notice;
                                    s.set(None);
                                },
                                option { value: "system", selected: eff_mode == "system", "System" }
                                option { value: "manual", selected: eff_mode == "manual", "Manual" }
                            }
                            label { class: "acc-label", r#for: "acc-time-zone", "Time zone" }
                            input {
                                id: "acc-time-zone",
                                class: "acc-input",
                                r#type: "text",
                                placeholder: "Asia/Bangkok",
                                maxlength: "80",
                                disabled: locked || eff_mode == "system",
                                value: "{eff_zone}",
                                aria_label: "Time zone",
                                oninput: move |e| {
                                    let mut z = draft_zone;
                                    z.set(e.value());
                                    let mut d = dirty;
                                    d.set(true);
                                    let mut f = failed;
                                    f.set(None);
                                    let mut s = notice;
                                    s.set(None);
                                },
                            }
                            label { class: "acc-label", r#for: "acc-time-hour", "Hour cycle" }
                            select {
                                id: "acc-time-hour",
                                class: "acc-input",
                                disabled: locked,
                                aria_label: "Hour cycle",
                                onchange: move |e| {
                                    let mut h = draft_hour;
                                    h.set(e.value());
                                    let mut d = dirty;
                                    d.set(true);
                                    let mut f = failed;
                                    f.set(None);
                                    let mut s = notice;
                                    s.set(None);
                                },
                                option { value: "h23", selected: eff_hour == "h23", "24 hour" }
                                option { value: "h12", selected: eff_hour == "h12", "12 hour" }
                            }
                            div { class: "acc-tools",
                                button {
                                    class: "acc-btn",
                                    disabled: locked || !dirty_now,
                                    onclick: move |_| submit.call(()),
                                    "Save time settings"
                                }
                                if held {
                                    button {
                                        class: "acc-btn acc-btn-ghost",
                                        onclick: move |_| retry_write.call(()),
                                        "Retry original time settings save"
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

#[derive(Clone, Debug, PartialEq, Eq)]
struct MfaEnrollAttempt {
    seq: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MfaVerifyAttempt {
    code: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct EmergencyAttempt {
    input: EmergencyInput,
    activate: bool,
}

fn emergency_cb(
    attempt: Signal<Option<EmergencyAttempt>>,
    failed: Signal<Option<AccountError>>,
    notice: Signal<Option<String>>,
    holding_slug: Option<String>,
    company_id: String,
    reason: String,
    activate: bool,
) -> Callback<()> {
    Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        if let Some(message) = emergency_issue(&company_id, &reason) {
            let mut f = failed;
            f.set(Some(AccountError::Invalid(message)));
            return;
        }
        let namespace = if activate {
            "account-emergency-activate"
        } else {
            "account-emergency-revoke"
        };
        let Some(key) = mint_key(
            namespace,
            &[
                holding_slug.as_deref().unwrap_or(""),
                &company_id,
                reason.trim(),
            ],
        ) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(EmergencyAttempt {
            input: EmergencyInput {
                holding_slug: holding_slug.clone(),
                company_id: company_id.clone(),
                reason: reason.clone(),
                key,
            },
            activate,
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
    let emergency_port = port.clone();
    let emergency = use_resource(move || {
        let p = emergency_port.clone();
        async move { p.get_emergency().await }
    });
    let enroll_attempt = use_signal(|| None::<MfaEnrollAttempt>);
    let enroll_seq = use_signal(|| 0u32);
    let enroll_failed = use_signal(|| None::<AccountError>);
    let enroll_notice = use_signal(|| None::<String>);
    let secret = use_signal(|| None::<MfaEnrollment>);
    let mfa_port = port.clone();
    let enroll_write = use_resource(move || {
        let p = mfa_port.clone();
        async move {
            let current = enroll_attempt.read().clone();
            match current {
                Some(current) => Some((current.seq, p.enroll_mfa().await)),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = enroll_attempt.read().clone() else {
            return;
        };
        let outcome = (*enroll_write.read()).clone();
        let Some(Some((came_seq, result))) = outcome else {
            return;
        };
        if came_seq != current.seq {
            return;
        }
        match result {
            Ok(enrolled) => {
                let mut a = enroll_attempt;
                a.set(None);
                let mut s = secret;
                s.set(Some(enrolled.clone()));
                let mut n = enroll_notice;
                n.set(Some(enrolled_line(&enrolled)));
                let mut f = enroll_failed;
                f.set(None);
            }
            Err(error) => {
                if !retryable(&error) {
                    let mut a = enroll_attempt;
                    a.set(None);
                }
                let mut f = enroll_failed;
                f.set(Some(error));
            }
        }
    });
    let code = use_signal(String::new);
    let verify_attempt = use_signal(|| None::<MfaVerifyAttempt>);
    let verify_failed = use_signal(|| None::<AccountError>);
    let verify_notice = use_signal(|| None::<String>);
    let verify_port = port.clone();
    let verify_write = use_resource(move || {
        let p = verify_port.clone();
        async move {
            let current = verify_attempt.read().clone();
            match current {
                Some(current) => Some((current.code.clone(), p.verify_mfa(&current.code).await)),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = verify_attempt.read().clone() else {
            return;
        };
        let outcome = (*verify_write.read()).clone();
        let Some(Some((came_code, result))) = outcome else {
            return;
        };
        if came_code != current.code {
            return;
        }
        match result {
            Ok(verified) => {
                let mut a = verify_attempt;
                a.set(None);
                let mut s = secret;
                s.set(None);
                let mut n = verify_notice;
                n.set(Some(verified_line(&verified)));
                let mut f = verify_failed;
                f.set(None);
                let mut sec = security;
                sec.restart();
            }
            Err(error) => {
                if !retryable(&error) {
                    let mut a = verify_attempt;
                    a.set(None);
                }
                let mut f = verify_failed;
                f.set(Some(error));
            }
        }
    });
    let em_attempt = use_signal(|| None::<EmergencyAttempt>);
    let em_failed = use_signal(|| None::<AccountError>);
    let em_notice = use_signal(|| None::<String>);
    let em_company = use_signal(String::new);
    let em_holding = use_signal(String::new);
    let em_reason = use_signal(String::new);
    let em_port = port.clone();
    let em_write = use_resource(move || {
        let p = em_port.clone();
        async move {
            let current = em_attempt.read().clone();
            match current {
                Some(current) => {
                    let result = if current.activate {
                        p.activate_emergency(&current.input)
                            .await
                            .map(|done| emergency_activated_line(&done))
                    } else {
                        p.revoke_emergency(&current.input)
                            .await
                            .map(|done| emergency_revoked_line(&done))
                    };
                    Some(((current.activate, current.input.key.clone()), result))
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = em_attempt.read().clone() else {
            return;
        };
        let outcome = (*em_write.read()).clone();
        let Some(Some((came, result))) = outcome else {
            return;
        };
        if came != (current.activate, current.input.key.clone()) {
            return;
        }
        match result {
            Ok(line) => {
                let was_activate = current.activate;
                let mut a = em_attempt;
                a.set(None);
                if was_activate {
                    let mut c = em_company;
                    c.set(String::new());
                    let mut h = em_holding;
                    h.set(String::new());
                    let mut r = em_reason;
                    r.set(String::new());
                }
                let mut n = em_notice;
                n.set(Some(line));
                let mut f = em_failed;
                f.set(None);
                let mut e = emergency;
                e.restart();
            }
            Err(error) => {
                if !retryable(&error) {
                    let mut a = em_attempt;
                    a.set(None);
                }
                let mut f = em_failed;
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
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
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
    let enroll_failed_now = enroll_failed.read().clone();
    let enroll_busy = enroll_attempt.read().is_some() && enroll_failed_now.is_none();
    let enroll_held =
        enroll_attempt.read().is_some() && enroll_failed_now.as_ref().is_some_and(retryable);
    let enroll_notice_now = enroll_notice.read().clone();
    let secret_now = secret.read().clone();
    let code_now = code.read().clone();
    let verify_failed_now = verify_failed.read().clone();
    let verify_busy = verify_attempt.read().is_some() && verify_failed_now.is_none();
    let verify_held =
        verify_attempt.read().is_some() && verify_failed_now.as_ref().is_some_and(retryable);
    let verify_notice_now = verify_notice.read().clone();
    let em_failed_now = em_failed.read().clone();
    let em_busy = em_attempt.read().is_some() && em_failed_now.is_none();
    let em_held = em_attempt.read().is_some() && em_failed_now.as_ref().is_some_and(retryable);
    let em_notice_now = em_notice.read().clone();
    let em_company_now = em_company.read().clone();
    let em_holding_now = em_holding.read().clone();
    let em_reason_now = em_reason.read().clone();
    let em_issue = emergency_issue(&em_company_now, &em_reason_now);
    let em_locked = em_busy || em_held;
    let mfa_locked = enroll_busy || enroll_held || verify_busy || verify_held;
    let em_got = emergency.read();
    let enroll_retry = Callback::new(move |_: ()| {
        let mut w = enroll_write;
        w.restart();
    });
    let verify_retry = Callback::new(move |_: ()| {
        let mut w = verify_write;
        w.restart();
    });
    let em_retry_write = Callback::new(move |_: ()| {
        let mut w = em_write;
        w.restart();
    });
    let em_retry = Callback::new(move |_: ()| {
        let mut e = emergency;
        e.restart();
    });
    let enroll_cb = Callback::new(move |_: ()| {
        if enroll_attempt.read().is_some() {
            return;
        }
        let seq = enroll_seq.read().clone() + 1;
        let mut s = enroll_seq;
        s.set(seq);
        let mut a = enroll_attempt;
        a.set(Some(MfaEnrollAttempt { seq }));
        let mut f = enroll_failed;
        f.set(None);
        let mut n = enroll_notice;
        n.set(None);
    });
    let verify_cb = Callback::new(move |_: ()| {
        if verify_attempt.read().is_some() {
            return;
        }
        let text = code.read().clone();
        if let Some(message) = code_issue(&text) {
            let mut f = verify_failed;
            f.set(Some(AccountError::Invalid(message)));
            return;
        }
        let mut a = verify_attempt;
        a.set(Some(MfaVerifyAttempt { code: text }));
        let mut f = verify_failed;
        f.set(None);
        let mut n = verify_notice;
        n.set(None);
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
                        let em_view = view((*em_got).as_ref());
                        let em_rows: Vec<(Row, Callback<()>)> = match &em_view {
                            View::Ready(status) => status
                                .access
                                .iter()
                                .map(|row| {
                                    (
                                        emergency_row(row),
                                        emergency_cb(
                                            em_attempt,
                                            em_failed,
                                            em_notice,
                                            row.holding_slug.clone(),
                                            row.company_id.clone(),
                                            "Temporary access is no longer required.".to_owned(),
                                            false,
                                        ),
                                    )
                                })
                                .collect(),
                            View::Wait | View::Fail(_) => Vec::new(),
                        };
                        let activate_cb = emergency_cb(
                            em_attempt,
                            em_failed,
                            em_notice,
                            if em_holding_now.is_empty() {
                                None
                            } else {
                                Some(em_holding_now.clone())
                            },
                            em_company_now.clone(),
                            em_reason_now.clone(),
                            true,
                        );
                        rsx! {
                            dl { class: "acc-fields",
                                {field("Authenticator", mfa)}
                                {field("Legacy sessions", &legacy)}
                            }
                            if !can {
                                p { class: "acc-muted", "Verify an authenticator code before revoking sessions." }
                            }
                            h2 { class: "acc-h", "Authenticator" }
                            if let Some(enrolled) = &secret_now {
                                p { class: "acc-muted", "Setup key: "
                                    code { "{enrolled.secret}" }
                                }
                            }
                            label { class: "acc-label", r#for: "acc-mfa-code", "Six-digit code" }
                            input {
                                id: "acc-mfa-code",
                                class: "acc-input",
                                r#type: "text",
                                autocomplete: "one-time-code",
                                inputmode: "numeric",
                                maxlength: "6",
                                required: true,
                                disabled: mfa_locked,
                                value: "{code_now}",
                                aria_label: "Six-digit code",
                                oninput: move |e| {
                                    let mut c = code;
                                    c.set(e.value());
                                    let mut f = verify_failed;
                                    f.set(None);
                                    let mut n = verify_notice;
                                    n.set(None);
                                },
                            }
                            div { class: "acc-tools",
                                button {
                                    class: "acc-btn acc-btn-ghost",
                                    disabled: mfa_locked,
                                    onclick: move |_| enroll_cb.call(()),
                                    "Set up authenticator"
                                }
                                button {
                                    class: "acc-btn",
                                    disabled: mfa_locked || code_issue(&code_now).is_some(),
                                    onclick: move |_| verify_cb.call(()),
                                    "Verify code"
                                }
                                if enroll_held {
                                    button {
                                        class: "acc-btn acc-btn-ghost",
                                        onclick: move |_| enroll_retry.call(()),
                                        "Retry original authenticator setup"
                                    }
                                }
                                if verify_held {
                                    button {
                                        class: "acc-btn acc-btn-ghost",
                                        onclick: move |_| verify_retry.call(()),
                                        "Retry original verification"
                                    }
                                }
                            }
                            if enroll_busy || verify_busy {
                                p { class: "acc-muted", role: "status", "Working…" }
                            }
                            if let Some(error) = &enroll_failed_now {
                                p { class: "acc-error", role: "alert", "{error_line(error)}" }
                            }
                            if let Some(error) = &verify_failed_now {
                                p { class: "acc-error", role: "alert", "{error_line(error)}" }
                            }
                            if let Some(message) = &enroll_notice_now {
                                p { class: "acc-muted", role: "status", "{message}" }
                            }
                            if let Some(message) = &verify_notice_now {
                                p { class: "acc-muted", role: "status", "{message}" }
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
                            h2 { class: "acc-h", "Temporary emergency access" }
                            p { class: "acc-muted", "Only independently designated local recovery administrators can activate access. Every activation and revocation is audited and expires within one hour." }
                            match em_view {
                                View::Wait => rsx! { p { class: "acc-muted", role: "status", "Checking temporary access…" } },
                                View::Fail(error) => rsx! {
                                    p { class: "acc-error", role: "alert", "{error_line(error)}" }
                                    if retryable(error) {
                                        div { class: "acc-tools",
                                            button {
                                                class: "acc-btn acc-btn-ghost",
                                                onclick: move |_| em_retry.call(()),
                                                "Retry temporary access"
                                            }
                                        }
                                    }
                                },
                                View::Ready(status) => rsx! {
                                    if status.access.is_empty() {
                                        p { class: "acc-muted", "No temporary emergency access is active in this session." }
                                    }
                                    div { class: "acc-rows",
                                        for (row, on_deactivate) in em_rows {
                                            div { class: "acc-row", key: "{row.id}",
                                                span { class: "acc-row-title", "{row.title}" }
                                                span { class: "acc-row-sub", "{row.sub}" }
                                                span { class: "acc-row-amount", "{row.amount}" }
                                                div { class: "acc-tools",
                                                    button {
                                                        class: "acc-btn acc-btn-ghost",
                                                        disabled: em_locked,
                                                        aria_label: "Deactivate for this session",
                                                        onclick: move |_| on_deactivate.call(()),
                                                        "Deactivate for this session"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if let Some(message) = emergency_unavailable_line(status) {
                                        p { class: "acc-muted", role: "status", "{message}" }
                                    }
                                },
                            }
                            label { class: "acc-label", r#for: "acc-emergency-holding", "Holding slug (blank for platform)" }
                            input {
                                id: "acc-emergency-holding",
                                class: "acc-input",
                                r#type: "text",
                                autocomplete: "off",
                                maxlength: "120",
                                disabled: em_locked,
                                value: "{em_holding_now}",
                                aria_label: "Holding slug (blank for platform)",
                                oninput: move |e| {
                                    let mut h = em_holding;
                                    h.set(e.value());
                                    let mut f = em_failed;
                                    f.set(None);
                                    let mut n = em_notice;
                                    n.set(None);
                                },
                            }
                            label { class: "acc-label", r#for: "acc-emergency-company", "Company ID (or platform)" }
                            input {
                                id: "acc-emergency-company",
                                class: "acc-input",
                                r#type: "text",
                                autocomplete: "off",
                                maxlength: "160",
                                required: true,
                                disabled: em_locked,
                                value: "{em_company_now}",
                                aria_label: "Company ID (or platform)",
                                oninput: move |e| {
                                    let mut c = em_company;
                                    c.set(e.value());
                                    let mut f = em_failed;
                                    f.set(None);
                                    let mut n = em_notice;
                                    n.set(None);
                                },
                            }
                            label { class: "acc-label", r#for: "acc-emergency-reason", "Recovery reason" }
                            textarea {
                                id: "acc-emergency-reason",
                                class: "acc-input",
                                value: "{em_reason_now}",
                                rows: "2",
                                minlength: "10",
                                maxlength: "1000",
                                required: true,
                                disabled: em_locked,
                                aria_label: "Recovery reason",
                                oninput: move |e| {
                                    let mut r = em_reason;
                                    r.set(e.value());
                                    let mut f = em_failed;
                                    f.set(None);
                                    let mut n = em_notice;
                                    n.set(None);
                                },
                            }
                            div { class: "acc-tools",
                                button {
                                    class: "acc-btn",
                                    disabled: em_locked || em_issue.is_some(),
                                    onclick: move |_| activate_cb.call(()),
                                    "Activate temporary access"
                                }
                                if em_held {
                                    button {
                                        class: "acc-btn acc-btn-ghost",
                                        onclick: move |_| em_retry_write.call(()),
                                        "Retry original temporary access request"
                                    }
                                }
                            }
                            if em_busy {
                                p { class: "acc-muted", role: "status", "Working…" }
                            }
                            if let Some(error) = &em_failed_now {
                                p { class: "acc-error", role: "alert", "{error_line(error)}" }
                            }
                            if let Some(message) = &em_notice_now {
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
            if let Some(message) = password_issue(existing, &current_password, &current_confirm) {
                let mut f = failed;
                f.set(Some(AccountError::Invalid(message)));
                return;
            }
            let Some(key) = mint_key("account-invitation-accept", &[&token]) else {
                let mut f = failed;
                f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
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

#[derive(Clone, Debug, PartialEq, Eq)]
struct DeviceSelectAttempt {
    input: DeviceSelection,
}

fn device_select_cb(
    attempt: Signal<Option<DeviceSelectAttempt>>,
    failed: Signal<Option<AccountError>>,
    notice: Signal<Option<String>>,
    input: DeviceSelection,
) -> Callback<()> {
    Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let mut a = attempt;
        a.set(Some(DeviceSelectAttempt {
            input: input.clone(),
        }));
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
    })
}

#[allow(non_snake_case)]
pub fn DeviceAccountsRecord(port: Arc<dyn AccountPort>) -> Element {
    let first = port.clone();
    let devices = use_resource(move || {
        let p = first.clone();
        async move { p.list_device_accounts().await }
    });
    let snapshot = use_signal(|| None::<DeviceAccounts>);
    let init_tried = use_signal(|| None::<i64>);
    let init_attempt = use_signal(|| None::<i64>);
    let init_failed = use_signal(|| None::<AccountError>);
    let init_port = port.clone();
    let init_write = use_resource(move || {
        let p = init_port.clone();
        async move {
            let current = init_attempt.read().clone();
            match current {
                Some(revision) => {
                    Some((revision, p.initialize_device_accounts(Some(revision)).await))
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        if init_attempt.read().is_some() {
            return;
        }
        let got = devices.read();
        if let View::Ready(current) = view((*got).as_ref()) {
            if !current.initialized && init_tried.read().clone() != Some(current.revision) {
                let revision = current.revision;
                let mut t = init_tried;
                t.set(Some(revision));
                let mut a = init_attempt;
                a.set(Some(revision));
                let mut f = init_failed;
                f.set(None);
            }
        }
    });
    use_effect(move || {
        let Some(current) = init_attempt.read().clone() else {
            return;
        };
        let outcome = (*init_write.read()).clone();
        let Some(Some((came, result))) = outcome else {
            return;
        };
        if came != current {
            return;
        }
        match result {
            Ok(done) => {
                let mut a = init_attempt;
                a.set(None);
                let mut s = snapshot;
                s.set(Some(done));
                let mut f = init_failed;
                f.set(None);
                let mut d = devices;
                d.restart();
            }
            Err(error) => {
                if !retryable(&error) {
                    let mut a = init_attempt;
                    a.set(None);
                }
                let mut f = init_failed;
                f.set(Some(error));
            }
        }
    });
    let attempt = use_signal(|| None::<DeviceSelectAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let notice = use_signal(|| None::<String>);
    let write_port = port.clone();
    let select_write = use_resource(move || {
        let p = write_port.clone();
        async move {
            let current = attempt.read().clone();
            match current {
                Some(current) => Some((
                    current.input.clone(),
                    p.set_active_device(&current.input).await,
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
        let Some(Some((came, result))) = outcome else {
            return;
        };
        if came != current.input {
            return;
        }
        match result {
            Ok(done) => {
                let mut a = attempt;
                a.set(None);
                let mut s = snapshot;
                s.set(Some(done.clone()));
                let mut n = notice;
                n.set(Some(device_selected_line(&done)));
                let mut f = failed;
                f.set(None);
                let mut d = devices;
                d.restart();
            }
            Err(error) => {
                let conflict = matches!(error, AccountError::Conflict(_));
                if !retryable(&error) || conflict {
                    let mut a = attempt;
                    a.set(None);
                }
                if conflict {
                    let mut s = snapshot;
                    s.set(None);
                    let mut d = devices;
                    d.restart();
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let got = devices.read();
    let ready_list = match view((*got).as_ref()) {
        View::Ready(data) => Some(data.clone()),
        View::Wait | View::Fail(_) => None,
    };
    let effective = snapshot.read().clone().or(ready_list);
    let init_failed_now = init_failed.read().clone();
    let init_busy = init_attempt.read().is_some() && init_failed_now.is_none();
    let init_held =
        init_attempt.read().is_some() && init_failed_now.as_ref().is_some_and(retryable);
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let notice_now = notice.read().clone();
    let locked = busy || held;
    let retry = Callback::new(move |_: ()| {
        let mut s = snapshot;
        s.set(None);
        let mut t = init_tried;
        t.set(None);
        let mut a = init_attempt;
        a.set(None);
        let mut f = init_failed;
        f.set(None);
        let mut d = devices;
        d.restart();
    });
    let retry_init = Callback::new(move |_: ()| {
        let mut w = init_write;
        w.restart();
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = select_write;
        w.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Saved accounts")}
            section { class: "acc-card", aria_label: "Saved accounts",
                match &effective {
                    Some(current) => {
                        let picks: Vec<(Row, Callback<()>, bool)> = current
                            .accounts
                            .iter()
                            .map(|account| {
                                (
                                    device_row(account),
                                    device_select_cb(
                                        attempt,
                                        failed,
                                        notice,
                                        device_selection(account, current.revision),
                                    ),
                                    account.current,
                                )
                            })
                            .collect();
                        rsx! {
                            p { class: "acc-muted",
                                "Choose a saved account to use on this device. Each account keeps its own roles and permissions."
                            }
                            if !current.initialized && init_busy {
                                p { class: "acc-muted", role: "status", "Preparing saved accounts…" }
                            }
                            if current.accounts.is_empty() {
                                div { class: "acc-empty",
                                    p { class: "acc-empty-title", "No saved accounts yet" }
                                    p { class: "acc-muted",
                                        "Sign in with an account to save it on this device."
                                    }
                                }
                            } else {
                                div { class: "acc-rows",
                                    for (row, on_use, is_current) in picks {
                                        div { class: "acc-row", key: "{row.id}",
                                            span { class: "acc-row-title", "{row.title}" }
                                            span { class: "acc-row-sub", "{row.sub}" }
                                            span { class: "acc-row-amount", "{row.amount}" }
                                            div { class: "acc-tools",
                                                button {
                                                    class: "acc-btn",
                                                    disabled: locked || is_current,
                                                    aria_label: "Use this saved account",
                                                    onclick: move |_| on_use.call(()),
                                                    "Use this account"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            if let Some(error) = &init_failed_now {
                                p { class: "acc-error", role: "alert", "{error_line(error)}" }
                                if init_held {
                                    div { class: "acc-tools",
                                        button {
                                            class: "acc-btn acc-btn-ghost",
                                            onclick: move |_| retry_init.call(()),
                                            "Retry original saved accounts setup"
                                        }
                                    }
                                } else {
                                    div { class: "acc-tools",
                                        button {
                                            class: "acc-btn acc-btn-ghost",
                                            onclick: move |_| retry.call(()),
                                            "Retry saved accounts"
                                        }
                                    }
                                }
                            }
                        }
                    }
                    None => match view((*got).as_ref()) {
                        View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry),
                        View::Ready(_) => rsx! {},
                    },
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
                            "Retry account selection"
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SessionAttempt {
    input: SessionRevoke,
    all: bool,
}

fn session_cb(
    attempt: Signal<Option<SessionAttempt>>,
    failed: Signal<Option<AccountError>>,
    notice: Signal<Option<String>>,
    all: bool,
) -> Callback<()> {
    Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let namespace = if all {
            "account-sessions-all"
        } else {
            "account-sessions-others"
        };
        let Some(key) = mint_key(namespace, &[if all { "all" } else { "others" }]) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(SessionAttempt {
            input: SessionRevoke { key },
            all,
        }));
        let mut f = failed;
        f.set(None);
        let mut n = notice;
        n.set(None);
    })
}

#[allow(non_snake_case)]
pub fn SessionsRecord(port: Arc<dyn AccountPort>) -> Element {
    let first = port.clone();
    let load = use_resource(move || {
        let p = first.clone();
        async move { p.list_sessions().await }
    });
    let snapshot = use_signal(|| None::<Vec<ListedSession>>);
    let attempt = use_signal(|| None::<SessionAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let notice = use_signal(|| None::<String>);
    let write_port = port.clone();
    let revoke_write = use_resource(move || {
        let p = write_port.clone();
        async move {
            let current = attempt.read().clone();
            match current {
                Some(current) => {
                    let result = if current.all {
                        p.revoke_all_sessions(&current.input).await
                    } else {
                        p.revoke_other_sessions(&current.input).await
                    };
                    Some((current.input.key.clone(), current.all, result))
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*revoke_write.read()).clone();
        let Some(Some((came_key, came_all, result))) = outcome else {
            return;
        };
        if came_key != current.input.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = attempt;
                a.set(None);
                let mut n = notice;
                n.set(Some(if came_all {
                    all_signed_out_line(&receipt)
                } else {
                    others_signed_out_line(&receipt)
                }));
                let mut f = failed;
                f.set(None);
                if came_all {
                    let mut s = snapshot;
                    s.set(Some(Vec::new()));
                } else {
                    let mut s = snapshot;
                    s.set(None);
                    let mut r = load;
                    r.restart();
                }
            }
            Err(error) => {
                let conflict = matches!(error, AccountError::Conflict(_));
                if !retryable(&error) || conflict {
                    let mut a = attempt;
                    a.set(None);
                }
                if conflict {
                    let mut s = snapshot;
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
    let ready_list = match view((*got).as_ref()) {
        View::Ready(data) => Some(data.clone()),
        View::Wait | View::Fail(_) => None,
    };
    let effective = snapshot.read().clone().or(ready_list);
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let notice_now = notice.read().clone();
    let locked = busy || held;
    let retry = Callback::new(move |_: ()| {
        let mut s = snapshot;
        s.set(None);
        let mut r = load;
        r.restart();
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = revoke_write;
        w.restart();
    });
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Active sign-ins")}
            section { class: "acc-card", aria_label: "Active sign-ins",
                match &effective {
                    Some(current) => {
                        let rows: Vec<Row> = session_rows(current);
                        let on_others = session_cb(attempt, failed, notice, false);
                        let on_all = session_cb(attempt, failed, notice, true);
                        let others_ok = can_revoke_others(current);
                        let all_ok = can_revoke_all(current);
                        rsx! {
                            p { class: "acc-muted",
                                "Each sign-in is listed for this account. Signing out other sign-ins keeps this sign-in active; signing out all sign-ins ends every sign-in, including this one."
                            }
                            if rows.is_empty() {
                                div { class: "acc-empty",
                                    p { class: "acc-empty-title", "No active sign-ins" }
                                    p { class: "acc-muted",
                                        "Sign in to see your active sign-ins."
                                    }
                                }
                            } else {
                                div { class: "acc-rows",
                                    for row in rows {
                                        div { class: "acc-row", key: "{row.id}",
                                            span { class: "acc-row-title", "{row.title}" }
                                            span { class: "acc-row-sub", "{row.sub}" }
                                            span { class: "acc-row-amount", "{row.amount}" }
                                        }
                                    }
                                }
                            }
                            div { class: "acc-tools",
                                button {
                                    class: "acc-btn acc-btn-ghost",
                                    disabled: locked || !others_ok,
                                    aria_label: "Sign out other sign-ins",
                                    onclick: move |_| on_others.call(()),
                                    "Sign out other sign-ins"
                                }
                                button {
                                    class: "acc-btn acc-btn-danger",
                                    disabled: locked || !all_ok,
                                    aria_label: "Sign out all sign-ins",
                                    onclick: move |_| on_all.call(()),
                                    "Sign out all sign-ins"
                                }
                            }
                        }
                    }
                    None => match view((*got).as_ref()) {
                        View::Wait => rsx! { p { class: "acc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry),
                        View::Ready(_) => rsx! {},
                    },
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
                            "Retry sign-in sign out"
                        }
                    }
                }
            }
        }
    }
}
