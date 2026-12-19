use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    AccountError, AccountPort, QuickArea, quick_from_ok, valid_return_path, work_from_ok,
};
use crate::screens::{
    AccountShell, ActivateRecord, AssignmentDetailRecord, ChangePasswordRecord,
    CurrentSessionRecord, DeviceAccountsRecord, ForgotPasswordRecord, InvitationListRecord,
    JoinRecord, LaunchRecord, LegalContinueRecord, LegalEnrollRecord, MyAccess, NotFoundRecord,
    ProfileImageRecord, ProfileRecord, QuickAccessShelf, ResetPasswordRecord, RoleContext,
    SecurityRecord, SessionsRecord, ShellCurrent, SignInRecord, SignUpRecord, SsoAuthorizeRecord,
    TimePreferenceRecord, VerifyEmailRecord, VerifyEmailTokenRecord, VerifyPasswordRecord,
    WorkContextRecord, error_line, retryable,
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
    },
    VerifyEmail,
    VerifyEmailToken {
        token: String,
        next: Option<String>,
        revision: Option<i64>,
    },
    SignUp {
        invitation_token: String,
    },
    Join {
        holding: String,
        token: String,
    },
    MyProfile,
    MyAccessList,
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
        next: Option<String>,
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

const SELF_PATHS: [&str; 3] = ["/my-access", "/security", "/my-profile"];
const CREDENTIAL_KEYS: [&str; 5] = ["code", "state", "token", "session_token", "_rsc"];

fn raw_bad(value: &str) -> bool {
    value.chars().any(|character| {
        matches!(character, '\\')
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
            !CREDENTIAL_KEYS.contains(&key.as_str())
        })
        .collect();
    let mut out = path.to_owned();
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    if let Some(fragment) = hash {
        out.push('#');
        out.push_str(fragment);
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
        if hash.is_none() && before_hash.starts_with("/account/launch?") {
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
        return LaunchOutcome::Go(target.to_owned());
    }
    match account_workspace_login_return(Some(target)) {
        Some(login_next) => LaunchOutcome::Login(format!(
            "/login?next={}",
            erpx_client::wire::escape(&login_next)
        )),
        None => LaunchOutcome::Invalid,
    }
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
                next: sso_next.or_else(|| one("next")),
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
        },
        "/verify-email" => match one("token") {
            Some(token) if !token.is_empty() => AccountRoute::VerifyEmailToken {
                token,
                next: one("next"),
                revision: revision_of(&pairs),
            },
            _ => AccountRoute::VerifyEmail,
        },
        "/signup" => AccountRoute::SignUp {
            invitation_token: one("invitation_token")
                .or_else(|| one("token"))
                .unwrap_or_default(),
        },
        "/join" => AccountRoute::Join {
            holding: one("holding").unwrap_or_default(),
            token: one("token").unwrap_or_default(),
        },
        "/my-profile" => AccountRoute::MyProfile,
        "/my-access" => AccountRoute::MyAccessList,
        "/my-access/assignment" => AccountRoute::AssignmentDetail {
            id: one("id").unwrap_or_default(),
        },
        "/security" => AccountRoute::Security,
        "/legal-portal/enroll" => AccountRoute::LegalEnroll {
            token: one("token").unwrap_or_default(),
        },
        "/legal-portal/continue" => {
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
        "/account/device-return" => AccountRoute::DeviceReturn { next: one("next") },
        "/work-role" => {
            let from = one("from").filter(|value| quick_from_ok(QuickArea::WorkRole, Some(value)));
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
    let first = port.clone();
    let session = use_resource(move || {
        let p = first.clone();
        async move { p.get_current_session().await }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = session;
        r.restart();
    });
    let resolved = {
        let got = session.read();
        match (*got).as_ref() {
            None => None,
            Some(Ok(Some(info))) if !info.user_id.is_empty() => Some(Ok(info.user_id.clone())),
            Some(Ok(_)) => Some(Err(AccountError::Unauthorized)),
            Some(Err(error)) => Some(Err(error.clone())),
        }
    };
    match resolved {
        None => rsx! {
            p { class: "acc-muted", "Loading…" }
        },
        Some(Err(error)) => {
            let line = error_line(&error);
            let show_retry = retryable(&error);
            rsx! {
                div { class: "acc-load-error",
                    p { class: "acc-error", role: "alert", "{line}" }
                    if show_retry {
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
        Some(Ok(user_id)) => TimePreferenceRecord(port, user_id),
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
    match route {
        AccountRoute::Home | AccountRoute::ProductEntry | AccountRoute::MyProfile => rsx! {
            div {
                {AccountShell(ShellCurrent::Profile, language.clone(), apps_href.clone())}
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
            let callback = next.filter(|value| valid_return_path(value));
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
        AccountRoute::ResetPassword { token } => ResetPasswordRecord(port, token),
        AccountRoute::VerifyEmail => VerifyEmailRecord(port),
        AccountRoute::VerifyEmailToken {
            token,
            next,
            revision,
        } => {
            let callback = next.filter(|value| valid_return_path(value));
            VerifyEmailTokenRecord(port, token, callback, revision)
        }
        AccountRoute::SignUp { invitation_token } => SignUpRecord(port, invitation_token),
        AccountRoute::Join { holding, token } => JoinRecord(port, holding, token),
        AccountRoute::MyAccessList => rsx! {
            div {
                {AccountShell(ShellCurrent::Access, language.clone(), apps_href.clone())}
                {MyAccess(port.clone())}
                {InvitationListRecord(port.clone())}
                {QuickAccessShelf(port.clone(), QuickArea::MyAccess, None, false, false)}
            }
        },
        AccountRoute::AssignmentDetail { id } => AssignmentDetailRecord(port, id),
        AccountRoute::Security => rsx! {
            div {
                {AccountShell(ShellCurrent::Security, language.clone(), apps_href.clone())}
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
        AccountRoute::DeviceReturn { .. } => DeviceAccountsRecord(port),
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
        assert_eq!(account_workspace_target(Some("/account/profile")), None);
        assert_eq!(account_workspace_target(Some("//evil.test/my-access")), None);
        assert_eq!(account_workspace_target(Some("/my-access%2f..%2fsecret")), None);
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
    }

    #[test]
    fn parser_maps_routes_and_rejects_bad_legal_continue() {
        assert_eq!(parse_account_route("/", ""), AccountRoute::Home);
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

    struct Stub;

    impl AccountPort for Stub {
        fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
            Box::pin(async move {
                Ok(Profile {
                    name: "Ada Example".to_owned(),
                    email: "ada@example.test".to_owned(),
                    language: "en".to_owned(),
                    appearance: "system".to_owned(),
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
                    appearance: "system".to_owned(),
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
            Box::pin(async move {
                Ok(Some(SessionInfo {
                    user_id: "user-1".to_owned(),
                    name: "Ada Example".to_owned(),
                    email: "ada@example.test".to_owned(),
                    email_verified: true,
                    image: None,
                    session_id: "session-1".to_owned(),
                    expires_at: "2027-01-15T20:30:00.000Z".to_owned(),
                    created_at: "2027-01-15T08:30:00.000Z".to_owned(),
                    updated_at: "2027-01-15T08:30:00.000Z".to_owned(),
                }))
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
    }

    fn app(p: AppP) -> Element {
        AccountApp(
            p.port,
            p.route,
            "en".to_owned(),
            "/apps".to_owned(),
            "https://legal.example.test".to_owned(),
        )
    }

    #[derive(Default)]
    struct Out {
        texts: Vec<String>,
    }

    impl Out {
        fn has(&self, needle: &str) -> bool {
            self.texts.iter().any(|text| text.contains(needle))
        }
    }

    fn collect(out: &mut Out, mutations: &Mutations) {
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    out.texts.push(value.clone());
                }
                Mutation::SetAttribute {
                    value: AttributeValue::Text(value),
                    ..
                } => out.texts.push(value.clone()),
                _ => {}
            }
        }
    }

    fn render(route: AccountRoute) -> Out {
        let mut dom = VirtualDom::new_with_props(
            app,
            AppP {
                port: Arc::new(Stub),
                route,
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
}
