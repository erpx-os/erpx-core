use std::sync::Arc;

use dioxus::prelude::*;
use erpx_pms_product_ui::{HttpPmsPort, PmsHome, PmsPort};

#[component]
pub fn PmsStandalone() -> Element {
    let stand = crate::select::stand("PMS");
    let mut http = HttpPmsPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("PMS") {
        http = http.with_context(context);
    }
    let port: Arc<dyn PmsPort> = Arc::new(http);
    rsx! {
        { PmsHome(port, stand.slug) }
    }
}
