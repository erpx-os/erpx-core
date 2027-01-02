use std::sync::Arc;

use dioxus::prelude::*;

use erpx_client::Transport;

use crate::entry::not_found_element;
use crate::port::{FormPort, HttpFormPort};
use crate::public_form::PublicForm;
use crate::route::{route_config, route_config_from_query};

pub struct PublicFormRouteProps {
    pub host_key: Option<String>,
    pub base_url: String,
    pub holding_slug: String,
    pub form_id: String,
    pub origin: Option<String>,
    pub utm_source: Option<String>,
    pub campaign_id: Option<String>,
}

#[allow(non_snake_case)]
pub fn PublicFormRoute<T: Transport + Send + Sync + 'static>(
    transport: T,
    props: PublicFormRouteProps,
) -> Element {
    let PublicFormRouteProps {
        host_key,
        base_url,
        holding_slug,
        form_id,
        origin,
        utm_source,
        campaign_id,
    } = props;
    let mut memo = use_signal(|| None::<Arc<dyn FormPort>>);
    match route_config(
        &base_url,
        host_key.as_deref(),
        &holding_slug,
        &form_id,
        origin.as_deref(),
        utm_source.as_deref(),
        campaign_id.as_deref(),
    ) {
        Some(config) => {
            if memo.peek().is_none() {
                let made: Arc<dyn FormPort> = Arc::new(HttpFormPort::new(transport));
                memo.set(Some(made));
            }
            let port = memo.peek().clone().unwrap();
            PublicForm(port, config)
        }
        None => not_found_element(),
    }
}

#[allow(non_snake_case)]
pub fn PublicFormRouteFromQuery<T: Transport + Send + Sync + 'static>(
    transport: T,
    host_key: Option<String>,
    base_url: String,
    holding_slug: String,
    form_id: String,
    origin: Option<String>,
    query: Option<String>,
) -> Element {
    let mut memo = use_signal(|| None::<Arc<dyn FormPort>>);
    match route_config_from_query(
        &base_url,
        host_key.as_deref(),
        &holding_slug,
        &form_id,
        origin.as_deref(),
        query.as_deref(),
    ) {
        Some(config) => {
            if memo.peek().is_none() {
                let made: Arc<dyn FormPort> = Arc::new(HttpFormPort::new(transport));
                memo.set(Some(made));
            }
            let port = memo.peek().clone().unwrap();
            PublicForm(port, config)
        }
        None => not_found_element(),
    }
}
