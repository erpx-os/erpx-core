use std::sync::Arc;

use dioxus::prelude::*;
use erpx_projects_product_ui::{HttpProjectsPort, ProjectsHome, ProjectsPort};

#[component]
pub fn ProjectsStandalone() -> Element {
    let stand = crate::select::stand("PROJECTS");
    let mut http = HttpProjectsPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("PROJECTS") {
        http = http.with_context(context);
    }
    let port: Arc<dyn ProjectsPort> = Arc::new(http);
    rsx! {
        { ProjectsHome(port, stand.slug) }
    }
}
