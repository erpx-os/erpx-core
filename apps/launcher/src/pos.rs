use std::sync::Arc;

use dioxus::prelude::*;
use erpx_pos_product_ui::{HttpPosPort, PosHome, PosPort};

#[component]
pub fn PosStandalone() -> Element {
    let stand = crate::select::stand("POS");
    let mut http = HttpPosPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    let context = crate::select::context("POS").map(|context| {
        let context = context.with_module("pos").with_destination("pos");
        match crate::select::setting("ERPX_INBOX_COOKIE") {
            Some(cookie) => context.with_proof(cookie),
            None => context,
        }
    });
    if let Some(context) = context {
        http = http.with_context(context);
    }
    let port: Arc<dyn PosPort> = Arc::new(http);
    rsx! {
        { PosHome(port, stand.slug) }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn standalone_context_carries_pos_stamp() {
        let context = crate::select::context("POS").expect("context");
        assert_eq!(context.module(), Some("pos"));
        assert_eq!(context.destination(), Some("pos"));
    }
}
