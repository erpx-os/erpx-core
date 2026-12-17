use std::sync::Arc;

use dioxus::prelude::*;
use erpx_supply_product_ui::{HttpSupplyPort, SupplyHome, SupplyPort};

#[component]
pub fn SupplyStandalone() -> Element {
    let stand = crate::select::stand("SUPPLY");
    let mut http = HttpSupplyPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("SUPPLY") {
        http = http.with_context(context);
    }
    let port: Arc<dyn SupplyPort> = Arc::new(http);
    rsx! {
        { SupplyHome(port, stand.slug) }
    }
}
