use std::sync::Arc;

use dioxus::prelude::*;
use erpx_sales_product_ui::{HttpSalesPort, SalesHome, SalesPort};

#[component]
pub fn SalesStandalone() -> Element {
    let stand = crate::select::stand("SALES");
    let mut http = HttpSalesPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("SALES") {
        http = http.with_context(context);
    }
    let port: Arc<dyn SalesPort> = Arc::new(http);
    rsx! {
        { SalesHome(port, stand.slug) }
    }
}
