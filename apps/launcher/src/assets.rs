use std::sync::Arc;

use dioxus::prelude::*;
use erpx_assets_product_ui::{AssetsPort, HttpAssetsPort};

#[component]
pub fn AssetsStandalone() -> Element {
    let stand = crate::select::stand("ASSETS");
    let mut http = HttpAssetsPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    let context = crate::select::context("ASSETS")
        .map(|context| context.with_module("assets").with_destination("assets"));
    if let Some(context) = context {
        http = http.with_context(context);
    }
    let port: Arc<dyn AssetsPort> = Arc::new(http);
    rsx! {
        { erpx_assets_product_ui::AssetsStandalone(port, stand.slug) }
    }
}
