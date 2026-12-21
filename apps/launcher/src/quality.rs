use dioxus::prelude::*;
use erpx_quality_product_ui::QualityRoute;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Gate {
    Open(erpx_client::Context),
    SignInRequired,
}

fn gate(context: Option<erpx_client::Context>) -> Gate {
    match context {
        Some(context) => Gate::Open(context),
        None => Gate::SignInRequired,
    }
}

#[cfg(target_arch = "wasm32")]
fn company_selector() -> Option<String> {
    crate::select::stored_company_selector()
}

#[cfg(not(target_arch = "wasm32"))]
fn company_selector() -> Option<String> {
    None
}

fn live_context(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    fallback: Option<erpx_client::Context>,
) -> (Option<erpx_client::Context>, Option<String>) {
    let mut inbox = erpx_client::HttpInbox::new(
        base.to_owned(),
        slug.to_owned(),
        headers.to_vec(),
        erpx_ui::live_transport(),
    )
    .with_requested_company(company_selector());
    let _ = inbox.bootstrap();
    let user_id = inbox
        .work_context()
        .and_then(|work| work.user_id().map(str::to_owned));
    (inbox.context().cloned().or(fallback), user_id)
}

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
    let held = use_signal(|| live_context(&stand.base, &stand.slug, &stand.headers, fallback));
    let (held_context, held_user) = held.read().clone();
    let Gate::Open(context) = gate(held_context) else {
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
    fn standalone_mount_bootstraps_and_gates_before_any_quality_fetch() {
        let source = include_str!("quality.rs");
        let start = source.find("pub fn QualityStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount.find("live_context").expect("bootstrap");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let view = mount.find("QualityRoute").expect("view");
        assert!(boot < gate_at && gate_at < view);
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
}
