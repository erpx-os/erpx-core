use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::Transport;
use erpx_forms_product_ui::{
    Config, FormPort, FormsEntry, HttpFormPort, PublicForm, PublicFormRoute,
};

#[derive(Clone)]
pub struct Port(Arc<dyn FormPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub fn port<T: Transport + Send + Sync + 'static>(transport: T) -> Port {
    Port(Arc::new(HttpFormPort::new(transport)))
}

#[component]
pub fn EntryView(host_key: Option<String>) -> Element {
    FormsEntry(host_key)
}

#[component]
pub fn FormView(port: Port, config: Config) -> Element {
    PublicForm(port.0, config)
}

#[allow(non_snake_case)]
pub fn Route<T: Transport + Send + Sync + 'static>(
    transport: T,
    host_key: Option<String>,
    base_url: String,
    holding_slug: String,
    form_id: String,
    origin: Option<String>,
    utm_source: Option<String>,
    campaign_id: Option<String>,
) -> Element {
    PublicFormRoute(
        transport,
        host_key,
        base_url,
        holding_slug,
        form_id,
        origin,
        utm_source,
        campaign_id,
    )
}
