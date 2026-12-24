use std::sync::Arc;

use dioxus::prelude::*;
use erpx_booking_product_ui::{
    BookingPort, DirectoryRecord, HotelList, HotelRecordScreen, HttpBookingPort, ManageRecord,
    SearchInput, hash_token, valid_link,
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Route {
    Entry,
    List(String),
    Hotel(String, String),
    Manage(String, String),
    Missing,
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn arg_value<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    let mut index = 0;
    while index < args.len() {
        if args[index] == name {
            return args.get(index + 1).map(String::as_str);
        }
        if let Some(value) = args[index].strip_prefix(&format!("{name}=")) {
            return Some(value);
        }
        index += 1;
    }
    None
}

#[cfg(any(target_arch = "wasm32", test))]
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

fn slug_ok(slug: &str) -> bool {
    slug != "." && slug != ".." && valid_link(slug)
}

#[cfg(any(target_arch = "wasm32", test))]
fn route_from_path(path: &str, hash: &str) -> Route {
    let path = strip_base(path);
    match path {
        "" | "/" | "/product-entry" => Route::Entry,
        _ => match path.split('/').collect::<Vec<_>>().as_slice() {
            ["", "book", holding] if slug_ok(holding) => Route::List(holding.to_string()),
            ["", "book", holding, tail] if slug_ok(holding) => {
                if *tail == "manage" {
                    Route::Manage(
                        holding.to_string(),
                        hash_token(hash).unwrap_or_default(),
                    )
                } else if erpx_client::wire::booking::valid_property_id(tail) {
                    Route::Hotel(holding.to_string(), tail.to_string())
                } else {
                    Route::Missing
                }
            }
            _ => Route::Missing,
        },
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn entry() -> Route {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    route_from_args(&args)
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn route_from_args(args: &[String]) -> Route {
    let holding = arg_value(args, "--holding").unwrap_or_default();
    if !slug_ok(holding) {
        return Route::Entry;
    }
    let manage = args
        .iter()
        .any(|arg| arg == "--manage" || arg == "--manage=true");
    if manage {
        let token = arg_value(args, "--token")
            .filter(|value| valid_link(value))
            .unwrap_or_default()
            .to_owned();
        return Route::Manage(holding.to_owned(), token);
    }
    let property = arg_value(args, "--property").unwrap_or_default();
    if erpx_client::wire::booking::valid_property_id(property) {
        Route::Hotel(holding.to_owned(), property.to_owned())
    } else {
        Route::List(holding.to_owned())
    }
}

#[cfg(target_arch = "wasm32")]
fn entry_path() -> String {
    web_sys::window()
        .and_then(|window| window.location().pathname().ok())
        .unwrap_or_default()
}

#[cfg(target_arch = "wasm32")]
fn entry_hash() -> String {
    web_sys::window()
        .and_then(|window| window.location().hash().ok())
        .unwrap_or_default()
}

#[cfg(target_arch = "wasm32")]
fn entry() -> Route {
    route_from_path(&entry_path(), &entry_hash())
}

fn host_ok(host: Option<&str>) -> bool {
    host.is_none_or(|host| erpx_client::slug_for_host(host).is_some())
}

fn booking_enabled(raw: Option<&str>) -> bool {
    raw != Some("false")
}

fn booking_open() -> bool {
    booking_enabled(crate::select::setting("PMS_STRIPE_BOOKING_ENABLED").as_deref())
}

#[cfg(any(target_arch = "wasm32", test))]
fn probe_disabled(status: u16, body: &str) -> bool {
    status == 404
        && erpx_client::wire::error_fields(body).0.as_deref() == Some("BOOKING_COMING_SOON")
}

#[cfg(target_arch = "wasm32")]
fn server_off(base: &str, slug: &str) -> bool {
    use erpx_client::Transport as _;
    let url = erpx_client::wire::booking::url(base, slug, "catalog");
    let sent = erpx_client::wire::public_headers(&[], &[]);
    erpx_ui::live_transport()
        .get(&url, &sent)
        .map(|reply| probe_disabled(reply.status, &reply.body))
        .unwrap_or(false)
}

#[cfg(not(target_arch = "wasm32"))]
fn server_off(_base: &str, _slug: &str) -> bool {
    false
}

#[cfg(target_arch = "wasm32")]
fn entry_host() -> Option<String> {
    web_sys::window()
        .and_then(|window| {
            let location = window.location();
            crate::select::host_from_parts(location.host().ok(), location.hostname().ok())
        })
        .filter(|host| !host.is_empty())
}

#[cfg(not(target_arch = "wasm32"))]
fn entry_host() -> Option<String> {
    None
}

#[cfg(any(target_arch = "wasm32", test))]
fn cookie_value(raw: &str, name: &str) -> Option<String> {
    for part in raw.split(';') {
        let part = part.trim();
        if let Some((key, value)) = part.split_once('=') {
            if key.trim() == name {
                return Some(value.trim().to_owned());
            }
        }
    }
    None
}

#[cfg(any(target_arch = "wasm32", test))]
fn lang_of(raw: &str) -> &'static str {
    if cookie_value(raw, "erpx_language").as_deref() == Some("th") {
        "th"
    } else {
        "en"
    }
}

#[cfg(any(target_arch = "wasm32", test))]
fn theme_of(raw: &str) -> &'static str {
    match cookie_value(raw, "erpx_appearance").as_deref() {
        Some("light") => "light",
        Some("dark") => "dark",
        _ => "system",
    }
}

#[cfg(target_arch = "wasm32")]
fn apply_lang_theme() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(document) = window.document() else {
        return;
    };
    let raw = crate::document_cookies(&document);
    if let Some(element) = document.document_element() {
        let _ = element.set_attribute("lang", lang_of(&raw));
        let _ = element.set_attribute("data-theme", theme_of(&raw));
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn apply_lang_theme() {}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn origin_from_base(base: &str) -> Option<String> {
    let base = base.trim_end_matches('/');
    let (scheme, rest) = base.split_once("://")?;
    if scheme != "https" && scheme != "http" {
        return None;
    }
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .filter(|authority| !authority.is_empty() && !authority.contains('@'))?;
    Some(format!("{scheme}://{authority}"))
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn origin_host(authority: &str) -> &str {
    if let Some(inner) = authority.strip_prefix('[') {
        inner.split(']').next().unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default()
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn authorized_origin(raw: &str) -> Option<String> {
    let valid = erpx_ui::valid_account_origin(raw)?;
    let authority = valid.split("://").nth(1)?;
    let host = if crate::select::browser_test_authority(authority) {
        authority
    } else {
        origin_host(authority)
    };
    erpx_client::slug_for_host(host).is_some().then_some(valid)
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn native_origin(args: &[String], base: &str) -> Option<String> {
    if let Some(value) = arg_value(args, "--origin").filter(|value| !value.is_empty()) {
        return origin_from_base(value).and_then(|origin| authorized_origin(&origin));
    }
    origin_from_base(base).and_then(|origin| authorized_origin(&origin))
}

#[cfg(not(target_arch = "wasm32"))]
fn entry_origin(base: &str) -> Option<String> {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    native_origin(&args, base)
}

#[cfg(target_arch = "wasm32")]
fn entry_origin(_base: &str) -> Option<String> {
    web_sys::window()
        .and_then(|window| window.location().origin().ok())
        .filter(|origin| !origin.is_empty() && origin != "null")
}

fn port_base(base: &str, origin: Option<&str>) -> String {
    let base = base.trim_end_matches('/');
    if !base.is_empty() {
        return base.to_owned();
    }
    origin.unwrap_or_default().trim_end_matches('/').to_owned()
}

fn route_tag(route: &Route) -> String {
    match route {
        Route::Entry => "entry".to_owned(),
        Route::List(holding) => format!("list|{holding}"),
        Route::Hotel(holding, property) => format!("hotel|{holding}|{property}"),
        Route::Manage(holding, _) => format!("manage|{holding}"),
        Route::Missing => "missing".to_owned(),
    }
}

fn port_slug<'a>(route: &'a Route, fallback: &'a str) -> &'a str {
    match route {
        Route::List(holding) | Route::Hotel(holding, _) | Route::Manage(holding, _) => holding,
        Route::Entry | Route::Missing => fallback,
    }
}

fn resolve_entry(route: Route, company: Option<&str>) -> Route {
    match route {
        Route::Entry => company
            .filter(|slug| slug_ok(slug))
            .map_or(Route::Entry, |slug| Route::List(slug.to_owned())),
        other => other,
    }
}

fn mount_key(
    base: &str,
    tag: &str,
    origin: Option<&str>,
    company: Option<&str>,
) -> String {
    format!(
        "{base}|{tag}|{}|{}",
        origin.unwrap_or_default(),
        company.unwrap_or_default()
    )
}

fn search_input() -> SearchInput {
    SearchInput {
        arrival: String::new(),
        departure: String::new(),
        adults: 0,
        child_ages: Vec::new(),
        quantity: 0,
    }
}

#[component]
pub fn BookingStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let _seen_route = route_tick;
    let stand = crate::select::stand("BOOKING");
    let route = entry();
    let authorized = host_ok(entry_host().as_deref());
    let mut enabled = booking_open();
    let origin = entry_origin(&stand.base);
    let company = erpx_ui::company_selector();
    let route = resolve_entry(route, company.as_deref());
    apply_lang_theme();
    let mount = mount_key(
        &stand.base,
        &route_tag(&route),
        origin.as_deref(),
        company.as_deref(),
    );
    let slug = port_slug(&route, &stand.slug).to_owned();
    let base = port_base(&stand.base, origin.as_deref());
    let scope = format!(
        "{base}|{slug}|{}|{}",
        origin.as_deref().unwrap_or_default(),
        stand
            .headers
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join(";")
    );
    let mut probe_memo = use_signal(|| None::<(String, bool)>);
    if authorized && enabled {
        let cached = probe_memo.read().clone();
        enabled = match cached {
            Some((tag, off)) if tag == scope => !off,
            _ => {
                let off = server_off(&base, &slug);
                probe_memo.set(Some((scope.clone(), off)));
                !off
            }
        };
    }
    let mut memo = use_signal(|| None::<(String, Option<Arc<dyn BookingPort>>)>);
    let port = if authorized && enabled {
        let current = memo.read().clone();
        match current {
            Some((tag, built)) if tag == scope => built,
            _ => {
                let built = HttpBookingPort::new(
                    base.clone(),
                    slug.clone(),
                    origin.clone().unwrap_or_default(),
                    stand.headers.clone(),
                    erpx_ui::live_transport(),
                )
                .ok()
                .map(|http| Arc::new(http) as Arc<dyn BookingPort>);
                memo.set(Some((scope.clone(), built.clone())));
                built
            }
        }
    } else {
        None
    };
    let body = match (authorized, &route, &port) {
        (false, _, _) => rsx! {
            section { class: "bk-card", role: "alert", aria_label: "Booking not found",
                p { class: "bk-error", role: "alert", "Hotel not found" }
            }
        },
        (_, Route::Entry, Some(port)) => DirectoryRecord(port.clone(), Some("booking".to_owned())),
        (_, Route::List(holding), Some(port)) => {
            HotelList(port.clone(), holding.clone(), search_input())
        }
        (_, Route::Hotel(holding, property), Some(port)) => HotelRecordScreen(
            port.clone(),
            holding.clone(),
            property.clone(),
            search_input(),
        ),
        (_, Route::Manage(holding, token), Some(port)) => {
            ManageRecord(port.clone(), holding.clone(), token.clone())
        }
        _ => rsx! {
            section { class: "bk-card", role: "alert", aria_label: "Booking not found",
                p { class: "bk-error", role: "alert", "Hotel not found" }
            }
        },
    };
    rsx! {
        document::Title { "ERPX · Work connected" }
        document::Meta { name: "robots", content: "noindex, nofollow" }
        document::Meta {
            name: "description",
            content: "A calm, connected workplace for enterprise operations.",
        }
        div { key: "{mount}", {body} }
    }
}

#[cfg(test)]
mod tests {
    use super::Route;

    #[test]
    fn authorized_origin_preserves_only_the_browser_test_port() {
        assert_eq!(
            super::authorized_origin("https://acme.erpxbrowser.test:3102").as_deref(),
            Some("https://acme.erpxbrowser.test:3102")
        );
        assert_eq!(super::authorized_origin("https://acme.erpxbrowser.test"), None);
        assert_eq!(
            super::authorized_origin("https://acme.erpxbrowser.test:3103"),
            None
        );
        assert_eq!(
            super::authorized_origin("https://account.erpxbrowser.test:3102"),
            None
        );
        assert_eq!(
            super::authorized_origin("https://acme.jesadakorn.com").as_deref(),
            Some("https://acme.jesadakorn.com")
        );
        assert_eq!(
            super::authorized_origin("http://127.0.0.1:3100").as_deref(),
            Some("http://127.0.0.1:3100")
        );
    }

    #[test]
    fn path_accepts_only_the_authorized_booking_links() {
        assert_eq!(super::route_from_path("", ""), Route::Entry);
        assert_eq!(super::route_from_path("/", ""), Route::Entry);
        assert_eq!(super::route_from_path("/product-entry", ""), Route::Entry);
        assert_eq!(
            super::route_from_path("/book/acme", ""),
            Route::List("acme".to_owned())
        );
        assert_eq!(
            super::route_from_path("/book/acme/hotel-1", ""),
            Route::Hotel("acme".to_owned(), "hotel-1".to_owned())
        );
        assert_eq!(
            super::route_from_path("/dom/book/acme/hotel-1", ""),
            Route::Hotel("acme".to_owned(), "hotel-1".to_owned())
        );
        assert_eq!(
            super::route_from_path("/blitz/book/acme", ""),
            Route::List("acme".to_owned())
        );
    }

    #[test]
    fn path_rejects_unknown_extra_and_unsafe_segments() {
        for path in [
            "/book",
            "/book/",
            "/book/acme/",
            "/book/acme/hotel-1/extra",
            "/book/./hotel-1",
            "/book/../hotel-1",
            "/book/acme/has space",
            "/book/acme/has\ttab",
            "/other/acme/hotel-1",
            "/Book/acme/hotel-1",
            "book/acme/hotel-1",
        ] {
            assert_eq!(
                super::route_from_path(path, ""),
                Route::Missing,
                "{path:?}"
            );
        }
        let long = format!("/book/acme/{}", "x".repeat(129));
        assert_eq!(super::route_from_path(&long, ""), Route::Missing);
    }

    #[test]
    fn manage_route_reserves_the_segment_and_reads_only_the_hash_token() {
        assert_eq!(
            super::route_from_path("/book/acme/manage", "#token=link-token-1"),
            Route::Manage("acme".to_owned(), "link-token-1".to_owned())
        );
        assert_eq!(
            super::route_from_path("/book/acme/manage", "#token=has%20space"),
            Route::Manage("acme".to_owned(), String::new())
        );
        assert_eq!(
            super::route_from_path("/book/acme/manage", ""),
            Route::Manage("acme".to_owned(), String::new())
        );
        assert_eq!(
            super::route_from_path("/book/acme/Manage", ""),
            Route::Hotel("acme".to_owned(), "Manage".to_owned())
        );
    }

    #[test]
    fn arg_route_reads_holding_property_manage_and_token() {
        let args: Vec<String> = [
            "--holding=acme",
            "--property",
            "hotel-1",
            "--token=link-token-1",
        ]
        .iter()
        .map(|arg| arg.to_string())
        .collect();
        assert_eq!(
            super::route_from_args(&args),
            Route::Hotel("acme".to_owned(), "hotel-1".to_owned())
        );
        let args: Vec<String> = ["--holding", "acme", "--manage"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        assert_eq!(
            super::route_from_args(&args),
            Route::Manage("acme".to_owned(), String::new())
        );
        let args: Vec<String> = ["--holding=acme", "--manage=true", "--token=has space"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        assert_eq!(
            super::route_from_args(&args),
            Route::Manage("acme".to_owned(), String::new())
        );
        assert_eq!(super::route_from_args(&[]), Route::Entry);
        let args: Vec<String> = ["--holding=..", "--property=hotel-1"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        assert_eq!(super::route_from_args(&args), Route::Entry);
    }

    #[test]
    fn host_gate_allows_only_authorized_hosts_and_the_native_host() {
        assert!(super::host_ok(None));
        assert!(super::host_ok(Some("acme.jesadakorn.com")));
        assert!(super::host_ok(Some("ACME.JESADAKORN.COM:443")));
        assert!(super::host_ok(Some("127.0.0.1")));
        assert!(!super::host_ok(Some("evil.example.test")));
        assert!(!super::host_ok(Some("acme.jesadakorn.com.evil.example.test")));
        assert!(!super::host_ok(Some("")));
    }

    #[test]
    fn origin_from_base_extracts_scheme_and_authority_only() {
        assert_eq!(
            super::origin_from_base("https://acme.example.test/book/acme"),
            Some("https://acme.example.test".to_owned())
        );
        assert_eq!(
            super::origin_from_base("http://127.0.0.1:3100"),
            Some("http://127.0.0.1:3100".to_owned())
        );
        for base in [
            "",
            "/api/public/booking/acme/catalog",
            "ftp://acme.example.test",
            "https://user@acme.example.test",
        ] {
            assert_eq!(super::origin_from_base(base), None, "{base}");
        }
    }

    #[test]
    fn native_origin_prefers_the_origin_arg_then_the_base() {
        let base = "https://acme.jesadakorn.com";
        let args: Vec<String> = ["--origin=https://northstar.jesadakorn.com"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        assert_eq!(
            super::native_origin(&args, base),
            Some("https://northstar.jesadakorn.com".to_owned())
        );
        let args: Vec<String> = ["--origin="].iter().map(|arg| arg.to_string()).collect();
        assert_eq!(
            super::native_origin(&args, base),
            Some("https://acme.jesadakorn.com".to_owned())
        );
        assert_eq!(super::native_origin(&[], ""), None);
        assert_eq!(
            super::native_origin(&[], "http://127.0.0.1:3100"),
            Some("http://127.0.0.1:3100".to_owned())
        );
    }

    #[test]
    fn native_origin_rejects_foreign_and_insecure_public_origins() {
        let base = "https://acme.jesadakorn.com";
        for origin in [
            "--origin=https://evil.example.test",
            "--origin=https://acme.jesadakorn.com.evil.example.test",
            "--origin=http://acme.jesadakorn.com",
            "--origin=https://account-dev-erpx.jesadakorn.com",
            "--origin=https://user@acme.jesadakorn.com",
        ] {
            let args: Vec<String> = [origin].iter().map(|arg| arg.to_string()).collect();
            assert_eq!(super::native_origin(&args, base), None, "{origin}");
        }
        assert_eq!(
            super::native_origin(&[], "https://evil.example.test"),
            None
        );
        assert_eq!(
            super::native_origin(&[], "http://acme.jesadakorn.com"),
            None
        );
    }

    #[test]
    fn port_base_uses_the_scoped_base_then_the_origin() {
        assert_eq!(
            super::port_base("https://api.example.test/", Some("https://acme.example.test")),
            "https://api.example.test"
        );
        assert_eq!(
            super::port_base("", Some("https://acme.example.test/")),
            "https://acme.example.test"
        );
        assert_eq!(super::port_base("", None), "");
    }

    #[test]
    fn mount_key_never_carries_the_manage_token() {
        let first = super::Route::Manage("acme".to_owned(), "link-token-1".to_owned());
        let second = super::Route::Manage("acme".to_owned(), "link-token-2".to_owned());
        assert_eq!(
            super::route_tag(&first),
            super::route_tag(&second)
        );
        let origin = Some("https://acme.example.test");
        let key = super::mount_key(
            "https://api.example.test",
            &super::route_tag(&first),
            origin,
            None,
        );
        assert!(!key.contains("link-token"));
        assert_ne!(
            key,
            super::mount_key(
                "https://api.example.test",
                &super::route_tag(&super::Route::Manage("northstar".to_owned(), String::new())),
                origin,
                None,
            )
        );
    }

    #[test]
    fn port_slug_prefers_the_path_holding() {
        assert_eq!(
            super::port_slug(&Route::Hotel("acme".to_owned(), "hotel-1".to_owned()), "local"),
            "acme"
        );
        assert_eq!(super::port_slug(&Route::Entry, "local"), "local");
    }

    #[test]
    fn standalone_mount_scopes_the_real_transport_without_logging_tokens() {
        let source = include_str!("booking.rs");
        let start = source.find("pub fn BookingStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let stand_at = mount.find("stand(\"BOOKING\")").expect("stand");
        let entry_at = mount.find("entry()").expect("entry");
        let port_at = mount.find("HttpBookingPort::new").expect("port");
        let live_at = mount.find("live_transport()").expect("transport");
        assert!(stand_at < entry_at && entry_at < port_at && port_at < live_at);
        assert!(mount.contains("host_ok"));
        assert!(!mount.contains("eprintln"));
        assert!(!mount.contains("println"));
    }

    #[test]
    fn booking_gate_disables_only_on_exact_false() {
        assert!(!super::booking_enabled(Some("false")));
        assert!(super::booking_enabled(Some("true")));
        assert!(super::booking_enabled(Some("FALSE")));
        assert!(super::booking_enabled(Some("False")));
        assert!(super::booking_enabled(Some("")));
        assert!(super::booking_enabled(None));
    }

    #[test]
    fn disabled_booking_builds_no_port_and_reads_no_secret_env() {
        let source = include_str!("booking.rs");
        let start = source.find("pub fn BookingStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("booking_open()").expect("gate");
        let probe_at = mount.find("server_off(").expect("probe");
        let port_at = mount.find("HttpBookingPort::new").expect("port");
        assert!(gate_at < probe_at && probe_at < port_at);
        assert!(mount.contains("if authorized && enabled"));
        assert!(mount.contains("probe_memo"));
        assert!(!source.contains("std::env::var(\"PMS_STRIPE_BOOKING_ENABLED\")"));
        assert!(source.contains("setting(\"PMS_STRIPE_BOOKING_ENABLED\")"));
        assert!(source.contains("BOOKING_COMING_SOON"));
    }

    #[test]
    fn probe_disables_only_on_coming_soon_404() {
        let off = "{\"error\":{\"code\":\"BOOKING_COMING_SOON\"}}";
        assert!(super::probe_disabled(404, off));
        assert!(!super::probe_disabled(200, off));
        assert!(!super::probe_disabled(500, off));
        assert!(!super::probe_disabled(
            404,
            "{\"error\":{\"code\":\"NOT_FOUND\"}}"
        ));
        assert!(!super::probe_disabled(404, ""));
        assert!(!super::probe_disabled(404, "BOOKING_COMING_SOON"));
    }

    #[test]
    fn entry_route_uses_directory_until_an_authenticated_holding_resolves() {
        for company in [None, Some(""), Some(".."), Some("has space")] {
            assert_eq!(
                super::resolve_entry(Route::Entry, company),
                Route::Entry,
                "{company:?}"
            );
        }
        assert_eq!(
            super::resolve_entry(Route::Entry, Some("acme")),
            Route::List("acme".to_owned())
        );
    }

    #[test]
    fn entry_route_never_rewrites_deep_links_or_missing() {
        let routes = [
            Route::List("northstar".to_owned()),
            Route::Hotel("northstar".to_owned(), "hotel-1".to_owned()),
            Route::Manage("northstar".to_owned(), "link-token-1".to_owned()),
            Route::Missing,
        ];
        for company in [None, Some("acme")] {
            for route in routes.clone() {
                assert_eq!(super::resolve_entry(route.clone(), company), route);
            }
        }
    }

    #[test]
    fn entry_directory_is_host_gated_and_missing_has_no_directory_fallback() {
        let source = include_str!("booking.rs");
        let start = source.find("pub fn BookingStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let denied_at = mount.find("(false, _, _)").expect("foreign host gate");
        let entry_at = mount.find("Route::Entry, Some(port)").expect("entry");
        assert!(denied_at < entry_at);
        assert!(mount.contains("resolve_entry(route, company.as_deref())"));
        assert!(mount.contains("DirectoryRecord(port.clone(), Some(\"booking\".to_owned()))"));
        assert!(!mount.contains("DirectoryRecord(port.clone(), None)"));
    }
}
