use std::sync::Arc;

use dioxus::prelude::*;
use erpx_it_product_ui::{HttpItPort, ItHome, ItPort};

#[component]
pub fn ItStandalone() -> Element {
    let stand = crate::select::stand("IT");
    let mut http = HttpItPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("IT") {
        http = http.with_context(context);
    }
    let port: Arc<dyn ItPort> = Arc::new(http);
    rsx! {
        { ItHome(port, stand.slug) }
    }
}
