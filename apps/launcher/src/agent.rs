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

#[component]
fn EditorView(port: Port, slug: String) -> Element {
    MenuEditor(port.0, slug)
}

#[component]
pub fn AgentStandalone() -> Element {
    let stand = crate::select::stand("AGENT");
    let port: Arc<dyn MenuEditorPort> = Arc::new(HttpMenuEditorPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    ));
    let slug = stand.slug;
    rsx! {
        EditorView { port: Port(port), slug: slug }
    }
}
