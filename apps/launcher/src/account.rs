use std::sync::Arc;

use dioxus::prelude::*;
use erpx_account_product_ui::{
    AccountApp, AccountPort, AccountRoute, HttpAccountPort, parse_account_route,
};

#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn canonical_url(path: &str, host: Option<&str>) -> bool {
    host.is_some_and(crate::select::account_host)
        && (crate::select::account_entry_path(path) || crate::shared_entry(path))
}

#[cfg(not(any(target_arch = "wasm32", test)))]
pub(crate) fn canonical_url(_path: &str, _host: Option<&str>) -> bool {
    false
}

fn strip_base(raw: &str) -> &str {
    for base in ["/dom", "/blitz"] {
        if let Some(rest) = raw.strip_prefix(base) {
            if rest.is_empty() {
                return "/";
            }
            if rest.starts_with('/') || rest.starts_with('?') || rest.starts_with('#') {
                return rest;
            }
        }
    }
    raw
}

fn split_raw(raw: &str) -> (String, String) {
    let raw = strip_base(raw);
    let (before_hash, hash) = match raw.split_once('#') {
        Some((head, tail)) => (head, Some(tail)),
        None => (raw, None),
    };
    let (path, search) = match before_hash.split_once('?') {
        Some((head, tail)) => (head, Some(tail)),
        None => (before_hash, None),
    };
    let query = match search {
        Some(value) => value.to_owned(),
        None => match hash {
            Some(fragment) => match fragment.split_once('?') {
                Some((_, params)) => params.to_owned(),
                None if fragment.contains('=') || fragment.starts_with('/') => {
                    fragment.strip_prefix('/').unwrap_or(fragment).to_owned()
                }
                None => String::new(),
            },
            None => String::new(),
        },
    };
    let path = if path.is_empty() { "/" } else { path };
    (path.to_owned(), query)
}

fn route_at(raw: &str) -> AccountRoute {
    let (path, query) = split_raw(raw);
    let route = parse_account_route(&path, &query);
    match route {
        AccountRoute::ResetPassword { token, invalid }
            if token.is_empty() && !invalid =>
        {
            let combined = format!("?{query}");
            let (search_token, search_invalid) = erpx_ui::token_from_search(&combined);
            AccountRoute::ResetPassword {
                token: search_token.clone().unwrap_or_default(),
                invalid: search_invalid && search_token.is_none(),
            }
        }
        other => other,
    }
}

fn raw_route() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let Some(location) = web_sys::window().map(|window| window.location()) else {
            return String::new();
        };
        format!(
            "{}{}{}",
            location.pathname().unwrap_or_default(),
            location.search().unwrap_or_default(),
            location.hash().unwrap_or_default()
        )
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::select::setting("ERPX_ACCOUNT_ROUTE").unwrap_or_default()
    }
}

#[cfg(target_arch = "wasm32")]
fn language() -> String {
    let raw = web_sys::window()
        .and_then(|window| window.document())
        .map(|document| crate::document_cookies(&document));
    let value = raw.as_deref().and_then(|cookies| {
        cookies.split(';').find_map(|part| {
            let (key, value) = part.trim().split_once('=')?;
            (key.trim() == "erpx_language").then_some(value.trim().to_owned())
        })
    });
    if value.as_deref() == Some("th") {
        "th".to_owned()
    } else {
        "en".to_owned()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn language() -> String {
    "en".to_owned()
}

fn port_scope(base: &str, slug: &str, headers: &[(String, String)]) -> String {
    fn push(out: &mut String, value: &str) {
        out.push_str(&value.len().to_string());
        out.push(':');
        out.push_str(value);
        out.push(';');
    }
    fn digest(out: &mut String, value: &str) {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in value.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        out.push_str(&format!("{hash:016x};"));
    }
    let mut out = String::new();
    push(&mut out, base);
    push(&mut out, slug);
    push(&mut out, &headers.len().to_string());
    for (name, value) in headers {
        push(&mut out, name);
        digest(&mut out, value);
    }
    out
}

fn mount_key(base: &str, slug: &str, path: &str) -> String {
    fn push(out: &mut String, value: &str) {
        out.push_str(&value.len().to_string());
        out.push(':');
        out.push_str(value);
        out.push(';');
    }
    let mut out = String::new();
    push(&mut out, base);
    push(&mut out, slug);
    push(&mut out, path);
    out
}

fn account_port(
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
) -> Arc<dyn AccountPort> {
    let transport = erpx_ui::account_transport(&base);
    if erpx_client::slug(&slug) {
        Arc::new(HttpAccountPort::with_holding(base, headers, transport, slug))
    } else {
        Arc::new(HttpAccountPort::new(base, headers, transport))
    }
}

#[component]
pub fn AccountStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let _seen_route = route_tick;
    let stand = crate::select::stand("ACCOUNT");
    let origin = crate::select::account_origin();
    let raw = raw_route();
    let (path, _) = split_raw(&raw);
    let mut memo = use_signal(|| (String::new(), None::<Arc<dyn AccountPort>>));
    let Some(base) = origin else {
        return rsx! {
            div { class: "acc-root",
                section { class: "acc-card", role: "alert", aria_label: "Account unavailable",
                    h2 { "Account unavailable" }
                    p { class: "acc-muted", "Open ERPX Account from its account address, then sign in." }
                }
            }
        };
    };
    let scope = port_scope(&base, &stand.slug, &stand.headers);
    let current = memo.read().clone();
    if current.0 != scope || current.1.is_none() {
        let built = account_port(base.clone(), stand.slug.clone(), stand.headers.clone());
        memo.set((scope, Some(built)));
    }
    let port = memo.read().clone().1.expect("memoized account port");
    let legal_base = {
        let legal = crate::select::stand("LEGAL").base;
        let legal = legal.trim_end_matches('/');
        if legal.is_empty() {
            base.clone()
        } else {
            legal.to_owned()
        }
    };
    let route = route_at(&raw);
    let mount = mount_key(&base, &stand.slug, &path);
    rsx! {
        div { key: "{mount}",
            { AccountApp(port, route, language(), "/applications".to_owned(), legal_base) }
        }
    }
}

#[cfg(test)]
mod tests {
    use erpx_account_product_ui::AccountRoute;

    #[test]
    fn split_raw_strips_bases_and_keeps_path_and_query() {
        assert_eq!(
            super::split_raw("/my-profile?tab=inbox"),
            ("/my-profile".to_owned(), "tab=inbox".to_owned())
        );
        assert_eq!(
            super::split_raw("/dom/my-access"),
            ("/my-access".to_owned(), String::new())
        );
        assert_eq!(
            super::split_raw("/blitz/security#top"),
            ("/security".to_owned(), String::new())
        );
        assert_eq!(super::split_raw(""), ("/".to_owned(), String::new()));
        assert_eq!(super::split_raw("/dom"), ("/".to_owned(), String::new()));
        assert_eq!(
            super::split_raw("/reset-password#token=abc"),
            ("/reset-password".to_owned(), "token=abc".to_owned())
        );
        assert_eq!(
            super::split_raw("/reset-password#?token=abc"),
            ("/reset-password".to_owned(), "token=abc".to_owned())
        );
        assert_eq!(
            super::split_raw("/login#/my-access?next=%2Fmy-profile"),
            ("/login".to_owned(), "next=%2Fmy-profile".to_owned())
        );
        assert_eq!(
            super::split_raw("/security#section"),
            ("/security".to_owned(), String::new())
        );
    }

    #[test]
    fn route_at_parses_account_routes_and_reset_hash_token() {
        assert_eq!(super::route_at("/login?next=%2Fmy-access"), AccountRoute::Login {
            next: Some("/my-access".to_owned()),
            reason: None,
            revision: None,
        });
        assert_eq!(
            super::route_at("/reset-password?token=abc"),
            AccountRoute::ResetPassword {
                token: "abc".to_owned(),
                invalid: false,
            }
        );
        assert_eq!(
            super::route_at("/reset-password#token=abc"),
            AccountRoute::ResetPassword {
                token: "abc".to_owned(),
                invalid: false,
            }
        );
        assert_eq!(
            super::route_at("/my-access/assignment?id=as-1"),
            AccountRoute::AssignmentDetail {
                id: "as-1".to_owned(),
            }
        );
        assert_eq!(super::route_at("/bogus"), AccountRoute::NotFound);
        assert_eq!(super::route_at("/"), AccountRoute::Home);
    }

    #[test]
    fn port_scope_changes_with_cookie_but_never_carries_it() {
        let base = "https://account-dev-erpx.jesadakorn.com";
        let first = vec![("cookie".to_owned(), "session=one".to_owned())];
        let second = vec![("cookie".to_owned(), "session=two".to_owned())];
        let scope = super::port_scope(base, "acme", &first);
        assert_eq!(scope, super::port_scope(base, "acme", &first));
        assert_ne!(scope, super::port_scope(base, "acme", &second));
        assert_ne!(scope, super::port_scope(base, "northstar", &first));
        assert!(!scope.contains("session=one"));
        assert!(!scope.contains("session=two"));
    }

    #[test]
    fn mount_key_uses_path_without_query_secrets() {
        let key = super::mount_key("https://account.example", "acme", "/reset-password");
        assert_eq!(key, super::mount_key("https://account.example", "acme", "/reset-password"));
        assert_ne!(key, super::mount_key("https://account.example", "acme", "/login"));
        assert!(!key.contains("token"));
    }

    #[test]
    fn standalone_mount_pins_account_origin_before_any_account_fetch() {
        let source = include_str!("account.rs");
        let start = source.find("pub fn AccountStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let origin_at = mount.find("crate::select::account_origin()").expect("origin");
        let denied_at = mount.find("Account unavailable").expect("denied card");
        let view_at = mount.find("AccountApp(").expect("view");
        assert!(origin_at < denied_at && denied_at < view_at);
        assert_eq!(
            mount.matches("crate::select::account_origin()").count(),
            1
        );
        assert_eq!(mount.matches("use_signal").count(), 1);
        assert!(!mount.contains("use_bound_context"));
        assert!(!mount.contains("Gate::Open"));
        assert!(!mount.contains("live_transport"));
        assert!(mount.contains("account_port(base.clone()"));
        assert!(mount.contains("\"/applications\".to_owned()"));
        let helper = source.find("fn account_port(").expect("port helper");
        let helper_body = &source[helper..start];
        assert!(helper_body.contains("erpx_ui::account_transport(&base)"));
        assert!(helper_body.contains("HttpAccountPort::with_holding"));
        assert!(helper_body.contains("HttpAccountPort::new"));
        assert!(!helper_body.contains("live_transport"));
    }
}
