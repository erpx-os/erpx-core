use std::sync::Arc;

use dioxus::prelude::*;
use erpx_manufacturing_product_ui::{HttpManufacturingPort, ManufacturingHome, ManufacturingPort};

#[component]
pub fn ManufacturingStandalone() -> Element {
    let stand = crate::select::stand("MANUFACTURING");
    let mut http = HttpManufacturingPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("MANUFACTURING") {
        http = http.with_context(context);
    }
    let port: Arc<dyn ManufacturingPort> = Arc::new(http);
    rsx! {
        { ManufacturingHome(port, stand.slug) }
    }
}
