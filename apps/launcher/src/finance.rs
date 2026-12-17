use std::sync::Arc;

use dioxus::prelude::*;
use erpx_finance_product_ui::{FinanceHome, FinancePort, HttpFinancePort};

#[component]
pub fn FinanceStandalone() -> Element {
    let stand = crate::select::stand("FINANCE");
    let mut http = HttpFinancePort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("FINANCE") {
        http = http.with_context(context);
    }
    let port: Arc<dyn FinancePort> = Arc::new(http);
    rsx! {
        { FinanceHome(port, stand.slug) }
    }
}
