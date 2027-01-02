use crate::evidence::InvocationEvidencePanel;
use crate::generate::GeneratePanel;
use crate::impact::PermissionImpactPanel;
use crate::port::MenuEditorPort;
use crate::review::PendingReviewPanel;
use crate::submissions::SubmissionsPanel;
use dioxus::prelude::*;
use std::sync::Arc;

const CSS: &str = ".me-root{font-family:system-ui,sans-serif;max-width:56rem;margin:0 auto;padding:1rem;display:grid;gap:1rem}.me-card{border:1px solid #d4d4d8;border-radius:.5rem;padding:1rem;display:grid;gap:.75rem}.me-field{display:grid;gap:.25rem}.me-label{font-weight:600}.me-input{padding:.4rem;border:1px solid #a1a1aa;border-radius:.375rem}.me-area{min-height:7rem}.me-btn{padding:.5rem 1rem;border-radius:.375rem;border:1px solid #18181b;background:#18181b;color:#fff;cursor:pointer}.me-btn-ghost{background:#fff;color:#18181b}.me-btn[disabled]{opacity:.5;cursor:default}.me-error{color:#b91c1c}.me-muted{color:#52525b}.me-row{display:flex;justify-content:space-between;gap:1rem;flex-wrap:wrap;border-top:1px solid #e4e4e7;padding:.5rem 0}.me-row>span{min-width:0;overflow-wrap:anywhere}.me-actions{display:flex;gap:.5rem;flex-wrap:wrap}h1{font-size:1.4rem}h2{font-size:1.1rem;margin:0}.me-drawer{position:fixed;top:0;right:0;height:100dvh;width:min(28rem,100vw);background:#fff;border-left:1px solid #d4d4d8;overflow-y:auto;padding:1rem;z-index:20;display:grid;gap:.75rem;align-content:start;box-shadow:-.5rem 0 1.5rem rgba(0,0,0,.18)}";

#[derive(Clone)]
pub(crate) struct PortRef(pub(crate) Arc<dyn MenuEditorPort>);

impl PartialEq for PortRef {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn GenerateView(port: PortRef) -> Element {
    GeneratePanel(port.0)
}

#[component]
fn ReviewView(port: PortRef) -> Element {
    PendingReviewPanel(port.0)
}

#[component]
fn ImpactView(port: PortRef) -> Element {
    PermissionImpactPanel(port.0)
}

#[component]
fn SubmissionsView(port: PortRef) -> Element {
    SubmissionsPanel(port.0)
}

#[component]
fn EvidenceView(port: PortRef) -> Element {
    InvocationEvidencePanel(port.0)
}

#[allow(non_snake_case)]
pub fn MenuEditor(port: Arc<dyn MenuEditorPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "me-root", style { "{CSS}" }
            div {
                p { class: "me-muted", "Supplementary menus · {holding_slug}" }
                h1 { "Supplementary menu editor" }
            }
            GenerateView { port: PortRef(port.clone()) }
            ReviewView { port: PortRef(port.clone()) }
            ImpactView { port: PortRef(port.clone()) }
            SubmissionsView { port: PortRef(port.clone()) }
            EvidenceView { port: PortRef(port) }
        }
    }
}
