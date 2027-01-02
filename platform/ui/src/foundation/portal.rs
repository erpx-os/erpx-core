use std::sync::Arc;

use dioxus::prelude::*;

use super::client_config::{default_base, live_config, loopback_host, setting};
use super::company_selector::stored_company_selector;
use super::customer::customer_strip_base;
use super::query::decode_part;
use super::role_choice::{role_go, role_next};

#[cfg(target_arch = "wasm32")]
use super::client_config::{location_host, location_origin};
use super::{
    Aurora, CSS, Live, blocked_transport, client_transport, held_context, pct_decode,
    upload_segment_ok, with_selector_header,
};

#[cfg(target_arch = "wasm32")]
use super::recruit_xhr_text;

#[derive(Clone)]
pub(super) struct PortalPort(pub(super) Arc<dyn erpx_portal_product_ui::PortalPort>);

impl PartialEq for PortalPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(super) struct PortalBytes {
    pub(super) inner: Live,
    pub(super) base: String,
    pub(super) slug: String,
}

pub(super) fn portal_upload_ok(base: &str, slug: &str, url: &str) -> bool {
    let base = base.trim_end_matches('/');
    if !erpx_client::slug(slug)
        || url.is_empty()
        || url.bytes().any(|byte| {
            byte <= b' ' || byte == b'\\' || byte == b'?' || byte == b'#'
        })
    {
        return false;
    }
    let prefix = format!("{base}/api/customer-portal/{slug}/attachments/uploads/");
    let Some(intent) = url
        .strip_prefix(&prefix)
        .and_then(|rest| rest.strip_suffix("/content"))
    else {
        return false;
    };
    let lower = intent.to_ascii_lowercase();
    !intent.is_empty()
        && !intent.contains('/')
        && !intent.contains('@')
        && intent != "."
        && intent != ".."
        && !intent.contains("..")
        && !lower.contains("%2f")
        && !lower.contains("%5c")
        && !lower.contains("%2e")
        && upload_segment_ok(intent)
}

pub(super) fn portal_bytes(
    inner: Live,
    base: String,
    slug: String,
) -> Arc<dyn erpx_portal_product_ui::BytesTransport> {
    Arc::new(PortalBytes { inner, base, slug })
}

impl Live {
    pub fn portal_upload_transport(
        self,
        base: &str,
        slug: &str,
    ) -> Option<Arc<dyn erpx_portal_product_ui::BytesTransport>> {
        let base = base.trim_end_matches('/');
        (self.blocked.is_none() && erpx_client::slug(slug))
            .then(|| portal_bytes(self, base.to_owned(), slug.to_owned()))
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl erpx_portal_product_ui::BytesTransport for PortalBytes {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<erpx_client::TransportResponse, String> {
        if !portal_upload_ok(&self.base, &self.slug, url) {
            return Err("support evidence upload URL refused".to_owned());
        }
        self.inner.send("PUT", url, headers, Some(body))
    }
}

#[cfg(target_arch = "wasm32")]
impl erpx_portal_product_ui::BytesTransport for PortalBytes {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<erpx_client::TransportResponse, String> {
        if let Some(error) = &self.inner.blocked {
            return Err(error.clone());
        }
        if !portal_upload_ok(&self.base, &self.slug, url) {
            return Err("support evidence upload URL refused".to_owned());
        }
        let xhr = web_sys::XmlHttpRequest::new().map_err(recruit_xhr_text)?;
        xhr.open_with_async("PUT", url, false)
            .map_err(recruit_xhr_text)?;
        xhr.set_with_credentials(true);
        for (name, value) in headers {
            if !name.eq_ignore_ascii_case("cookie") {
                xhr.set_request_header(name, value).map_err(recruit_xhr_text)?;
            }
        }
        let array = web_sys::js_sys::Uint8Array::new_with_length(body.len() as u32);
        array.copy_from(body);
        xhr.send_with_opt_js_u8_array(Some(&array))
            .map_err(recruit_xhr_text)?;
        Ok(erpx_client::TransportResponse {
            status: xhr.status().map_err(recruit_xhr_text)?,
            body: xhr
                .response_text()
                .map_err(recruit_xhr_text)?
                .unwrap_or_default(),
        })
    }
}

pub(super) fn live_portal_port(held: Option<erpx_client::Context>) -> PortalPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport, bytes) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
            Some(portal_bytes(
                client_transport(config.fingerprint.clone()),
                config.base.clone(),
                config.slug.clone(),
            )),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
            None,
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_portal_product_ui::HttpPortalPort::new(base, slug, headers, transport);
    if let Some(bytes) = bytes {
        http = http.with_upload_transport(bytes);
    }
    PortalPort(Arc::new(http))
}

#[derive(Clone)]
pub(super) struct LegalPortalPort(pub(super) Arc<dyn erpx_legal_portal_product_ui::LegalPortalPort>);

impl PartialEq for LegalPortalPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(super) fn live_legal_portal_port(
    held: Option<erpx_client::Context>,
    user_id: Option<String>,
) -> LegalPortalPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http =
        erpx_legal_portal_product_ui::HttpLegalPortalPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    if let Some(user_id) = user_id {
        http = http.with_context_user(user_id);
    }
    LegalPortalPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PortalScreen {
    Home,
    Tickets,
    Ticket,
    Enroll,
    EnrollNotice,
}

pub(super) fn portal_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty() && id.chars().count() <= 200 && !id.chars().any(char::is_control))
        .then(|| id.to_owned())
}

pub(super) fn portal_token(text: &str) -> Option<String> {
    let token = text.trim();
    (!token.is_empty() && token.chars().count() <= 2048 && !token.chars().any(char::is_control))
        .then(|| token.to_owned())
}

#[cfg(test)]
#[test]
fn portal_id_trims_and_rejects_empty() {
    assert_eq!(portal_id("  tb-1  "), Some("tb-1".to_owned()));
    assert_eq!(portal_id(""), None);
    assert_eq!(portal_id("   "), None);
    assert_eq!(portal_id("a\nb"), None);
    assert_eq!(portal_id(&"x".repeat(201)), None);
    assert_eq!(portal_id(&"x".repeat(200)), Some("x".repeat(200)));
}

#[cfg(test)]
#[test]
fn portal_token_trims_and_bounds_length() {
    assert_eq!(portal_token("  tok-1  "), Some("tok-1".to_owned()));
    assert_eq!(portal_token(""), None);
    assert_eq!(portal_token("   "), None);
    assert_eq!(portal_token("a\nb"), None);
    assert_eq!(portal_token(&"x".repeat(2049)), None);
    assert_eq!(portal_token(&"x".repeat(2048)), Some("x".repeat(2048)));
}

#[cfg(test)]
#[test]
fn portal_home_target_keeps_actual_order_on_exact_portal_path() {
    for raw in [
        "/customer-portal/acme?order=binding-1",
        "/customer-portal/acme?order=binding-1#customer-order-binding-1",
        "/dom/customer-portal/acme?order=binding-1",
        "/blitz/customer-portal/acme?order=binding-1",
        "  /customer-portal/acme?order=binding-1  ",
    ] {
        assert_eq!(
            portal_home_target("acme", raw),
            raw.trim()
                .trim_start_matches("/dom")
                .trim_start_matches("/blitz"),
            "{raw}"
        );
    }
    assert_eq!(
        portal_home_target("acme", "/dom/customer-portal/acme?order=binding-1"),
        "/customer-portal/acme?order=binding-1"
    );
    assert_eq!(
        portal_home_target("acme", "/blitz/customer-portal/acme?order=binding-1"),
        "/customer-portal/acme?order=binding-1"
    );
}

#[cfg(test)]
#[test]
fn portal_home_target_fails_closed_off_exact_portal_path() {
    for (slug, raw) in [
        ("acme", "/customer-portal/northstar?order=binding-1"),
        ("acme", "/customer-portal/acme/tickets?order=binding-1"),
        ("acme", "/holdings/acme?order=binding-1"),
        ("acme", "/"),
        ("acme", ""),
    ] {
        assert_eq!(
            portal_home_target(slug, raw),
            "/customer-portal/acme",
            "{raw}"
        );
    }
}

#[cfg(test)]
#[test]
fn portal_home_view_routes_validated_location_into_deep_link() {
    let source = include_str!("portal.rs");
    assert!(source.contains("fn portal_home_target(slug: &str, raw: &str) -> String"));
    let start = source
        .find(concat!(
            "fn PortalHome",
            "View(port: PortalPort, slug: String) -> Element"
        ))
        .expect("PortalHomeView");
    let rest = &source[start..];
    let end = rest.find("\n#[component]").expect("next component");
    let view = &rest[..end];
    assert!(view.contains("portal_home_target(&slug, &portal_login_raw())"));
    assert!(view.contains(
        "erpx_portal_product_ui::PortalHomeDeepLink(port.0, slug, target)"
    ));
    assert!(!view.contains("erpx_portal_product_ui::PortalHome(port.0, slug)"));
}

pub(super) fn portal_home_target(slug: &str, raw: &str) -> String {
    let portal_path = format!("/customer-portal/{slug}");
    let stripped = customer_strip_base(raw.trim());
    let path = stripped.split(['?', '#']).next().unwrap_or_default();
    if path == portal_path {
        stripped.to_owned()
    } else {
        portal_path
    }
}

#[component]
pub(super) fn PortalHomeView(port: PortalPort, slug: String) -> Element {
    let target = portal_home_target(&slug, &portal_login_raw());
    erpx_portal_product_ui::PortalHomeDeepLink(port.0, slug, target)
}

#[component]
pub(super) fn PortalTicketListView(port: PortalPort, slug: String) -> Element {
    erpx_portal_product_ui::TicketList(port.0, slug)
}

#[component]
pub(super) fn PortalTicketRecordView(port: PortalPort, slug: String, id: String) -> Element {
    erpx_portal_product_ui::TicketRecord(port.0, slug, id)
}

#[component]
pub(super) fn PortalEnrollView(port: PortalPort, token: String, verified: bool) -> Element {
    erpx_portal_product_ui::EnrollForm(port.0, token, verified)
}

#[component]
pub(super) fn PortalEnrollNoticeView(verified: bool) -> Element {
    erpx_portal_product_ui::EnrollNotice(verified)
}

pub(super) fn portal_login_path(raw: Option<&str>) -> bool {
    raw.map(|raw| raw.split(['?', '#']).next().unwrap_or_default()) == Some("/login")
}

pub(super) fn portal_login_param(raw: &str, key: &str) -> Option<String> {
    if !portal_login_path(Some(raw)) {
        return None;
    }
    let query = raw.split('#').next()?.split_once('?')?.1;
    let mut found: Option<String> = None;
    for pair in query.split('&') {
        let (name, value) = match pair.split_once('=') {
            Some((name, value)) => (name, value),
            None => (pair, ""),
        };
        if decode_part(name) == key {
            if found.is_some() {
                return None;
            }
            found = Some(pct_decode(value)?);
        }
    }
    found
}

pub(super) fn portal_login_host_ok(host: Option<&str>) -> bool {
    match host {
        Some(host) => erpx_client::slug_for_host(host).is_some(),
        None => true,
    }
}

pub(super) fn portal_login_origin_ok(origin: Option<&str>, host: Option<&str>) -> bool {
    let Some(origin) = origin else {
        return false;
    };
    crate::account_recovery::valid_account_origin(origin).is_some() && host.is_some_and(loopback_host)
}

pub(super) fn portal_login_raw() -> String {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(route) = setting("ERPX_PORTAL_ROUTE") {
        return route;
    }
    role_next()
}

pub(super) fn portal_login_front_port() -> Option<crate::front_access::FrontPort> {
    #[cfg(target_arch = "wasm32")]
    let origin = location_origin()
        .filter(|value| portal_login_origin_ok(Some(value), location_host().as_deref()));
    #[cfg(not(target_arch = "wasm32"))]
    let origin = live_config()
        .ok()
        .and_then(|config| config.account_anchor)
        .or_else(|| setting("ERPX_ACCOUNT_ORIGIN"));
    origin.as_deref().and_then(crate::front_access::live_front_access)
}

pub(super) fn verify_email_path(raw: Option<&str>) -> bool {
    raw.map(|raw| raw.split(['?', '#']).next().unwrap_or_default())
        == Some("/front-access/verify-email")
}

pub(super) fn verify_email_raw() -> String {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(route) = setting("ERPX_FRONT_ACCESS_ROUTE") {
        return route;
    }
    role_next()
}

pub(super) fn verify_email_param(raw: &str, key: &str) -> Option<String> {
    if !verify_email_path(Some(raw)) {
        return None;
    }
    let query = raw.split('#').next()?.split_once('?')?.1;
    let mut found: Option<String> = None;
    for pair in query.split('&') {
        let (name, value) = match pair.split_once('=') {
            Some((name, value)) => (name, value),
            None => (pair, ""),
        };
        if decode_part(name) == key {
            if found.is_some() {
                return None;
            }
            found = Some(pct_decode(value)?);
        }
    }
    found
}

pub(super) fn marketing_path(raw: Option<&str>) -> bool {
    raw.map(|raw| raw.split(['?', '#']).next().unwrap_or_default()) == Some("/marketing")
}

pub(super) fn marketing_asset_from_route(slug: &str, raw: &str) -> Option<Option<String>> {
    let bare = raw.split('#').next().unwrap_or_default();
    let path = bare.split('?').next().unwrap_or_default();
    let query = bare.split_once('?').map(|(_, query)| query).unwrap_or_default();
    let mut found = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        let Some(key) = pct_decode(raw_key) else {
            continue;
        };
        if key != "assetId" {
            continue;
        }
        if found.is_some() {
            return Some(None);
        }
        found = Some(raw_value);
    }
    let raw_value = found?;
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let scoped = match parts.as_slice() {
        ["marketing"] => slug.is_empty(),
        ["holdings", owner, "marketing"] => {
            !slug.is_empty() && pct_decode(owner).as_deref() == Some(slug)
        }
        _ => false,
    };
    if !scoped {
        return Some(None);
    }
    let spaced = raw_value.replace('+', " ");
    let Some(decoded) = pct_decode(&spaced) else {
        return Some(None);
    };
    let id = decoded.trim();
    if id.is_empty() || id.chars().count() > 200 || id.chars().any(char::is_control) {
        return Some(None);
    }
    Some(Some(id.to_owned()))
}

pub(super) fn marketing_raw_route() -> String {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(route) = setting("ERPX_MARKETING_ROUTE") {
        return route;
    }
    role_next()
}

#[component]
pub(super) fn MarketingView() -> Element {
    rsx! {
        div { class: "fx-root",
            style { "{CSS}" }
            a { href: "#main", "Skip to content" }
            header { class: "fx-hero",
                Aurora {}
                div { class: "fx-hero-inner",
                    div { class: "fx-top",
                        strong { class: "fx-brand", i { aria_hidden: "true" } "ERPX" }
                        nav { aria_label: "Sections",
                            a { href: "#work", "Work" }
                            a { href: "#people", "People" }
                            a { href: "#operations", "Operations" }
                            a { href: "#finance", "Finance" }
                        }
                        a { class: "fx-btn fx-btn-ghost", href: "/", "Open console" }
                    }
                }
            }
            main { id: "main", class: "fx-main",
                section { class: "fx-card",
                    p { class: "fx-eyebrow fx-eyebrow-dark", "EARLY-ACCESS PREVIEW" }
                    h1 { class: "fx-title", "Bring the whole day into view." }
                    p { class: "fx-muted",
                        "Work moves better when everyone can see how it connects. ERPX gives your people, operations, and finances one place to move forward together."
                    }
                    div { class: "fx-actions",
                        a { class: "fx-btn fx-btn-primary", href: "/", "Open console" }
                        a { class: "fx-btn fx-btn-ghost", href: "#explore", "Explore ERPX" }
                    }
                    p { class: "fx-muted", "A connected workspace, taking shape with early users." }
                }
                section { class: "fx-card", aria_label: "Illustrative ERPX console preview with synthetic data",
                    p { class: "fx-eyebrow fx-eyebrow-dark", "MONDAY · SAMPLE WORKSPACE" }
                    p { class: "fx-h2", "A clearer day starts here." }
                    ul { class: "fx-list",
                        li { "IN MOTION · 24 · items across teams" }
                        li { "READY TO REVIEW · 08 · decisions to make" }
                        li { "COMING UP · 12 · planned activities" }
                    }
                    ul { class: "fx-list",
                        li { "Review the weekly team plan · People" }
                        li { "Confirm supplier request · Operations" }
                        li { "Check pending expenses · Finance" }
                    }
                    p { class: "fx-muted", "Illustrative preview · Synthetic data" }
                }
                section { id: "explore", class: "fx-card",
                    p { class: "fx-eyebrow fx-eyebrow-dark", "ONE CONNECTED WORKSPACE" }
                    h2 { class: "fx-h2", "Less searching for context. More room to do good work." }
                    p { class: "fx-muted",
                        "ERPX brings the parts of a working day closer together. Explore how teams can move from an update to a decision, and from a decision to action."
                    }
                }
                section { class: "fx-card", aria_label: "Explore ERPX capabilities",
                    article { id: "work",
                        h3 { class: "fx-h2", "Work" }
                        p { class: "fx-muted", "01 / 04 · Keep the next step in sight." }
                        p { "Bring requests, decisions, and follow-through into a shared view, so teams can see what needs attention." }
                    }
                    article { id: "people",
                        h3 { class: "fx-h2", "People" }
                        p { class: "fx-muted", "02 / 04 · Make room for better teamwork." }
                        p { "Connect roles, schedules, and everyday people processes with the work happening around them." }
                    }
                    article { id: "operations",
                        h3 { class: "fx-h2", "Operations" }
                        p { class: "fx-muted", "03 / 04 · See the day as it unfolds." }
                        p { "Give teams a clearer view of service, stock, and operational handoffs across their workspace." }
                    }
                    article { id: "finance",
                        h3 { class: "fx-h2", "Finance" }
                        p { class: "fx-muted", "04 / 04 · Bring context to every number." }
                        p { "Follow spending, approvals, and financial activity alongside the decisions that move them forward." }
                    }
                }
                section { class: "fx-card",
                    p { class: "fx-eyebrow fx-eyebrow-dark", "THE NEXT STEP" }
                    h2 { class: "fx-h2", "See the work behind the work." }
                    p { class: "fx-muted", "Take a look around the early-access console and see how the pieces fit together." }
                    div { class: "fx-actions",
                        a { class: "fx-btn fx-btn-primary", href: "/", "Open console" }
                    }
                }
            }
            footer { class: "fx-card",
                p { class: "fx-muted", "ERPX · Early-access preview" }
                a { class: "fx-btn fx-btn-ghost", href: "/", "Open console" }
            }
        }
    }
}

#[component]
pub(super) fn VerifyEmailView(raw: String) -> Element {
    let Some(front) = portal_login_front_port() else {
        return rsx! {
            div { class: "fx-root",
                style { "{CSS}" }
                main { class: "fx-main",
                    section { class: "fx-card", aria_label: "Sign in required",
                        h2 { class: "fx-h2", "Sign in required" }
                        p { class: "fx-muted", "Sign in to your workspace and pick up where you left off." }
                        div { class: "fx-actions",
                            a { class: "fx-btn fx-btn-primary", href: "/login", "Sign in" }
                        }
                    }
                }
            }
        };
    };
    rsx! {
        div { class: "fx-root",
            style { "{CSS}" }
            main { class: "fx-main",
                crate::front_access::VerifyEmail {
                    port: front,
                    token: verify_email_param(&raw, "token"),
                    invalid_link: None,
                    callback_url: verify_email_param(&raw, "callbackURL"),
                    sign_in_href: Some("/login".to_owned()),
                    verify_href: Some("/front-access/verify-email".to_owned()),
                }
            }
        }
    }
}

pub(super) fn portal_login_error(
    error: crate::front_access::AccessError,
) -> erpx_portal_product_ui::PortalError {
    use crate::front_access::AccessError;
    match error {
        AccessError::InvalidCredentials | AccessError::UnauthorizedRole => {
            erpx_portal_product_ui::PortalError::Unauthorized
        }
        AccessError::InvalidEmail
        | AccessError::PasswordTooLong
        | AccessError::PasswordInvalid
        | AccessError::InvalidReturn => erpx_portal_product_ui::PortalError::Invalid(
            crate::front_access::access_error_copy(error).to_owned(),
        ),
        AccessError::ProofUnavailable
        | AccessError::DeviceChanged
        | AccessError::WrongHost
        | AccessError::Throttled
        | AccessError::Unavailable
        | AccessError::Offline => erpx_portal_product_ui::PortalError::Unavailable(
            crate::front_access::access_error_copy(error).to_owned(),
        ),
    }
}

pub(super) fn portal_login_fallback_href(next: Option<&str>) -> String {
    let next =
        erpx_portal_product_ui::port::login_return_path(next).unwrap_or_else(|| "/".to_owned());
    format!("/sso/start?next={}", erpx_client::wire::escape(&next))
}

#[cfg(test)]
#[test]
fn portal_login_path_matches_only_exact_login() {
    assert!(portal_login_path(Some("/login")));
    assert!(portal_login_path(Some("/login?reason=sign_in")));
    assert!(portal_login_path(Some("/login?next=%2Fholdings%2Facme#top")));
    assert!(portal_login_path(Some("/login#top")));
    for raw in [
        "/login/",
        "/Login",
        "/loginx",
        "/log",
        "",
        "//login",
        "/holdings/acme/login",
        "https://evil.test/login",
        "/login/../login",
    ] {
        assert!(!portal_login_path(Some(raw)), "{raw}");
    }
    assert!(!portal_login_path(None));
}

#[cfg(test)]
#[test]
fn portal_login_params_decode_once_and_deny_duplicates() {
    let raw = "/login?next=%2Fholdings%2Facme%2Fcustomer-portal%2Facme&reason=sign_in";
    assert_eq!(
        portal_login_param(raw, "next").as_deref(),
        Some("/holdings/acme/customer-portal/acme")
    );
    assert_eq!(portal_login_param(raw, "reason").as_deref(), Some("sign_in"));
    assert_eq!(portal_login_param(raw, "connection"), None);
    assert_eq!(
        portal_login_param("/login?next=%2Fholdings%2Facme&next=%2Fplatform%2Fx", "next"),
        None
    );
    assert_eq!(portal_login_param("/login?next=%zz", "next"), None);
    assert_eq!(portal_login_param("/login#next=%2Fholdings%2Facme", "next"), None);
    assert_eq!(
        portal_login_param("/holdings/acme?next=%2Fplatform%2Fx", "next"),
        None
    );
    assert_eq!(
        portal_login_param("/login?n%65xt=%2Fholdings%2Facme", "next").as_deref(),
        Some("/holdings/acme")
    );
}

#[cfg(test)]
#[test]
fn portal_login_context_denies_evil_and_strips_secret_next() {
    let ready = "/login?next=%2Fholdings%2Facme%3Ftoken%3Dsecret%26tab%3Dinbox&reason=sign_in";
    let context = erpx_portal_product_ui::login_context(
        portal_login_param(ready, "next").as_deref(),
        portal_login_param(ready, "reason").as_deref(),
        None,
        false,
    );
    assert_eq!(context.next.as_deref(), Some("/holdings/acme?tab=inbox"));
    assert!(context.expired_session);
    assert_eq!(context.directory, None);
    assert!(!context.registration);
    let evil = "/login?next=%2F%2Fevil.test%2Fholdings%2Facme&reason=expired";
    let denied = erpx_portal_product_ui::login_context(
        portal_login_param(evil, "next").as_deref(),
        portal_login_param(evil, "reason").as_deref(),
        None,
        false,
    );
    assert_eq!(denied.next, None);
    assert!(!denied.expired_session);
}

#[cfg(test)]
#[test]
fn portal_login_host_and_origin_deny_account_and_holding_hosts() {
    assert!(portal_login_host_ok(Some("acme.jesadakorn.com")));
    assert!(portal_login_host_ok(Some("localhost")));
    assert!(!portal_login_host_ok(Some("account-dev-erpx.jesadakorn.com")));
    assert!(!portal_login_host_ok(Some("evil.test")));
    assert!(portal_login_host_ok(None));
    assert!(portal_login_origin_ok(
        Some("http://127.0.0.1:3100"),
        Some("127.0.0.1")
    ));
    assert!(portal_login_origin_ok(
        Some("http://localhost:3100"),
        Some("localhost")
    ));
    assert!(!portal_login_origin_ok(
        Some("https://acme.jesadakorn.com"),
        Some("acme.jesadakorn.com")
    ));
    assert!(!portal_login_origin_ok(
        Some("https://account-dev-erpx.jesadakorn.com"),
        Some("account-dev-erpx.jesadakorn.com")
    ));
    assert!(!portal_login_origin_ok(
        Some("http://account.example"),
        Some("127.0.0.1")
    ));
    assert!(!portal_login_origin_ok(None, Some("127.0.0.1")));
    assert!(!portal_login_origin_ok(Some("https://account.example"), None));
}

#[cfg(test)]
#[test]
fn portal_login_error_maps_auth_denials_without_credentials() {
    use crate::front_access::AccessError;
    assert_eq!(
        portal_login_error(AccessError::InvalidCredentials),
        erpx_portal_product_ui::PortalError::Unauthorized
    );
    assert_eq!(
        portal_login_error(AccessError::UnauthorizedRole),
        erpx_portal_product_ui::PortalError::Unauthorized
    );
    assert_eq!(
        portal_login_error(AccessError::InvalidEmail),
        erpx_portal_product_ui::PortalError::Invalid("Enter a valid email address.".to_owned())
    );
    assert_eq!(
        portal_login_error(AccessError::Offline),
        erpx_portal_product_ui::PortalError::Unavailable(
            "Unable to reach Account. Check your connection, then try again.".to_owned()
        )
    );
}

#[cfg(test)]
#[test]
fn portal_login_fallback_href_keeps_only_sanitized_next() {
    assert_eq!(
        portal_login_fallback_href(Some("/holdings/acme?token=secret&tab=inbox")),
        "/sso/start?next=%2Fholdings%2Facme%3Ftab%3Dinbox"
    );
    assert_eq!(
        portal_login_fallback_href(Some("//evil.test/holdings/acme")),
        "/sso/start?next=%2F"
    );
    assert_eq!(portal_login_fallback_href(None), "/sso/start?next=%2F");
}

#[component]
pub(super) fn PortalLoginView(raw: String, signed_in: bool) -> Element {
    use crate::front_access::FrontAccessPort as _;
    let mut email = use_signal(String::new);
    let mut password = use_signal(String::new);
    let dir_username = use_signal(String::new);
    let mut dir_password = use_signal(String::new);
    let mut busy = use_signal(|| false);
    let mut failed = use_signal(|| None::<erpx_portal_product_ui::PortalError>);
    let mut authed = use_signal(|| false);
    let context = erpx_portal_product_ui::login_context(
        portal_login_param(&raw, "next").as_deref(),
        portal_login_param(&raw, "reason").as_deref(),
        None,
        false,
    );
    let Some(front) = portal_login_front_port() else {
        let href = portal_login_fallback_href(context.next.as_deref());
        return rsx! {
            div { class: "fx-root",
                style { "{CSS}" }
                main { class: "fx-main",
                    section { class: "fx-card", aria_label: "Sign in required",
                        h2 { class: "fx-h2", "Sign in required" }
                        p { class: "fx-muted", "Sign in to your workspace and pick up where you left off." }
                        div { class: "fx-actions",
                            a { class: "fx-btn fx-btn-primary", href: "{href}", "Sign in" }
                        }
                    }
                }
            }
        };
    };
    let callback_next = context.next.clone().filter(|value| value != "/");
    let on_sign_in = {
        let port = front.clone();
        let next = callback_next.clone();
        Callback::new(move |_| {
            if *busy.read() {
                return;
            }
            let value = email.read().trim().to_owned();
            let secret = password.read().clone();
            password.set(String::new());
            failed.set(None);
            busy.set(true);
            match port.0.sign_in(&value, &secret, next.as_deref()) {
                Ok(()) => {
                    email.set(String::new());
                    authed.set(true);
                }
                Err(error) => failed.set(Some(portal_login_error(error))),
            }
            busy.set(false);
        })
    };
    let on_directory = {
        let port = front.clone();
        let next = callback_next.clone();
        let directory = context.directory.clone();
        Callback::new(move |_| {
            if *busy.read() {
                return;
            }
            let Some(directory) = directory.clone() else {
                return;
            };
            dir_password.set(String::new());
            if directory.mode != "oidc" {
                failed.set(Some(portal_login_error(
                    crate::front_access::AccessError::Unavailable,
                )));
                return;
            }
            failed.set(None);
            busy.set(true);
            let provider = format!("directory-{}", directory.id);
            match port.0.sign_in_social(&provider, next.as_deref()) {
                Ok(url) => {
                    if !role_go(&url) {
                        failed.set(Some(portal_login_error(
                            crate::front_access::AccessError::Unavailable,
                        )));
                    }
                }
                Err(error) => failed.set(Some(portal_login_error(error))),
            }
            busy.set(false);
        })
    };
    let signed_now = signed_in || *authed.read();
    let busy_now = *busy.read();
    let failed_now = failed.read().clone();
    rsx! {
        erpx_portal_product_ui::PortalLogin {
            context: context.clone(),
            signed_in: signed_now,
            email,
            password,
            dir_username,
            dir_password,
            busy: busy_now,
            failed: failed_now,
            on_sign_in,
            on_directory,
        }
    }
}

#[component]
pub(super) fn PortalPanel(port: PortalPort, slug: String) -> Element {
    let mut screen = use_signal(|| PortalScreen::Home);
    let mut ticket_text = use_signal(String::new);
    let mut ticket_pick = use_signal(|| None::<String>);
    let mut enroll_text = use_signal(String::new);
    let mut enroll_pick = use_signal(|| None::<String>);
    let mut verified = use_signal(|| false);
    let now = *screen.read();
    let ticket_value = ticket_text.read().clone();
    let enroll_value = enroll_text.read().clone();
    let ticket = ticket_pick.read().clone();
    let enroll = enroll_pick.read().clone();
    let verified_now = *verified.read();
    rsx! {
        section { class: "fx-card", aria_label: "Customer portal",
            nav { class: "fx-tiles", aria_label: "Customer portal screens",
                button {
                    class: if now == PortalScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PortalScreen::Home { "true" } else { "false" },
                    aria_label: "Open customer documents",
                    onclick: move |_| screen.set(PortalScreen::Home),
                    span { class: "fx-tile-label", "Documents" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PortalScreen::Tickets { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PortalScreen::Tickets { "true" } else { "false" },
                    aria_label: "Open support tickets",
                    onclick: move |_| screen.set(PortalScreen::Tickets),
                    span { class: "fx-tile-label", "Tickets" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PortalScreen::Ticket { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PortalScreen::Ticket { "true" } else { "false" },
                    aria_label: "Open support ticket",
                    onclick: move |_| screen.set(PortalScreen::Ticket),
                    span { class: "fx-tile-label", "Ticket" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PortalScreen::Enroll { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PortalScreen::Enroll { "true" } else { "false" },
                    aria_label: "Open portal enrollment",
                    onclick: move |_| screen.set(PortalScreen::Enroll),
                    span { class: "fx-tile-label", "Enroll" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PortalScreen::EnrollNotice { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PortalScreen::EnrollNotice { "true" } else { "false" },
                    aria_label: "Open enrollment notice",
                    onclick: move |_| screen.set(PortalScreen::EnrollNotice),
                    span { class: "fx-tile-label", "Enroll notice" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
            }
            if now == PortalScreen::Enroll || now == PortalScreen::EnrollNotice {
                label {
                    input {
                        r#type: "checkbox",
                        checked: verified_now,
                        aria_label: "Email verified",
                        onclick: move |_| {
                            let current = *verified.read();
                            verified.set(!current);
                        },
                    }
                    " Email verified"
                }
            }
            match now {
                PortalScreen::Home => rsx! {
                    PortalHomeView { port: port.clone(), slug: slug.clone() }
                },
                PortalScreen::Tickets => rsx! {
                    PortalTicketListView { port: port.clone(), slug: slug.clone() }
                },
                PortalScreen::Ticket => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{ticket_value}",
                            placeholder: "Ticket ID",
                            aria_label: "Ticket ID",
                            oninput: move |evt| ticket_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: portal_id(&ticket_value).is_none(),
                            onclick: move |_| ticket_pick.set(portal_id(&ticket_text.read())),
                            "Open ticket"
                        }
                    }
                    if let Some(id) = &ticket {
                        div { key: "portal-ticket-{id}",
                            PortalTicketRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a ticket ID to open the ticket." }
                    }
                },
                PortalScreen::Enroll => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "password",
                            value: "{enroll_value}",
                            placeholder: "Invitation token",
                            aria_label: "Invitation token",
                            autocomplete: "off",
                            oninput: move |evt| enroll_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: portal_token(&enroll_value).is_none(),
                            onclick: move |_| enroll_pick.set(portal_token(&enroll_text.read())),
                            "Open enrollment"
                        }
                    }
                    if let Some(token) = &enroll {
                        div { key: "portal-enroll-{token}",
                            PortalEnrollView { port: port.clone(), token: token.clone(), verified: verified_now }
                        }
                    } else {
                        p { class: "fx-muted", "Enter the invitation token to open enrollment." }
                    }
                },
                PortalScreen::EnrollNotice => rsx! {
                    PortalEnrollNoticeView { verified: verified_now }
                },
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LegalPortalScreen {
    Home,
    Entry,
    Launch,
    Continue,
    Enroll,
}

pub(super) fn legal_portal_share_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty() && id.chars().count() <= 200 && !id.chars().any(char::is_control))
        .then(|| id.to_owned())
}

pub(super) fn legal_portal_enroll_token(text: &str) -> Option<String> {
    let token = text.trim();
    (!token.is_empty() && token.chars().count() <= 8000 && !token.chars().any(char::is_control))
        .then(|| token.to_owned())
}

#[component]
pub(super) fn LegalPortalHomeView(port: LegalPortalPort, slug: String) -> Element {
    erpx_legal_portal_product_ui::PortalHome(port.0, slug)
}

#[component]
pub(super) fn LegalPortalContinueView(port: LegalPortalPort, slug: String, share: String) -> Element {
    erpx_legal_portal_product_ui::Continue(port.0, slug, share)
}

#[component]
pub(super) fn LegalPortalEnrollView(port: LegalPortalPort, token: String) -> Element {
    erpx_legal_portal_product_ui::LegalEnroll(port.0, token, None)
}

#[component]
pub(super) fn LegalPortalPanel(port: LegalPortalPort, slug: String) -> Element {
    let mut screen = use_signal(|| LegalPortalScreen::Home);
    let mut share_text = use_signal(String::new);
    let mut share_pick = use_signal(|| None::<String>);
    let mut enroll_text = use_signal(String::new);
    let mut enroll_pick = use_signal(|| None::<String>);
    let now = *screen.read();
    let share_value = share_text.read().clone();
    let enroll_value = enroll_text.read().clone();
    let share = share_pick.read().clone();
    let enroll = enroll_pick.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "Legal portal",
            nav { class: "fx-tiles", aria_label: "Legal portal screens",
                button {
                    class: if now == LegalPortalScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalPortalScreen::Home { "true" } else { "false" },
                    aria_label: "Open legal portal documents",
                    onclick: move |_| screen.set(LegalPortalScreen::Home),
                    span { class: "fx-tile-label", "Documents" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "\u{203a}" }
                }
                for (target, label, action) in [
                    (LegalPortalScreen::Entry, "Invitation guide", "Open legal portal entry"),
                    (LegalPortalScreen::Launch, "Launch", "Open legal portal launch"),
                ] {
                    button {
                        key: "{action}",
                        class: if now == target { "fx-tile fx-tile-active" } else { "fx-tile" },
                        aria_pressed: if now == target { "true" } else { "false" },
                        aria_label: "{action}",
                        onclick: move |_| screen.set(target),
                        span { class: "fx-tile-label", "{label}" }
                    }
                }
                button {
                    class: if now == LegalPortalScreen::Continue { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalPortalScreen::Continue { "true" } else { "false" },
                    aria_label: "Open shared document",
                    onclick: move |_| screen.set(LegalPortalScreen::Continue),
                    span { class: "fx-tile-label", "Continue" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "\u{203a}" }
                }
                button {
                    class: if now == LegalPortalScreen::Enroll { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalPortalScreen::Enroll { "true" } else { "false" },
                    aria_label: "Open legal portal enrollment",
                    onclick: move |_| screen.set(LegalPortalScreen::Enroll),
                    span { class: "fx-tile-label", "Enroll" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "\u{203a}" }
                }
            }
            match now {
                LegalPortalScreen::Home => rsx! {
                    LegalPortalHomeView { port: port.clone(), slug: slug.clone() }
                },
                LegalPortalScreen::Entry => erpx_legal_portal_product_ui::LegalPortalEntry(Some("legal-portal".into())),
                LegalPortalScreen::Launch => erpx_legal_portal_product_ui::LegalPortalLaunch(
                    Some("legal-portal".into()),
                    Some(erpx_legal_portal_product_ui::home_href(&slug)),
                ),
                LegalPortalScreen::Continue => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{share_value}",
                            placeholder: "Share ID",
                            aria_label: "Share ID",
                            oninput: move |evt| share_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: legal_portal_share_id(&share_value).is_none(),
                            onclick: move |_| share_pick.set(legal_portal_share_id(&share_text.read())),
                            "Open shared document"
                        }
                    }
                    if let Some(id) = &share {
                        div { key: "legal-portal-share-{id}",
                            LegalPortalContinueView { port: port.clone(), slug: slug.clone(), share: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a share ID to open the shared document." }
                    }
                },
                LegalPortalScreen::Enroll => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "password",
                            value: "{enroll_value}",
                            placeholder: "Invitation token",
                            aria_label: "Invitation token",
                            autocomplete: "off",
                            oninput: move |evt| enroll_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: legal_portal_enroll_token(&enroll_value).is_none(),
                            onclick: move |_| enroll_pick.set(legal_portal_enroll_token(&enroll_text.read())),
                            "Open enrollment"
                        }
                    }
                    if let Some(token) = &enroll {
                        div { key: "legal-portal-enroll-{token}",
                            LegalPortalEnrollView { port: port.clone(), token: token.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter the invitation token to open enrollment." }
                    }
                },
            }
        }
    }
}
