use std::sync::Arc;

use dioxus::prelude::*;
use erpx_apps_product_ui::{AppsHome, AppsPort, HttpAppsPort};

#[component]
pub fn AppsStandalone() -> Element {
    let stand = crate::select::stand("APPS");
    let mut http = HttpAppsPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("APPS") {
        http = http.with_context(context);
    }
    let port: Arc<dyn AppsPort> = Arc::new(http);
    rsx! {
        { AppsHome(port, stand.slug) }
    }
}
