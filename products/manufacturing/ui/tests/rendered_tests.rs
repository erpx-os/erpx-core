use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_manufacturing_product_ui::port::{
    Access, FlowAssign, Fut, InitialBranch, InitialDecision, InitialFlow, InitialFlowStep,
    InitialProduct, InitialReadiness, InitialReceipt, InitialRecord, InitialSelection,
    InitialView, InitialWarehouse, ManufacturingError, ManufacturingPort, MasterProduct,
    MasterWarehouse, Order, OrderEvent, OrderEventPage, OrderPage, PostingAccount, PostingChart,
    PostingCommand, PostingConfig, PostingDefaults, PostingInput, PostingView, PrepareInitial,
    Recommendation, RecommendationPage, Scenario, ScenarioPage, Spec, SpecPage,
};
use erpx_manufacturing_product_ui::screens::{
    InitialStockRecord, InitialStockSettings, ManufacturingHome, ManufacturingSettings, OrderList,
    OrderPanel, OrderRecord, PostingSettings, ScenarioList, ScenarioRecord, SpecList, SpecRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn ManufacturingPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq, Props)]
struct RootProps {
    port: Port,
    slug: String,
    id: String,
}

fn home(props: RootProps) -> Element {
    ManufacturingHome(props.port.0, props.slug)
}

fn specs(props: RootProps) -> Element {
    SpecList(props.port.0, props.slug)
}

fn spec(props: RootProps) -> Element {
    SpecRecord(props.port.0, props.slug, props.id)
}

fn scenarios(props: RootProps) -> Element {
    ScenarioList(props.port.0, props.slug)
}

fn scenario(props: RootProps) -> Element {
    ScenarioRecord(props.port.0, props.slug, props.id)
}

fn order(props: RootProps) -> Element {
    OrderRecord(props.port.0, props.slug, props.id)
}

fn orders(props: RootProps) -> Element {
    OrderList(props.port.0, props.slug)
}

fn panel(props: RootProps) -> Element {
    OrderPanel(props.port.0, None, None, true, Access::none())
}

fn panel_record(props: RootProps) -> Element {
    let initial = if props.id.is_empty() {
        None
    } else {
        Some(props.id.clone())
    };
    OrderPanel(props.port.0, initial, None, true, Access::none())
}

fn posting(props: RootProps) -> Element {
    PostingSettings(props.port.0, props.slug)
}

fn settings(props: RootProps) -> Element {
    ManufacturingSettings(props.port.0, props.slug)
}

fn initial_settings(props: RootProps) -> Element {
    InitialStockSettings(props.port.0, props.slug)
}

fn initial_record(props: RootProps) -> Element {
    InitialStockRecord(props.port.0, props.slug, props.id)
}

fn posting_rendered() -> PostingView {
    PostingView {
        company_id: "co1".to_owned(),
        available: true,
        configured: Some(false),
        version: Some(0),
        can_configure: true,
        context_key: Some("a".repeat(64)),
        configuration: None,
        charts: vec![PostingChart {
            id: "chart1".to_owned(),
            name: "Main THB chart".to_owned(),
            base_currency: "THB".to_owned(),
        }],
        accounts: vec![PostingAccount {
            id: "acct1".to_owned(),
            chart_id: "chart1".to_owned(),
            code: "1001".to_owned(),
            name: "Receivable".to_owned(),
            category: "asset".to_owned(),
            currency: "THB".to_owned(),
            control_kind: "receivable".to_owned(),
        }],
        expected_sales_defaults: Some(PostingDefaults {
            id: "defaults1".to_owned(),
            version: 2,
        }),
        requires_approved_defaults: true,
        unsupported_existing_mapping: false,
        unavailable_reason: None,
        access: Access {
            read: true,
            write: true,
            review: false,
            role: Some("finance".to_owned()),
        },
    }
}

fn posting_configured_rendered() -> PostingView {
    let mut page = posting_rendered();
    page.configured = Some(true);
    page.version = Some(1);
    page.can_configure = false;
    page.access.write = false;
    page.configuration = Some(PostingConfig {
        chart_id: "chart1".to_owned(),
        currency: "THB".to_owned(),
        receivable_account_id: "acct1".to_owned(),
        payable_account_id: "acct2".to_owned(),
        revenue_account_id: "acct3".to_owned(),
        inventory_account_id: "acct4".to_owned(),
        clearing_account_id: "acct5".to_owned(),
        cogs_account_id: "acct6".to_owned(),
        input_tax_account_id: "acct7".to_owned(),
        output_tax_account_id: "acct8".to_owned(),
        cash_account_id: "acct9".to_owned(),
    });
    page
}

#[derive(Default)]
struct Rendered {
    texts: Vec<String>,
    tags: Vec<String>,
}

impl Rendered {
    fn has(&self, needle: &str) -> bool {
        self.texts.iter().any(|text| text.contains(needle))
    }

    fn short_texts(&self) -> Vec<&str> {
        self.texts
            .iter()
            .map(String::as_str)
            .filter(|text| text.len() <= 160)
            .collect()
    }
}

fn collect(out: &mut Rendered, mutations: &Mutations) {
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => {
                out.texts.push(value.clone());
            }
            Mutation::CreateElement { tag, .. } => out.tags.push(tag.clone()),
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } => out.texts.push(value.clone()),
            _ => {}
        }
    }
}

fn render<P: Clone + PartialEq + 'static>(root: fn(P) -> Element, props: P) -> Rendered {
    let mut dom = VirtualDom::new_with_props(root, props);
    let mut out = Rendered::default();
    collect(&mut out, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect(&mut out, &mutations);
        if done {
            break;
        }
    }
    out
}

fn assert_has(rendered: &Rendered, needle: &str) {
    assert!(
        rendered.has(needle),
        "missing {needle:?} in texts {:?} tags {:?}",
        rendered.short_texts(),
        rendered.tags
    );
}

fn assert_lacks(rendered: &Rendered, needle: &str) {
    assert!(
        !rendered.has(needle),
        "unexpected {needle:?} in texts {:?} tags {:?}",
        rendered.short_texts(),
        rendered.tags
    );
}

fn props(fake: Fake, id: &str) -> RootProps {
    RootProps {
        port: Port(fake.arc()),
        slug: "acme".to_owned(),
        id: id.to_owned(),
    }
}

struct Fake {
    specs: Vec<Spec>,
    scenarios: Vec<Scenario>,
    recommendations: Vec<Recommendation>,
    orders: Vec<Order>,
    order_events: Vec<OrderEvent>,
    posting: PostingView,
    initial: InitialView,
    flow: InitialFlow,
    access: Access,
    fail: Option<ManufacturingError>,
}

fn initial_rendered() -> InitialView {
    InitialView {
        company_id: "co1".to_owned(),
        available: true,
        currency: Some("THB".to_owned()),
        document_currency: Some("THB".to_owned()),
        context_key: None,
        unavailable_reason: Some("selection-required".to_owned()),
        can_prepare: false,
        can_create_warehouse: true,
        can_create_product: false,
        selection: InitialSelection::default(),
        readiness: InitialReadiness {
            schema_available: true,
            posting_configured: true,
            variance_account_available: false,
            posting_period_available: false,
        },
        warehouses: vec![InitialWarehouse {
            id: "wh1".to_owned(),
            name: "Main warehouse".to_owned(),
            branch_id: "br1".to_owned(),
        }],
        branches: vec![InitialBranch {
            id: "br1".to_owned(),
            name: "Bangkok branch".to_owned(),
        }],
        products: vec![InitialProduct {
            id: "prod1".to_owned(),
            sku: "SKU-1".to_owned(),
            name: "Widget A".to_owned(),
            unit: "each".to_owned(),
            tracking_mode: "none".to_owned(),
        }],
        record: None,
        access: Access {
            read: true,
            write: false,
            review: false,
            role: Some("viewer".to_owned()),
        },
    }
}

fn initial_record_rendered() -> InitialRecord {
    InitialRecord {
        id: "cnt1".to_owned(),
        number: "IC-1".to_owned(),
        status: "submitted".to_owned(),
        version: 2,
        count_date: "2026-09-01".to_owned(),
        reason: "opening physical count".to_owned(),
        warehouse_id: "wh1".to_owned(),
        warehouse_name: "Main warehouse".to_owned(),
        product_id: "prod1".to_owned(),
        sku: "SKU-1".to_owned(),
        product_name: "Widget A".to_owned(),
        unit: "each".to_owned(),
        tracking_mode: "none".to_owned(),
        counted_quantity: "25".to_owned(),
        counted_value: "250.00".to_owned(),
        unit_cost: Some("10.00".to_owned()),
        lots: Vec::new(),
        journal_id: None,
        can_submit: false,
        can_approve: true,
        can_post: false,
        can_reject: true,
        can_cancel: false,
        decisions: vec![InitialDecision {
            action: "submit".to_owned(),
            reason: None,
            actor_name: "Planner One".to_owned(),
            created_at: 100,
        }],
    }
}

fn initial_flow_rendered() -> InitialFlow {
    InitialFlow {
        kind: "stock_count".to_owned(),
        record_id: "cnt1".to_owned(),
        record_version: 2,
        version: 1,
        can_act: true,
        can_manage: true,
        blocker: None,
        steps: vec![InitialFlowStep {
            key: "review".to_owned(),
            action: "Review count".to_owned(),
            primary_name: Some("Reviewer One".to_owned()),
            blocker: None,
        }],
    }
}

impl Fake {
    fn sample() -> Self {
        Self {
            specs: vec![
                Spec {
                    id: "spec1".to_owned(),
                    name: "Widget A".to_owned(),
                    mode: "make".to_owned(),
                    output_product_id: "prod1".to_owned(),
                    batch_quantity_milli: 10_000,
                    expected_yield_bps: 9_500,
                    state: "approved".to_owned(),
                    version: 3,
                    line_count: 2,
                    operation_count: 1,
                },
                Spec {
                    id: "spec2".to_owned(),
                    name: "Widget B".to_owned(),
                    mode: "make".to_owned(),
                    output_product_id: "prod2".to_owned(),
                    batch_quantity_milli: 2_500,
                    expected_yield_bps: 9_000,
                    state: "draft".to_owned(),
                    version: 1,
                    line_count: 1,
                    operation_count: 0,
                },
            ],
            scenarios: vec![Scenario {
                id: "scn1".to_owned(),
                specification_id: "spec1".to_owned(),
                specification_version: 3,
                demand_quantity_milli: 25_000,
                due_date: "2026-09-01".to_owned(),
                capacity_minutes: 480,
                state: "calculated".to_owned(),
                version: 2,
                shortage_count: 1,
            }],
            recommendations: vec![
                Recommendation {
                    id: "rec1".to_owned(),
                    scenario_id: "scn1".to_owned(),
                    scenario_version: 2,
                    recommended_quantity_milli: 25_000,
                    required_minutes: 300,
                    feasible_date: "2026-08-20".to_owned(),
                    state: "proposed".to_owned(),
                    version: 1,
                },
                Recommendation {
                    id: "rec2".to_owned(),
                    scenario_id: "scn-other".to_owned(),
                    scenario_version: 1,
                    recommended_quantity_milli: 5_000,
                    required_minutes: 60,
                    feasible_date: "2026-08-21".to_owned(),
                    state: "proposed".to_owned(),
                    version: 1,
                },
            ],
            orders: vec![
                Order {
                    id: "ord1".to_owned(),
                    specification_id: "spec1".to_owned(),
                    specification_version: 3,
                    specification_name: "Widget A".to_owned(),
                    planned_quantity_milli: 25_000,
                    status: "planned".to_owned(),
                    version: 1,
                    warehouse_id: "wh1".to_owned(),
                    updated_at: 1_700_000_000_000,
                },
                Order {
                    id: "ord2".to_owned(),
                    specification_id: "spec2".to_owned(),
                    specification_version: 1,
                    specification_name: "Widget B".to_owned(),
                    planned_quantity_milli: 5_000,
                    status: "completed".to_owned(),
                    version: 6,
                    warehouse_id: "wh1".to_owned(),
                    updated_at: 1_700_000_100_000,
                },
            ],
            order_events: vec![OrderEvent {
                id: "e1".to_owned(),
                order_id: "ord1".to_owned(),
                version: 1,
                action: "create".to_owned(),
                actor_id: "planner1".to_owned(),
                reason: "approved recommendation".to_owned(),
                status: "planned".to_owned(),
                created_at: 100,
            }],
            posting: posting_rendered(),
            initial: initial_rendered(),
            flow: initial_flow_rendered(),
            access: Access {
                read: true,
                write: true,
                review: true,
                role: Some("planner".to_owned()),
            },
            fail: None,
        }
    }

    fn empty() -> Self {
        let mut fake = Self::sample();
        fake.specs.clear();
        fake.scenarios.clear();
        fake.recommendations.clear();
        fake.orders.clear();
        fake.order_events.clear();
        fake
    }

    fn readonly() -> Self {
        let mut fake = Self::sample();
        fake.access = Access {
            read: true,
            write: false,
            review: false,
            role: Some("viewer".to_owned()),
        };
        fake
    }

    fn writer() -> Self {
        let mut fake = Self::sample();
        fake.access = Access {
            read: true,
            write: true,
            review: false,
            role: Some("planner".to_owned()),
        };
        fake
    }

    fn failing(error: ManufacturingError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }

    fn arc(self) -> Arc<dyn ManufacturingPort> {
        Arc::new(self)
    }

    fn ready<'a, T: Send + 'a>(&'a self, value: T) -> Fut<'a, T> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(value),
            }
        })
    }
}

impl ManufacturingPort for Fake {
    fn access<'a>(&'a self) -> Fut<'a, Access> {
        let access = self.access.clone();
        Box::pin(async move { Ok(access) })
    }

    fn list_specs<'a>(&'a self) -> Fut<'a, SpecPage> {
        self.ready(SpecPage {
            items: self.specs.clone(),
            access: self.access.clone(),
        })
    }

    fn get_spec<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Spec>> {
        let found = self.specs.iter().find(|spec| spec.id == id).cloned();
        self.ready(found)
    }

    fn list_scenarios<'a>(&'a self) -> Fut<'a, ScenarioPage> {
        self.ready(ScenarioPage {
            items: self.scenarios.clone(),
            access: self.access.clone(),
        })
    }

    fn get_scenario<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Scenario>> {
        let found = self
            .scenarios
            .iter()
            .find(|scenario| scenario.id == id)
            .cloned();
        self.ready(found)
    }

    fn list_recommendations<'a>(&'a self) -> Fut<'a, RecommendationPage> {
        self.ready(RecommendationPage {
            items: self.recommendations.clone(),
            access: self.access.clone(),
        })
    }

    fn list_scenario_recommendations<'a>(
        &'a self,
        scenario_id: &'a str,
    ) -> Fut<'a, RecommendationPage> {
        let items: Vec<Recommendation> = self
            .recommendations
            .iter()
            .filter(|rec| rec.scenario_id == scenario_id)
            .cloned()
            .collect();
        self.ready(RecommendationPage {
            items,
            access: self.access.clone(),
        })
    }

    fn get_recommendation<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Recommendation>> {
        let found = self
            .recommendations
            .iter()
            .find(|rec| rec.id == id)
            .cloned();
        self.ready(found)
    }

    fn list_order_events<'a>(&'a self, order_id: &'a str) -> Fut<'a, OrderEventPage> {
        let items: Vec<OrderEvent> = self
            .order_events
            .iter()
            .filter(|event| event.order_id == order_id)
            .cloned()
            .collect();
        self.ready(OrderEventPage {
            items,
            access: self.access.clone(),
        })
    }

    fn list_orders<'a>(&'a self) -> Fut<'a, OrderPage> {
        self.ready(OrderPage {
            items: self.orders.clone(),
            access: self.access.clone(),
        })
    }

    fn get_order<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Order>> {
        let found = self.orders.iter().find(|order| order.id == id).cloned();
        self.ready(found)
    }

    fn posting_view<'a>(&'a self) -> Fut<'a, PostingView> {
        self.ready(self.posting.clone())
    }

    fn init_posting<'a>(&'a self, input: &'a PostingInput, _key: &'a str) -> Fut<'a, PostingCommand> {
        self.ready(PostingCommand {
            id: input.company_id.clone(),
            status: "configured".to_owned(),
            version: 1,
        })
    }

    fn initial_view<'a>(&'a self, _selection: &'a InitialSelection) -> Fut<'a, InitialView> {
        self.ready(self.initial.clone())
    }

    fn initial_record<'a>(&'a self, id: &'a str) -> Fut<'a, InitialView> {
        let mut page = self.initial.clone();
        if id == "cnt1" {
            page.record = Some(initial_record_rendered());
        }
        self.ready(page)
    }

    fn initial_flow<'a>(&'a self, _id: &'a str) -> Fut<'a, InitialFlow> {
        self.ready(self.flow.clone())
    }

    fn prepare_initial<'a>(
        &'a self,
        _input: &'a PrepareInitial,
        key: &'a str,
    ) -> Fut<'a, InitialReceipt> {
        self.ready(InitialReceipt {
            id: format!("count-{key}"),
            status: Some("draft".to_owned()),
            version: 1,
            journal_id: None,
        })
    }

    fn decide_initial<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        _reason: Option<&'a str>,
        _attachments: &'a [String],
        _key: &'a str,
    ) -> Fut<'a, InitialReceipt> {
        let status = match action {
            "submit" => "submitted",
            "approve" => "approved",
            "post" => "posted",
            "reject" => "rejected",
            _ => "cancelled",
        };
        self.ready(InitialReceipt {
            id: id.to_owned(),
            status: Some(status.to_owned()),
            version: expected_version + 1,
            journal_id: None,
        })
    }

    fn create_master_warehouse<'a>(
        &'a self,
        _input: &'a MasterWarehouse,
        key: &'a str,
    ) -> Fut<'a, InitialReceipt> {
        self.ready(InitialReceipt {
            id: format!("warehouses-{key}"),
            status: None,
            version: 1,
            journal_id: None,
        })
    }

    fn create_master_product<'a>(
        &'a self,
        _input: &'a MasterProduct,
        key: &'a str,
    ) -> Fut<'a, InitialReceipt> {
        self.ready(InitialReceipt {
            id: format!("products-{key}"),
            status: None,
            version: 1,
            journal_id: None,
        })
    }

    fn assign_initial_flow<'a>(
        &'a self,
        id: &'a str,
        input: &'a FlowAssign,
        _key: &'a str,
    ) -> Fut<'a, InitialReceipt> {
        self.ready(InitialReceipt {
            id: id.to_owned(),
            status: None,
            version: input.expected_version + 1,
            journal_id: None,
        })
    }
}

#[test]
fn home_renders_tiles() {
    let out = render(home, props(Fake::sample(), ""));
    for needle in [
        "Manufacturing home",
        "Manufacturing · acme",
        "Specifications",
        "Planning scenarios",
        "Planned demand",
        "25.000",
        "Scenario shortages",
        "Proposed recommendations",
        "Loaded",
    ] {
        assert_has(&out, needle);
    }
}

#[test]
fn home_renders_empty_tiles() {
    let out = render(home, props(Fake::empty(), ""));
    for needle in [
        "Manufacturing home",
        "Specifications",
        "Planning scenarios",
        "Planned demand",
        "Proposed recommendations",
    ] {
        assert_has(&out, needle);
    }
    assert_lacks(&out, "Widget A");
    assert_lacks(&out, "25.000");
}

#[test]
fn home_renders_error_caption() {
    let out = render(
        home,
        props(
            Fake::failing(ManufacturingError::Unavailable(
                "manufacturing store is down".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&out, "Manufacturing home");
    assert_has(&out, "manufacturing store is down");
    assert_lacks(&out, "Widget A");
}

#[test]
fn spec_list_renders_rows_and_create() {
    let out = render(specs, props(Fake::sample(), ""));
    for needle in [
        "Specifications",
        "New specification",
        "Widget A",
        "make · approved",
        "10.000",
        "Widget B",
        "make · draft",
        "2.500",
    ] {
        assert_has(&out, needle);
    }
}

#[test]
fn spec_list_renders_empty_state() {
    let out = render(specs, props(Fake::empty(), ""));
    assert_has(&out, "No specifications yet");
    assert_has(&out, "New specifications will appear here as soon as they arrive.");
    assert_lacks(&out, "Widget A");
}

#[test]
fn spec_list_renders_unauthorized_sign_in() {
    let out = render(
        specs,
        props(Fake::failing(ManufacturingError::Unauthorized), ""),
    );
    assert_has(&out, "Sign-in required");
    assert_has(&out, "your session has expired");
    assert_has(&out, "Try again");
    assert_lacks(&out, "Widget A");
    assert_lacks(&out, "New specification");
}

#[test]
fn spec_record_renders_approved_detail_and_retire() {
    let out = render(spec, props(Fake::sample(), "spec1"));
    for needle in [
        "Specification",
        "Widget A",
        "Output product",
        "prod1",
        "Batch quantity",
        "10.000",
        "Expected yield",
        "9500 bps",
        "approved",
        "Review reason",
        "Retire specification",
    ] {
        assert_has(&out, needle);
    }
    assert_lacks(&out, "Approve specification");
}

#[test]
fn spec_record_renders_draft_review_actions() {
    let out = render(spec, props(Fake::sample(), "spec2"));
    for needle in [
        "Widget B",
        "9000 bps",
        "draft",
        "Review reason",
        "Approve specification",
        "Reject specification",
    ] {
        assert_has(&out, needle);
    }
    assert_lacks(&out, "Retire specification");
}

#[test]
fn spec_record_renders_not_found() {
    let out = render(spec, props(Fake::sample(), "gone"));
    assert_has(&out, "Specification not found");
    assert_has(&out, "It may belong to another workspace, or it may no longer exist.");
    assert_lacks(&out, "Widget A");
}

#[test]
fn spec_record_readonly_hides_review() {
    let out = render(spec, props(Fake::readonly(), "spec2"));
    assert_has(&out, "Widget B");
    assert_has(&out, "cannot review it");
    assert_lacks(&out, "Approve specification");
    assert_lacks(&out, "Reject specification");
}

#[test]
fn spec_record_writer_without_review_hides_review() {
    let out = render(spec, props(Fake::writer(), "spec2"));
    assert_has(&out, "Widget B");
    assert_has(&out, "cannot review it");
    assert_has(&out, "records.write");
    assert_has(&out, "records.review");
    assert_lacks(&out, "Approve specification");
    assert_lacks(&out, "Reject specification");
}

#[test]
fn spec_record_renders_forbidden() {
    let out = render(
        spec,
        props(Fake::failing(ManufacturingError::Forbidden), "spec1"),
    );
    assert_has(&out, "No permission");
    assert_has(&out, "You don't have permission");
    assert_has(&out, "Try again");
    assert_lacks(&out, "Widget A");
}

#[test]
fn scenario_list_renders_rows_and_create() {
    let out = render(scenarios, props(Fake::sample(), ""));
    for needle in [
        "Planning scenarios",
        "New planning scenario",
        "scn1",
        "calculated · 2026-09-01",
        "25.000",
        "Production progress",
        "Work order id",
        "View production progress",
        "Enter a work order id to see its production progress.",
    ] {
        assert_has(&out, needle);
    }
}

#[test]
fn scenario_list_renders_empty_state() {
    let out = render(scenarios, props(Fake::empty(), ""));
    assert_has(&out, "No planning scenarios yet");
    assert_has(&out, "New planning scenarios will appear here as soon as they arrive.");
    assert_lacks(&out, "scn1");
}

#[test]
fn scenario_record_renders_detail_recommendation_and_cancel() {
    let out = render(scenario, props(Fake::sample(), "scn1"));
    for needle in [
        "Planning scenario",
        "Specification",
        "spec1 · v3",
        "Demand quantity",
        "25.000",
        "Due date",
        "2026-09-01",
        "Capacity minutes",
        "480",
        "Shortages",
        "rec1",
        "scn1 · v2",
        "Recommended quantity",
        "Required minutes",
        "300",
        "Feasible date",
        "2026-08-20",
        "proposed",
        "Review reason",
        "Approve recommendation",
        "Reject recommendation",
        "Cancellation reason",
        "Cancel scenario",
        "Production progress",
    ] {
        assert_has(&out, needle);
    }
    assert_lacks(&out, "rec2");
    assert_lacks(&out, "No recommendation for this scenario yet.");
}

#[test]
fn scenario_record_renders_not_found() {
    let out = render(scenario, props(Fake::sample(), "gone"));
    assert_has(&out, "Planning scenario not found");
    assert_has(&out, "It may belong to another workspace, or it may no longer exist.");
    assert_lacks(&out, "scn1");
}

#[test]
fn scenario_record_readonly_hides_review_and_cancel() {
    let out = render(scenario, props(Fake::readonly(), "scn1"));
    assert_has(&out, "rec1");
    assert_has(&out, "cannot review it");
    assert_has(&out, "cannot cancel it");
    assert_lacks(&out, "Approve recommendation");
    assert_lacks(&out, "Reject recommendation");
    assert_lacks(&out, "Cancel scenario");
}

#[test]
fn scenario_record_writer_without_review_hides_review() {
    let out = render(scenario, props(Fake::writer(), "scn1"));
    assert_has(&out, "rec1");
    assert_has(&out, "cannot review it");
    assert_lacks(&out, "Approve recommendation");
    assert_lacks(&out, "Reject recommendation");
}

#[test]
fn order_record_renders_planned_progress_and_reserve() {
    let out = render(order, props(Fake::sample(), "ord1"));
    for needle in [
        "Work order",
        "Production progress",
        "ord1",
        "planned",
        "create",
        "v1 · create",
        "planned · approved recommendation",
        "planner1",
        "Reservation hold (minutes)",
        "Reservation reason",
        "Reserve materials",
        "Cancel work order",
    ] {
        assert_has(&out, needle);
    }
}

#[test]
fn order_record_renders_empty_for_unknown_order() {
    let out = render(order, props(Fake::sample(), "gone"));
    assert_has(&out, "Production progress");
    assert_has(&out, "No production events were returned");
    assert_lacks(&out, "Reserve materials");
    assert_lacks(&out, "planner1");
}

#[test]
fn order_record_readonly_shows_reserve_permission_note() {
    let out = render(order, props(Fake::readonly(), "ord1"));
    assert_has(&out, "ord1");
    assert_has(&out, "cannot reserve materials here");
    assert_has(&out, "records.write permission");
    assert_lacks(&out, "Reserve materials");
}

#[test]
fn order_list_renders_rows() {
    let out = render(orders, props(Fake::sample(), ""));
    for needle in [
        "Manufacturing orders",
        "Manufacturing · acme",
        "Widget A",
        "planned · spec1",
        "25.000",
        "Widget B",
        "completed · spec2",
        "5.000",
        "Production progress",
    ] {
        assert_has(&out, needle);
    }
    assert_lacks(&out, "No work orders yet");
}

#[test]
fn order_list_renders_empty_state() {
    let out = render(orders, props(Fake::empty(), ""));
    assert_has(&out, "No work orders yet");
    assert_has(
        &out,
        "Work orders created from approved recommendations will appear here",
    );
    assert_lacks(&out, "Widget A");
}

#[test]
fn order_list_renders_unauthorized_sign_in() {
    let out = render(
        orders,
        props(Fake::failing(ManufacturingError::Unauthorized), ""),
    );
    assert_has(&out, "Sign-in required");
    assert_has(&out, "your session has expired");
    assert_lacks(&out, "Widget A");
}

#[test]
fn order_list_renders_forbidden() {
    let out = render(
        orders,
        props(Fake::failing(ManufacturingError::Forbidden), ""),
    );
    assert_has(&out, "No permission");
    assert_has(&out, "You don't have permission");
    assert_has(&out, "Try again");
    assert_lacks(&out, "Widget A");
}

#[test]
fn order_panel_renders_lookup_prompt() {
    let out = render(panel, props(Fake::sample(), ""));
    for needle in [
        "Production progress",
        "Work order id",
        "View production progress",
        "Enter a work order id to see its production progress.",
    ] {
        assert_has(&out, needle);
    }
    assert_lacks(&out, "planner1");
}

fn awaiting_qc_fake(access: Access) -> Fake {
    let mut fake = Fake::sample();
    fake.access = access;
    fake.order_events[0].status = "awaiting_qc".to_owned();
    fake.order_events[0].version = 4;
    fake
}

#[test]
fn order_panel_awaiting_qc_writer_cannot_fail_qc() {
    let access = Access {
        read: true,
        write: true,
        review: false,
        role: Some("operator".to_owned()),
    };
    let out = render(panel_record, props(awaiting_qc_fake(access), "ord1"));
    assert_lacks(&out, "Fail QC");
    assert_lacks(&out, "Pass QC");
    assert_has(&out, "records.review");
}

#[test]
fn order_panel_awaiting_qc_reviewer_sees_qc_evidence_forms() {
    let access = Access {
        read: true,
        write: false,
        review: true,
        role: Some("inspector".to_owned()),
    };
    let out = render(panel_record, props(awaiting_qc_fake(access), "ord1"));
    assert_has(&out, "Pass QC");
    assert_has(&out, "Fail QC");
    assert_has(&out, "Evidence attachment sets (optional, comma separated)");
}

#[test]
fn posting_settings_renders_configure_form() {
    let out = render(posting, props(Fake::sample(), ""));
    for needle in [
        "Manufacturing posting settings",
        "Manufacturing · acme",
        "Actual chart",
        "Main THB chart",
        "Document currency",
        "Setup reason",
        "Receivable account",
        "Cash account",
        "Configure Manufacturing posting",
        "Approved Sales defaults edition defaults1",
    ] {
        assert_has(&out, needle);
    }
    assert_lacks(&out, "Saved Manufacturing mapping");
}

#[test]
fn posting_settings_renders_configured_readonly() {
    let mut fake = Fake::sample();
    fake.posting = posting_configured_rendered();
    let out = render(posting, props(fake, ""));
    for needle in [
        "Manufacturing posting settings",
        "already has a saved Manufacturing posting mapping",
        "read-only here",
        "Chart",
        "chart1",
        "Currency",
        "THB",
        "Receivable account",
        "Receivable",
        "Cash account",
        "acct9",
        "Saved Manufacturing mapping",
    ] {
        assert_has(&out, needle);
    }
    assert_lacks(&out, "Configure Manufacturing posting");
}

#[test]
fn posting_settings_renders_forbidden_without_form() {
    let out = render(
        posting,
        props(Fake::failing(ManufacturingError::Forbidden), ""),
    );
    assert_has(&out, "Manufacturing posting settings");
    assert_has(&out, "No permission");
    assert_lacks(&out, "Configure Manufacturing posting");
    assert_lacks(&out, "Actual chart");
}

#[test]
fn manufacturing_settings_alias_renders_posting_form() {
    let out = render(settings, props(Fake::sample(), ""));
    assert_has(&out, "Manufacturing posting settings");
    assert_has(&out, "Configure Manufacturing posting");
}

#[test]
fn initial_stock_settings_renders_review_and_role_gates() {
    let out = render(initial_settings, props(Fake::sample(), ""));
    for needle in [
        "Manufacturing initial physical stock",
        "Production posting: Configured",
        "Variance account 5400: Not ready",
        "Main warehouse",
        "SKU-1",
        "Review warehouse, item, accounts and current period",
        "Create actual branch warehouse",
        "cannot prepare one",
        "Record counted quantity and verified cost",
    ] {
        assert_has(&out, needle);
    }
    assert_lacks(&out, "Create stock catalogue item");
}

#[test]
fn initial_stock_record_renders_decisions_and_flow() {
    let out = render(initial_record, props(Fake::sample(), "cnt1"));
    for needle in [
        "IC-1",
        "submitted",
        "Main warehouse",
        "Approve count",
        "Reject for correction",
        "Review count",
        "Reviewer One",
        "Assign this count only",
        "Save count decision",
    ] {
        assert_has(&out, needle);
    }
    assert_lacks(&out, "Submit for review");
    assert_lacks(&out, "Post count");
}

#[test]
fn initial_stock_settings_renders_forbidden_without_form() {
    let out = render(
        initial_settings,
        props(Fake::failing(ManufacturingError::Forbidden), ""),
    );
    assert_has(&out, "Manufacturing initial physical stock");
    assert_has(&out, "No permission");
    assert_lacks(&out, "Review warehouse, item, accounts and current period");
    assert_lacks(&out, "Record counted quantity and verified cost");
}

#[test]
fn initial_stock_settings_renders_unavailable_note() {
    let mut fake = Fake::sample();
    fake.initial.available = false;
    fake.initial.unavailable_reason = Some("stock-authority-required".to_owned());
    fake.initial.warehouses.clear();
    fake.initial.branches.clear();
    fake.initial.products.clear();
    fake.initial.can_create_warehouse = false;
    fake.initial.can_create_product = false;
    let out = render(initial_settings, props(fake, ""));
    assert_has(&out, "current Stock assignment");
    assert_has(&out, "No eligible warehouse exists");
}
