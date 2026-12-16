use std::sync::Arc;

use dioxus::prelude::*;
use erpx_assets_product_ui::{AssetsHome, AssetsPort, HttpAssetsPort};

#[cfg(not(target_arch = "wasm32"))]
fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

#[cfg(target_arch = "wasm32")]
fn setting(_name: &str) -> Option<String> {
    None
}

pub fn selected() -> bool {
    setting("ERPX_STANDALONE_PRODUCT").as_deref() == Some("assets")
}

fn value(name: &str, fallback: &str) -> String {
    setting(name).unwrap_or_else(|| fallback.to_owned())
}

fn host_for(slug: &str) -> String {
    setting("ERPX_ASSETS_HOST").unwrap_or_else(|| match slug {
        "acme" => "acme.erpx.localhost:3443".to_owned(),
        other => format!("{other}.erpx.localhost:3443"),
    })
}

fn context() -> Option<erpx_client::Context> {
    let revision: u64 = setting("ERPX_ASSETS_REVISION")
        .and_then(|text| text.parse().ok())
        .unwrap_or(0);
    let version: u64 = setting("ERPX_ASSETS_ASSIGNMENT_VERSION")
        .and_then(|text| text.parse().ok())
        .unwrap_or(1);
    erpx_client::Context::new(
        value("ERPX_ASSETS_COMPANY", "acme-co"),
        value("ERPX_ASSETS_USER", "local-dev"),
        revision,
        version,
        setting("ERPX_ASSETS_BRANCH"),
        setting("ERPX_ASSETS_DEPARTMENT"),
    )
}

#[component]
pub fn AssetsStandalone() -> Element {
    let slug = value("ERPX_ASSETS_SLUG", "acme");
    let base = setting("ERPX_ASSETS_BASE_URL")
        .or_else(|| setting("ERPX_INBOX_BASE_URL"))
        .unwrap_or_else(|| "http://127.0.0.1:3100".to_owned());
    let mut headers = Vec::new();
    if let Some(cookie) = setting("ERPX_INBOX_COOKIE") {
        headers.push(("cookie".to_owned(), cookie));
    }
    headers.push(("host".to_owned(), host_for(&slug)));
    let mut http = HttpAssetsPort::new(base, slug.clone(), headers, erpx_ui::live_transport());
    if let Some(context) = context() {
        http = http.with_context(context);
    }
    let port: Arc<dyn AssetsPort> = Arc::new(http);
    rsx! {
        { AssetsHome(port, slug) }
    }
}
