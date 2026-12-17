use std::sync::Arc;

use dioxus::prelude::*;
use erpx_crm_product_ui::{CrmHome, CrmPort, HttpCrmPort};

#[component]
pub fn CrmStandalone() -> Element {
    let stand = crate::select::stand("CRM");
    let mut http = HttpCrmPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("CRM") {
        http = http.with_context(context);
    }
    let port: Arc<dyn CrmPort> = Arc::new(http);
    rsx! {
        { CrmHome(port, stand.slug) }
    }
}
