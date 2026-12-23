use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations, Properties};
use dioxus::prelude::*;
use erpx_client::{Transport, TransportResponse};
use erpx_supply_product_ui::port::{HttpSupplyPort, SupplyPort};
use erpx_supply_product_ui::screens::{
    PurchaseOrderRecord, RfqRecordSection, StockRegisterList, SupplyHome, WarehouseList,
};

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

#[derive(Clone, PartialEq, Props)]
struct RecordProps {
    port: Port,
    holding_slug: String,
    id: String,
}

#[derive(Clone, PartialEq, Props)]
struct SectionProps {
    port: Port,
    holding_slug: String,
    id: String,
    record_section: String,
}

fn stock_root(props: RootProps) -> Element {
    StockRegisterList(props.port.0, props.holding_slug)
}

fn warehouse_root(props: RootProps) -> Element {
    WarehouseList(props.port.0, props.holding_slug)
}

fn order_root(props: RecordProps) -> Element {
    PurchaseOrderRecord(props.port.0, props.holding_slug, props.id)
}

fn rfq_root(props: SectionProps) -> Element {
    RfqRecordSection(
        props.port.0,
        props.holding_slug,
        props.id,
        props.record_section,
    )
}

fn lane_port() -> Port {
    Port(Arc::new(HttpSupplyPort::new(
        "http://127.0.0.1:9",
        "local",
        Vec::new(),
        Lane249,
    )))
}

struct Lane249;

fn reply(status: u16, body: &str) -> TransportResponse {
    TransportResponse {
        status,
        body: body.to_owned(),
    }
}

fn lane249_reply(url: &str) -> TransportResponse {
    if url.contains("stock-register") {
        return reply(
            401,
            r#"{"error":{"code":"UNAUTHORIZED","message":"Sign in."}}"#,
        );
    }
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

fn render_texts<P>(root: fn(P) -> Element, props: P) -> Vec<String>
where
    P: Clone + PartialEq + Properties + 'static,
{
    let mut dom = VirtualDom::new_with_props(root, props);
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
    texts
}

fn has(texts: &[String], needle: &str) -> bool {
    texts.iter().any(|text| text == needle)
}

#[test]
fn supply_home_mounts_on_lane249_failing_reads_without_panic() {
    let texts = render_texts(
        home_root,
        RootProps {
            port: lane_port(),
            holding_slug: "local".to_owned(),
        },
    );
    assert!(
        texts.iter().any(|text| text.contains("Supply home")),
        "home did not mount: {texts:?}"
    );
}

#[test]
fn stock_list_mounts_on_lane249_unauthorized_read() {
    let texts = render_texts(
        stock_root,
        RootProps {
            port: lane_port(),
            holding_slug: "local".to_owned(),
        },
    );
    assert!(has(&texts, "Stock register"), "{texts:?}");
    assert!(has(&texts, "Sign-in required"), "{texts:?}");
    assert!(!has(&texts, "No stock register entries"), "{texts:?}");
}

#[test]
fn warehouse_list_mounts_on_lane249_setup_read() {
    let texts = render_texts(
        warehouse_root,
        RootProps {
            port: lane_port(),
            holding_slug: "local".to_owned(),
        },
    );
    assert!(has(&texts, "Warehouses"), "{texts:?}");
    assert!(
        has(
            &texts,
            "Configure the company posting accounts before processing orders."
        ),
        "{texts:?}"
    );
    assert!(!has(&texts, "No warehouses yet"), "{texts:?}");
}

#[test]
fn order_record_mounts_on_lane249_setup_read() {
    let texts = render_texts(
        order_root,
        RecordProps {
            port: lane_port(),
            holding_slug: "local".to_owned(),
            id: "ord-a".to_owned(),
        },
    );
    assert!(has(&texts, "Purchase order"), "{texts:?}");
    assert!(
        has(
            &texts,
            "Configure the company posting accounts before processing orders."
        ),
        "{texts:?}"
    );
    assert!(!has(&texts, "Purchase order not found"), "{texts:?}");
}

#[test]
fn order_record_rejects_malformed_id_without_read() {
    let texts = render_texts(
        order_root,
        RecordProps {
            port: lane_port(),
            holding_slug: "local".to_owned(),
            id: "bad id".to_owned(),
        },
    );
    assert!(has(&texts, "Purchase order"), "{texts:?}");
    assert!(has(&texts, "Use a current purchase order."), "{texts:?}");
    assert!(!has(&texts, "Purchase order not found"), "{texts:?}");
}

#[test]
fn rfq_record_mounts_on_lane249_unauthorized_read() {
    let texts = render_texts(
        rfq_root,
        SectionProps {
            port: lane_port(),
            holding_slug: "local".to_owned(),
            id: "rfq-a".to_owned(),
            record_section: "overview".to_owned(),
        },
    );
    assert!(has(&texts, "Request for quotation"), "{texts:?}");
    assert!(has(&texts, "Sign-in required"), "{texts:?}");
    assert!(!has(&texts, "Request not found"), "{texts:?}");
}

#[test]
fn rfq_record_rejects_unknown_section_without_read() {
    let texts = render_texts(
        rfq_root,
        SectionProps {
            port: lane_port(),
            holding_slug: "local".to_owned(),
            id: "rfq-a".to_owned(),
            record_section: "history".to_owned(),
        },
    );
    assert!(
        has(&texts, "Request for quotation section not found"),
        "{texts:?}"
    );
}
