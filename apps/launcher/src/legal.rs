use std::sync::Arc;

use dioxus::prelude::*;
use erpx_legal_product_ui::{HttpLegalPort, LegalHome, LegalPort};

#[component]
pub fn LegalStandalone() -> Element {
    let stand = crate::select::stand("LEGAL");
    let mut http = HttpLegalPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("LEGAL") {
        http = http.with_context(context);
    }
    let port: Arc<dyn LegalPort> = Arc::new(http);
    rsx! {
        { LegalHome(port, stand.slug) }
    }
}
