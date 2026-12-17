use std::sync::Arc;

use dioxus::prelude::*;
use erpx_customer_product_ui::{CustomerHome, CustomerPort, HttpCustomerPort};

#[component]
pub fn CustomerStandalone() -> Element {
    let stand = crate::select::stand("CUSTOMER");
    let mut http = HttpCustomerPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("CUSTOMER") {
        http = http.with_context(context);
    }
    let port: Arc<dyn CustomerPort> = Arc::new(http);
    rsx! {
        { CustomerHome(port, stand.slug) }
    }
}
