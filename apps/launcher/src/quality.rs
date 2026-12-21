use crate::select::{Gate, gate};
use dioxus::prelude::*;
use erpx_quality_product_ui::QualityRoute;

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

#[component]
pub fn QualityStandalone() -> Element {
    let stand = crate::select::stand("QUALITY");
    let fallback = crate::select::context("QUALITY");
    let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);
    let context = match crate::select::resolve_context(held_context, fallback, denied) {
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
    rsx! {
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
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains("Some(context)"));
        assert!(mount.contains("held_user"));
        assert!(mount.contains("Sign in required"));
        assert!(mount.contains("origin(&stand.base)"));
        assert!(!mount.contains("None::<String>"));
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
    fn quality_reads_location_for_origin_only_without_route_tick() {
        let source = include_str!("quality.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("location().origin()"));
        assert_eq!(production.matches("location()").count(), 1);
        assert!(!production.contains("pathname()"));
        assert!(!production.contains("search()"));
        assert!(!production.contains("hash()"));
        assert!(!production.contains("watch_popstate"));
        assert!(!production.contains("use_route_tick"));
    }
}
