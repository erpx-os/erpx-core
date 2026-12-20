use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_client::{Transport, TransportResponse};
use erpx_supply_product_ui::port::{HttpSupplyPort, SupplyPort};
use erpx_supply_product_ui::screens::SupplyHome;

#[derive(Clone)]
struct Port(Arc<dyn SupplyPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq, Props)]
struct RootProps {
    port: Port,
    holding_slug: String,
}

fn home_root(props: RootProps) -> Element {
    SupplyHome(props.port.0, props.holding_slug)
}

struct Lane249;

fn reply(status: u16, body: &str) -> TransportResponse {
    TransportResponse {
        status,
        body: body.to_owned(),
    }
}

fn lane249_reply(url: &str) -> TransportResponse {
    if url.contains("native-transfer-list/read") {
        return reply(
            401,
            r#"{"error":{"code":"INVENTORY_ACTOR_INVALID","message":"Use a validated Inventory actor context."}}"#,
        );
    }
    if url.contains("procurement-rfqs") {
        return reply(
            401,
            r#"{"error":{"code":"PROCUREMENT_RFQ_UNAUTHENTICATED","message":"Sign in with a current work context."}}"#,
        );
    }
    if url.contains("supplier-bills") {
        return reply(
            401,
            r#"{"error":{"code":"SUPPLIER_BILL_WORKSPACE_UNAUTHENTICATED","message":"Sign in with a current work context."}}"#,
        );
    }
    if url.contains("quality/alerts") {
        return reply(200, r#"{"data":{"alerts":[]}}"#);
    }
    if url.contains("/quality") {
        return reply(
            200,
            r#"{"data":{"holds":[],"stock":[],"lots":[],"products":[],"specifications":[],"specMetrics":[],"canHold":false,"canManageSpecs":false}}"#,
        );
    }
    if url.contains("posting-setup") {
        return reply(
            503,
            r#"{"error":{"code":"COMMERCE_SETUP_REQUIRED","message":"Configure the company posting accounts before processing orders."}}"#,
        );
    }
    if url.contains("commerce") {
        return reply(
            503,
            r#"{"error":{"code":"COMMERCE_SETUP_REQUIRED","message":"Configure the company posting accounts before processing orders."}}"#,
        );
    }
    reply(404, "Not Found")
}

impl Transport for Lane249 {
    fn get(&self, url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
        Ok(lane249_reply(url))
    }

    fn post(
        &self,
        url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Ok(lane249_reply(url))
    }

    fn patch(
        &self,
        url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Ok(lane249_reply(url))
    }
}

fn collect(out: &mut Vec<String>, mutations: &Mutations) {
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => {
                out.push(value.clone());
            }
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } => out.push(value.clone()),
            _ => {}
        }
    }
}

#[test]
fn supply_home_mounts_on_lane249_failing_reads_without_panic() {
    let http = HttpSupplyPort::new("http://127.0.0.1:9", "local", Vec::new(), Lane249);
    let props = RootProps {
        port: Port(Arc::new(http)),
        holding_slug: "local".to_owned(),
    };
    let mut dom = VirtualDom::new_with_props(home_root, props);
    let mut texts = Vec::new();
    collect(&mut texts, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect(&mut texts, &mutations);
        if done {
            break;
        }
    }
    assert!(
        texts.iter().any(|text| text.contains("Supply home")),
        "home did not mount: {texts:?}"
    );
}
