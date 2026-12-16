use std::sync::Arc;

use dioxus::prelude::*;
use erpx_manufacturing_product_ui::{HttpManufacturingPort, ManufacturingHome, ManufacturingPort};

#[cfg(not(target_arch = "wasm32"))]
fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

#[cfg(target_arch = "wasm32")]
fn setting(_name: &str) -> Option<String> {
    None
}

pub fn selected() -> bool {
    setting("ERPX_STANDALONE_PRODUCT").as_deref() == Some("manufacturing")
}

fn value(name: &str, fallback: &str) -> String {
    setting(name).unwrap_or_else(|| fallback.to_owned())
}

fn host_for(slug: &str) -> String {
    setting("ERPX_MANUFACTURING_HOST").unwrap_or_else(|| match slug {
        "acme" => "acme.erpx.localhost:3443".to_owned(),
        other => format!("{other}.erpx.localhost:3443"),
    })
}

fn context() -> Option<erpx_client::Context> {
    let revision: u64 = setting("ERPX_MANUFACTURING_REVISION")
        .and_then(|text| text.parse().ok())
        .unwrap_or(0);
    let version: u64 = setting("ERPX_MANUFACTURING_ASSIGNMENT_VERSION")
        .and_then(|text| text.parse().ok())
        .unwrap_or(1);
    erpx_client::Context::new(
        value("ERPX_MANUFACTURING_COMPANY", "acme-co"),
        value("ERPX_MANUFACTURING_USER", "local-dev"),
        revision,
        version,
        setting("ERPX_MANUFACTURING_BRANCH"),
        setting("ERPX_MANUFACTURING_DEPARTMENT"),
    )
}

#[component]
pub fn ManufacturingStandalone() -> Element {
    let slug = value("ERPX_MANUFACTURING_SLUG", "acme");
    let base = setting("ERPX_MANUFACTURING_BASE_URL")
        .or_else(|| setting("ERPX_INBOX_BASE_URL"))
        .unwrap_or_else(|| "http://127.0.0.1:3100".to_owned());
    let mut headers = Vec::new();
    if let Some(cookie) = setting("ERPX_INBOX_COOKIE") {
        headers.push(("cookie".to_owned(), cookie));
    }
    headers.push(("host".to_owned(), host_for(&slug)));
    let mut http = HttpManufacturingPort::new(base, slug.clone(), headers, erpx_ui::live_transport());
    if let Some(context) = context() {
        http = http.with_context(context);
    }
    let port: Arc<dyn ManufacturingPort> = Arc::new(http);
    rsx! {
        { ManufacturingHome(port, slug) }
    }
}
