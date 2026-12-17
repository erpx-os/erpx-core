use std::sync::Arc;

use dioxus::prelude::*;
use erpx_service_product_ui::{ExceptionList, HttpServicePort, JobList, ServiceHome, ServicePort};

#[component]
pub fn ServiceStandalone() -> Element {
    let stand = crate::select::stand("SERVICE");
    let mut http = HttpServicePort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("SERVICE") {
        http = http.with_context(context);
    }
    let port: Arc<dyn ServicePort> = Arc::new(http);
    rsx! {
        { ServiceHome(port.clone(), stand.slug.clone()) }
        { JobList(port.clone(), stand.slug.clone()) }
        { ExceptionList(port, stand.slug) }
    }
}
