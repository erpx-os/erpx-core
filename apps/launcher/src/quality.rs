use std::sync::Arc;

use crate::select::{Gate, gate};
use dioxus::prelude::*;
use erpx_quality_product_ui::QualityRoute;
use erpx_supply_product_ui::{HttpSupplyPort, QualityHoldRecord, SupplyPort};

fn origin(base: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    if let Some(value) = web_sys::window()
        .and_then(|window| window.location().origin().ok())
        .filter(|value| !value.is_empty() && value != "null")
    {
        return Some(value);
    }
    base_origin(base)
}

fn base_origin(base: &str) -> Option<String> {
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
        crate::select::setting("ERPX_QUALITY_ROUTE").unwrap_or_default()
    }
}

fn route_path(raw: &str) -> &str {
    raw.split(['?', '#']).next().unwrap_or_default()
}

fn mount_key(
    base: &str,
    slug: &str,
    origin: Option<&str>,
    context: &erpx_client::Context,
    user: Option<&str>,
    raw: &str,
) -> String {
    fn push(out: &mut String, value: &str) {
        out.push_str(&value.len().to_string());
        out.push(':');
        out.push_str(value);
        out.push(';');
    }
    let mut out = String::new();
    push(&mut out, base);
    push(&mut out, slug);
    push(&mut out, origin.unwrap_or_default());
    push(
        &mut out,
        &erpx_client::ContextIdentity::stamp_with_user(&Some(context.clone()), user),
    );
    push(&mut out, raw);
    out
}

fn foreign_company(
    held: Option<&erpx_client::Context>,
    fallback: Option<&erpx_client::Context>,
    selector: Option<&str>,
) -> bool {
    let Some(selector) = selector else {
        return false;
    };
    [held, fallback]
        .into_iter()
        .flatten()
        .any(|context| context.company() != selector)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    List,
    Hold(String),
    Unavailable,
}

fn pct(value: &str) -> Option<String> {
    fn digit(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            out.push(digit(*bytes.get(index + 1)?)? * 16 + digit(*bytes.get(index + 2)?)?);
            index += 3;
        } else if bytes[index] == b'+' {
            out.push(b' ');
            index += 1;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn section_key_ambiguous(raw: &str) -> bool {
    fn key_ambiguous(pair: &str, exact_ok: bool) -> bool {
        let Some(key) = pair.split('=').next().and_then(pct) else {
            return false;
        };
        let trimmed = key.trim_end_matches(|ch: char| ch <= ' ');
        let record = trimmed.eq_ignore_ascii_case("recordsection");
        let section = trimmed.eq_ignore_ascii_case("section");
        if exact_ok {
            (record && key != "recordSection") || (section && key != "section")
        } else {
            record || section
        }
    }
    let bare = raw.split('#').next().unwrap_or_default();
    let mut segments = bare.split('?');
    let _ = segments.next();
    segments.any(|segment| {
        segment.split('&').any(|pair| {
            let mut parts = pair.split(';');
            let first = parts.next().unwrap_or_default();
            key_ambiguous(first, true) || parts.any(|part| key_ambiguous(part, false))
        })
    })
}

fn entry_for(slug: &str, raw: &str) -> Entry {
    let path = route_path(raw);
    if path.is_empty()
        || matches!(
            path,
            "/" | "/dom" | "/dom/" | "/blitz" | "/blitz/" | "/product-entry"
                | "/dom/product-entry" | "/blitz/product-entry"
        )
    {
        return Entry::List;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.first() != Some(&"")
        || parts.get(1) != Some(&"holdings")
        || slug.is_empty()
        || parts.get(2) != Some(&slug)
    {
        return Entry::Unavailable;
    }
    let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    if parts.get(at) != Some(&"inventory-quality") || parts.get(at + 1) != Some(&"quality") {
        return Entry::Unavailable;
    }
    if parts.get(at + 2) == Some(&"") {
        return Entry::Unavailable;
    }
    if !crate::select::record_section_query_ok(raw, &["overview"]) || section_key_ambiguous(raw) {
        return Entry::Unavailable;
    }
    let hold = |id: &str| {
        if id.trim() == id && erpx_quality_product_ui::valid_id(id) {
            Entry::Hold(id.to_owned())
        } else {
            Entry::Unavailable
        }
    };
    match parts.len() - at {
        2 => Entry::List,
        3 => hold(parts[at + 2]),
        4 if parts[at + 3] == "overview" => hold(parts[at + 2]),
        _ => Entry::Unavailable,
    }
}

fn hold_context(context: erpx_client::Context) -> erpx_client::Context {
    let context = context.with_module("supply").with_destination("supply");
    match (context.proof(), crate::select::setting("ERPX_INBOX_COOKIE")) {
        (None, Some(cookie)) => context.with_proof(cookie),
        _ => context,
    }
}

fn hold_port(
    stand: &crate::select::Stand,
    context: erpx_client::Context,
) -> Arc<dyn SupplyPort> {
    Arc::new(
        HttpSupplyPort::new(
            stand.base.clone(),
            stand.slug.clone(),
            stand.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(hold_context(context)),
    )
}

#[component]
pub fn QualityStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let _seen_route = route_tick;
    let stand = crate::select::stand("QUALITY");
    let fallback = crate::select::context("QUALITY");
    let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);
    let selector = crate::select::company_selector();
    let foreign = foreign_company(
        held_context.as_ref(),
        fallback.as_ref(),
        selector.as_deref(),
    );
    let context = match crate::select::resolve_context(held_context, fallback, denied || foreign) {
        Ok(context) => context,
        Err(()) => {
            return rsx! {
                div { class: "q-root",
                    section { class: "q-card", aria_label: "Quality sign in required",
                        h2 { class: "q-title", "Sign in required" }
                        p { class: "q-muted", "The signed-in workspace and the configured workspace disagree. Sign in again and choose one company workspace to open Quality." }
                    }
                }
            };
        }
    };
    let Gate::Open(context) = gate(context) else {
        return rsx! {
            div { class: "q-root",
                section { class: "q-card", aria_label: "Quality sign in required",
                    h2 { class: "q-title", "Sign in required" }
                    p { class: "q-muted", "Sign in and choose a company workspace to open Quality." }
                }
            }
        };
    };
    let origin = origin(&stand.base);
    let raw = raw_route();
    let mount = mount_key(
        &stand.base,
        &stand.slug,
        origin.as_deref(),
        &context,
        held_user.as_deref(),
        route_path(&raw),
    );
    let entry = entry_for(&stand.slug, &raw);
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "q-root",
                section { class: "q-card", role: "alert", aria_label: "Quality holds",
                    h2 { class: "q-title", "Not found" }
                    p { class: "q-muted", "This page is not available." }
                }
            }
        };
    }
    if let Entry::Hold(id) = entry {
        let port = hold_port(&stand, context.clone());
        return rsx! {
            div { key: "{mount}",
                { QualityHoldRecord(port, stand.slug.clone(), id) }
            }
        };
    }
    rsx! {
        div { key: "{mount}",
            { QualityRoute(
                erpx_ui::live_transport(),
                stand.base,
                stand.slug,
                origin,
                stand.headers,
                Some(context),
                held_user,
            ) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Gate;

    #[test]
    fn gate_requires_a_live_context_and_open_carries_the_four_stamps() {
        assert_eq!(super::gate(None), Gate::SignInRequired);
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let Gate::Open(open) = super::gate(Some(context)) else {
            panic!("held context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.revision(), 4);
        assert_eq!(open.assignment_version(), 2);
    }

    #[test]
    fn denied_or_contested_context_never_opens_quality() {
        let ctx = |company: &str, assignment: &str, revision: u64, version: u64| {
            erpx_client::Context::new(company, assignment, revision, version, None, None)
                .expect("context")
        };
        let live = ctx("co-acme", "as-7", 4, 2);
        let fallback = ctx("co-acme", "as-7", 4, 2);
        assert_eq!(super::gate(None), Gate::SignInRequired);
        for denied in [
            crate::select::resolve_context(Some(live.clone()), Some(fallback.clone()), true)
                .ok()
                .flatten(),
            crate::select::resolve_context(None, Some(fallback.clone()), true)
                .ok()
                .flatten(),
            crate::select::resolve_context(Some(live.clone()), None, true)
                .ok()
                .flatten(),
            crate::select::resolve_context(None, None, true)
                .ok()
                .flatten(),
        ] {
            assert_eq!(super::gate(denied), Gate::SignInRequired);
        }
        for contested in [
            ctx("co-other", "as-7", 4, 2),
            ctx("co-acme", "as-9", 4, 2),
            ctx("co-acme", "as-7", 5, 2),
            ctx("co-acme", "as-7", 4, 3),
        ] {
            let mismatched =
                crate::select::resolve_context(Some(live.clone()), Some(contested.clone()), false)
                    .ok()
                    .flatten();
            assert_eq!(super::gate(mismatched), Gate::SignInRequired);
            let flipped =
                crate::select::resolve_context(Some(contested.clone()), Some(live.clone()), false)
                    .ok()
                    .flatten();
            assert_eq!(super::gate(flipped), Gate::SignInRequired);
        }
        let agreed =
            crate::select::resolve_context(Some(live.clone()), Some(fallback.clone()), false)
                .ok()
                .flatten();
        assert!(matches!(super::gate(agreed), Gate::Open(_)));
        let fallback_only = crate::select::resolve_context(None, Some(fallback), false)
            .ok()
            .flatten();
        assert!(matches!(super::gate(fallback_only), Gate::Open(_)));
        let live_only = crate::select::resolve_context(Some(live), None, false)
            .ok()
            .flatten();
        assert!(matches!(super::gate(live_only), Gate::Open(_)));
    }

    #[test]
    fn changed_bound_context_and_stamps_fail_closed() {
        let ctx = |branch: &str, department: &str| {
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some(branch.to_owned()),
                Some(department.to_owned()),
            )
            .expect("context")
        };
        let live = ctx("main", "ops");
        let fallback = ctx("main", "ops");
        for denied in [
            crate::select::resolve_context(None, Some(fallback.clone()), true),
            crate::select::resolve_context(
                Some(live.clone()),
                Some(fallback.clone()),
                true,
            ),
            crate::select::resolve_context(
                Some(live.clone()),
                Some(ctx("side", "ops")),
                false,
            ),
            crate::select::resolve_context(
                Some(live.clone()),
                Some(ctx("main", "sales")),
                false,
            ),
        ] {
            assert_eq!(denied, Err(()));
            assert_eq!(super::gate(denied.ok().flatten()), Gate::SignInRequired);
        }
        let agreed =
            crate::select::resolve_context(Some(live), Some(fallback), false)
                .expect("agreed")
                .expect("context");
        let Gate::Open(open) = super::gate(Some(agreed)) else {
            panic!("agreed stamps must open the gate");
        };
        assert_eq!(open.branch(), Some("main"));
        assert_eq!(open.department(), Some("ops"));
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_quality_fetch() {
        let source = include_str!("quality.rs");
        let start = source.find("pub fn QualityStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bootstrap");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let view = mount.find("QualityRoute").expect("view");
        let resolved = mount.find("resolve_context").expect("resolved context");
        let denied_at = mount.find("Err(())").expect("denied return");
        assert!(boot < resolved && resolved < denied_at && denied_at < gate_at);
        assert!(boot < gate_at && gate_at < view);
        assert!(denied_at < view);
        assert_eq!(
            mount.matches("crate::select::use_bound_context(&stand)").count(),
            1
        );
        assert!(!mount.contains("live_context"));
        assert!(!mount.contains("use_signal"));
        assert!(!mount.contains("bootstrap_denied"));
        assert!(mount.contains("resolve_context(held_context, fallback, denied || foreign)"));
        assert!(mount.contains("crate::select::company_selector()"));
        assert!(mount.contains("foreign_company("));
        assert!(mount.contains("Some(context)"));
        assert!(mount.contains("held_user"));
        assert!(mount.contains("Sign in required"));
        assert!(mount.contains("origin(&stand.base)"));
        assert!(!mount.contains("None::<String>"));
    }

    #[test]
    fn stale_foreign_company_identity_never_opens_quality() {
        let ctx = |company: &str| {
            erpx_client::Context::new(company, "as-7", 4, 2, None, None).expect("context")
        };
        let held = ctx("co-acme");
        let foreign = ctx("co-other");
        assert!(!super::foreign_company(Some(&held), None, Some("co-acme")));
        assert!(!super::foreign_company(None, Some(&held), Some("co-acme")));
        assert!(!super::foreign_company(None, None, Some("co-acme")));
        assert!(!super::foreign_company(Some(&foreign), None, None));
        assert!(super::foreign_company(Some(&foreign), None, Some("co-acme")));
        assert!(super::foreign_company(None, Some(&foreign), Some("co-acme")));
        assert!(super::foreign_company(Some(&held), Some(&foreign), Some("co-acme")));
        for (live, fallback) in [
            (Some(foreign.clone()), None),
            (None, Some(foreign.clone())),
            (Some(held.clone()), Some(foreign.clone())),
        ] {
            let denied = super::foreign_company(live.as_ref(), fallback.as_ref(), Some("co-acme"));
            let resolved = crate::select::resolve_context(live, fallback, denied)
                .ok()
                .flatten();
            assert_eq!(super::gate(resolved), Gate::SignInRequired);
        }
        let denied = super::foreign_company(Some(&held), None, Some("co-acme"));
        let resolved = crate::select::resolve_context(Some(held), None, denied)
            .expect("resolved")
            .expect("context");
        assert_eq!(resolved.company(), "co-acme");
        assert!(matches!(super::gate(Some(resolved)), Gate::Open(_)));
    }

    #[test]
    fn origin_derives_scheme_and_authority_from_the_base() {
        assert_eq!(
            super::origin("https://acme.example.test:8443/api/v1").as_deref(),
            Some("https://acme.example.test:8443")
        );
        assert_eq!(
            super::origin("http://127.0.0.1:3100").as_deref(),
            Some("http://127.0.0.1:3100")
        );
        assert_eq!(super::origin(""), None);
        assert_eq!(super::origin("ftp://acme.example.test"), None);
        assert_eq!(super::origin("https://user@acme.example.test"), None);
        let source = include_str!("quality.rs");
        let start = source.find("fn origin(").expect("origin");
        let rest = &source[start..];
        let end = rest.find("fn base_origin(").expect("base origin");
        let body = &rest[..end];
        assert!(body.contains("location().origin()"));
        assert!(body.contains("\"null\""));
    }

    #[test]
    fn second_window_uses_the_shared_route_config_under_its_own_origin() {
        let first_origin = super::origin("https://acme.example.test:8443/api/v1");
        let first = erpx_quality_product_ui::route_config(
            "https://acme.example.test:8443/api/v1",
            "acme",
            first_origin.as_deref(),
        )
        .expect("first window config");
        let second_origin = super::origin("https://northstar.example.test/api/v1");
        let second = erpx_quality_product_ui::route_config(
            "https://northstar.example.test/api/v1",
            "northstar",
            second_origin.as_deref(),
        )
        .expect("second window config");
        assert_eq!(first.holding_slug, "acme");
        assert_eq!(
            first.origin.as_deref(),
            Some("https://acme.example.test:8443")
        );
        assert_eq!(second.holding_slug, "northstar");
        assert_eq!(
            second.origin.as_deref(),
            Some("https://northstar.example.test")
        );
        assert_eq!(
            first.origin.as_deref(),
            Some("https://acme.example.test:8443")
        );
        assert!(erpx_quality_product_ui::route_config(
            "http://northstar.example.test/api/v1",
            "northstar",
            None,
        )
        .is_none());
        assert!(erpx_quality_product_ui::route_config(
            "https://northstar.example.test/api/v1",
            "NORTHSTAR",
            None,
        )
        .is_none());
    }

    #[test]
    fn quality_navigation_remounts_on_route_and_context_change() {
        let ctx = |company: &str, revision: u64, version: u64| {
            erpx_client::Context::new(company, "as-7", revision, version, None, None)
                .expect("context")
        };
        let live = ctx("co-acme", 4, 2);
        let scoped = |branch: Option<&str>, department: Option<&str>| {
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                branch.map(str::to_owned),
                department.map(str::to_owned),
            )
            .expect("context")
        };
        let detail = "/holdings/acme/inventory-quality/quality/hold-1";
        let alert_detail = "/quality/hold-1";
        let list = "/holdings/acme/inventory-quality/quality";
        let base = "https://acme.example.test/api/v1";
        let first = super::mount_key(base, "acme", Some("https://acme.example.test"), &live, Some("u-1"), detail);
        assert_eq!(
            first,
            super::mount_key(base, "acme", Some("https://acme.example.test"), &live, Some("u-1"), detail)
        );
        assert_eq!(
            super::route_path("/holdings/acme/inventory-quality/quality/hold-1?recordSection=overview#top"),
            detail
        );
        assert_eq!(
            super::route_path("/holdings/acme/inventory-quality/quality/hold-1#top"),
            detail
        );
        assert_eq!(super::route_path(detail), detail);
        assert_eq!(super::route_path(""), "");
        assert_eq!(
            first,
            super::mount_key(base, "acme", Some("https://acme.example.test"), &live, Some("u-1"), super::route_path("/holdings/acme/inventory-quality/quality/hold-1?recordSection=overview#top"))
        );
        assert_ne!(
            first,
            super::mount_key(base, "acme", Some("https://acme.example.test"), &live, Some("u-1"), "/holdings/acme/inventory-quality/quality/hold-2")
        );
        assert_ne!(
            first,
            super::mount_key(base, "acme", Some("https://acme.example.test"), &live, Some("u-1"), alert_detail)
        );
        assert_ne!(
            first,
            super::mount_key(base, "acme", Some("https://acme.example.test"), &live, Some("u-1"), list)
        );
        assert_ne!(
            first,
            super::mount_key(base, "acme", Some("https://acme.example.test"), &live, Some("u-1"), "")
        );
        assert_ne!(
            first,
            super::mount_key(base, "acme", Some("https://acme.example.test"), &ctx("co-other", 4, 2), Some("u-1"), detail)
        );
        assert_ne!(
            first,
            super::mount_key(base, "acme", Some("https://acme.example.test"), &ctx("co-acme", 5, 2), Some("u-1"), detail)
        );
        assert_ne!(
            first,
            super::mount_key(base, "acme", Some("https://acme.example.test"), &ctx("co-acme", 4, 3), Some("u-1"), detail)
        );
        assert_ne!(
            first,
            super::mount_key(base, "acme", Some("https://acme.example.test"), &live, Some("u-2"), detail)
        );
        assert_ne!(
            first,
            super::mount_key(base, "northstar", Some("https://acme.example.test"), &live, Some("u-1"), detail)
        );
        let scoped_first = super::mount_key(base, "acme", Some("https://acme.example.test"), &scoped(Some("main"), Some("ops")), Some("u-1"), detail);
        assert_eq!(
            scoped_first,
            super::mount_key(base, "acme", Some("https://acme.example.test"), &scoped(Some("main"), Some("ops")), Some("u-1"), detail)
        );
        assert_ne!(
            scoped_first,
            super::mount_key(base, "acme", Some("https://acme.example.test"), &scoped(Some("side"), Some("ops")), Some("u-1"), detail)
        );
        assert_ne!(
            scoped_first,
            super::mount_key(base, "acme", Some("https://acme.example.test"), &scoped(Some("main"), Some("sales")), Some("u-1"), detail)
        );
        assert_ne!(
            scoped_first,
            super::mount_key(base, "acme", Some("https://acme.example.test"), &scoped(None, Some("ops")), Some("u-1"), detail)
        );
        assert_ne!(
            scoped_first,
            super::mount_key(base, "acme", Some("https://acme.example.test"), &scoped(Some("main"), None), Some("u-1"), detail)
        );
        assert_ne!(
            scoped_first,
            super::mount_key(base, "acme", Some("https://acme.example.test"), &scoped(Some("main"), Some("ops")), Some("u-1"), list)
        );
        let source = include_str!("quality.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert_eq!(production.matches("location()").count(), 2);
        assert!(!production.contains("watch_popstate"));
        let start = production.find("pub fn QualityStandalone").expect("mount");
        let mount = &production[start..];
        let tick = mount.find("crate::select::use_route_tick()").expect("route tick");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let key_at = mount.find("mount_key(").expect("mount key");
        let view = mount.find("QualityRoute").expect("view");
        assert_eq!(mount.matches("crate::select::use_route_tick()").count(), 1);
        assert!(tick < gate_at && gate_at < key_at && key_at < view);
        assert!(mount.contains("let _seen_route = route_tick;"));
        assert!(mount.contains("key: \"{mount}\""));
        assert!(mount.contains("let raw = raw_route();"));
        assert!(mount.contains("route_path(&raw)"));
        assert!(!mount.contains("&raw_route()"));
        assert!(!mount.contains("pathname()"));
        assert!(!mount.contains("search()"));
        assert!(!mount.contains("hash()"));
        let raw_start = production.find("fn raw_route(").expect("raw route");
        let raw_end = production.find("fn mount_key(").expect("mount key fn");
        let raw_body = &production[raw_start..raw_end];
        assert!(raw_body.contains("pathname()"));
        assert!(raw_body.contains("search()"));
        assert!(raw_body.contains("hash()"));
        assert!(raw_body.contains("ERPX_QUALITY_ROUTE"));
    }

    #[test]
    fn standalone_cold_start_preserves_the_record_on_a_quality_deep_link() {
        let hold = super::Entry::Hold("hold-1".to_owned());
        for raw in [
            "/holdings/acme/inventory-quality/quality/hold-1",
            "/holdings/acme/inventory-quality/quality/hold-1/overview",
            "/holdings/acme/inventory-quality/quality/hold-1?recordSection=overview",
            "/holdings/acme/inventory-quality/quality/hold-1?recordSection=overview#top",
            "/holdings/acme/inventory-quality/quality/hold-1/overview?section=overview#top",
            "/holdings/acme/@record/inventory-quality/quality/hold-1",
            "/holdings/acme/@record/inventory-quality/quality/hold-1/overview",
            "/holdings/acme/@record/inventory-quality/quality/hold-1?recordSection=overview",
        ] {
            assert_eq!(super::entry_for("acme", raw), hold, "{raw}");
        }
        for raw in [
            "",
            "/",
            "/product-entry",
            "/holdings/acme/inventory-quality/quality",
            "/holdings/acme/@record/inventory-quality/quality",
            "/holdings/acme/inventory-quality/quality?tab=holds",
            "/holdings/acme/inventory-quality/quality#top",
        ] {
            assert_eq!(super::entry_for("acme", raw), super::Entry::List, "{raw}");
        }
    }

    #[test]
    fn quality_bare_roots_open_list_and_unknown_paths_fail_closed() {
        for raw in [
            "",
            "/",
            "/dom",
            "/dom/",
            "/blitz",
            "/blitz/",
            "/product-entry",
            "/dom/product-entry",
            "/blitz/product-entry",
            "/dom?product=quality",
            "/blitz/product-entry?product=quality",
        ] {
            assert_eq!(super::entry_for("acme", raw), super::Entry::List, "{raw}");
        }
        for raw in [
            "/nowhere?product=quality",
            "/product-entry/child?product=quality",
            "/dom/product-entry/child?product=quality",
            "/quality?product=quality",
        ] {
            assert_eq!(
                super::entry_for("acme", raw),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn standalone_cold_start_fails_closed_instead_of_falling_back_to_the_list() {
        for raw in [
            "/holdings/other/inventory-quality/quality/hold-1",
            "/holdings/other/inventory-quality/quality",
            "/holdings/ACME/inventory-quality/quality/hold-1",
            "/holdings//inventory-quality/quality/hold-1",
            "/holdings/acme/inventory-quality/quality/",
            "/holdings/acme/@record/inventory-quality/quality/",
            "/holdings/acme/inventory-quality/quality/hold-1/",
            "/holdings/acme/inventory-quality/quality/hold-1/bogus",
            "/holdings/acme/inventory-quality/quality/hold-1/overview/extra",
            "/holdings/acme/inventory-quality/quality/hold-1/Overview",
            "/holdings/acme/inventory-quality/quality/hold-1/%6fverview",
            "/holdings/acme/inventory-quality/quality/hold 1",
            "/holdings/acme/inventory-quality/quality/hold%31",
            "/holdings/acme/inventory-quality/quality/..",
            "/holdings/acme/inventory-quality/quality/hold-1?recordSection=history",
            "/holdings/acme/inventory-quality/quality/hold-1?recordSection=bogus",
            "/holdings/acme/inventory-quality/quality/hold-1?RecordSection=overview",
            "/holdings/acme/inventory-quality/quality/hold-1?section=history",
            "/holdings/acme/inventory-quality/quality/hold-1?recordSection=overview&section=overview",
            "/holdings/acme/inventory-quality/quality/hold-1?recordSection=overview&recordSection=overview",
            "/holdings/acme/inventory-quality/quality/hold-1?tab=lines;section=history",
            "/holdings/acme/inventory-quality/quality?recordSection=history",
            "/holdings/acme/@record/@record/inventory-quality/quality/hold-1",
            "/holdings/acme/inventory-quality/counts/count-1",
            "/quality/hold-1",
            "holdings/acme/inventory-quality/quality/hold-1",
        ] {
            assert_eq!(
                super::entry_for("acme", raw),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("", "/holdings//inventory-quality/quality/hold-1"),
            super::Entry::Unavailable
        );
        assert_eq!(
            super::entry_for("", "/holdings/acme/inventory-quality/quality/hold-1"),
            super::Entry::Unavailable
        );
    }

    #[test]
    fn standalone_entry_gate_runs_after_sign_in_and_before_any_quality_fetch() {
        let source = include_str!("quality.rs");
        let start = source.find("pub fn QualityStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let entry_at = mount.find("entry_for(&stand.slug, &raw)").expect("entry");
        let denied_at = mount.find("Not found").expect("unavailable copy");
        let hold_at = mount.find("QualityHoldRecord").expect("hold view");
        let view = mount.find("QualityRoute").expect("view");
        assert!(gate_at < entry_at && entry_at < denied_at && denied_at < view);
        assert!(entry_at < hold_at && hold_at < view);
        assert_eq!(mount.matches("QualityRoute").count(), 1);
        assert_eq!(mount.matches("QualityHoldRecord").count(), 1);
        assert!(mount.contains("if entry == Entry::Unavailable"));
        assert!(mount.contains("if let Entry::Hold(id) = entry"));
        assert!(mount.contains("hold_port(&stand, context.clone())"));
    }

    #[test]
    fn hold_context_stamps_supply_without_losing_the_tenant_stamps() {
        let context = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let stamped = super::hold_context(context);
        assert_eq!(stamped.company(), "co-acme");
        assert_eq!(stamped.assignment(), "as-7");
        assert_eq!(stamped.revision(), 4);
        assert_eq!(stamped.assignment_version(), 2);
        assert_eq!(stamped.branch(), Some("main"));
        assert_eq!(stamped.department(), Some("ops"));
        assert_eq!(stamped.module(), Some("supply"));
        assert_eq!(stamped.destination(), Some("supply"));
        let source = include_str!("quality.rs");
        let start = source.find("fn hold_port(").expect("hold port");
        let rest = &source[start..];
        let end = rest.find("#[component]").expect("mount");
        let body = &rest[..end];
        assert!(body.contains("HttpSupplyPort::new"));
        assert!(body.contains("stand.base.clone()"));
        assert!(body.contains("stand.slug.clone()"));
        assert!(body.contains("stand.headers.clone()"));
        assert!(body.contains("erpx_ui::live_transport()"));
        assert!(body.contains(".with_context(hold_context(context))"));
    }
}
