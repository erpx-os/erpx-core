use dioxus::prelude::*;
use erpx_forms_product_ui::{
    FormsEntry, PublicFormRoute, PublicFormRouteProps, route_config, usable_campaign, usable_source, valid_id, valid_slug,
};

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
fn entry_from_path(path: &str) -> (String, String) {
    let path = strip_base(path);
    match path.split('/').collect::<Vec<_>>().as_slice() {
        ["", "forms", holding, form] => (holding.to_string(), form.to_string()),
        _ => (String::new(), String::new()),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn entry() -> (String, String) {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    (
        arg_value(&args, "--holding").unwrap_or_default().to_owned(),
        arg_value(&args, "--form").unwrap_or_default().to_owned(),
    )
}

#[cfg(target_arch = "wasm32")]
fn entry_path() -> String {
    web_sys::window()
        .and_then(|window| window.location().pathname().ok())
        .unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
fn entry_path() -> String {
    String::new()
}

#[cfg(target_arch = "wasm32")]
fn entry() -> (String, String) {
    entry_from_path(&entry_path())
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Entry,
    Form,
    Missing,
}

fn kind(path: &str, holding: &str, form: &str) -> Kind {
    #[cfg(any(target_arch = "wasm32", test))]
    let path = strip_base(path);
    if (path.is_empty() || path == "/" || path == "/product-entry")
        && holding.is_empty()
        && form.is_empty()
    {
        Kind::Entry
    } else if valid_slug(holding) && valid_id(form) {
        Kind::Form
    } else {
        Kind::Missing
    }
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
fn native_origin(args: &[String], base: &str) -> Option<String> {
    arg_value(args, "--origin")
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| origin_from_base(base))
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

#[cfg(any(target_arch = "wasm32", test))]
fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = |byte: u8| -> Option<u8> {
                    match byte {
                        b'0'..=b'9' => Some(byte - b'0'),
                        b'a'..=b'f' => Some(byte - b'a' + 10),
                        b'A'..=b'F' => Some(byte - b'A' + 10),
                        _ => None,
                    }
                };
                match (hex(bytes[index + 1]), hex(bytes[index + 2])) {
                    (Some(high), Some(low)) => {
                        out.push((high << 4) | low);
                        index += 3;
                    }
                    _ => {
                        out.push(b'%');
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(any(target_arch = "wasm32", test))]
fn tracking_from_search(search: &str) -> (Option<String>, Option<String>) {
    let query = search.trim_start_matches('?');
    let query = query.split('#').next().unwrap_or_default();
    let value_of = |name: &str| {
        query.split('&').find_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            (key == name).then(|| decode(value))
        })
    };
    let source = value_of("utm_source").and_then(|value| usable_source(&value));
    let campaign = value_of("campaignId")
        .and_then(|value| usable_campaign(&value))
        .or_else(|| value_of("campaign_id").and_then(|value| usable_campaign(&value)));
    (source, campaign)
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn tracking_from_args(args: &[String]) -> (Option<String>, Option<String>) {
    (
        arg_value(args, "--utm_source").and_then(usable_source),
        arg_value(args, "--campaignId")
            .and_then(usable_campaign)
            .or_else(|| arg_value(args, "--campaign_id").and_then(usable_campaign)),
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn entry_tracking() -> (Option<String>, Option<String>) {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    tracking_from_args(&args)
}

#[cfg(target_arch = "wasm32")]
fn entry_tracking() -> (Option<String>, Option<String>) {
    let search = web_sys::window()
        .and_then(|window| window.location().search().ok())
        .unwrap_or_default();
    tracking_from_search(&search)
}

fn loopback_http(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = if let Some(bracket) = authority.strip_prefix('[') {
        bracket.split(']').next().unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default()
    };
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

fn host_authority(value: &str) -> Option<&str> {
    let authority = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://").filter(|_| loopback_http(value)))?;
    let authority = authority.split('/').next()?;
    (!authority.is_empty()).then_some(authority)
}

fn scoped(base: &str, holding: &str, origin: Option<&str>) -> bool {
    let base = base.trim_end_matches('/');
    match origin.and_then(host_authority) {
        Some(authority) => {
            if !base.is_empty()
                && host_authority(base)
                    .is_none_or(|base_authority| !base_authority.eq_ignore_ascii_case(authority))
            {
                return false;
            }
            erpx_client::slug_for_host(authority).is_none_or(|want| want == holding)
        }
        None if origin.is_none() => host_authority(base)
            .and_then(erpx_client::slug_for_host)
            .is_none_or(|want| want == holding),
        None => true,
    }
}

fn admitted(base: &str, holding: &str, form: &str, origin: Option<&str>) -> bool {
    route_config(base, Some("forms"), holding, form, origin, None, None).is_some()
        && scoped(base, holding, origin)
}

fn mount_key(
    base: &str,
    holding: &str,
    form: &str,
    origin: Option<&str>,
    company: Option<&str>,
) -> String {
    format!(
        "{base}|{holding}|{form}|{}|{}",
        origin.unwrap_or_default(),
        company.unwrap_or_default()
    )
}

#[component]
pub fn FormsStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let _seen_route = route_tick;
    let stand = crate::select::stand("FORMS");
    let (holding_slug, form_id) = entry();
    let path = entry_path();
    let view = kind(&path, &holding_slug, &form_id);
    let (utm_source, campaign_id) = entry_tracking();
    let origin = entry_origin(&stand.base);
    let view = match view {
        Kind::Form if !admitted(&stand.base, &holding_slug, &form_id, origin.as_deref()) => {
            Kind::Missing
        }
        other => other,
    };
    let company = erpx_ui::company_selector();
    apply_lang_theme();
    let mount = mount_key(
        &stand.base,
        &holding_slug,
        &form_id,
        origin.as_deref(),
        company.as_deref(),
    );
    rsx! {
        document::Title { "ERPX · Work connected" }
        document::Meta { name: "robots", content: "noindex, nofollow" }
        document::Meta {
            name: "description",
            content: "A calm, connected workplace for enterprise operations.",
        }
        div { key: "{mount}",
            {
                match view {
                    Kind::Entry => FormsEntry(Some("forms".to_owned())),
                    Kind::Form => PublicFormRoute(
                        erpx_ui::live_transport(),
                        PublicFormRouteProps {
                            host_key: Some("forms".to_owned()),
                            base_url: stand.base,
                            holding_slug,
                            form_id,
                            origin,
                            utm_source,
                            campaign_id,
                        },
                    ),
                    Kind::Missing => FormsEntry(None),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn entry_path_accepts_the_crate_forms_route_only() {
        assert_eq!(
            super::entry_from_path("/forms/acme/form-1"),
            ("acme".to_owned(), "form-1".to_owned())
        );
        for path in [
            "",
            "/forms",
            "/forms/acme",
            "/forms/acme/form-1/extra",
            "/other/acme/form-1",
            "forms/acme/form-1",
        ] {
            assert_eq!(
                super::entry_from_path(path),
                (String::new(), String::new()),
                "{path}"
            );
        }
    }

    #[test]
    fn arg_entry_reads_holding_and_form_values() {
        let args: Vec<String> = ["--holding=acme", "--form", "form-1"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        assert_eq!(super::arg_value(&args, "--holding"), Some("acme"));
        assert_eq!(super::arg_value(&args, "--form"), Some("form-1"));
        assert_eq!(super::arg_value(&args, "--missing"), None);
    }

    #[test]
    fn origin_from_base_extracts_scheme_and_authority_only() {
        assert_eq!(
            super::origin_from_base("https://acme.example.test/forms/acme/form-1"),
            Some("https://acme.example.test".to_owned())
        );
        assert_eq!(
            super::origin_from_base("https://acme.example.test:8443/"),
            Some("https://acme.example.test:8443".to_owned())
        );
        assert_eq!(
            super::origin_from_base("http://127.0.0.1:3100"),
            Some("http://127.0.0.1:3100".to_owned())
        );
        assert_eq!(
            super::origin_from_base("http://[::1]:3197/path?x=1"),
            Some("http://[::1]:3197".to_owned())
        );
        for base in [
            "",
            "/api/public/marketing/acme/form-1",
            "ftp://acme.example.test",
            "https://",
            "https:///path",
            "https://user@acme.example.test",
        ] {
            assert_eq!(super::origin_from_base(base), None, "{base}");
        }
    }

    #[test]
    fn native_origin_prefers_the_origin_arg_then_the_base() {
        let base = "http://127.0.0.1:3100";
        let args: Vec<String> = ["--origin=https://acme.example.test"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        assert_eq!(
            super::native_origin(&args, base),
            Some("https://acme.example.test".to_owned())
        );
        let args: Vec<String> = ["--origin", "https://acme.example.test"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        assert_eq!(
            super::native_origin(&args, base),
            Some("https://acme.example.test".to_owned())
        );
        let args: Vec<String> = ["--origin="].iter().map(|arg| arg.to_string()).collect();
        assert_eq!(
            super::native_origin(&args, base),
            Some("http://127.0.0.1:3100".to_owned())
        );
        assert_eq!(
            super::native_origin(&[], base),
            Some("http://127.0.0.1:3100".to_owned())
        );
        assert_eq!(super::native_origin(&[], ""), None);
    }

    #[test]
    fn tracking_from_search_forwards_only_legacy_allowlisted_keys() {
        assert_eq!(
            super::tracking_from_search("?utm_source=spring+sale&campaignId=camp-1"),
            (Some("spring sale".to_owned()), Some("camp-1".to_owned()))
        );
        assert_eq!(
            super::tracking_from_search(
                "utm_source=spring&utm_medium=email&utm_campaign=launch&campaignId=camp-1&campaign_id=snake&token=secret"
            ),
            (Some("spring".to_owned()), Some("camp-1".to_owned()))
        );
        assert_eq!(
            super::tracking_from_search("?campaign_id=snake&utm_campaign=launch&campaign=plain"),
            (None, Some("snake".to_owned()))
        );
        assert_eq!(
            super::tracking_from_search("?campaignId=&campaign_id=snake"),
            (None, Some("snake".to_owned()))
        );
        assert_eq!(
            super::tracking_from_search("?campaignId=camp-1&campaign_id=snake"),
            (None, Some("camp-1".to_owned()))
        );
        assert_eq!(
            super::tracking_from_search("?campaignId=a%00b&campaignId=camp-2&campaign_id=snake"),
            (None, Some("snake".to_owned()))
        );
        assert_eq!(
            super::tracking_from_search("?UTM_SOURCE=spring&CampaignId=camp-1"),
            (None, None)
        );
        assert_eq!(
            super::tracking_from_search("?utm_sourcex=spring&xcampaignId=camp-1"),
            (None, None)
        );
        assert_eq!(super::tracking_from_search(""), (None, None));
        assert_eq!(
            super::tracking_from_search("?utm_source=&campaignId="),
            (None, None)
        );
        assert_eq!(
            super::tracking_from_search("?utm_source=a%00b&utm_source=valid"),
            (None, None)
        );
        assert_eq!(
            super::tracking_from_search(
                "?utm_source=first&utm_source=second&campaignId=one&campaignId=two"
            ),
            (Some("first".to_owned()), Some("one".to_owned()))
        );
        assert_eq!(
            super::tracking_from_search("?utm_source=caf%C3%A9#campaignId=camp-1"),
            (Some("café".to_owned()), None)
        );
    }

    #[test]
    fn tracking_from_args_forwards_only_legacy_allowlisted_flags() {
        let args: Vec<String> = [
            "--utm_source=spring",
            "--campaignId",
            "camp-1",
            "--utm_medium=email",
            "--campaign_id=snake",
        ]
        .iter()
        .map(|arg| arg.to_string())
        .collect();
        assert_eq!(
            super::tracking_from_args(&args),
            (Some("spring".to_owned()), Some("camp-1".to_owned()))
        );
        let rejected: Vec<String> = ["--campaign_id=snake", "--utm_campaign=launch", "--token=secret"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        assert_eq!(
            super::tracking_from_args(&rejected),
            (None, Some("snake".to_owned()))
        );
        let snake_fallback: Vec<String> = ["--campaignId=", "--campaign_id=snake"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        assert_eq!(
            super::tracking_from_args(&snake_fallback),
            (None, Some("snake".to_owned()))
        );
        assert_eq!(super::tracking_from_args(&[]), (None, None));
    }

    #[test]
    fn tracking_scope_change_preserves_mount_identity_and_invalidates_prior_tracking() {
        let origin = Some("https://acme.example.test");
        let first = super::tracking_from_search("?utm_source=spring&campaignId=camp-1");
        assert_eq!(
            first,
            (Some("spring".to_owned()), Some("camp-1".to_owned()))
        );
        let key = super::mount_key("https://api.example.test", "acme", "form-1", origin, None);
        assert_eq!(
            key,
            super::mount_key("https://api.example.test", "acme", "form-1", origin, None)
        );
        assert_ne!(
            key,
            super::mount_key("https://api.example.test", "northstar", "form-1", origin, None)
        );
        assert_ne!(
            key,
            super::mount_key("https://api.example.test", "acme", "form-2", origin, None)
        );
        assert_eq!(super::tracking_from_search(""), (None, None));
        assert_eq!(
            super::tracking_from_search("?utm_source=fall"),
            (Some("fall".to_owned()), None)
        );
    }

    #[test]
    fn loader_leaves_forms_paths_in_place() {
        let source = include_str!("../index.html");
        let support = source
            .find("path.indexOf(\"/support/\") === 0")
            .expect("support guard");
        let forms = source
            .find("path.indexOf(\"/forms/\") === 0")
            .expect("forms guard");
        let redirect = source.find("go(\"dom\")").expect("dom redirect");
        assert!(support < forms && forms < redirect);
    }

    #[test]
    fn standalone_mount_reads_stand_and_renders_the_public_route_without_a_gate() {
        let source = include_str!("forms.rs");
        let start = source.find("pub fn FormsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let stand_at = mount.find("stand(\"FORMS\")").expect("stand");
        let entry_at = mount.find("entry()").expect("entry");
        let view = mount.find("PublicFormRoute").expect("view");
        assert!(stand_at < entry_at && entry_at < view);
        let origin_at = mount.find("entry_origin(&stand.base)").expect("origin");
        assert!(entry_at < origin_at && origin_at < view);
        assert!(mount.contains("stand.base"));
        assert!(mount.contains("Some(\"forms\".to_owned())"));
        assert!(!mount.contains("account_origin"));
        assert!(!mount.contains("HttpInbox"));
        assert!(!mount.contains("with_context_user"));
        assert!(!mount.contains("Sign in required"));
    }

    #[test]
    fn mount_key_changes_with_base_holding_form_origin_and_company() {
        let origin = Some("https://acme.example.test");
        let company = Some("co-acme");
        let first = super::mount_key(
            "https://api.example.test",
            "acme",
            "form-1",
            origin,
            company,
        );
        assert_eq!(
            first,
            super::mount_key(
                "https://api.example.test",
                "acme",
                "form-1",
                origin,
                company,
            )
        );
        for changed in [
            super::mount_key(
                "https://other.example.test",
                "acme",
                "form-1",
                origin,
                company,
            ),
            super::mount_key(
                "https://api.example.test",
                "northstar",
                "form-1",
                origin,
                company,
            ),
            super::mount_key(
                "https://api.example.test",
                "acme",
                "form-2",
                origin,
                company,
            ),
            super::mount_key(
                "https://api.example.test",
                "acme",
                "form-1",
                Some("https://other.example.test"),
                company,
            ),
            super::mount_key("https://api.example.test", "acme", "form-1", None, company),
            super::mount_key(
                "https://api.example.test",
                "acme",
                "form-1",
                origin,
                Some("co-northstar"),
            ),
            super::mount_key("https://api.example.test", "acme", "form-1", origin, None),
        ] {
            assert_ne!(first, changed);
        }
    }

    #[test]
    fn direct_open_after_a_switch_remounts_without_binding_the_old_context() {
        let source = include_str!("forms.rs");
        let start = source.find("pub fn FormsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let company_at = mount.find("erpx_ui::company_selector()").expect("company");
        let key_at = mount.find("mount_key(").expect("mount_key");
        let div_at = mount.find("key: \"{mount}\"").expect("keyed div");
        let view_at = mount.find("PublicFormRoute").expect("view");
        assert!(company_at < key_at && key_at < div_at && div_at < view_at);
        assert!(mount.contains("company.as_deref()"));
        let entry_at = mount.find("entry()").expect("entry");
        let tracking_at = mount.find("entry_tracking()").expect("tracking");
        assert!(entry_at < tracking_at && tracking_at < view_at);
        assert!(mount.contains("utm_source"));
        assert!(mount.contains("campaign_id"));
        assert!(!mount.contains("None::<String>"));
        assert!(!mount.contains("HttpInbox"));
        assert!(!mount.contains("with_context"));
        assert!(!mount.contains("x-erpx-context"));
        assert!(!mount.contains("account_origin"));
    }

    #[test]
    fn shared_route_tick_hook_reacquires_entry_without_tick_keyed_reset() {
        let source = include_str!("forms.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(!production.contains("watch_popstate"));
        assert!(!production.contains("add_event_listener_with_callback"));
        let start = source.find("pub fn FormsStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let hook_at = mount
            .find("crate::select::use_route_tick()")
            .expect("shared route tick hook");
        let entry_at = mount.find("entry()").expect("entry");
        assert!(hook_at < entry_at);
        assert!(mount.contains("let _seen_route = route_tick;"));
        assert!(!mount.contains("route_tick.read()"));
        assert!(!mount.contains("watched"));
        let key_at = mount.find("mount_key(").expect("mount_key");
        let view_at = mount.find("PublicFormRoute").expect("view");
        assert!(!mount[key_at..view_at].contains("route_tick"));
        assert_eq!(
            super::entry_from_path("/forms/acme/form-1"),
            super::entry_from_path("/forms/acme/form-1")
        );
        let origin = Some("https://acme.example.test");
        assert_eq!(
            super::mount_key("https://api.example.test", "acme", "form-1", origin, None),
            super::mount_key("https://api.example.test", "acme", "form-1", origin, None)
        );
        assert_ne!(
            super::mount_key("https://api.example.test", "acme", "form-1", origin, None),
            super::mount_key("https://api.example.test", "acme", "form-2", origin, None)
        );
    }

    #[test]
    fn standalone_delegates_port_identity_to_the_product_route() {
        let source = include_str!("forms.rs");
        let start = source.find("pub fn FormsStandalone").expect("mount");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[start..tests_at];
        assert!(mount.contains("erpx_ui::live_transport()"));
        assert!(mount.contains("PublicFormRoute"));
        assert!(!mount.contains("Arc::new"));
        assert!(!mount.contains("HttpFormPort"));
        assert!(!mount.contains("use_signal"));
        assert!(!mount.contains("use_memo"));
        let key_start = source.find("fn mount_key(").expect("mount_key");
        let key_end = source[key_start..].find("#[component]").expect("component");
        let key_fn = &source[key_start..key_start + key_end];
        for kept in ["base: &str", "holding: &str", "form: &str", "origin", "company"] {
            assert!(key_fn.contains(kept), "{kept}");
        }
        for excluded in ["utm", "campaign", "transport", "header", "cookie", "user", "token"] {
            assert!(!key_fn.contains(excluded), "{excluded}");
        }
        let origin = Some("https://acme.example.test");
        assert_eq!(
            super::mount_key("https://api.example.test", "acme", "form-1", origin, None),
            super::mount_key("https://api.example.test", "acme", "form-1", origin, None)
        );
        assert_ne!(
            super::mount_key("https://api.example.test", "acme", "form-1", origin, None),
            super::mount_key("https://api.example.test", "northstar", "form-1", origin, None)
        );
    }

    #[test]
    fn root_paths_classify_as_entry_forms_as_form_and_unknown_as_missing() {
        for path in ["", "/", "/dom", "/dom/", "/blitz", "/blitz/"] {
            assert_eq!(super::kind(path, "", ""), super::Kind::Entry, "{path}");
        }
        assert_eq!(
            super::kind("/forms/acme/form-1", "acme", "form-1"),
            super::Kind::Form
        );
        assert_eq!(
            super::kind("/forms/ACME!/form-1", "ACME!", "form-1"),
            super::Kind::Missing
        );
        assert_eq!(super::kind("", "acme", ""), super::Kind::Missing);
        assert_eq!(super::kind("", "", "form-1"), super::Kind::Missing);
        assert_eq!(super::kind("/forms/acme/bad id", "acme", "bad id"), super::Kind::Missing);
        assert_eq!(super::kind("/forms/acme/..", "acme", ".."), super::Kind::Missing);
        assert_eq!(
            super::kind("/forms/acme-1_x/form-1", "acme-1_x", "form-1"),
            super::Kind::Form
        );
        let wide_slug = "a".repeat(129);
        assert_eq!(
            super::kind("/forms/x/form-1", &wide_slug, "form-1"),
            super::Kind::Missing
        );
        for path in [
            "/forms",
            "/forms/acme",
            "/forms/acme/form-1/extra",
            "/other/acme/form-1",
            "/dom/other",
        ] {
            assert_eq!(super::kind(path, "", ""), super::Kind::Missing, "{path}");
        }
    }

    #[test]
    fn legacy_entry_links_reach_guidance_and_renderer_bases_reach_the_form() {
        for path in ["/product-entry", "/dom/product-entry", "/blitz/product-entry"] {
            assert_eq!(super::kind(path, "", ""), super::Kind::Entry, "{path}");
        }
        assert_eq!(
            super::kind("/product-entry/", "", ""),
            super::Kind::Missing
        );
        assert_eq!(
            super::kind("/product-entry", "acme", ""),
            super::Kind::Missing
        );
        for path in ["/dom/forms/acme/form-1", "/blitz/forms/acme/form-1"] {
            let (holding, form) = super::entry_from_path(path);
            assert_eq!(
                (holding.as_str(), form.as_str()),
                ("acme", "form-1"),
                "{path}"
            );
            assert_eq!(super::kind(path, &holding, &form), super::Kind::Form, "{path}");
        }
        assert_eq!(
            super::entry_from_path("/product-entry"),
            (String::new(), String::new())
        );
        assert_eq!(
            super::entry_from_path("/dom/product-entry"),
            (String::new(), String::new())
        );
    }

    #[test]
    fn denied_entry_paths_never_admit_the_public_route() {
        for (holding, form) in [
            ("Acme", "form-1"),
            ("", "form-1"),
            ("acme", ""),
            ("acme", "bad id"),
            ("acme", ".."),
            ("%2e%2e", "form-1"),
        ] {
            assert!(
                !super::admitted(
                    "https://acme.example.test",
                    holding,
                    form,
                    Some("https://acme.example.test"),
                ),
                "{holding} {form}"
            );
            assert_eq!(
                super::kind("/forms/x/y", holding, form),
                super::Kind::Missing,
                "{holding} {form}"
            );
        }
        for origin in [
            "http://acme.example.test",
            "https://user@acme.example.test",
            "ftp://acme.example.test",
            "https://acme.example.test ",
            "",
        ] {
            assert!(
                !super::admitted("https://acme.example.test", "acme", "form-1", Some(origin)),
                "{origin}"
            );
        }
        assert!(!super::admitted(
            "https://northstar.jesadakorn.com",
            "acme",
            "form-1",
            Some("https://northstar.jesadakorn.com"),
        ));
        assert!(!super::admitted(
            "https://api.example.test",
            "acme",
            "form-1",
            Some("https://acme.example.test"),
        ));
        assert!(!super::admitted(
            "https://acme.jesadakorn.com",
            "northstar",
            "form-1",
            None,
        ));
        for (base, holding, origin) in [
            ("https://acme.example.test", "acme", Some("https://acme.example.test")),
            ("", "acme", None),
            ("", "northstar", Some("https://northstar.example.test")),
            (
                "http://127.0.0.1:3100",
                "acme",
                Some("http://127.0.0.1:3100"),
            ),
            (
                "https://acme.jesadakorn.com",
                "acme",
                Some("https://acme.jesadakorn.com"),
            ),
        ] {
            assert!(
                super::admitted(base, holding, "form-1", origin),
                "{base} {holding} {origin:?}"
            );
        }
        let (holding, form) = super::entry_from_path("/forms/%2e%2e/form-1");
        assert_eq!(super::kind("/forms/%2e%2e/form-1", &holding, &form), super::Kind::Missing);
        let source = include_str!("forms.rs");
        let start = source.find("pub fn FormsStandalone").expect("mount");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[start..tests_at];
        let admitted_at = mount
            .find("admitted(&stand.base, &holding_slug, &form_id, origin.as_deref())")
            .expect("admission guard");
        let view_at = mount.find("PublicFormRoute").expect("view");
        assert!(admitted_at < view_at);
        assert!(mount.contains("Kind::Missing"));
    }

    #[test]
    fn lang_and_theme_follow_the_legacy_cookies_with_safe_defaults() {
        assert_eq!(
            super::cookie_value("a=1; erpx_language=th", "erpx_language"),
            Some("th".to_owned())
        );
        assert_eq!(super::cookie_value("a=1", "erpx_language"), None);
        assert_eq!(super::lang_of("erpx_language=th; erpx_appearance=dark"), "th");
        assert_eq!(super::lang_of("erpx_language=en"), "en");
        assert_eq!(super::lang_of("erpx_appearance=dark"), "en");
        assert_eq!(super::lang_of(""), "en");
        assert_eq!(super::theme_of("erpx_appearance=dark"), "dark");
        assert_eq!(super::theme_of("erpx_appearance=light"), "light");
        assert_eq!(super::theme_of("erpx_appearance=neon"), "system");
        assert_eq!(super::theme_of(""), "system");
    }

    #[test]
    fn standalone_wires_root_entry_and_head_metadata_around_the_form() {
        let source = include_str!("forms.rs");
        let start = source.find("pub fn FormsStandalone").expect("mount");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[start..tests_at];
        assert!(mount.contains("document::Title"));
        assert!(mount.contains("ERPX · Work connected"));
        assert!(mount.contains("document::Meta"));
        assert!(mount.contains("noindex, nofollow"));
        assert!(mount.contains("apply_lang_theme()"));
        let entry_at = mount
            .find("FormsEntry(Some(\"forms\".to_owned()))")
            .expect("entry view");
        let form_at = mount.find("PublicFormRoute").expect("form view");
        let missing_at = mount.find("FormsEntry(None)").expect("missing view");
        assert!(entry_at < form_at && form_at < missing_at);
    }

    use std::sync::{Arc, Mutex};

    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
    use dioxus::prelude::*;

    use super::{PublicFormRoute, PublicFormRouteProps};

    #[derive(Clone)]
    struct Stub(Arc<Mutex<Vec<(String, String)>>>);

    impl PartialEq for Stub {
        fn eq(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }

    impl erpx_client::Transport for Stub {
        fn get(&self, url: &str, _headers: &[(String, String)]) -> Result<erpx_client::TransportResponse, String> {
            self.0.lock().unwrap().push(("GET".to_owned(), url.to_owned()));
            Ok(erpx_client::TransportResponse {
                status: 200,
                body: "{\"data\":{\"id\":\"form-1\",\"name\":\"Contact\",\"version\":2,\"preview\":{\"headline\":\"Preview hi\",\"summary\":\"Preview sum\"},\"presentation\":{\"ready\":true,\"blockers\":[],\"content\":{\"id\":\"content-1\",\"version\":3,\"headline\":\"Approved hi\",\"summary\":\"Approved sum\"},\"media\":{\"id\":\"pub-1\",\"altText\":\"Acme mark\",\"revision\":1}},\"consentRequired\":true}}".to_owned(),
            })
        }

        fn post(&self, _url: &str, _headers: &[(String, String)], _body: &str) -> Result<erpx_client::TransportResponse, String> {
            Err("no network in test".to_owned())
        }

        fn patch(&self, _url: &str, _headers: &[(String, String)], _body: &str) -> Result<erpx_client::TransportResponse, String> {
            Err("no network in test".to_owned())
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct SecondWindowProps {
        stub: Stub,
        holding: String,
        form: String,
    }

    fn second_window_root(props: SecondWindowProps) -> Element {
        PublicFormRoute(
            props.stub,
            PublicFormRouteProps {
                host_key: Some("forms".to_owned()),
                base_url: "https://northstar.example.test".to_owned(),
                holding_slug: props.holding,
                form_id: props.form,
                origin: Some("https://northstar.example.test".to_owned()),
                utm_source: None,
                campaign_id: None,
            },
        )
    }

    fn collect_texts(texts: &mut Vec<String>, mutations: &Mutations) {
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => texts.push(value.clone()),
                Mutation::SetAttribute { value: AttributeValue::Text(value), .. } => texts.push(value.clone()),
                _ => {}
            }
        }
    }

    #[test]
    fn second_window_entry_renders_the_shared_route_without_network() {
        let (holding, form) = super::entry_from_path("/forms/northstar/form-1");
        let stub = Stub(Arc::new(Mutex::new(Vec::new())));
        let mut dom = VirtualDom::new_with_props(
            second_window_root,
            SecondWindowProps { stub: stub.clone(), holding, form },
        );
        let mut texts = Vec::new();
        collect_texts(&mut texts, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect_texts(&mut texts, &mutations);
            if done {
                break;
            }
        }
        assert!(texts.iter().any(|text| text.contains("Approved hi")), "{texts:?}");
        assert!(!texts.iter().any(|text| text.contains("This page is not available.")), "{texts:?}");
        assert_eq!(
            *stub.0.lock().unwrap(),
            vec![("GET".to_owned(), "https://northstar.example.test/api/public/marketing/northstar/form-1".to_owned())]
        );
    }
}
