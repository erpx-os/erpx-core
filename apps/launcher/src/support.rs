use std::sync::Arc;

use dioxus::prelude::*;
use erpx_support_product_ui::{HttpSupportPort, SupportHome, SupportPort};

#[component]
pub fn SupportStandalone() -> Element {
    let stand = crate::select::stand("SUPPORT");
    let mut http = HttpSupportPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("SUPPORT") {
        http = http.with_context(context);
    }
    let port: Arc<dyn SupportPort> = Arc::new(http);
    rsx! {
        { SupportHome(port, stand.slug) }
    }
}
