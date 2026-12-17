use std::sync::Arc;

use dioxus::prelude::*;
use erpx_people_product_ui::{HttpPeoplePort, PeopleHome, PeoplePort};

#[component]
pub fn PeopleStandalone() -> Element {
    let stand = crate::select::stand("PEOPLE");
    let mut http = HttpPeoplePort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("PEOPLE") {
        http = http.with_context(context);
    }
    let port: Arc<dyn PeoplePort> = Arc::new(http);
    rsx! {
        { PeopleHome(port, stand.slug) }
    }
}
