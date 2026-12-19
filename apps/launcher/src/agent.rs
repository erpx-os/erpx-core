use std::sync::Arc;

use dioxus::prelude::*;
use erpx_agent_product_ui::{HttpMenuEditorPort, MenuEditor, MenuEditorPort};

#[derive(Clone)]
struct Port(Arc<dyn MenuEditorPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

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
) -> Option<erpx_client::Context> {
    let mut inbox = erpx_client::HttpInbox::new(
        base.to_owned(),
        slug.to_owned(),
        headers.to_vec(),
        erpx_ui::live_transport(),
    )
    .with_requested_company(company_selector());
    let _ = inbox.bootstrap();
    inbox.context().cloned().or(fallback)
}

fn with_selector_header(
    mut headers: Vec<(String, String)>,
    held: Option<&erpx_client::Context>,
    stored: Option<String>,
) -> Vec<(String, String)> {
    let company = held
        .map(|context| context.company().to_owned())
        .or_else(|| stored.filter(|value| crate::select::valid_company_selector(value)));
    if let Some(company) = company {
        if !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("x-erpx-requested-company"))
        {
            headers.push(("x-erpx-requested-company".to_owned(), company));
        }
    }
    headers
}

#[component]
fn EditorView(port: Port, slug: String) -> Element {
    MenuEditor(port.0, slug)
}

#[component]
pub fn AgentStandalone() -> Element {
    let stand = crate::select::stand("AGENT");
    let fallback = crate::select::context("AGENT");
    let held = use_signal(|| live_context(&stand.base, &stand.slug, &stand.headers, fallback));
    let Gate::Open(context) = gate(held.read().clone()) else {
        return rsx! {
            div { class: "me-root",
                section { class: "me-card", aria_label: "Agent sign in required",
                    h2 { "Sign in required" }
                    p { class: "me-muted", "Sign in and choose a company workspace to open Agent." }
                }
            }
        };
    };
    let headers = with_selector_header(stand.headers, Some(&context), company_selector());
    let port: Arc<dyn MenuEditorPort> = Arc::new(HttpMenuEditorPort::new(
        stand.base,
        stand.slug.clone(),
        headers,
        erpx_ui::live_transport(),
    ));
    let slug = stand.slug;
    rsx! {
        EditorView { port: Port(port), slug: slug }
    }
}

#[cfg(test)]
mod tests {
    use super::{Gate, gate, with_selector_header};

    #[test]
    fn gate_requires_a_live_context_and_open_carries_the_four_stamps() {
        assert_eq!(gate(None), Gate::SignInRequired);
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let Gate::Open(open) = gate(Some(context)) else {
            panic!("held context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.revision(), 4);
        assert_eq!(open.assignment_version(), 2);
    }

    #[test]
    fn selector_header_prefers_the_held_company_and_falls_back_to_the_stored_selector() {
        let held =
            erpx_client::Context::new("co-beacon", "as-7", 4, 2, None, None).expect("context");
        assert_eq!(
            with_selector_header(Vec::new(), Some(&held), Some("co-acme".to_owned())),
            vec![("x-erpx-requested-company".to_owned(), "co-beacon".to_owned())]
        );
        assert_eq!(
            with_selector_header(Vec::new(), None, Some("co-beacon".to_owned())),
            vec![("x-erpx-requested-company".to_owned(), "co-beacon".to_owned())]
        );
        assert_eq!(with_selector_header(Vec::new(), None, None), Vec::new());
        assert_eq!(
            with_selector_header(Vec::new(), None, Some("bad\nco".to_owned())),
            Vec::new()
        );
    }

    #[test]
    fn selector_header_never_duplicates_an_existing_requested_company() {
        let held =
            erpx_client::Context::new("co-beacon", "as-7", 4, 2, None, None).expect("context");
        let existing = vec![("X-ERPX-Requested-Company".to_owned(), "co-acme".to_owned())];
        assert_eq!(with_selector_header(existing.clone(), Some(&held), None), existing);
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_agent_fetch() {
        let source = include_str!("agent.rs");
        let start = source.find("pub fn AgentStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount.find("live_context").expect("bootstrap");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpMenuEditorPort::new").expect("port");
        let view = mount.find("EditorView").expect("view");
        assert!(boot < gate_at && gate_at < port && port < view);
        assert!(mount
            .contains("with_selector_header(stand.headers, Some(&context), company_selector())"));
        assert!(mount.contains("Sign in required"));
    }
}
