use std::sync::Arc;

use dioxus::prelude::*;
use erpx_assets_product_ui::{AssetsHome, AssetsPort, HttpAssetsPort};

#[component]
pub fn AssetsStandalone() -> Element {
    let stand = crate::select::stand("ASSETS");
    let mut http = HttpAssetsPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("ASSETS") {
        http = http.with_context(context);
    }
    let port: Arc<dyn AssetsPort> = Arc::new(http);
    rsx! {
        { AssetsHome(port, stand.slug) }
    }
}
