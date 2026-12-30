use std::sync::Arc;

use dioxus::prelude::*;
use erpx_booking_product_ui::{
    BookingPort, DirectoryRecord, HotelList, HotelRecordScreen, HttpBookingPort, ManageRecord,
    SearchInput, hash_clears_token, hash_token, valid_link,
};

pub(crate) fn saved_always_standalone(product: crate::select::Product) -> bool {
    product == crate::select::Product::Booking
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Route {
    Entry,
    List(String),
    Hotel(String, String),
    Manage(String, String, bool),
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
fn registered_holding(slug: &str) -> bool {
    matches!(slug, "acme" | "northstar" | "erpx" | "ezze")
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
                        hash_clears_token(hash),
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

#[cfg(any(target_arch = "wasm32", test))]
fn route_for_host(path: &str, hash: &str, host: Option<&str>) -> Route {
    let Some(holding) = host
        .and_then(|host| erpx_client::slug_for_host(host))
        .filter(|slug| *slug != "local")
    else {
        return route_from_path(path, hash);
    };
    match strip_base(path).split('/').collect::<Vec<_>>().as_slice() {
        [""] | ["", ""] | ["", "product-entry"] => Route::List(holding.to_string()),
        ["", "book"] | ["", "book", ""] => Route::List(holding.to_string()),
        ["", "book", "manage"] => Route::Manage(
            holding.to_string(),
            hash_token(hash).unwrap_or_default(),
            hash_clears_token(hash),
        ),
        ["", "book", tail] if *tail == holding => Route::List(holding.to_string()),
        ["", "book", tail] if registered_holding(tail) => Route::Missing,
        ["", "book", tail] if erpx_client::wire::booking::valid_property_id(tail) => {
            Route::Hotel(holding.to_string(), tail.to_string())
        }
        ["", "book", other, ..] if *other != holding => Route::Missing,
        _ => route_from_path(path, hash),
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
        let cleared = arg_value(args, "--token") == Some("");
        return Route::Manage(holding.to_owned(), token, cleared);
    }
    match arg_value(args, "--property") {
        Some(property) if erpx_client::wire::booking::valid_property_id(property) => {
            Route::Hotel(holding.to_owned(), property.to_owned())
        }
        Some(property) if !property.is_empty() => Route::Missing,
        _ => Route::List(holding.to_owned()),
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
    route_for_host(&entry_path(), &entry_hash(), entry_host().as_deref())
}

#[cfg(target_arch = "wasm32")]
struct HashGuard {
    callback:
        Option<web_sys::wasm_bindgen::closure::Closure<dyn FnMut(web_sys::wasm_bindgen::JsValue)>>,
}

#[cfg(target_arch = "wasm32")]
impl HashGuard {
    fn listen(mut tick: dioxus::prelude::Signal<u64>) -> Self {
        use dioxus::prelude::{ReadableExt, WritableExt};
        use web_sys::wasm_bindgen::JsCast;
        let Some(window) = web_sys::window() else {
            return Self { callback: None };
        };
        let callback = web_sys::wasm_bindgen::closure::Closure::wrap(Box::new(
            move |_event: web_sys::wasm_bindgen::JsValue| {
                let next = tick.read().wrapping_add(1);
                tick.set(next);
            },
        ) as Box<dyn FnMut(web_sys::wasm_bindgen::JsValue)>);
        if window
            .add_event_listener_with_callback("hashchange", callback.as_ref().unchecked_ref())
            .is_err()
        {
            return Self { callback: None };
        }
        Self {
            callback: Some(callback),
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl Drop for HashGuard {
    fn drop(&mut self) {
        use web_sys::wasm_bindgen::JsCast;
        if let (Some(callback), Some(window)) = (&self.callback, web_sys::window()) {
            let _ = window.remove_event_listener_with_callback(
                "hashchange",
                callback.as_ref().unchecked_ref(),
            );
        }
    }
}

fn use_hash_tick() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        use dioxus::prelude::{ReadableExt, use_signal};
        let tick = use_signal(|| 0u64);
        let _guard = use_signal(|| HashGuard::listen(tick));
        *tick.read()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        0
    }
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

fn port_origin(raw: Option<&str>) -> String {
    let raw = raw.unwrap_or_default().trim_end_matches('/');
    if raw.contains(['@', '#']) || !erpx_client::wire::booking::valid_origin(raw) {
        return String::new();
    }
    raw.to_owned()
}

fn port_base(base: &str, origin: Option<&str>) -> String {
    let base = base.trim_end_matches('/');
    if !base.is_empty() {
        return base.to_owned();
    }
    origin.unwrap_or_default().trim_end_matches('/').to_owned()
}

fn token_tag(token: &str) -> String {
    if token.is_empty() {
        return String::new();
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in token.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash ^= hash >> 33;
    hash = hash.wrapping_mul(0xff51_afd7_ed55_8ccd);
    hash ^= hash >> 33;
    format!("{hash:016x}")
}

fn route_tag(route: &Route) -> String {
    match route {
        Route::Entry => "entry".to_owned(),
        Route::List(holding) => format!("list|{holding}"),
        Route::Hotel(holding, property) => format!("hotel|{holding}|{property}"),
        Route::Manage(holding, token, cleared) => {
            format!("manage|{holding}|{}|{}", token_tag(token), u8::from(*cleared))
        }
        Route::Missing => "missing".to_owned(),
    }
}

fn port_slug<'a>(route: &'a Route, fallback: &'a str) -> &'a str {
    match route {
        Route::List(holding) | Route::Hotel(holding, _) | Route::Manage(holding, _, _) => holding,
        Route::Entry | Route::Missing => fallback,
    }
}

fn manage_prop(token: &str, cleared: bool) -> String {
    if cleared {
        String::new()
    } else {
        token.to_owned()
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
    let hash_tick = use_hash_tick();
    let _seen_hash = hash_tick;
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
                    port_origin(origin.as_deref()),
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
        (_, Route::Manage(holding, token, cleared), Some(port)) => {
            ManageRecord(port.clone(), holding.clone(), manage_prop(token, *cleared))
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
            Route::Manage("acme".to_owned(), "link-token-1".to_owned(), false)
        );
        assert_eq!(
            super::route_from_path("/book/acme/manage", "#token=has%20space"),
            Route::Manage("acme".to_owned(), String::new(), false)
        );
        assert_eq!(
            super::route_from_path("/book/acme/manage", "#token=a&token=b"),
            Route::Manage("acme".to_owned(), String::new(), false)
        );
        assert_eq!(
            super::route_from_path("/book/acme/manage", ""),
            Route::Manage("acme".to_owned(), String::new(), false)
        );
        assert_eq!(
            super::route_from_path("/book/acme/manage", "#token="),
            Route::Manage("acme".to_owned(), String::new(), true)
        );
        assert_eq!(
            super::route_from_path("/book/acme/manage", "#token"),
            Route::Manage("acme".to_owned(), String::new(), true)
        );
        assert_eq!(
            super::route_from_path("/book/acme/manage", "#from=pay&token="),
            Route::Manage("acme".to_owned(), String::new(), true)
        );
        assert_eq!(
            super::route_from_path("/book/acme/Manage", ""),
            Route::Hotel("acme".to_owned(), "Manage".to_owned())
        );
        assert_eq!(
            super::route_from_path("/dom/book/acme/manage", "#token=link-token-1"),
            Route::Manage("acme".to_owned(), "link-token-1".to_owned(), false)
        );
        assert_eq!(
            super::route_from_path("/blitz/book/acme/manage", ""),
            Route::Manage("acme".to_owned(), String::new(), false)
        );
        assert_eq!(
            super::route_from_path("/dom/book/acme/manage", "#token="),
            Route::Manage("acme".to_owned(), String::new(), true)
        );
        for path in ["/book/../manage", "/book/./manage", "/book/has space/manage"] {
            assert_eq!(super::route_from_path(path, "#token=link-token-1"), Route::Missing, "{path:?}");
        }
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
            Route::Manage("acme".to_owned(), String::new(), false)
        );
        let args: Vec<String> = ["--holding=acme", "--manage=true", "--token=has space"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        assert_eq!(
            super::route_from_args(&args),
            Route::Manage("acme".to_owned(), String::new(), false)
        );
        let args: Vec<String> = ["--holding=acme", "--manage", "--token="]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        assert_eq!(
            super::route_from_args(&args),
            Route::Manage("acme".to_owned(), String::new(), true)
        );
        let args: Vec<String> = ["--holding", "acme", "--manage", "--token", ""]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        assert_eq!(
            super::route_from_args(&args),
            Route::Manage("acme".to_owned(), String::new(), true)
        );
        assert_eq!(super::route_from_args(&[]), Route::Entry);
        let args: Vec<String> = ["--holding=..", "--property=hotel-1"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        assert_eq!(super::route_from_args(&args), Route::Entry);
        let args: Vec<String> = ["--holding=..", "--manage", "--token=link-token-1"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        assert_eq!(super::route_from_args(&args), Route::Entry);
    }

    #[test]
    fn arg_route_rejects_a_present_invalid_property_instead_of_listing() {
        for property in ["has space", "has\ttab"] {
            let args: Vec<String> = ["--holding=acme", "--property", property]
                .iter()
                .map(|arg| arg.to_string())
                .collect();
            assert_eq!(super::route_from_args(&args), Route::Missing, "{property:?}");
        }
        let long = format!("--holding=acme --property={}", "x".repeat(129));
        let args: Vec<String> = long.split(' ').map(|arg| arg.to_string()).collect();
        assert_eq!(super::route_from_args(&args), Route::Missing);
        let args: Vec<String> = ["--holding=acme", "--property="]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        assert_eq!(
            super::route_from_args(&args),
            Route::List("acme".to_owned())
        );
        let args: Vec<String> = ["--holding=acme"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        assert_eq!(
            super::route_from_args(&args),
            Route::List("acme".to_owned())
        );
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
        let first = super::Route::Manage("acme".to_owned(), "link-token-1".to_owned(), false);
        let second = super::Route::Manage("acme".to_owned(), "link-token-2".to_owned(), false);
        assert_ne!(
            super::route_tag(&first),
            super::route_tag(&second)
        );
        assert_eq!(
            super::route_tag(&first),
            super::route_tag(&super::Route::Manage(
                "acme".to_owned(),
                "link-token-1".to_owned(),
                false
            ))
        );
        assert_ne!(
            super::route_tag(&first),
            super::route_tag(&super::Route::Manage("acme".to_owned(), String::new(), false))
        );
        assert_ne!(
            super::route_tag(&super::Route::Manage("acme".to_owned(), String::new(), false)),
            super::route_tag(&super::Route::Manage("acme".to_owned(), String::new(), true))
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
                &super::route_tag(&second),
                origin,
                None,
            )
        );
        assert_ne!(
            key,
            super::mount_key(
                "https://api.example.test",
                &super::route_tag(&super::Route::Manage("northstar".to_owned(), String::new(), false)),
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
        assert_eq!(
            super::port_slug(&Route::List("acme".to_owned()), "local"),
            "acme"
        );
        assert_eq!(
            super::port_slug(
                &Route::Manage("acme".to_owned(), "link-token-1".to_owned(), false),
                "local"
            ),
            "acme"
        );
        assert_eq!(super::port_slug(&Route::Entry, "local"), "local");
    }

    #[test]
    fn catalog_list_route_is_scoped_to_its_own_holding() {
        assert_eq!(
            super::route_from_path("/dom/book/acme", ""),
            Route::List("acme".to_owned())
        );
        let acme = super::route_tag(&Route::List("acme".to_owned()));
        let northstar = super::route_tag(&Route::List("northstar".to_owned()));
        assert_ne!(acme, northstar);
        assert_ne!(
            super::mount_key("", &acme, None, None),
            super::mount_key("", &northstar, None, None)
        );
        assert_eq!(
            super::resolve_entry(Route::List("acme".to_owned()), Some("northstar")),
            Route::List("acme".to_owned())
        );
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
    fn port_origin_passes_valid_https_and_rejects_insecure_origins() {
        assert_eq!(
            super::port_origin(Some("https://acme.jesadakorn.com")),
            "https://acme.jesadakorn.com"
        );
        assert_eq!(
            super::port_origin(Some("https://acme.jesadakorn.com:8443")),
            "https://acme.jesadakorn.com:8443"
        );
        for origin in [
            "https://127.0.0.1",
            "https://127.0.0.1:3100",
            "https://localhost",
            "https://localhost:3100",
            "https://LOCALHOST:3100",
        ] {
            assert_eq!(super::port_origin(Some(origin)), origin, "{origin:?}");
        }
        for origin in [
            None,
            Some(""),
            Some("null"),
            Some("http://127.0.0.1:3100"),
            Some("http://localhost:3100"),
            Some("http://[::1]:3100"),
            Some("http://[::1]"),
            Some("https://[::1]:3100"),
            Some("http://acme.jesadakorn.com"),
            Some("https://user@acme.jesadakorn.com"),
            Some("https://user:pass@acme.jesadakorn.com"),
            Some("https://acme.jesadakorn.com#frag"),
            Some("https://acme.jesadakorn.com#"),
            Some("https://user@acme.jesadakorn.com#frag"),
            Some("https://acme.jesadakorn.com/#frag"),
            Some("https://acme.jesadakorn.com/path"),
            Some("http://127.0.0.1:99999"),
            Some("ftp://127.0.0.1:3100"),
            Some("http://127.0.0.1:3100/path"),
        ] {
            assert_eq!(super::port_origin(origin), "", "{origin:?}");
        }
        assert_eq!(
            super::port_origin(
                super::native_origin(&[], "http://127.0.0.1:3100").as_deref()
            ),
            ""
        );
        let source = include_str!("booking.rs");
        let head = source.split("#[cfg(test)]").next().expect("head");
        assert!(head.contains("port_origin(origin.as_deref())"));
        assert!(!head.contains("origin.clone().unwrap_or_default()"));
    }

    #[test]
    fn native_probe_is_noop_and_wasm_probe_uses_transport() {
        #[cfg(not(target_arch = "wasm32"))]
        assert!(!super::server_off("http://127.0.0.1:3100", "acme"));
        let source = include_str!("booking.rs");
        let head = source.split("#[cfg(test)]").next().expect("head");
        let wasm_at = head
            .find("#[cfg(target_arch = \"wasm32\")]\nfn server_off(base: &str, slug: &str) -> bool")
            .expect("wasm probe");
        let wasm_probe = &head[wasm_at..];
        let probe = wasm_probe.get(..600).unwrap_or(wasm_probe);
        assert!(probe.contains("live_transport()"));
        assert!(probe.contains("probe_disabled(reply.status, &reply.body)"));
        let native_at = head
            .find("#[cfg(not(target_arch = \"wasm32\"))]\nfn server_off(_base: &str, _slug: &str) -> bool")
            .expect("native probe");
        let native_probe = &head[native_at..];
        let stub = native_probe.get(..200).unwrap_or(native_probe);
        assert!(stub.contains("\n    false\n}"));
        assert!(!stub.contains("live_transport()"));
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
            Route::Manage("northstar".to_owned(), "link-token-1".to_owned(), false),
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

    #[test]
    fn manage_token_switch_through_hash_reread_remounts_without_the_raw_token() {
        let first = super::route_from_path("/book/acme/manage", "#token=link-token-1");
        let second = super::route_from_path("/book/acme/manage", "#token=link-token-2");
        assert_ne!(first, second);
        assert_ne!(
            super::route_tag(&first),
            super::route_tag(&second)
        );
        let key = super::mount_key("", &super::route_tag(&second), None, None);
        assert!(!key.contains("link-token"));
        let cleared = super::route_from_path("/book/acme/manage", "");
        assert_ne!(
            super::route_tag(&second),
            super::route_tag(&cleared)
        );
        let absent = super::route_from_path("/book/acme/manage", "");
        let empty = super::route_from_path("/book/acme/manage", "#token=");
        let bare = super::route_from_path("/book/acme/manage", "#token");
        assert_eq!(empty, bare);
        assert_ne!(super::route_tag(&absent), super::route_tag(&empty));
        assert_eq!(
            absent,
            super::route_from_path("/book/acme/manage", "#token=a&token=b")
        );
        assert_eq!(
            absent,
            super::route_from_path("/book/acme/manage", "#token=has%20space")
        );
        assert_eq!(
            absent,
            super::route_from_path("/book/acme/manage", "#from=pay")
        );
    }

    #[test]
    fn manage_clear_forwards_no_prop_token_to_the_record() {
        assert_eq!(super::manage_prop("link-token-1", true), "");
        assert_eq!(super::manage_prop("link-token-1", false), "link-token-1");
        assert_eq!(super::manage_prop("", false), "");
        assert_eq!(super::manage_prop("", true), "");
        let source = include_str!("booking.rs");
        let head = source.split("#[cfg(test)]").next().expect("head");
        assert!(head.contains("manage_prop(token, *cleared)"));
        assert!(!head.contains("Route::Manage(holding, token, _)"));
    }

    #[test]
    fn standalone_listens_for_hashchange_to_reread_the_manage_token() {
        let source = include_str!("booking.rs");
        let head = source.split("#[cfg(test)]").next().expect("head");
        assert!(head.contains("hash_clears_token(hash)"));
        assert!(head.contains("add_event_listener_with_callback(\"hashchange\""));
        assert!(head.contains("remove_event_listener_with_callback(\n                \"hashchange\""));
        let start = source.find("pub fn BookingStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("use_hash_tick()"));
        assert!(mount.contains("let route = entry();"));
    }

    #[test]
    fn holding_short_links_resolve_the_holding_from_the_host() {
        let acme = Some("acme.jesadakorn.com");
        let northstar = Some("northstar.jesadakorn.com");
        assert_eq!(
            super::route_for_host("/book", "", acme),
            Route::List("acme".to_owned())
        );
        assert_eq!(
            super::route_for_host("/book/manage", "#token=link-token-1", acme),
            Route::Manage("acme".to_owned(), "link-token-1".to_owned(), false)
        );
        assert_eq!(
            super::route_for_host("/book/hotel-1", "", northstar),
            Route::Hotel("northstar".to_owned(), "hotel-1".to_owned())
        );
        assert_eq!(
            super::route_for_host("/dom/book", "", acme),
            Route::List("acme".to_owned())
        );
        assert_eq!(
            super::route_for_host("/blitz/book/manage", "#token=", acme),
            Route::Manage("acme".to_owned(), String::new(), true)
        );
        assert_eq!(
            super::route_for_host("/book/acme/hotel-1", "", acme),
            Route::Hotel("acme".to_owned(), "hotel-1".to_owned())
        );
        assert_eq!(
            super::route_for_host("/book/acme/manage", "#token=link-token-1", acme),
            Route::Manage("acme".to_owned(), "link-token-1".to_owned(), false)
        );
        assert_eq!(
            super::route_for_host("/book/acme", "", acme),
            Route::List("acme".to_owned())
        );
        assert_eq!(
            super::route_for_host("/book/", "", acme),
            Route::List("acme".to_owned())
        );
        assert_eq!(
            super::route_for_host("/dom/book/", "", acme),
            Route::List("acme".to_owned())
        );
        assert_eq!(
            super::route_for_host("/book/acme/acme", "", acme),
            Route::Hotel("acme".to_owned(), "acme".to_owned())
        );
        assert_eq!(
            super::route_for_host("/book/hotel-1", "", acme),
            Route::Hotel("acme".to_owned(), "hotel-1".to_owned())
        );
    }

    #[test]
    fn holding_host_root_and_product_entry_pin_the_host_holding() {
        let acme = Some("acme.jesadakorn.com");
        for path in ["", "/", "/product-entry", "/dom", "/dom/product-entry"] {
            assert_eq!(
                super::route_for_host(path, "", acme),
                Route::List("acme".to_owned()),
                "{path}"
            );
        }
        assert_eq!(
            super::resolve_entry(
                super::route_for_host("/", "", acme),
                Some("northstar")
            ),
            Route::List("acme".to_owned())
        );
        assert_eq!(
            super::route_for_host("/product-entry", "", Some("northstar.jesadakorn.com")),
            Route::List("northstar".to_owned())
        );
        assert_eq!(
            super::route_for_host("/product-entry/", "", acme),
            Route::Missing
        );
    }

    #[test]
    fn holding_host_rejects_cross_holding_and_unsupported_short_paths() {
        let acme = Some("acme.jesadakorn.com");
        for path in [
            "/book/northstar/hotel-1",
            "/book/northstar/manage",
            "/book/has space",
            "/book/hotel-1/extra",
            "/other/hotel-1",
        ] {
            assert_eq!(
                super::route_for_host(path, "#token=link-token-1", acme),
                Route::Missing,
                "{path}"
            );
        }
        assert_eq!(
            super::route_for_host("/book/northstar", "", acme),
            Route::Missing
        );
        for slug in ["northstar", "erpx", "ezze"] {
            assert_eq!(
                super::route_for_host(&format!("/book/{slug}"), "", acme),
                Route::Missing,
                "{slug}"
            );
        }
        assert_eq!(
            super::route_for_host("/book/acme", "", Some("northstar.jesadakorn.com")),
            Route::Missing
        );
        assert_eq!(
            super::route_for_host("/book/acme/northstar", "", acme),
            Route::Hotel("acme".to_owned(), "northstar".to_owned())
        );
        assert_eq!(
            super::route_for_host(
                "/book/northstar/northstar",
                "",
                Some("northstar.jesadakorn.com")
            ),
            Route::Hotel("northstar".to_owned(), "northstar".to_owned())
        );
    }

    #[test]
    fn registered_holding_covers_only_the_registered_slugs() {
        for slug in ["acme", "northstar", "erpx", "ezze"] {
            assert!(super::registered_holding(slug), "{slug}");
        }
        for slug in ["hotel-1", "local", "manage", "Northstar", "globex", ""] {
            assert!(!super::registered_holding(slug), "{slug:?}");
        }
    }

    #[test]
    fn generic_and_loopback_hosts_keep_the_canonical_reading() {
        for host in [None, Some("127.0.0.1"), Some("evil.example.test")] {
            assert_eq!(
                super::route_for_host("/book/acme", "", host),
                Route::List("acme".to_owned())
            );
            assert_eq!(
                super::route_for_host("/book/acme/hotel-1", "", host),
                Route::Hotel("acme".to_owned(), "hotel-1".to_owned())
            );
            assert_eq!(super::route_for_host("/book", "", host), Route::Missing);
            assert_eq!(super::route_for_host("/", "", host), Route::Entry);
        }
        let source = include_str!("booking.rs");
        assert!(source.contains("route_for_host(&entry_path(), &entry_hash(), entry_host().as_deref())"));
    }
}
