use std::sync::Arc;

use dioxus::prelude::*;
use erpx_learn_product_ui::{HttpLearnPort, LearnHome, LearnPort};

#[component]
pub fn LearnStandalone() -> Element {
    let stand = crate::select::stand("LEARN");
    let mut http = HttpLearnPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("LEARN") {
        http = http.with_context(context);
    }
    let port: Arc<dyn LearnPort> = Arc::new(http);
    rsx! {
        { LearnHome(port, stand.slug) }
    }
}
