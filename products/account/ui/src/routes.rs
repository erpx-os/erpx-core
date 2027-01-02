use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    AccountError, AccountPort, QuickArea, SessionInfo, quick_from_ok, valid_return_path,
    work_from_ok,
};
use crate::screens::{
    AccessReviewsRecord, AccountShell, ActivateRecord, AssignmentDetailRecord, ChangePasswordRecord,
    CurrentSessionRecord, ForgotPasswordRecord, InvitationListRecord,
    JoinRecord, LaunchRecord, LegalContinueRecord, LegalEnrollRecord, MyAccess, NotFoundRecord,
    OnboardingRecord, ProfileImageRecord, ProfileRecord, QuickAccessShelf, ResetPasswordRecord,
    RoleContext,
    SecurityRecord, SessionsRecord, ShellCurrent, SignInRecord, SignUpRecord, SsoAuthorizeRecord,
    TimePreferenceRecord, VerifyEmailRecord, VerifyEmailTokenRecord, VerifyPasswordRecord,
    WorkContextRecord, error_line, home_allows, home_denied_line, retryable,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccountRoute {
    Home,
    ProductEntry,
    Login {
        next: Option<String>,
        reason: Option<String>,
        revision: Option<i64>,
    },
    SsoAuthorize {
        transaction: Option<String>,
        state: Option<String>,
        challenge: Option<String>,
    },
    Activate {
        token: String,
    },
    ForgotPassword,
    ResetPassword {
        token: String,
        invalid: bool,
    },
    VerifyEmail,
    VerifyEmailToken {
        token: String,
        next: Option<String>,
        revision: Option<i64>,
    },
    SignUp {
        invitation_token: Option<String>,
    },
    Join {
        holding: String,
        token: String,
    },
    Onboarding,
    MyProfile,
    MyAccessList,
    AccessReviews,
    AssignmentDetail {
        id: String,
    },
    Security,
    LegalEnroll {
        token: String,
    },
    LegalContinue {
        holding: String,
        share: String,
    },
    Launch {
        next: Option<String>,
    },
    DeviceReturn {
        app: Option<String>,
        next: Option<String>,
        holding: Option<String>,
        valid: bool,
    },
    WorkRole {
        from: Option<String>,
    },
    WorkContext {
        from: String,
        company_id: Option<String>,
    },
    NotFound,
}

fn percent_decode(value: &str, plus_space: bool) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                let hex = value.get(index + 1..index + 3)?;
                if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                    return None;
                }
                out.push(u8::from_str_radix(hex, 16).ok()?);
                index += 3;
            }
            b'+' if plus_space => {
                out.push(b' ');
                index += 1;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn query_pairs(raw: &str) -> Vec<(String, String)> {
    raw.split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((key, value)) => (
                percent_decode(key, true).unwrap_or_default(),
                percent_decode(value, true).unwrap_or_default(),
            ),
            None => (percent_decode(pair, true).unwrap_or_default(), String::new()),
        })
        .collect()
}

fn single<'a>(pairs: &'a [(String, String)], key: &str) -> Option<Option<&'a str>> {
    let mut found: Option<&str> = None;
    let mut seen = false;
    for (name, value) in pairs {
        if name == key {
            if seen {
                return None;
            }
            seen = true;
            found = Some(value.as_str());
        }
    }
    Some(found)
}

fn revision_of(pairs: &[(String, String)]) -> Option<i64> {
    let value = single(pairs, "revision")??;
    let parsed: i64 = value.parse().ok()?;
    (0..=9_007_199_254_740_991).contains(&parsed).then_some(parsed)
}

const SELF_PATHS: [&str; 4] = ["/my-access", "/access-reviews", "/security", "/my-profile"];
const CREDENTIAL_KEYS: [&str; 5] = ["code", "state", "token", "session_token", "_rsc"];

fn is_credential(key: &str) -> bool {
    CREDENTIAL_KEYS
        .iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(key))
}

fn raw_bad(value: &str) -> bool {
    value.chars().any(|character| {
        matches!(character, '\\' | '\u{feff}')
            || character.is_whitespace()
            || ('\u{0000}'..='\u{001f}').contains(&character)
            || character == '\u{007f}'
    })
}

fn decoded_bad(value: &str) -> bool {
    value.chars().any(|character| {
        matches!(character, '\\')
            || ('\u{0000}'..='\u{001f}').contains(&character)
            || character == '\u{007f}'
    })
}

pub fn account_workspace_target(value: Option<&str>) -> Option<String> {
    let value = value?;
    if value.encode_utf16().count() > 2000
        || !value.starts_with('/')
        || value.starts_with("//")
        || raw_bad(value)
    {
        return None;
    }
    let decoded = percent_decode(value, false)?;
    if decoded.starts_with("//") || decoded_bad(&decoded) {
        return None;
    }
    let (before_hash, hash) = match value.split_once('#') {
        Some((head, tail)) => (head, Some(tail)),
        None => (value, None),
    };
    let (path, query) = match before_hash.split_once('?') {
        Some((head, tail)) => (head, Some(tail)),
        None => (before_hash, None),
    };
    if !SELF_PATHS.contains(&path) {
        return None;
    }
    let kept: Vec<&str> = query
        .unwrap_or_default()
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter(|pair| {
            let key = pair.split('=').next().unwrap_or_default();
            let key = percent_decode(key, true).unwrap_or_default();
            !is_credential(&key)
        })
        .collect();
    let mut out = path.to_owned();
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    if let Some(fragment) = hash {
        let kept: Vec<&str> = fragment
            .split('&')
            .filter(|pair| !pair.is_empty())
            .filter(|pair| {
                let key = pair.split('=').next().unwrap_or_default();
                let key = percent_decode(key, true).unwrap_or_default();
                !is_credential(&key)
            })
            .collect();
        if !kept.is_empty() {
            out.push('#');
            out.push_str(&kept.join("&"));
        }
    }
    Some(out)
}

pub fn account_workspace_login_return(value: Option<&str>) -> Option<String> {
    let value = value?;
    let mut target = account_workspace_target(Some(value));
    if target.is_none()
        && value.starts_with("/account/launch?")
        && value.encode_utf16().count() <= 4096
        && percent_decode(value, false).is_some()
    {
        let (before_hash, hash) = match value.split_once('#') {
            Some((head, tail)) => (head, Some(tail)),
            None => (value, None),
        };
        if hash.unwrap_or_default().is_empty() && before_hash.starts_with("/account/launch?") {
            let query = &before_hash["/account/launch?".len()..];
            let pairs = query_pairs(query);
            let only_next = pairs.iter().all(|(key, _)| key == "next");
            if only_next {
                if let Some(Some(next)) = single(&pairs, "next") {
                    target = account_workspace_target(Some(next));
                }
            }
        }
    }
    let target = target?;
    let built = format!(
        "/account/launch?next={}",
        erpx_client::wire::escape(&target)
    );
    if built == "/" || !valid_return_path(&built) {
        return None;
    }
    Some(built)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchOutcome {
    Go(String),
    Login(String),
    Invalid,
}

pub fn launch_outcome(target: Option<&str>, signed_in: bool) -> LaunchOutcome {
    let Some(target) = target else {
        return LaunchOutcome::Invalid;
    };
    if signed_in {
        return match account_workspace_target(Some(target)) {
            Some(sanitized) => LaunchOutcome::Go(sanitized),
            None => LaunchOutcome::Invalid,
        };
    }
    match account_workspace_login_return(Some(target)) {
        Some(login_next) => LaunchOutcome::Login(format!(
            "/login?next={}",
            erpx_client::wire::escape(&login_next)
        )),
        None => LaunchOutcome::Invalid,
    }
}

pub fn safe_return_path(value: &str) -> Option<String> {
    if !valid_return_path(value) {
        return None;
    }
    let before_hash = value.split('#').next().unwrap_or(value);
    let (path, query) = match before_hash.split_once('?') {
        Some((head, tail)) => (head, Some(tail)),
        None => (before_hash, None),
    };
    let decoded_path = percent_decode(path, false)?;
    if decoded_path
        .split('/')
        .any(|segment| segment == "." || segment == "..")
    {
        return None;
    }
    for prefix in ["/sso", "/api/auth", "/login", "/product-entry"] {
        if decoded_path == prefix || decoded_path.starts_with(&format!("{prefix}/")) {
            return None;
        }
    }
    let kept: Vec<&str> = query
        .unwrap_or_default()
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter(|pair| {
            let key = pair.split('=').next().unwrap_or_default();
            let key = percent_decode(key, true).unwrap_or_default();
            !is_credential(&key)
        })
        .collect();
    let mut out = path.to_owned();
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    Some(out)
}

fn login_callback(value: &str) -> Option<String> {
    if let Some(query) = value.strip_prefix("/sso/authorize?") {
        let pairs = query_pairs(query);
        let rebuilt = match (
            single(&pairs, "transaction"),
            single(&pairs, "state"),
            single(&pairs, "challenge"),
        ) {
            (Some(Some(transaction)), Some(Some(state)), Some(Some(challenge))) => {
                crate::screens::sso_authorize_href(transaction, state, challenge)
            }
            _ => None,
        };
        if rebuilt.as_deref() == Some(value) {
            return rebuilt;
        }
    }
    safe_return_path(value)
}

fn holding_segment(path: &str) -> Option<&str> {
    path.strip_prefix("/holdings/")?
        .split('/')
        .next()
        .filter(|segment| !segment.is_empty())
}

pub fn account_launch_for(
    current_user: Option<&str>,
    holding: Option<&str>,
    next: Option<&str>,
) -> LaunchOutcome {
    if holding.is_some_and(|value| !legal_param_ok(value, 100)) {
        return LaunchOutcome::Invalid;
    }
    let signed_in = current_user.is_some_and(|value| !value.is_empty());
    if let Some(target) = account_workspace_target(next) {
        return launch_outcome(Some(&target), signed_in);
    }
    let (Some(holding), Some(raw)) = (holding, next) else {
        return LaunchOutcome::Invalid;
    };
    let Some(target) = safe_return_path(raw) else {
        return LaunchOutcome::Invalid;
    };
    if !work_from_ok(&target) {
        return LaunchOutcome::Invalid;
    }
    let Some(segment) = holding_segment(&target).and_then(|value| percent_decode(value, false))
    else {
        return LaunchOutcome::Invalid;
    };
    if segment != holding {
        return LaunchOutcome::Invalid;
    }
    if signed_in {
        LaunchOutcome::Go(target)
    } else {
        LaunchOutcome::Login(format!(
            "/login?next={}",
            erpx_client::wire::escape(&target)
        ))
    }
}

const DEVICE_RETURN_APPS: [&str; 16] = [
    "apps", "admin", "pos", "pms", "finance", "people", "sales", "supply", "assets", "projects",
    "recruit", "learn", "support", "service", "legal", "manufacturing",
];

fn device_return_app_ok(value: &str) -> bool {
    DEVICE_RETURN_APPS.contains(&value)
}

pub fn device_return_target(
    app: Option<&str>,
    next: Option<&str>,
    holding: Option<&str>,
) -> Option<String> {
    let app = app.filter(|value| device_return_app_ok(value))?;
    if holding.is_some_and(|value| !legal_param_ok(value, 100)) {
        return None;
    }
    let next = next
        .and_then(safe_return_path)
        .unwrap_or_else(|| "/".to_owned());
    let mut out = format!(
        "/account/device-return?app={}&next={}",
        erpx_client::wire::escape(app),
        erpx_client::wire::escape(&next)
    );
    if let Some(holding) = holding {
        out.push_str(&format!(
            "&holding={}",
            erpx_client::wire::escape(holding)
        ));
    }
    Some(out)
}

fn legal_param_ok(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.chars().count() <= max
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

pub fn parse_account_route(path: &str, raw_query: &str) -> AccountRoute {
    let pairs = query_pairs(raw_query);
    let one = |key: &str| single(&pairs, key).flatten().map(str::to_owned);
    match path {
        "/" => AccountRoute::Home,
        "/product-entry" => AccountRoute::ProductEntry,
        "/login" => {
            let sso_next = match (
                single(&pairs, "sso"),
                single(&pairs, "state"),
                single(&pairs, "challenge"),
            ) {
                (Some(Some(transaction)), Some(Some(state)), Some(Some(challenge))) => {
                    crate::screens::sso_authorize_href(transaction, state, challenge)
                }
                _ => None,
            };
            AccountRoute::Login {
                next: sso_next
                    .or_else(|| one("next").and_then(|value| safe_return_path(&value))),
                reason: one("reason"),
                revision: revision_of(&pairs),
            }
        }
        "/sso/authorize" => AccountRoute::SsoAuthorize {
            transaction: one("transaction"),
            state: one("state"),
            challenge: one("challenge"),
        },
        "/activate" => AccountRoute::Activate {
            token: one("token").unwrap_or_default(),
        },
        "/forgot-password" => AccountRoute::ForgotPassword,
        "/reset-password" => AccountRoute::ResetPassword {
            token: one("token").unwrap_or_default(),
            invalid: pairs
                .iter()
                .any(|(key, value)| key == "error" && !value.is_empty()),
        },
        "/verify-email" => match one("token") {
            Some(token) if !token.is_empty() => AccountRoute::VerifyEmailToken {
                token,
                next: one("next").and_then(|value| safe_return_path(&value)),
                revision: revision_of(&pairs),
            },
            _ => AccountRoute::VerifyEmail,
        },
        "/signup" => AccountRoute::SignUp {
            invitation_token: one("invitation_token")
                .filter(|value| !value.is_empty())
                .or_else(|| one("token").filter(|value| !value.is_empty())),
        },
        "/join" => AccountRoute::Join {
            holding: one("holding").unwrap_or_default(),
            token: one("token").unwrap_or_default(),
        },
        "/onboarding" => AccountRoute::Onboarding,
        "/my-profile" => AccountRoute::MyProfile,
        "/my-access" => AccountRoute::MyAccessList,
        "/access-reviews" => AccountRoute::AccessReviews,
        "/my-access/assignment" => AccountRoute::AssignmentDetail {
            id: one("id").unwrap_or_default(),
        },
        "/security" => AccountRoute::Security,
        "/legal-portal/enroll" => AccountRoute::LegalEnroll {
            token: one("token").unwrap_or_default(),
        },
        "/legal-portal/continue" => {
            let bare = raw_query.strip_suffix('#').unwrap_or(raw_query);
            let pairs = query_pairs(bare);
            let one = |key: &str| single(&pairs, key).flatten().map(str::to_owned);
            let only_legal = pairs
                .iter()
                .all(|(key, _)| key == "holding" || key == "share");
            match (one("holding"), one("share")) {
                (Some(holding), Some(share))
                    if only_legal
                        && legal_param_ok(&holding, 100)
                        && legal_param_ok(&share, 200) =>
                {
                    AccountRoute::LegalContinue { holding, share }
                }
                _ => AccountRoute::NotFound,
            }
        }
        "/account/launch" => {
            let only_next = pairs.iter().all(|(key, _)| key == "next");
            if only_next && single(&pairs, "next").is_some() {
                let raw_next = one("next");
                AccountRoute::Launch {
                    next: raw_next
                        .as_deref()
                        .and_then(|value| account_workspace_target(Some(value))),
                }
            } else {
                AccountRoute::Launch { next: None }
            }
        }
        "/account/device-return" => {
            let closed = pairs
                .iter()
                .all(|(key, _)| matches!(key.as_str(), "app" | "next" | "holding"));
            let app = one("app").filter(|value| device_return_app_ok(value));
            let holding = one("holding").filter(|value| legal_param_ok(value, 100));
            let next = one("next").and_then(|value| safe_return_path(&value));
            let valid = path.len() + 1 + raw_query.len() <= 4096
                && closed
                && matches!(single(&pairs, "app"), Some(Some(_)))
                && single(&pairs, "next").is_some()
                && single(&pairs, "holding").is_some()
                && app.is_some()
                && one("holding").is_none_or(|value| legal_param_ok(&value, 100));
            AccountRoute::DeviceReturn {
                app: valid.then_some(app).flatten(),
                next: if valid {
                    Some(next.unwrap_or_else(|| "/".to_owned()))
                } else {
                    None
                },
                holding: valid.then_some(holding).flatten(),
                valid,
            }
        }
        "/work-role" => {
            let from = one("from")
                .and_then(|value| safe_return_path(&value))
                .filter(|value| quick_from_ok(QuickArea::WorkRole, Some(value)));
            AccountRoute::WorkRole { from }
        }
        "/work-context" => {
            let from = one("from")
                .filter(|value| work_from_ok(value))
                .unwrap_or_default();
            let company_id = match single(&pairs, "companyId") {
                None => Some(String::new()),
                Some(None) => None,
                Some(Some(value)) => Some(value.to_owned()),
            };
            AccountRoute::WorkContext { from, company_id }
        }
        _ => AccountRoute::NotFound,
    }
}

#[allow(non_snake_case)]
fn TimePreferenceRoute(port: Arc<dyn AccountPort>) -> Element {
    let live = use_signal(|| port.clone());
    let session = use_resource(move || {
        let p = live.read().clone();
        async move {
            let result: Result<Option<SessionInfo>, AccountError> =
                p.get_current_session().await;
            (p, result)
        }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = session;
        r.restart();
    });
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
    }
    let session_now = (*session.read())
        .clone()
        .filter(|pair| Arc::ptr_eq(&pair.0, &port))
        .map(|pair| pair.1);
    let empty_user = matches!(&session_now, Some(Ok(Some(info))) if info.user_id.is_empty());
    if empty_user || home_denied_line(&session_now).is_some() {
        let line = if empty_user {
            error_line(&AccountError::Unauthorized)
        } else {
            home_denied_line(&session_now).unwrap_or_default()
        };
        let show_retry = matches!(&session_now, Some(Err(error)) if retryable(error));
        rsx! {
            div { class: "acc-load-error",
                p { class: "acc-error", role: "alert", "{line}" }
                div { class: "acc-tools",
                    a { class: "acc-btn", href: "/login?next=%2Fmy-profile", "Sign in to continue" }
                    if show_retry {
                        button {
                            class: "acc-btn acc-btn-ghost",
                            onclick: move |_| retry.call(()),
                            "Retry"
                        }
                    }
                }
            }
        }
    } else if !home_allows(&session_now) {
        rsx! {
            p { class: "acc-muted", "Loading…" }
        }
    } else {
        match &session_now {
            Some(Ok(Some(info))) => TimePreferenceRecord(port, info.user_id.clone()),
            _ => rsx! {
                p { class: "acc-muted", "Loading…" }
            },
        }
    }
}

fn locale_of(raw: &str) -> &'static str {
    let primary = raw.trim().split(['-', '_']).next().unwrap_or_default();
    if primary.eq_ignore_ascii_case("th") {
        "th"
    } else {
        "en"
    }
}

fn theme_of(raw: &str) -> &'static str {
    match raw.trim() {
        "light" => "light",
        "dark" => "dark",
        _ => "system",
    }
}

#[allow(non_snake_case)]
pub fn AccountApp(
    port: Arc<dyn AccountPort>,
    route: AccountRoute,
    language: String,
    apps_href: String,
    legal_base: String,
) -> Element {
    let locale = locale_of(&language);
    let live = use_signal(|| port.clone());
    let pref = use_resource(move || {
        let p = live.read().clone();
        async move {
            let result = p.get_profile().await;
            (p, result)
        }
    });
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
    }
    let theme = {
        let got = pref.read();
        match (*got)
            .as_ref()
            .filter(|pair| Arc::ptr_eq(&pair.0, &port))
            .map(|pair| &pair.1)
        {
            Some(Ok(profile)) => theme_of(&profile.appearance),
            _ => "system",
        }
    };
    let body = match route {
        AccountRoute::Home | AccountRoute::ProductEntry | AccountRoute::MyProfile => rsx! {
            div {
                {AccountShell(ShellCurrent::Profile, locale.to_owned(), apps_href.clone())}
                {ProfileRecord(port.clone())}
                {ProfileImageRecord(port.clone())}
                {TimePreferenceRoute(port.clone())}
            }
        },
        AccountRoute::Login {
            next,
            revision,
            ..
        } => {
            let callback = next.and_then(|value| login_callback(&value));
            SignInRecord(port, callback, revision)
        }
        AccountRoute::SsoAuthorize {
            transaction,
            state,
            challenge,
        } => SsoAuthorizeRecord(
            port,
            transaction.unwrap_or_default(),
            state.unwrap_or_default(),
            challenge.unwrap_or_default(),
        ),
        AccountRoute::Activate { token } => ActivateRecord(port, token),
        AccountRoute::ForgotPassword => ForgotPasswordRecord(port),
        AccountRoute::ResetPassword { token, invalid } => ResetPasswordRecord(
            port,
            if invalid { String::new() } else { token },
        ),
        AccountRoute::VerifyEmail => VerifyEmailRecord(port),
        AccountRoute::VerifyEmailToken {
            token,
            next,
            revision,
        } => {
            let callback = next.and_then(|value| safe_return_path(&value));
            VerifyEmailTokenRecord(port, token, callback, revision)
        }
        AccountRoute::SignUp { invitation_token } => {
            SignUpRecord(port, invitation_token.unwrap_or_default())
        }
        AccountRoute::Join { holding, token } => JoinRecord(port, holding, token),
        AccountRoute::Onboarding => OnboardingRecord(port),
        AccountRoute::MyAccessList => rsx! {
            div {
                {AccountShell(ShellCurrent::Access, locale.to_owned(), apps_href.clone())}
                {MyAccess(port.clone(), false)}
                {InvitationListRecord(port.clone())}
                {QuickAccessShelf(port.clone(), QuickArea::MyAccess, None, false, false)}
            }
        },
        AccountRoute::AccessReviews => rsx! {
            div {
                {AccountShell(ShellCurrent::Access, locale.to_owned(), apps_href.clone())}
                {AccessReviewsRecord(port.clone())}
            }
        },
        AccountRoute::AssignmentDetail { id } => AssignmentDetailRecord(port, id),
        AccountRoute::Security => rsx! {
            div {
                {AccountShell(ShellCurrent::Security, locale.to_owned(), apps_href.clone())}
                {SecurityRecord(port.clone())}
                {ChangePasswordRecord(port.clone())}
                {VerifyPasswordRecord(port.clone())}
                {SessionsRecord(port.clone())}
                {CurrentSessionRecord(port.clone())}
                {QuickAccessShelf(port.clone(), QuickArea::Security, None, false, false)}
            }
        },
        AccountRoute::LegalEnroll { token } => LegalEnrollRecord(port, legal_base, token),
        AccountRoute::LegalContinue { holding, share } => LegalContinueRecord(port, holding, share),
        AccountRoute::Launch { next } => LaunchRecord(port, next),
        AccountRoute::DeviceReturn {
            app,
            next,
            holding,
            valid,
        } => {
            match device_return_target(app.as_deref(), next.as_deref(), holding.as_deref())
                .filter(|_| valid)
            {
                Some(target) => rsx! {
                    div { class: "acc-root",
                        section { class: "acc-card", aria_label: "Device return",
                            p { class: "acc-muted", role: "status", "Continue to your app." }
                            div { class: "acc-tools",
                                a { class: "acc-btn", href: "{target}", "Continue" }
                            }
                        }
                    }
                },
                None => NotFoundRecord(port),
            }
        }
        AccountRoute::WorkContext { from, company_id } => {
            WorkContextRecord(port, from, company_id)
        }
        AccountRoute::WorkRole { from } => rsx! {
            div {
                {RoleContext(port.clone())}
                {QuickAccessShelf(port, QuickArea::WorkRole, from, false, false)}
            }
        },
        AccountRoute::NotFound => NotFoundRecord(port),
    };
    rsx! {
        div { lang: "{locale}", dir: "ltr", "data-locale": "{locale}", "data-theme": "{theme}", "data-layout": "account",
            {body}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_target_keeps_only_self_paths_and_strips_credentials() {
        assert_eq!(
            account_workspace_target(Some("/my-access?widget=roles&token=secret")),
            Some("/my-access?widget=roles".to_owned())
        );
        assert_eq!(
            account_workspace_target(Some("/security#top")),
            Some("/security#top".to_owned())
        );
        assert_eq!(
            account_workspace_target(Some("/my-access?TOKEN=secret&widget=roles")),
            Some("/my-access?widget=roles".to_owned())
        );
        assert_eq!(
            account_workspace_target(Some("/my-access?Token=secret&Code=abc&State=x")),
            Some("/my-access".to_owned())
        );
        assert_eq!(
            account_workspace_target(Some("/security#token=secret")),
            Some("/security".to_owned())
        );
        assert_eq!(
            account_workspace_target(Some("/security#TOKEN=secret")),
            Some("/security".to_owned())
        );
        assert_eq!(
            account_workspace_target(Some("/security#top&token=secret")),
            Some("/security#top".to_owned())
        );
        assert_eq!(account_workspace_target(Some("/account/profile")), None);
        assert_eq!(account_workspace_target(Some("//evil.test/my-access")), None);
        assert_eq!(account_workspace_target(Some("/my-access%2f..%2fsecret")), None);
        assert_eq!(
            account_workspace_target(Some("/my-access?tab=inbox\u{feff}")),
            None
        );
        assert_eq!(account_workspace_target(Some("https://evil.test/my-access")), None);
        assert_eq!(account_workspace_target(None), None);
    }

    #[test]
    fn login_return_wraps_target_in_launch_bridge() {
        assert_eq!(
            account_workspace_login_return(Some("/my-profile")),
            Some("/account/launch?next=%2Fmy-profile".to_owned())
        );
        assert_eq!(
            account_workspace_login_return(Some("/account/launch?next=%2Fsecurity")),
            Some("/account/launch?next=%2Fsecurity".to_owned())
        );
        assert_eq!(
            account_workspace_login_return(Some("/account/launch?next=%2Fsecurity#")),
            Some("/account/launch?next=%2Fsecurity".to_owned())
        );
        assert_eq!(
            account_workspace_login_return(Some("/account/launch?next=%2Fsecurity#top")),
            None
        );
        assert_eq!(account_workspace_login_return(Some("/login")), None);
        assert_eq!(account_workspace_login_return(Some("/account/launch?next=%2Flogin")), None);
        assert_eq!(
            launch_outcome(Some("/my-access"), true),
            LaunchOutcome::Go("/my-access".to_owned())
        );
        assert_eq!(
            launch_outcome(Some("/my-access"), false),
            LaunchOutcome::Login("/login?next=%2Faccount%2Flaunch%3Fnext%3D%252Fmy-access".to_owned())
        );
        assert_eq!(launch_outcome(None, true), LaunchOutcome::Invalid);
        assert_eq!(
            launch_outcome(Some("//evil.test/my-access"), true),
            LaunchOutcome::Invalid
        );
        assert_eq!(
            launch_outcome(Some("https://evil.test/my-access"), true),
            LaunchOutcome::Invalid
        );
        assert_eq!(
            launch_outcome(Some("https:evil.test/my-access"), true),
            LaunchOutcome::Invalid
        );
        assert_eq!(
            launch_outcome(Some("/login?next=%2Fmy-access"), true),
            LaunchOutcome::Invalid
        );
        assert_eq!(
            launch_outcome(Some("/my-access?token=secret"), true),
            LaunchOutcome::Go("/my-access".to_owned())
        );
        assert_eq!(
            launch_outcome(Some("/my-access?widget=roles&token=secret"), true),
            LaunchOutcome::Go("/my-access?widget=roles".to_owned())
        );
        assert_eq!(
            launch_outcome(Some("/my-access?TOKEN=secret&widget=roles"), true),
            LaunchOutcome::Go("/my-access?widget=roles".to_owned())
        );
        assert_eq!(
            launch_outcome(Some("/security#token=secret"), true),
            LaunchOutcome::Go("/security".to_owned())
        );
        assert_eq!(
            launch_outcome(Some("/holdings/acme/front"), true),
            LaunchOutcome::Invalid
        );
    }

    #[test]
    fn safe_return_strips_credentials_and_rejects_auth_prefixes() {
        assert_eq!(
            safe_return_path("/holdings/acme/front?token=secret&tab=inbox#top"),
            Some("/holdings/acme/front?tab=inbox".to_owned())
        );
        assert_eq!(safe_return_path("/login?next=%2Fmy-access"), None);
        assert_eq!(safe_return_path("/sso/authorize?transaction=x"), None);
        assert_eq!(safe_return_path("/api/auth/session"), None);
        assert_eq!(safe_return_path("/product-entry"), None);
        assert_eq!(safe_return_path("//evil.test/holdings/acme"), None);
        assert_eq!(safe_return_path("https://evil.test/my-access"), None);
        assert_eq!(safe_return_path("/x/../login"), None);
        assert_eq!(safe_return_path("/holdings/acme/./front"), None);
        assert_eq!(safe_return_path("/holdings/%2e%2e/login"), None);
        assert_eq!(safe_return_path("/holdings/acme/%2E/front"), None);
        assert_eq!(
            safe_return_path("/holdings/acme/.../front"),
            Some("/holdings/acme/.../front".to_owned())
        );
        assert_eq!(
            safe_return_path("/my-access?token=secret"),
            Some("/my-access".to_owned())
        );
        assert_eq!(
            safe_return_path("/holdings/acme/front?Token=secret&tab=inbox"),
            Some("/holdings/acme/front?tab=inbox".to_owned())
        );
        assert_eq!(
            safe_return_path("/my-access?TOKEN=secret&SESSION_TOKEN=x&_RSC=y"),
            Some("/my-access".to_owned())
        );
    }

    #[test]
    fn login_and_verify_callbacks_strip_credentials_and_auth_prefixes() {
        assert_eq!(
            login_callback("/my-access?token=secret&widget=roles"),
            Some("/my-access?widget=roles".to_owned())
        );
        assert_eq!(login_callback("/api/auth/session?token=secret"), None);
        assert_eq!(login_callback("/x/../login"), None);
        assert_eq!(
            login_callback("/account/launch?next=%2Fsecurity"),
            Some("/account/launch?next=%2Fsecurity".to_owned())
        );
        let authorize = format!(
            "/sso/authorize?transaction=123e4567-e89b-42d3-a456-426614174000&state={}&challenge={}",
            "s".repeat(43),
            "c".repeat(43)
        );
        assert_eq!(login_callback(&authorize), Some(authorize.clone()));
        assert_eq!(login_callback(&format!("{authorize}&extra=1")), None);
        assert_eq!(
            login_callback("/sso/authorize?transaction=x&state=y&challenge=z"),
            None
        );
        assert_eq!(
            parse_account_route("/login", "next=%2Fmy-access%3Ftoken%3Dsecret"),
            AccountRoute::Login {
                next: Some("/my-access".to_owned()),
                reason: None,
                revision: None
            }
        );
        assert_eq!(
            parse_account_route("/login", "next=%2Fapi%2Fauth%2Fsession"),
            AccountRoute::Login {
                next: None,
                reason: None,
                revision: None
            }
        );
        assert_eq!(
            parse_account_route(
                "/verify-email",
                "token=abc&next=%2Fmy-access%3Ftoken%3Dsecret"
            ),
            AccountRoute::VerifyEmailToken {
                token: "abc".to_owned(),
                next: Some("/my-access".to_owned()),
                revision: None
            }
        );
        assert_eq!(
            parse_account_route("/verify-email", "token=abc&next=%2Flogin"),
            AccountRoute::VerifyEmailToken {
                token: "abc".to_owned(),
                next: None,
                revision: None
            }
        );
    }

    #[test]
    fn parser_maps_signup_tokenless_and_invitation() {
        assert_eq!(
            parse_account_route("/signup", ""),
            AccountRoute::SignUp {
                invitation_token: None
            }
        );
        assert_eq!(
            parse_account_route("/signup", "token=abc"),
            AccountRoute::SignUp {
                invitation_token: Some("abc".to_owned())
            }
        );
        assert_eq!(
            parse_account_route("/signup", "invitation_token=xyz"),
            AccountRoute::SignUp {
                invitation_token: Some("xyz".to_owned())
            }
        );
        assert_eq!(
            parse_account_route("/signup", "invitation_token=&token=abc"),
            AccountRoute::SignUp {
                invitation_token: Some("abc".to_owned())
            }
        );
        for query in [
            "token=",
            "token=a&token=b",
            "invitation_token=a&invitation_token=b",
        ] {
            assert_eq!(
                parse_account_route("/signup", query),
                AccountRoute::SignUp {
                    invitation_token: None
                },
                "{query}"
            );
        }
    }

    #[test]
    fn onboarding_callback_maps_to_onboarding_route() {
        assert_eq!(
            safe_return_path("/onboarding"),
            Some("/onboarding".to_owned())
        );
        assert_eq!(login_callback("/onboarding"), Some("/onboarding".to_owned()));
        assert_eq!(
            parse_account_route("/login", "next=%2Fonboarding"),
            AccountRoute::Login {
                next: Some("/onboarding".to_owned()),
                reason: None,
                revision: None
            }
        );
        assert_eq!(
            parse_account_route("/onboarding", ""),
            AccountRoute::Onboarding
        );
        assert_eq!(
            parse_account_route("/onboarding", "next=%2Fmy-access"),
            AccountRoute::Onboarding
        );
        for path in [
            "/onboarding/",
            "/onboarding/extra",
            "/Onboarding",
            "/onboardings",
            "/onboardin",
            "",
        ] {
            assert_eq!(
                parse_account_route(path, ""),
                AccountRoute::NotFound,
                "{path}"
            );
        }
        let out = render(AccountRoute::Onboarding);
        assert!(out.has("Bring your team together"), "{:?}", out.texts);
        assert!(!out.has("That page was not found."), "{:?}", out.texts);
        let out = render(AccountRoute::NotFound);
        assert!(out.has("That page was not found."), "{:?}", out.texts);
        assert!(!out.has("Bring your team together"), "{:?}", out.texts);
        assert!(!out.has("Save profile"), "{:?}", out.texts);
    }

    #[test]
    fn launch_adapter_uses_current_user_and_holding() {
        assert_eq!(
            account_launch_for(Some("user-1"), Some("acme"), Some("/security")),
            LaunchOutcome::Go("/security".to_owned())
        );
        assert_eq!(
            account_launch_for(None, Some("acme"), Some("/security")),
            LaunchOutcome::Login(
                "/login?next=%2Faccount%2Flaunch%3Fnext%3D%252Fsecurity".to_owned()
            )
        );
        assert_eq!(
            account_launch_for(Some("user-1"), Some("acme"), Some("/holdings/acme/front?tab=inbox")),
            LaunchOutcome::Go("/holdings/acme/front?tab=inbox".to_owned())
        );
        assert_eq!(
            account_launch_for(Some(""), Some("acme"), Some("/holdings/acme/front")),
            LaunchOutcome::Login("/login?next=%2Fholdings%2Facme%2Ffront".to_owned())
        );
        assert_eq!(
            account_launch_for(Some("user-1"), Some("acme"), Some("/holdings/northstar/front")),
            LaunchOutcome::Invalid
        );
        assert_eq!(
            account_launch_for(Some("user-1"), None, Some("/holdings/acme/front")),
            LaunchOutcome::Invalid
        );
        assert_eq!(
            account_launch_for(Some("user-1"), Some("bad slug"), Some("/security")),
            LaunchOutcome::Invalid
        );
        assert_eq!(
            account_launch_for(Some("user-1"), Some("acme"), Some("/login")),
            LaunchOutcome::Invalid
        );
        assert_eq!(
            account_launch_for(Some("user-1"), Some("acme"), Some("/")),
            LaunchOutcome::Invalid
        );
    }

    #[test]
    fn device_return_target_builds_closed_bridge() {
        assert_eq!(
            device_return_target(Some("finance"), Some("/holdings/acme/front?token=secret"), Some("acme")),
            Some(
                "/account/device-return?app=finance&next=%2Fholdings%2Facme%2Ffront&holding=acme"
                    .to_owned()
            )
        );
        assert_eq!(
            device_return_target(Some("apps"), None, None),
            Some("/account/device-return?app=apps&next=%2F".to_owned())
        );
        assert_eq!(device_return_target(None, Some("/my-access"), None), None);
        assert_eq!(
            device_return_target(Some("bad app"), Some("/my-access"), None),
            None
        );
        assert_eq!(
            device_return_target(Some("apps"), Some("/my-access"), Some("bad slug")),
            None
        );
        for app in ["account", "booking", "portal", "legal-portal", "forms", "evilapp", ""] {
            assert_eq!(
                device_return_target(Some(app), Some("/my-access"), None),
                None,
                "{app}"
            );
        }
        assert_eq!(
            device_return_target(Some("admin"), Some("//evil.test/my-access"), Some("acme")),
            Some(
                "/account/device-return?app=admin&next=%2F&holding=acme".to_owned()
            )
        );
    }

    #[test]
    fn parser_maps_recovery_and_device_return_deep_links() {
        assert_eq!(
            parse_account_route("/reset-password", "token=abc&error=invalid"),
            AccountRoute::ResetPassword {
                token: "abc".to_owned(),
                invalid: true
            }
        );
        assert_eq!(
            parse_account_route("/reset-password", "token=abc&error="),
            AccountRoute::ResetPassword {
                token: "abc".to_owned(),
                invalid: false
            }
        );
        assert_eq!(
            parse_account_route("/account/device-return", ""),
            AccountRoute::DeviceReturn {
                app: None,
                next: None,
                holding: None,
                valid: false
            }
        );
        assert_eq!(
            parse_account_route("/account/device-return", "app=finance"),
            AccountRoute::DeviceReturn {
                app: Some("finance".to_owned()),
                next: Some("/".to_owned()),
                holding: None,
                valid: true
            }
        );
        assert_eq!(
            parse_account_route(
                "/account/device-return",
                "app=finance&next=%2F%2Fevil.test%2Fmy-access"
            ),
            AccountRoute::DeviceReturn {
                app: Some("finance".to_owned()),
                next: Some("/".to_owned()),
                holding: None,
                valid: true
            }
        );
        assert_eq!(
            parse_account_route(
                "/account/device-return",
                "app=finance&next=%2Fholdings%2Facme%2Ffront&holding=acme"
            ),
            AccountRoute::DeviceReturn {
                app: Some("finance".to_owned()),
                next: Some("/holdings/acme/front".to_owned()),
                holding: Some("acme".to_owned()),
                valid: true
            }
        );
        for query in [
            "app=finance&next=%2Fmy-access&extra=x",
            "app=finance&app=apps&next=%2Fmy-access",
            "next=%2Fmy-access",
            "app=bad%20app&next=%2Fmy-access",
            "app=finance&next=%2Fmy-access&holding=bad%20slug",
            "app=account&next=%2Fmy-access",
            "app=booking&next=%2Fmy-access",
            "app=portal&next=%2Fmy-access",
            "app=legal-portal&next=%2Fmy-access",
            "app=forms&next=%2Fmy-access",
            "app=evilapp&next=%2Fmy-access",
            "app=&next=%2Fmy-access",
            "app=finance&next=%2Fmy-access&next=%2Fsecurity",
            "app=finance&next=%2Fmy-access&holding=acme&holding=erpx",
            "app=finance&next=%2Fmy-access&holding=",
        ] {
            assert_eq!(
                parse_account_route("/account/device-return", query),
                AccountRoute::DeviceReturn {
                    app: None,
                    next: None,
                    holding: None,
                    valid: false
                },
                "{query}"
            );
        }
    }

    #[test]
    fn parser_maps_routes_and_rejects_bad_legal_continue() {
        assert_eq!(parse_account_route("/", ""), AccountRoute::Home);
        assert_eq!(
            parse_account_route("/access-reviews", ""),
            AccountRoute::AccessReviews
        );
        assert_eq!(
            parse_account_route("/access-reviews/", ""),
            AccountRoute::NotFound
        );
        assert_eq!(
            parse_account_route("/activate", "token=abc"),
            AccountRoute::Activate {
                token: "abc".to_owned()
            }
        );
        assert_eq!(
            parse_account_route("/join", "holding=acme&token=t1"),
            AccountRoute::Join {
                holding: "acme".to_owned(),
                token: "t1".to_owned()
            }
        );
        assert_eq!(
            parse_account_route("/legal-portal/continue", "holding=acme&share=s1"),
            AccountRoute::LegalContinue {
                holding: "acme".to_owned(),
                share: "s1".to_owned()
            }
        );
        assert_eq!(
            parse_account_route("/legal-portal/continue", "holding=acme&share=s1#"),
            AccountRoute::LegalContinue {
                holding: "acme".to_owned(),
                share: "s1".to_owned()
            }
        );
        assert_eq!(
            parse_account_route("/legal-portal/continue", "holding=acme&share=s1#frag"),
            AccountRoute::NotFound
        );
        assert_eq!(
            parse_account_route("/legal-portal/continue", "holding=acme&share=s1&extra=x"),
            AccountRoute::NotFound
        );
        assert_eq!(
            parse_account_route("/legal-portal/continue", "holding=acme"),
            AccountRoute::NotFound
        );
        assert_eq!(
            parse_account_route("/account/launch", "next=%2Fsecurity%3Ftab%3Dsessions"),
            AccountRoute::Launch {
                next: Some("/security?tab=sessions".to_owned())
            }
        );
        assert_eq!(
            parse_account_route("/account/launch", "next=%2Fevil&other=1"),
            AccountRoute::Launch { next: None }
        );
        assert_eq!(parse_account_route("/nope", ""), AccountRoute::NotFound);
        assert_eq!(
            parse_account_route("/login", "next=%2Fmy-access&next=%2Fsecurity"),
            AccountRoute::Login {
                next: None,
                reason: None,
                revision: None
            }
        );
    }

    #[test]
    fn parser_maps_login_sso_trio_to_authorize_next() {
        let transaction = "123e4567-e89b-42d3-a456-426614174000";
        let state = "s".repeat(43);
        let challenge = "c".repeat(43);
        let authorize = format!(
            "/sso/authorize?transaction={transaction}&state={state}&challenge={challenge}"
        );
        assert_eq!(
            parse_account_route(
                "/login",
                &format!("sso={transaction}&state={state}&challenge={challenge}")
            ),
            AccountRoute::Login {
                next: Some(authorize.clone()),
                reason: None,
                revision: None
            }
        );
        assert_eq!(
            parse_account_route(
                "/login",
                &format!(
                    "sso={transaction}&state={state}&challenge={challenge}&next=%2Fmy-access&reason=sign_in&revision=3"
                )
            ),
            AccountRoute::Login {
                next: Some(authorize),
                reason: Some("sign_in".to_owned()),
                revision: Some(3)
            }
        );
        for query in [
            format!(
                "sso={}&state={state}&challenge={challenge}&next=%2Fmy-access",
                transaction.to_uppercase()
            ),
            format!(
                "sso={transaction}&state={}&challenge={challenge}&next=%2Fmy-access",
                "s".repeat(42)
            ),
            format!(
                "sso={transaction}&state={state}&challenge={}++&next=%2Fmy-access",
                "c".repeat(42)
            ),
            format!("sso={transaction}&state={state}&next=%2Fmy-access"),
            format!(
                "sso={transaction}&sso={transaction}&state={state}&challenge={challenge}&next=%2Fmy-access"
            ),
            format!(
                "sso={transaction}&state={state}&state={state}&challenge={challenge}&next=%2Fmy-access"
            ),
            format!(
                "sso=short&state={state}&challenge={challenge}&next=%2Fmy-access"
            ),
        ] {
            assert_eq!(
                parse_account_route("/login", &query),
                AccountRoute::Login {
                    next: Some("/my-access".to_owned()),
                    reason: None,
                    revision: None
                },
                "{query}"
            );
        }
    }

    #[test]
    fn device_return_route_preserves_params_without_client_auth() {
        let route = parse_account_route(
            "/account/device-return",
            "app=finance&next=%2Fholdings%2Facme%2Ffront&holding=acme",
        );
        let target =
            "/account/device-return?app=finance&next=%2Fholdings%2Facme%2Ffront&holding=acme";
        for session in [
            StubSession::SignedIn,
            StubSession::Anonymous,
            StubSession::Pending,
        ] {
            let out = render_with(route.clone(), "en", "system", session);
            assert!(out.has_attr("href", target), "{target} {:?}", out.attrs);
            assert!(out.has("Continue to your app."), "{:?}", out.texts);
            assert!(!out.has("Loading…"), "{:?}", out.texts);
            assert!(!out.has("Sign in to continue"), "{:?}", out.texts);
        }
        for denied in [
            parse_account_route("/account/device-return", "app=evilapp&next=%2Fmy-access"),
            parse_account_route("/account/device-return", ""),
            AccountRoute::DeviceReturn {
                app: Some("evilapp".to_owned()),
                next: Some("/my-access".to_owned()),
                holding: None,
                valid: true,
            },
            AccountRoute::DeviceReturn {
                app: Some("finance".to_owned()),
                next: Some("/my-access".to_owned()),
                holding: None,
                valid: false,
            },
        ] {
            let out = render(denied);
            assert!(
                out.has("That page was not found."),
                "{:?}",
                out.texts
            );
            assert!(
                !out.attrs
                    .iter()
                    .any(|(key, value)| key == "href" && value.contains("device-return")),
                "{:?}",
                out.attrs
            );
        }
    }

    #[test]
    fn login_sso_route_reaches_sign_in_form() {
        let transaction = "123e4567-e89b-42d3-a456-426614174000";
        let query = format!(
            "sso={transaction}&state={}&challenge={}",
            "s".repeat(43),
            "c".repeat(43)
        );
        let out = render(parse_account_route("/login", &query));
        assert!(out.has("Sign in"), "{:?}", out.texts);
        assert!(out.has("Forgot password"), "{:?}", out.texts);
    }

    #[test]
    fn parser_maps_work_role_with_holding_from_only() {
        assert_eq!(
            parse_account_route("/work-role", "from=%2Fholdings%2Facme%2Ffront"),
            AccountRoute::WorkRole {
                from: Some("/holdings/acme/front".to_owned())
            }
        );
        assert_eq!(
            parse_account_route("/work-role", "from=%2Fplatform%2Fmanage"),
            AccountRoute::WorkRole { from: None }
        );
        assert_eq!(
            parse_account_route("/work-role", "from=%2Fsettings"),
            AccountRoute::WorkRole { from: None }
        );
        assert_eq!(
            parse_account_route("/work-role", ""),
            AccountRoute::WorkRole { from: None }
        );
        assert_eq!(
            parse_account_route(
                "/work-role",
                "from=%2Fholdings%2Facme&from=%2Fholdings%2Facme"
            ),
            AccountRoute::WorkRole { from: None }
        );
        assert_eq!(
            parse_account_route(
                "/work-role",
                "from=%2Fholdings%2Facme%2Ffront%3Ftoken%3Dsecret%26tab%3Dinbox"
            ),
            AccountRoute::WorkRole {
                from: Some("/holdings/acme/front?tab=inbox".to_owned())
            }
        );
        assert_eq!(
            parse_account_route(
                "/work-role",
                "from=%2Fholdings%2Facme%2Ffront%23token%3Dsecret"
            ),
            AccountRoute::WorkRole {
                from: Some("/holdings/acme/front".to_owned())
            }
        );
        for query in [
            "from=%2Fholdings%2Facme%2F..%2Ffront",
            "from=%2Fholdings%2F%252e%252e%2Ffront",
            "from=%2Fholdings%2Facme%252Ffront",
        ] {
            assert_eq!(
                parse_account_route("/work-role", query),
                AccountRoute::WorkRole { from: None },
                "{query}"
            );
        }
    }

    #[test]
    fn parser_maps_work_context_and_gates_bad_inputs() {
        assert_eq!(
            parse_account_route(
                "/work-context",
                "from=%2Fholdings%2Facme%2Ffront&companyId=co-1"
            ),
            AccountRoute::WorkContext {
                from: "/holdings/acme/front".to_owned(),
                company_id: Some("co-1".to_owned()),
            }
        );
        assert_eq!(
            parse_account_route("/work-context", "from=%2Fplatform%2Fmanage"),
            AccountRoute::WorkContext {
                from: "/platform/manage".to_owned(),
                company_id: None,
            }
        );
        for query in [
            "from=%2Fsettings",
            "from=%2Fholdings%2Facme%252Ffront",
            "from=%2Fholdings%2Facme&from=%2Fholdings%2Facme",
            "companyId=co-1",
            "",
        ] {
            assert_eq!(
                parse_account_route("/work-context", query),
                AccountRoute::WorkContext {
                    from: String::new(),
                    company_id: if query.contains("companyId") {
                        Some("co-1".to_owned())
                    } else {
                        None
                    },
                },
                "{query}"
            );
        }
        assert_eq!(
            parse_account_route(
                "/work-context",
                "from=%2Fholdings%2Facme%2Ffront&companyId="
            ),
            AccountRoute::WorkContext {
                from: "/holdings/acme/front".to_owned(),
                company_id: Some(String::new()),
            }
        );
        assert_eq!(
            parse_account_route(
                "/work-context",
                "from=%2Fholdings%2Facme%2Ffront&companyId=co-1&companyId=co-2"
            ),
            AccountRoute::WorkContext {
                from: "/holdings/acme/front".to_owned(),
                company_id: Some(String::new()),
            }
        );
        let long_company = "a".repeat(129);
        assert_eq!(
            parse_account_route(
                "/work-context",
                &format!("from=%2Fholdings%2Facme%2Ffront&companyId={long_company}")
            ),
            AccountRoute::WorkContext {
                from: "/holdings/acme/front".to_owned(),
                company_id: Some(long_company),
            }
        );
    }

    use crate::port::{
        AccountError, EmergencyStatus, Fut, Invitation, InvitationListItem, InvitationListScope,
        Profile, ProfileSave, QuickAccess, Security, SessionInfo, TimePreference,
    };
    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
    use dioxus::prelude::VirtualDom;
    use std::sync::Arc;

    #[derive(Clone)]
    enum StubSession {
        SignedIn,
        Anonymous,
        EmptyUser,
        Failed(AccountError),
        Pending,
    }

    fn sample_info(user_id: &str) -> SessionInfo {
        SessionInfo {
            user_id: user_id.to_owned(),
            name: "Ada Example".to_owned(),
            email: "ada@example.test".to_owned(),
            email_verified: true,
            image: None,
            session_id: "session-1".to_owned(),
            expires_at: "2027-01-15T20:30:00.000Z".to_owned(),
            created_at: "2027-01-15T08:30:00.000Z".to_owned(),
            updated_at: "2027-01-15T08:30:00.000Z".to_owned(),
        }
    }

    struct Stub {
        appearance: &'static str,
        session: StubSession,
    }

    impl AccountPort for Stub {
        fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
            Box::pin(async move {
                Ok(Profile {
                    name: "Ada Example".to_owned(),
                    email: "ada@example.test".to_owned(),
                    language: "en".to_owned(),
                    appearance: self.appearance.to_owned(),
                    version: 1,
                })
            })
        }

        fn save_profile<'a>(&'a self, _input: &'a ProfileSave) -> Fut<'a, Profile> {
            Box::pin(async move {
                Ok(Profile {
                    name: "Ada Example".to_owned(),
                    email: "ada@example.test".to_owned(),
                    language: "en".to_owned(),
                    appearance: self.appearance.to_owned(),
                    version: 2,
                })
            })
        }

        fn get_security<'a>(&'a self) -> Fut<'a, Security> {
            Box::pin(async move {
                Ok(Security {
                    account_key: "acct-stub".to_owned(),
                    revision: "rev-1".to_owned(),
                    mfa_enabled: false,
                    mfa_fresh_until: None,
                    families: Vec::new(),
                    legacy_sessions: 0,
                })
            })
        }

        fn inspect_invitation<'a>(&'a self, _token: &'a str) -> Fut<'a, Invitation> {
            Box::pin(async move { Err(AccountError::Unavailable("stub".to_owned())) })
        }

        fn list_assignments<'a>(&'a self) -> Fut<'a, Vec<crate::port::Assignment>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn list_invitations<'a>(
            &'a self,
            _scope: &'a InvitationListScope,
        ) -> Fut<'a, Vec<InvitationListItem>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn get_quick_access<'a>(
            &'a self,
            _area: QuickArea,
            _from: Option<&'a str>,
        ) -> Fut<'a, QuickAccess> {
            Box::pin(async move {
                Ok(QuickAccess {
                    pinned_ids: Some(Vec::new()),
                    version: 1,
                })
            })
        }

        fn get_emergency<'a>(&'a self) -> Fut<'a, EmergencyStatus> {
            Box::pin(async move {
                Ok(EmergencyStatus {
                    access: Vec::new(),
                    unavailable_scopes: Vec::new(),
                })
            })
        }

        fn list_sessions<'a>(&'a self) -> Fut<'a, Vec<crate::port::ListedSession>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn get_current_session<'a>(&'a self) -> Fut<'a, Option<SessionInfo>> {
            let session = self.session.clone();
            Box::pin(async move {
                match session {
                    StubSession::SignedIn => Ok(Some(sample_info("user-1"))),
                    StubSession::Anonymous => Ok(None),
                    StubSession::EmptyUser => Ok(Some(sample_info(""))),
                    StubSession::Failed(error) => Err(error),
                    StubSession::Pending => std::future::pending().await,
                }
            })
        }

        fn get_time_preference<'a>(&'a self, _user_id: &'a str) -> Fut<'a, TimePreference> {
            Box::pin(async move {
                Ok(TimePreference {
                    mode: "manual".to_owned(),
                    time_zone: Some("UTC".to_owned()),
                    hour_cycle: "h23".to_owned(),
                    version: 1,
                })
            })
        }
    }

    #[derive(Clone)]
    struct AppP {
        port: Arc<dyn AccountPort>,
        route: AccountRoute,
        language: String,
    }

    fn app(p: AppP) -> Element {
        AccountApp(
            p.port,
            p.route,
            p.language,
            "/apps".to_owned(),
            "https://legal.example.test".to_owned(),
        )
    }

    #[derive(Default)]
    struct Out {
        texts: Vec<String>,
        attrs: Vec<(String, String)>,
    }

    impl Out {
        fn has(&self, needle: &str) -> bool {
            self.texts.iter().any(|text| text.contains(needle))
        }

        fn has_attr(&self, name: &str, value: &str) -> bool {
            self.attrs
                .iter()
                .any(|(key, text)| key == name && text == value)
        }
    }

    fn collect(out: &mut Out, mutations: &Mutations) {
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    out.texts.push(value.clone());
                }
                Mutation::SetAttribute {
                    name,
                    value: AttributeValue::Text(value),
                    ..
                } => {
                    out.attrs.push((name.clone(), value.clone()));
                    out.texts.push(value.clone());
                }
                _ => {}
            }
        }
    }

    fn render(route: AccountRoute) -> Out {
        render_lang(route, "en")
    }

    fn render_lang(route: AccountRoute, language: &str) -> Out {
        render_with(route, language, "system", StubSession::SignedIn)
    }

    fn render_with(
        route: AccountRoute,
        language: &str,
        appearance: &'static str,
        session: StubSession,
    ) -> Out {
        let mut dom = VirtualDom::new_with_props(
            app,
            AppP {
                port: Arc::new(Stub { appearance, session }),
                route,
                language: language.to_owned(),
            },
        );
        let mut out = Out::default();
        collect(&mut out, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect(&mut out, &mutations);
            if done {
                break;
            }
        }
        out
    }

    #[test]
    fn my_access_shows_quick_shelf() {
        let out = render(AccountRoute::MyAccessList);
        assert!(out.has("Quick access"), "{:?}", out.texts);
        assert!(out.has("Roles & permissions"), "{:?}", out.texts);
        assert!(
            !out.has("Select a current workspace to save your shortcuts."),
            "{:?}",
            out.texts
        );
        assert!(!out.has("Open workspace"), "{:?}", out.texts);
    }

    #[test]
    fn security_shows_quick_shelf() {
        let out = render(AccountRoute::Security);
        assert!(out.has("Quick access"), "{:?}", out.texts);
        assert!(out.has("Authenticator & sessions"), "{:?}", out.texts);
        assert!(
            !out.has("Select a current workspace to save your shortcuts."),
            "{:?}",
            out.texts
        );
        assert!(!out.has("Open workspace"), "{:?}", out.texts);
    }

    #[test]
    fn work_context_route_shows_issue_for_bad_from_without_data() {
        let out = render(AccountRoute::WorkContext {
            from: "/settings".to_owned(),
            company_id: Some("co-1".to_owned()),
        });
        assert!(out.has("Current workspace"), "{:?}", out.texts);
        assert!(
            out.has("Use the current workspace page."),
            "{:?}",
            out.texts
        );
        assert!(!out.has("Selected role"), "{:?}", out.texts);
    }

    #[test]
    fn work_context_route_reaches_screen_for_valid_from() {
        let out = render(AccountRoute::WorkContext {
            from: "/holdings/acme/front".to_owned(),
            company_id: None,
        });
        assert!(out.has("Current workspace"), "{:?}", out.texts);
        assert!(
            !out.has("Use the current workspace page."),
            "{:?}",
            out.texts
        );
    }

    #[test]
    fn my_profile_lacks_quick_shelf() {
        let out = render(AccountRoute::MyProfile);
        assert!(!out.has("Quick access"), "{:?}", out.texts);
    }

    #[test]
    fn root_locale_and_theme_use_safe_allowlist() {
        assert_eq!(locale_of("en"), "en");
        assert_eq!(locale_of("en-US"), "en");
        assert_eq!(locale_of("th"), "th");
        assert_eq!(locale_of("th-TH"), "th");
        assert_eq!(locale_of("TH"), "th");
        assert_eq!(locale_of("fr"), "en");
        assert_eq!(locale_of("fr-FR"), "en");
        assert_eq!(locale_of(""), "en");
        assert_eq!(locale_of("en\" onload=\"x"), "en");
        assert_eq!(theme_of("light"), "light");
        assert_eq!(theme_of("dark"), "dark");
        assert_eq!(theme_of("system"), "system");
        assert_eq!(theme_of("blue"), "system");
        assert_eq!(theme_of(""), "system");
    }

    #[test]
    fn root_carries_safe_layout_metadata_for_unsupported_locale() {
        let login = AccountRoute::Login {
            next: None,
            reason: None,
            revision: None,
        };
        let out = render_lang(login.clone(), "fr");
        assert!(out.has_attr("lang", "en"), "{:?}", out.attrs);
        assert!(out.has_attr("data-locale", "en"), "{:?}", out.attrs);
        assert!(out.has_attr("dir", "ltr"), "{:?}", out.attrs);
        assert!(out.has_attr("data-theme", "system"), "{:?}", out.attrs);
        assert!(out.has_attr("data-layout", "account"), "{:?}", out.attrs);
        assert!(!out.has_attr("lang", "fr"), "{:?}", out.attrs);
        assert!(!out.has_attr("data-locale", "fr"), "{:?}", out.attrs);
        assert_eq!(
            out.attrs
                .iter()
                .filter(|(key, text)| key == "class" && text == "acc-root")
                .count(),
            1,
            "{:?}",
            out.attrs
        );
        assert!(out.texts.iter().any(|text| text == "ltr"), "{:?}", out.texts);
        assert!(out.texts.iter().any(|text| text == "account"), "{:?}", out.texts);
        assert!(!out.texts.iter().any(|text| text == "fr"), "{:?}", out.texts);
        let out = render_lang(login.clone(), "th-TH");
        assert!(out.has_attr("lang", "th"), "{:?}", out.attrs);
        assert!(out.has_attr("data-locale", "th"), "{:?}", out.attrs);
        assert!(out.has_attr("dir", "ltr"), "{:?}", out.attrs);
        assert!(out.has_attr("data-theme", "system"), "{:?}", out.attrs);
        let out = render_with(login, "en", "dark", StubSession::SignedIn);
        assert!(out.has_attr("data-locale", "en"), "{:?}", out.attrs);
        assert!(out.has_attr("data-theme", "dark"), "{:?}", out.attrs);
    }

    #[test]
    fn home_gate_pending_shows_loading_without_sign_in_prompt() {
        let out = render_with(
            AccountRoute::Home,
            "en",
            "system",
            StubSession::Pending,
        );
        assert!(out.has("Loading…"), "{:?}", out.texts);
        assert!(!out.has("Sign-in required"), "{:?}", out.texts);
        assert!(!out.has("Sign in to continue"), "{:?}", out.texts);
        assert!(!out.has("Retry"), "{:?}", out.texts);
        assert!(!out.has("Time settings"), "{:?}", out.texts);
    }

    #[test]
    fn home_gate_anonymous_shows_sign_in_without_retry_or_time_settings() {
        let out = render_with(
            AccountRoute::Home,
            "en",
            "system",
            StubSession::Anonymous,
        );
        assert!(out.has("Sign-in required"), "{:?}", out.texts);
        assert!(
            out.has_attr("href", "/login?next=%2Fmy-profile"),
            "{:?}",
            out.attrs
        );
        assert!(!out.has("Retry"), "{:?}", out.texts);
        assert!(!out.has("Time settings"), "{:?}", out.texts);
        assert!(!out.has("Save profile"), "{:?}", out.texts);
    }

    #[test]
    fn home_gate_session_error_shows_line_sign_in_and_retry() {
        let out = render_with(
            AccountRoute::Home,
            "en",
            "system",
            StubSession::Failed(AccountError::Unavailable("session down".to_owned())),
        );
        assert!(out.has("session down"), "{:?}", out.texts);
        assert!(
            out.has_attr("href", "/login?next=%2Fmy-profile"),
            "{:?}",
            out.attrs
        );
        assert!(out.has("Retry"), "{:?}", out.texts);
        assert!(!out.has("Time settings"), "{:?}", out.texts);
    }

    #[test]
    fn home_gate_empty_user_is_denied_without_retry_or_time_settings() {
        let out = render_with(
            AccountRoute::Home,
            "en",
            "system",
            StubSession::EmptyUser,
        );
        assert!(out.has("Sign-in required"), "{:?}", out.texts);
        assert!(
            out.has_attr("href", "/login?next=%2Fmy-profile"),
            "{:?}",
            out.attrs
        );
        assert!(!out.has("Retry"), "{:?}", out.texts);
        assert!(!out.has("Time settings"), "{:?}", out.texts);
    }
}
