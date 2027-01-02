use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::prelude::*;
use erpx_manufacturing_product_ui::port::{
    Access, ExistingSales, ExistingView, FlowAssign, Fut, InitialBranch, InitialDecision,
    InitialFlow, InitialFlowStep, InitialProduct, InitialReadiness, InitialReceipt, InitialRecord,
    InitialSelection, InitialView, InitialWarehouse, ManufacturingError, ManufacturingPort,
    MasterProduct, MasterWarehouse, Order, OrderCommand, OrderDetail, OrderEvent, OrderEventPage,
    OrderPage,
    PostingAccount, PostingChart, PostingCommand, PostingConfig, PostingDefaults, PostingInput,
    PostingView, PrepareInitial, PrepRate, PrepView, ProfileView, Recommendation,
    RecommendationPage, ReportOrder, Resource,
    ResourcePage, Scenario, ScenarioDetail, ScenarioPage, ScenarioShortage, Spec, SpecPage,
};
use erpx_manufacturing_product_ui::screens::{
    ExistingPostingSetup, InitialStockRecord, InitialStockSettings, ManufacturingHome,
    ManufacturingSettings, OrderList, OrderPanel, OrderRecord, OrderRecordSection,
    PostingPreparation, PostingSettings,
    RecommendationRecord, ResourceList, ScenarioList, ScenarioRecord, ScenarioRecordSection,
    SpecList, SpecRecord, SpecRecordSection,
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
    section: Option<String>,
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

fn scenario_section(props: RootProps) -> Element {
    ScenarioRecordSection(props.port.0, props.slug, props.id, props.section)
}

fn spec_section(props: RootProps) -> Element {
    SpecRecordSection(props.port.0, props.slug, props.id, props.section)
}

fn order_section(props: RootProps) -> Element {
    OrderRecordSection(props.port.0, props.slug, props.id, props.section)
}

fn recommendation(props: RootProps) -> Element {
    RecommendationRecord(props.port.0, props.slug, props.id)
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

fn existing(props: RootProps) -> Element {
    ExistingPostingSetup(props.port.0, props.slug)
}

fn settings(props: RootProps) -> Element {
    ManufacturingSettings(props.port.0, props.slug)
}

fn initial_settings(props: RootProps) -> Element {
    InitialStockSettings(props.port.0, props.slug, InitialSelection::default())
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
        section: None,
    }
}

fn section_props(fake: Fake, id: &str, section: Option<&str>) -> RootProps {
    let mut out = props(fake, id);
    out.section = section.map(|s| s.to_owned());
    out
}

struct Fake {
    specs: Vec<Spec>,
    scenarios: Vec<Scenario>,
    recommendations: Vec<Recommendation>,
    orders: Vec<Order>,
    order_events: Vec<OrderEvent>,
    posting: PostingView,
    initial: InitialView,
    initial_reads: Arc<Mutex<Vec<InitialSelection>>>,
    flow: InitialFlow,
    resources: Vec<Resource>,
    prep: PrepView,
    profiles: ProfileView,
    existing: ExistingView,
    access: Access,
    fail: Option<ManufacturingError>,
    latch: Option<Arc<Latch>>,
    decide_keys: Arc<Mutex<Vec<String>>>,
    decide_fail: Arc<Mutex<Option<ManufacturingError>>>,
    decide_latch: Option<Arc<Latch>>,
    access_fail: Option<ManufacturingError>,
    access_fail_live: Arc<Mutex<Option<ManufacturingError>>>,
    access_latch: Option<Arc<Latch>>,
    detail_fail: Option<ManufacturingError>,
    detail_latch: Option<Arc<Latch>>,
    report_log: Arc<Mutex<Vec<ReportOrder>>>,
    report_fail: Arc<Mutex<Option<ManufacturingError>>>,
    extra_events: Arc<Mutex<Vec<OrderEvent>>>,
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

fn prep_rendered() -> PrepView {
    PrepView {
        company_id: "co1".to_owned(),
        available: true,
        configured: Some(false),
        functional_currency: "THB".to_owned(),
        context_key: Some("a".repeat(64)),
        unavailable_reason: None,
        unsupported_existing_mapping: false,
        can_create_chart: false,
        can_create_account: false,
        can_create_period: false,
        can_confirm_rate: false,
        charts: Vec::new(),
        accounts: Vec::new(),
        periods: Vec::new(),
        rates: vec![PrepRate {
            id: "rate1".to_owned(),
            currency: "THB".to_owned(),
            effective_date: "2026-09-01".to_owned(),
            currency_per_usd: "35.000".to_owned(),
            confirmed_at: 100,
        }],
        access: Access {
            read: true,
            write: true,
            review: false,
            role: Some("finance".to_owned()),
        },
    }
}

fn profiles_rendered() -> ProfileView {
    ProfileView {
        company_id: "co1".to_owned(),
        available: true,
        context_key: Some("a".repeat(64)),
        can_prepare: false,
        unsupported_existing_mapping: false,
        currency: Some("THB".to_owned()),
        chart_id: None,
        unavailable_reason: None,
        charts: Vec::new(),
        accounts: Vec::new(),
        profiles: Vec::new(),
        access: Access {
            read: true,
            write: true,
            review: false,
            role: Some("finance".to_owned()),
        },
    }
}

fn existing_rendered() -> ExistingView {
    ExistingView {
        company_id: "co1".to_owned(),
        available: true,
        schema_available: true,
        configured: Some(true),
        confirmed: Some(false),
        version: Some(1),
        can_confirm: true,
        context_key: Some("a".repeat(64)),
        configuration: None,
        preview_chart: None,
        preview_accounts: Vec::new(),
        effective_sales: Some(ExistingSales {
            chart_id: "chart1".to_owned(),
            currency: "THB".to_owned(),
            receivable_account_id: "recv-1".to_owned(),
            revenue_account_id: "rev-1".to_owned(),
            output_tax_account_id: None,
        }),
        expected_sales_defaults: None,
        unavailable_reason: None,
        access: Access {
            read: true,
            write: true,
            review: false,
            role: Some("finance".to_owned()),
        },
    }
}

struct Latch {
    open: Mutex<bool>,
    wakers: Mutex<Vec<Waker>>,
}

struct WaitLatch {
    latch: Arc<Latch>,
}

impl Latch {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            open: Mutex::new(false),
            wakers: Mutex::new(Vec::new()),
        })
    }

    fn wait(self: &Arc<Self>) -> WaitLatch {
        WaitLatch {
            latch: self.clone(),
        }
    }

    fn release(&self) {
        *self.open.lock().unwrap() = true;
        let wakers = std::mem::take(&mut *self.wakers.lock().unwrap());
        for waker in wakers {
            waker.wake();
        }
    }
}

impl Future for WaitLatch {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if *self.latch.open.lock().unwrap() {
            return Poll::Ready(());
        }
        self.latch.wakers.lock().unwrap().push(cx.waker().clone());
        Poll::Pending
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
            detail: Default::default(),
            }],
            posting: posting_rendered(),
            initial: initial_rendered(),
            initial_reads: Arc::new(Mutex::new(Vec::new())),
            flow: initial_flow_rendered(),
            resources: vec![Resource {
                id: "res1".to_owned(),
                branch_id: "br1".to_owned(),
                code: "MIX1".to_owned(),
                name: "Mixer one".to_owned(),
                daily_minutes: 480,
                work_weekdays: vec![1, 2, 3, 4, 5],
                status: "active".to_owned(),
                version: 1,
            }],
            prep: prep_rendered(),
            profiles: profiles_rendered(),
            existing: existing_rendered(),
            access: Access {
                read: true,
                write: true,
                review: true,
                role: Some("planner".to_owned()),
            },
            fail: None,
            latch: None,
            decide_keys: Arc::new(Mutex::new(Vec::new())),
            decide_fail: Arc::new(Mutex::new(None)),
            decide_latch: None,
            access_fail: None,
            access_fail_live: Arc::new(Mutex::new(None)),
            access_latch: None,
            detail_fail: None,
            detail_latch: None,
            report_log: Arc::new(Mutex::new(Vec::new())),
            report_fail: Arc::new(Mutex::new(None)),
            extra_events: Arc::new(Mutex::new(Vec::new())),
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
        let latch = self.latch.clone();
        Box::pin(async move {
            if let Some(latch) = latch {
                latch.wait().await;
            }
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
        let fail = match self.access_fail.clone() {
            Some(error) => Some(error),
            None => self.access_fail_live.lock().unwrap().clone(),
        };
        let latch = self.access_latch.clone();
        Box::pin(async move {
            if let Some(latch) = latch {
                latch.wait().await;
            }
            match fail {
                Some(error) => Err(error),
                None => Ok(access),
            }
        })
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

    fn scenario_detail<'a>(&'a self, id: &'a str) -> Fut<'a, ScenarioDetail> {
        let fail = self.detail_fail.clone();
        let latch = self.detail_latch.clone();
        let found = self
            .scenarios
            .iter()
            .find(|scenario| scenario.id == id)
            .cloned();
        Box::pin(async move {
            if let Some(latch) = latch {
                latch.wait().await;
            }
            if let Some(error) = fail {
                return Err(error);
            }
            let scenario = found.ok_or(ManufacturingError::NotFound)?;
            let shortages = if scenario.shortage_count > 0 {
                let available = scenario.demand_quantity_milli.saturating_sub(5_000);
                vec![ScenarioShortage {
                    product_id: "prod1".to_owned(),
                    required_milli: scenario.demand_quantity_milli,
                    available_milli: available,
                    incoming_milli: 0,
                    shortage_milli: scenario.demand_quantity_milli - available,
                }]
            } else {
                Vec::new()
            };
            Ok(ScenarioDetail {
                scenario_id: id.to_owned(),
                shortages,
                comparison: None,
            })
        })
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
        let mut items: Vec<OrderEvent> = self
            .order_events
            .iter()
            .filter(|event| event.order_id == order_id)
            .cloned()
            .collect();
        items.extend(
            self.extra_events
                .lock()
                .unwrap()
                .iter()
                .filter(|event| event.order_id == order_id)
                .cloned()
                .collect::<Vec<OrderEvent>>(),
        );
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

    fn order_detail<'a>(&'a self, id: &'a str) -> Fut<'a, OrderDetail> {
        let found = self.orders.iter().find(|order| order.id == id).cloned();
        let mut events: Vec<OrderEvent> = self
            .order_events
            .iter()
            .filter(|event| event.order_id == id)
            .cloned()
            .collect();
        events.extend(
            self.extra_events
                .lock()
                .unwrap()
                .iter()
                .filter(|event| event.order_id == id)
                .cloned()
                .collect::<Vec<OrderEvent>>(),
        );
        let access = self.access.clone();
        let fail = self.fail.clone();
        let latch = self.latch.clone();
        Box::pin(async move {
            if let Some(latch) = latch {
                latch.wait().await;
            }
            if let Some(error) = fail {
                return Err(error);
            }
            let order = found.ok_or(ManufacturingError::NotFound)?;
            if !access.read {
                return Err(ManufacturingError::Forbidden);
            }
            Ok(OrderDetail {
                order,
                events,
                access,
            })
        })
    }

    fn report_order<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        _entry_date: Option<&'a str>,
        report: &'a ReportOrder,
        _key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        self.report_log.lock().unwrap().push(report.clone());
        if let Some(error) = self.report_fail.lock().unwrap().clone() {
            return Box::pin(async move { Err(error) });
        }
        self.extra_events.lock().unwrap().push(OrderEvent {
            id: format!("e{}", expected_version + 1),
            order_id: id.to_owned(),
            version: expected_version + 1,
            action: "report".to_owned(),
            actor_id: "planner1".to_owned(),
            reason: reason.to_owned(),
            status: "awaiting_qc".to_owned(),
            created_at: 400,
        detail: Default::default(),
        });
        Box::pin(async move {
            Ok(OrderCommand {
                id: id.to_owned(),
                status: "awaiting_qc".to_owned(),
                version: expected_version + 1,
                journal_id: None,
            })
        })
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

    fn initial_view<'a>(&'a self, selection: &'a InitialSelection) -> Fut<'a, InitialView> {
        self.initial_reads.lock().unwrap().push(selection.clone());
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
        key: &'a str,
    ) -> Fut<'a, InitialReceipt> {
        self.decide_keys.lock().unwrap().push(key.to_owned());
        let fail = self.decide_fail.lock().unwrap().clone();
        let latch = self.decide_latch.clone();
        let status = match action {
            "submit" => "submitted",
            "approve" => "approved",
            "post" => "posted",
            "reject" => "rejected",
            _ => "cancelled",
        };
        let receipt = InitialReceipt {
            id: id.to_owned(),
            status: Some(status.to_owned()),
            version: expected_version + 1,
            journal_id: None,
        };
        Box::pin(async move {
            if let Some(latch) = latch {
                latch.wait().await;
            }
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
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

    fn list_resources<'a>(&'a self) -> Fut<'a, ResourcePage> {
        self.ready(ResourcePage {
            items: self.resources.clone(),
            calendar: Vec::new(),
            access: self.access.clone(),
        })
    }

    fn prep_view<'a>(&'a self) -> Fut<'a, PrepView> {
        self.ready(self.prep.clone())
    }

    fn profiles_view<'a>(&'a self) -> Fut<'a, ProfileView> {
        self.ready(self.profiles.clone())
    }

    fn existing_view<'a>(&'a self) -> Fut<'a, ExistingView> {
        self.ready(self.existing.clone())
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
fn scenario_list_forbidden_shows_fail_block_without_rows_or_note() {
    let out = render(
        scenarios,
        props(Fake::failing(ManufacturingError::Forbidden), ""),
    );
    assert_has(&out, "No permission");
    assert_lacks(&out, "scn1");
    assert_lacks(&out, "No planning scenarios yet");
    assert_lacks(&out, "New planning scenario");
    assert_lacks(&out, "cannot create one");
}

#[test]
fn scenario_list_pending_hides_create_note() {
    let mut fake = Fake::readonly();
    fake.latch = Some(Latch::new());
    let out = render(scenarios, props(fake, ""));
    assert_has(&out, "Loading…");
    assert_lacks(&out, "cannot create one");
    assert_lacks(&out, "No planning scenarios yet");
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
        "Material shortages",
        "Required 25.000 · available 20.000 · incoming 0.000",
        "Total shortage 5.000.",
    ] {
        assert_has(&out, needle);
    }
    assert_lacks(&out, "rec2");
    assert_lacks(&out, "No recommendation for this scenario yet.");
    assert_lacks(&out, "Shortage line detail is unavailable here.");
}

#[test]
fn scenario_record_renders_not_found() {
    let out = render(scenario, props(Fake::sample(), "gone"));
    assert_has(&out, "Planning scenario not found");
    assert_has(&out, "It may belong to another workspace, or it may no longer exist.");
    assert_lacks(&out, "scn1");
}

#[test]
fn scenario_record_section_invalid_renders_not_found_without_detail() {
    let out = render(
        scenario_section,
        section_props(Fake::sample(), "scn1", Some("history")),
    );
    assert_has(&out, "Planning scenario not found");
    assert_has(
        &out,
        "It may belong to another workspace, or it may no longer exist.",
    );
    for needle in [
        "Demand quantity",
        "spec1 · v3",
        "rec1",
        "Approve recommendation",
        "Cancel scenario",
    ] {
        assert_lacks(&out, needle);
    }
}

#[test]
fn scenario_record_section_overview_renders_detail() {
    let out = render(
        scenario_section,
        section_props(Fake::sample(), "scn1", Some("overview")),
    );
    assert_has(&out, "Demand quantity");
    assert_has(&out, "spec1 · v3");
    assert_has(&out, "rec1");
    assert_lacks(&out, "Planning scenario not found");
}

#[test]
fn spec_record_section_invalid_renders_not_found_without_detail() {
    let (_, tree, _) = start(
        spec_section,
        section_props(Fake::sample(), "spec1", Some("history")),
    );
    let shown = tree.text_of(0);
    assert!(
        shown.contains("Specification not found"),
        "missing not-found in final DOM: {shown:?}"
    );
    assert!(
        shown.contains("It may belong to another workspace, or it may no longer exist."),
        "missing not-found detail in final DOM: {shown:?}"
    );
    for stale in ["Widget A", "Batch quantity", "Retire specification"] {
        assert!(
            !shown.contains(stale),
            "stale {stale:?} in final DOM: {shown:?}"
        );
    }
}

#[test]
fn spec_record_section_overview_recovers_authorized_detail() {
    let (_, tree, _) = start(
        spec_section,
        section_props(Fake::sample(), "spec1", Some("overview")),
    );
    let shown = tree.text_of(0);
    assert!(
        shown.contains("Widget A"),
        "authorized detail missing in final DOM: {shown:?}"
    );
    assert!(
        shown.contains("Retire specification"),
        "authorized action missing in final DOM: {shown:?}"
    );
    assert!(
        !shown.contains("Specification not found"),
        "unexpected not-found in final DOM: {shown:?}"
    );
}

#[test]
fn spec_record_section_forbidden_surfaces_fail_without_detail() {
    let (_, tree, _) = start(
        spec_section,
        section_props(
            Fake::failing(ManufacturingError::Forbidden),
            "spec1",
            Some("overview"),
        ),
    );
    let shown = tree.text_of(0);
    assert!(
        shown.contains("No permission"),
        "missing fail block in final DOM: {shown:?}"
    );
    for stale in ["Widget A", "Specification not found"] {
        assert!(
            !shown.contains(stale),
            "unexpected {stale:?} in final DOM: {shown:?}"
        );
    }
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
fn scenario_detail_denied_surfaces_fail_block_instead_of_note() {
    let mut fake = Fake::sample();
    fake.detail_fail = Some(ManufacturingError::Forbidden);
    let forbidden = render(scenario, props(fake, "scn1"));
    assert_has(&forbidden, "Demand quantity");
    assert_has(&forbidden, "No permission");
    assert_lacks(&forbidden, "Shortage line detail is unavailable here.");
    assert_lacks(&forbidden, "Material shortages");
    let mut fake = Fake::sample();
    fake.detail_fail = Some(ManufacturingError::Unauthorized);
    let signed_out = render(scenario, props(fake, "scn1"));
    assert_has(&signed_out, "Demand quantity");
    assert_has(&signed_out, "Sign-in required");
    assert_lacks(&signed_out, "Shortage line detail is unavailable here.");
    let mut fake = Fake::sample();
    fake.detail_fail = Some(ManufacturingError::Unavailable("detail exploded".to_owned()));
    let uncertain = render(scenario, props(fake, "scn1"));
    assert_has(&uncertain, "Shortage line detail is unavailable here.");
    assert_lacks(&uncertain, "No permission");
    assert_lacks(&uncertain, "Sign-in required");
    assert_lacks(&uncertain, "Material shortages");
}

#[test]
fn scenario_detail_pending_shows_loading_shortages() {
    let mut fake = Fake::sample();
    fake.detail_latch = Some(Latch::new());
    let out = render(scenario, props(fake, "scn1"));
    assert_has(&out, "Demand quantity");
    assert_has(&out, "Loading shortages…");
    assert_lacks(&out, "Material shortages");
    assert_lacks(&out, "Shortage line detail is unavailable here.");
    assert_lacks(&out, "No permission");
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
fn order_record_renders_not_found_for_wrong_company_order() {
    let out = render(order, props(Fake::sample(), "ord-other-company"));
    assert_has(&out, "Work order not found");
    assert_has(
        &out,
        "It may belong to another workspace, or it may no longer exist.",
    );
    assert_lacks(&out, "Widget A");
    assert_lacks(&out, "Reserve materials");
    assert_lacks(&out, "planner1");
}

#[test]
fn order_record_section_invalid_renders_not_found_without_detail() {
    let out = render(
        order_section,
        section_props(Fake::sample(), "ord1", Some("history")),
    );
    assert_has(&out, "Work order not found");
    assert_has(
        &out,
        "It may belong to another workspace, or it may no longer exist.",
    );
    for needle in [
        "Widget A",
        "ord1",
        "Production progress",
        "Reserve materials",
        "Cancel work order",
    ] {
        assert_lacks(&out, needle);
    }
}

#[test]
fn order_record_renders_denied_scope_for_forbidden() {
    let out = render(
        order,
        props(Fake::failing(ManufacturingError::Forbidden), "ord1"),
    );
    assert_has(
        &out,
        "This record is unavailable in your current work scope.",
    );
    assert_lacks(&out, "No permission");
    assert_lacks(&out, "Work order not found");
    assert_lacks(&out, "Widget A");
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
fn order_record_access_denied_hides_detail_and_panel() {
    let mut fake = Fake::sample();
    fake.access = Access::none();
    let no_access = render(order, props(fake, "ord1"));
    assert_has(&no_access, "Work order");
    assert_lacks(&no_access, "Work order not found");
    for needle in [
        "Widget A",
        "Production progress",
        "Reserve materials",
        "planner1",
    ] {
        assert_lacks(&no_access, needle);
    }
    let mut fake = Fake::sample();
    fake.access = Access {
        read: false,
        write: true,
        review: true,
        role: Some("planner".to_owned()),
    };
    let no_read = render(order, props(fake, "ord1"));
    assert_has(&no_read, "Work order");
    assert_lacks(&no_read, "Work order not found");
    for needle in [
        "Widget A",
        "Production progress",
        "Reserve materials",
        "planner1",
    ] {
        assert_lacks(&no_read, needle);
    }
    let mut fake = Fake::sample();
    fake.access_fail = Some(ManufacturingError::Forbidden);
    let forbidden = render(order, props(fake, "ord1"));
    assert_has(&forbidden, "No permission");
    assert_has(&forbidden, "You don't have permission");
    for needle in ["Widget A", "Reserve materials", "planner1"] {
        assert_lacks(&forbidden, needle);
    }
    let mut fake = Fake::sample();
    fake.access_fail = Some(ManufacturingError::Unauthorized);
    let signed_out = render(order, props(fake, "ord1"));
    assert_has(&signed_out, "Sign-in required");
    for needle in ["Widget A", "Reserve materials", "planner1"] {
        assert_lacks(&signed_out, needle);
    }
}

#[test]
fn order_record_access_pending_hides_detail() {
    let mut fake = Fake::sample();
    fake.access_latch = Some(Latch::new());
    let out = render(order, props(fake, "ord1"));
    assert_has(&out, "Loading…");
    for needle in ["Widget A", "Reserve materials", "planner1"] {
        assert_lacks(&out, needle);
    }
}

#[test]
fn order_record_access_pending_then_forbidden_hides_detail_and_panel() {
    let latch = Latch::new();
    let mut fake = Fake::sample();
    fake.access_latch = Some(latch.clone());
    fake.access_fail = Some(ManufacturingError::Forbidden);
    let (mut dom, mut tree, _) = start(order, props(fake, "ord1"));
    let pending = tree.text_of(0);
    assert!(
        pending.contains("Loading…"),
        "missing loading in pending final DOM: {pending:?}"
    );
    for stale in ["Widget A", "Production progress", "planner1"] {
        assert!(
            !pending.contains(stale),
            "unexpected {stale:?} in pending final DOM: {pending:?}"
        );
    }
    latch.release();
    let mut denied = Rendered::default();
    pump(&mut dom, &mut tree, &mut denied);
    for stale in ["Widget A", "Production progress", "Reserve materials", "planner1"] {
        assert_lacks(&denied, stale);
    }
    let shown = tree.text_of(0);
    assert!(
        shown.contains("No permission"),
        "missing fail block in denied final DOM: {shown:?}"
    );
    assert!(
        shown.contains("You don't have permission"),
        "missing fail detail in denied final DOM: {shown:?}"
    );
    for stale in [
        "Widget A",
        "Production progress",
        "Reserve materials",
        "planner1",
        "Loading…",
    ] {
        assert!(
            !shown.contains(stale),
            "unexpected {stale:?} in denied final DOM: {shown:?}"
        );
    }
}

#[test]
fn order_record_access_pending_then_no_read_hides_detail_and_panel() {
    let latch = Latch::new();
    let mut fake = Fake::sample();
    fake.access = Access::none();
    fake.access_latch = Some(latch.clone());
    let (mut dom, mut tree, _) = start(order, props(fake, "ord1"));
    let pending = tree.text_of(0);
    assert!(
        pending.contains("Loading…"),
        "missing loading in pending final DOM: {pending:?}"
    );
    for stale in ["Widget A", "Production progress", "planner1"] {
        assert!(
            !pending.contains(stale),
            "unexpected {stale:?} in pending final DOM: {pending:?}"
        );
    }
    latch.release();
    let mut denied = Rendered::default();
    pump(&mut dom, &mut tree, &mut denied);
    for stale in ["Widget A", "Production progress", "Reserve materials", "planner1"] {
        assert_lacks(&denied, stale);
    }
    assert_lacks(&denied, "cannot reserve materials here");
    let shown = tree.text_of(0);
    assert!(
        shown.contains("Work order"),
        "missing heading in denied final DOM: {shown:?}"
    );
    for stale in [
        "Widget A",
        "Production progress",
        "Reserve materials",
        "planner1",
        "cannot reserve materials here",
        "Loading…",
    ] {
        assert!(
            !shown.contains(stale),
            "unexpected {stale:?} in denied final DOM: {shown:?}"
        );
    }
}

#[test]
fn spec_record_access_pending_then_no_read_hides_detail() {
    let latch = Latch::new();
    let mut fake = Fake::sample();
    fake.access = Access::none();
    fake.access_latch = Some(latch.clone());
    let (mut dom, mut tree, _) = start(spec, props(fake, "spec1"));
    let pending = tree.text_of(0);
    assert!(
        pending.contains("Loading…"),
        "missing loading in pending final DOM: {pending:?}"
    );
    for stale in ["Widget A", "Batch quantity", "9500 bps"] {
        assert!(
            !pending.contains(stale),
            "unexpected {stale:?} in pending final DOM: {pending:?}"
        );
    }
    latch.release();
    let mut denied = Rendered::default();
    pump(&mut dom, &mut tree, &mut denied);
    for stale in ["Widget A", "Batch quantity", "9500 bps", "Retire specification"] {
        assert_lacks(&denied, stale);
    }
    let shown = tree.text_of(0);
    for stale in ["Widget A", "Batch quantity", "9500 bps", "Loading…"] {
        assert!(
            !shown.contains(stale),
            "unexpected {stale:?} in denied final DOM: {shown:?}"
        );
    }
}

#[test]
fn scenario_record_access_pending_then_no_read_hides_detail_and_panel() {
    let latch = Latch::new();
    let mut fake = Fake::sample();
    fake.access = Access::none();
    fake.access_latch = Some(latch.clone());
    let (mut dom, mut tree, _) = start(scenario, props(fake, "scn1"));
    let pending = tree.text_of(0);
    assert!(
        pending.contains("Loading…"),
        "missing loading in pending final DOM: {pending:?}"
    );
    for stale in ["Demand quantity", "25.000", "Production progress"] {
        assert!(
            !pending.contains(stale),
            "unexpected {stale:?} in pending final DOM: {pending:?}"
        );
    }
    latch.release();
    let mut denied = Rendered::default();
    pump(&mut dom, &mut tree, &mut denied);
    for stale in ["Demand quantity", "25.000", "Production progress"] {
        assert_lacks(&denied, stale);
    }
    let shown = tree.text_of(0);
    for stale in ["Demand quantity", "25.000", "Production progress", "Loading…"] {
        assert!(
            !shown.contains(stale),
            "unexpected {stale:?} in denied final DOM: {shown:?}"
        );
    }
}

#[test]
fn recommendation_record_access_pending_then_forbidden_hides_detail_and_panel() {
    let latch = Latch::new();
    let mut fake = Fake::sample();
    fake.access_latch = Some(latch.clone());
    fake.access_fail = Some(ManufacturingError::Forbidden);
    let (mut dom, mut tree, _) = start(recommendation, props(fake, "rec1"));
    let pending = tree.text_of(0);
    assert!(
        pending.contains("Planning recommendation"),
        "missing heading in pending final DOM: {pending:?}"
    );
    for stale in ["rec1", "2026-08-20", "Approve recommendation", "Production progress"] {
        assert!(
            !pending.contains(stale),
            "unexpected {stale:?} in pending final DOM: {pending:?}"
        );
    }
    latch.release();
    let mut denied = Rendered::default();
    pump(&mut dom, &mut tree, &mut denied);
    for stale in ["rec1", "2026-08-20", "Approve recommendation", "Production progress"] {
        assert_lacks(&denied, stale);
    }
    let shown = tree.text_of(0);
    assert!(
        shown.contains("No permission"),
        "missing fail block in denied final DOM: {shown:?}"
    );
    assert!(
        shown.contains("You don't have permission"),
        "missing fail detail in denied final DOM: {shown:?}"
    );
    for stale in [
        "rec1",
        "2026-08-20",
        "Approve recommendation",
        "Production progress",
        "Loading…",
    ] {
        assert!(
            !shown.contains(stale),
            "unexpected {stale:?} in denied final DOM: {shown:?}"
        );
    }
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
fn initial_stock_settings_seeds_the_first_authorized_read() {
    fn linked(props: RootProps) -> Element {
        let selection = erpx_manufacturing_product_ui::screens::initial_stock_link(
            "/manufacturing/acme/initial-stock?warehouseId=wh1&productId=prod1&countDate=2026-12-31",
            |raw| Some(raw.to_owned()),
        ).unwrap();
        InitialStockSettings(props.port.0, props.slug, selection)
    }
    let fake = Fake::sample();
    let reads = fake.initial_reads.clone();
    let _ = render(linked, props(fake, ""));
    assert_eq!(reads.lock().unwrap().first(), Some(&InitialSelection {
        warehouse_id: Some("wh1".to_owned()),
        product_id: Some("prod1".to_owned()),
        count_date: Some("2026-12-31".to_owned()),
    }));
}

#[test]
fn initial_stock_settings_renders_review_and_role_gates() {
    let out = render(initial_settings, props(Fake::sample(), ""));
    for needle in [
        "Manufacturing initial physical stock",
        "Production posting: Configured",
        "Variance account 5400: Review selected sources first",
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
    assert_lacks(&out, "No eligible warehouse exists");
    assert_lacks(&out, "Review warehouse, item, accounts and current period");
    assert_lacks(&out, "Record counted quantity and verified cost");
}

#[test]
fn initial_stock_settings_renders_schema_and_posting_notes() {
    let mut fake = Fake::sample();
    fake.initial.unavailable_reason = Some("schema-required".to_owned());
    let schema = render(initial_settings, props(fake, ""));
    assert_has(&schema, "Initial physical-count preparation is not ready.");
    assert_has(&schema, "Variance account 5400: Review selected sources first");
    assert_has(&schema, "Review warehouse, item, accounts and current period");
    let mut fake = Fake::sample();
    fake.initial.unavailable_reason = Some("manufacturing-posting-required".to_owned());
    let posting = render(initial_settings, props(fake, ""));
    assert_has(&posting, "Configure the real Manufacturing posting mapping first.");
}

#[test]
fn existing_posting_setup_hides_mapping_and_confirm_when_forbidden() {
    let denied = render(
        existing,
        props(Fake::failing(ManufacturingError::Forbidden), ""),
    );
    assert_has(&denied, "No permission");
    assert_lacks(&denied, "recv-1");
    assert_lacks(&denied, "rev-1");
    assert_lacks(&denied, "Confirm existing accounts");
    let allowed = render(existing, props(Fake::sample(), ""));
    assert_has(&allowed, "Confirm existing accounts");
    assert_lacks(&allowed, "No permission");
}

#[derive(Clone)]
struct SwitchProps {
    first: Port,
    second: Port,
    slug: String,
    first_id: String,
    second_id: String,
    gate: Arc<AtomicBool>,
}

impl PartialEq for SwitchProps {
    fn eq(&self, other: &Self) -> bool {
        self.first == other.first
            && self.second == other.second
            && self.slug == other.slug
            && self.first_id == other.first_id
            && self.second_id == other.second_id
            && Arc::ptr_eq(&self.gate, &other.gate)
    }
}

fn flipped(props: &SwitchProps) -> bool {
    props.gate.load(Ordering::Relaxed)
}

fn spec_switch_root(props: SwitchProps) -> Element {
    let port = if flipped(&props) {
        props.second.clone()
    } else {
        props.first.clone()
    };
    let id = if flipped(&props) {
        props.second_id.clone()
    } else {
        props.first_id.clone()
    };
    SpecRecord(port.0, props.slug.clone(), id)
}

fn spec_list_switch_root(props: SwitchProps) -> Element {
    let port = if flipped(&props) {
        props.second.clone()
    } else {
        props.first.clone()
    };
    SpecList(port.0, props.slug.clone())
}

fn order_switch_root(props: SwitchProps) -> Element {
    let port = if flipped(&props) {
        props.second.clone()
    } else {
        props.first.clone()
    };
    let id = if flipped(&props) {
        props.second_id.clone()
    } else {
        props.first_id.clone()
    };
    OrderRecord(port.0, props.slug.clone(), id)
}

fn other_specs_fake() -> Fake {
    let mut fake = Fake::sample();
    fake.specs[0].name = "Other Workspace Spec".to_owned();
    fake
}

fn other_orders_fake() -> Fake {
    let mut fake = Fake::sample();
    fake.order_events[0].reason = "other workspace order".to_owned();
    fake
}

fn switch_props(first: Fake, second: Fake, first_id: &str, second_id: &str) -> SwitchProps {
    SwitchProps {
        first: Port(first.arc()),
        second: Port(second.arc()),
        slug: "acme".to_owned(),
        first_id: first_id.to_owned(),
        second_id: second_id.to_owned(),
        gate: Arc::new(AtomicBool::new(false)),
    }
}

fn settle(dom: &mut VirtualDom, out: &mut Rendered) {
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect(out, &mutations);
        if done {
            break;
        }
    }
    let rebuilt = dom.rebuild_to_vec();
    collect(out, &rebuilt);
}

fn render_switch(root: fn(SwitchProps) -> Element, props: SwitchProps) -> (Rendered, Rendered) {
    let gate = props.gate.clone();
    let mut dom = VirtualDom::new_with_props(root, props);
    let mut first = Rendered::default();
    collect(&mut first, &dom.rebuild_to_vec());
    settle(&mut dom, &mut first);
    gate.store(true, Ordering::Relaxed);
    dom.mark_all_dirty();
    let mut second = Rendered::default();
    settle(&mut dom, &mut second);
    (first, second)
}

#[test]
fn spec_record_switches_port_in_hosted_mode() {
    let (first, second) = render_switch(
        spec_switch_root,
        switch_props(Fake::sample(), other_specs_fake(), "spec1", "spec1"),
    );
    assert_has(&first, "Widget A");
    assert_lacks(&first, "Other Workspace Spec");
    assert_has(&second, "Other Workspace Spec");
    assert_lacks(&second, "Widget A");
}

#[test]
fn spec_record_switches_id_without_remount() {
    let shared = Port(Fake::sample().arc());
    let (first, second) = render_switch(
        spec_switch_root,
        SwitchProps {
            first: shared.clone(),
            second: shared,
            slug: "acme".to_owned(),
            first_id: "spec1".to_owned(),
            second_id: "spec2".to_owned(),
            gate: Arc::new(AtomicBool::new(false)),
        },
    );
    assert_has(&first, "Widget A");
    assert_lacks(&first, "Widget B");
    assert_has(&second, "Widget B");
    assert_lacks(&second, "Widget A");
}

#[test]
fn spec_list_switches_port_in_hosted_mode() {
    let (first, second) = render_switch(
        spec_list_switch_root,
        switch_props(Fake::sample(), other_specs_fake(), "", ""),
    );
    assert_has(&first, "Widget A");
    assert_lacks(&first, "Other Workspace Spec");
    assert_has(&second, "Other Workspace Spec");
    assert_lacks(&second, "Widget A");
}

#[test]
fn order_record_switches_port_in_hosted_mode() {
    let (first, second) = render_switch(
        order_switch_root,
        switch_props(Fake::sample(), other_orders_fake(), "ord1", "ord1"),
    );
    assert_has(&first, "planned · approved recommendation");
    assert_lacks(&first, "other workspace order");
    assert_has(&second, "planned · other workspace order");
    assert_lacks(&second, "approved recommendation");
}

fn home_switch_root(props: SwitchProps) -> Element {
    let port = if flipped(&props) {
        props.second.clone()
    } else {
        props.first.clone()
    };
    ManufacturingHome(port.0, props.slug.clone())
}

fn posting_switch_root(props: SwitchProps) -> Element {
    let port = if flipped(&props) {
        props.second.clone()
    } else {
        props.first.clone()
    };
    PostingSettings(port.0, props.slug.clone())
}

fn initial_settings_switch_root(props: SwitchProps) -> Element {
    let port = if flipped(&props) {
        props.second.clone()
    } else {
        props.first.clone()
    };
    InitialStockSettings(port.0, props.slug.clone(), InitialSelection::default())
}

fn resources_switch_root(props: SwitchProps) -> Element {
    let port = if flipped(&props) {
        props.second.clone()
    } else {
        props.first.clone()
    };
    ResourceList(port.0, props.slug.clone())
}

fn prep_switch_root(props: SwitchProps) -> Element {
    let port = if flipped(&props) {
        props.second.clone()
    } else {
        props.first.clone()
    };
    PostingPreparation(port.0, props.slug.clone())
}

fn existing_switch_root(props: SwitchProps) -> Element {
    let port = if flipped(&props) {
        props.second.clone()
    } else {
        props.first.clone()
    };
    ExistingPostingSetup(port.0, props.slug.clone())
}

fn scenario_list_switch_root(props: SwitchProps) -> Element {
    let port = if flipped(&props) {
        props.second.clone()
    } else {
        props.first.clone()
    };
    ScenarioList(port.0, props.slug.clone())
}

fn recommendation_switch_root(props: SwitchProps) -> Element {
    let port = if flipped(&props) {
        props.second.clone()
    } else {
        props.first.clone()
    };
    let id = if flipped(&props) {
        props.second_id.clone()
    } else {
        props.first_id.clone()
    };
    RecommendationRecord(port.0, props.slug.clone(), id)
}

fn scenario_record_switch_root(props: SwitchProps) -> Element {
    let port = if flipped(&props) {
        props.second.clone()
    } else {
        props.first.clone()
    };
    let id = if flipped(&props) {
        props.second_id.clone()
    } else {
        props.first_id.clone()
    };
    ScenarioRecord(port.0, props.slug.clone(), id)
}

fn order_list_switch_root(props: SwitchProps) -> Element {
    let port = if flipped(&props) {
        props.second.clone()
    } else {
        props.first.clone()
    };
    OrderList(port.0, props.slug.clone())
}

fn initial_record_switch_root(props: SwitchProps) -> Element {
    let port = if flipped(&props) {
        props.second.clone()
    } else {
        props.first.clone()
    };
    let id = if flipped(&props) {
        props.second_id.clone()
    } else {
        props.first_id.clone()
    };
    InitialStockRecord(port.0, props.slug.clone(), id)
}

fn other_posting_fake() -> Fake {
    let mut fake = Fake::sample();
    fake.posting.charts[0].name = "Other THB chart".to_owned();
    fake
}

fn other_resources_fake() -> Fake {
    let mut fake = Fake::sample();
    fake.resources[0].name = "Other mixer".to_owned();
    fake
}

fn other_prep_fake() -> Fake {
    let mut fake = Fake::sample();
    fake.prep.rates[0].currency_per_usd = "36.500".to_owned();
    fake
}

fn other_existing_fake() -> Fake {
    let mut fake = Fake::sample();
    fake.existing.effective_sales = Some(ExistingSales {
        chart_id: "chart2".to_owned(),
        currency: "THB".to_owned(),
        receivable_account_id: "recv-2".to_owned(),
        revenue_account_id: "rev-2".to_owned(),
        output_tax_account_id: None,
    });
    fake
}

#[test]
fn home_switches_port_in_hosted_mode() {
    let (first, second) = render_switch(
        home_switch_root,
        switch_props(
            Fake::sample(),
            Fake::failing(ManufacturingError::Unauthorized),
            "",
            "",
        ),
    );
    assert_has(&first, "Loaded");
    assert_has(&first, "25.000");
    assert_lacks(&first, "Sign-in required");
    assert_has(&second, "Sign-in required");
    assert_lacks(&second, "Loaded");
    assert_lacks(&second, "25.000");
}

#[test]
fn posting_settings_switches_port_in_hosted_mode() {
    let (first, second) = render_switch(
        posting_switch_root,
        switch_props(Fake::sample(), other_posting_fake(), "", ""),
    );
    assert_has(&first, "Main THB chart");
    assert_lacks(&first, "Other THB chart");
    assert_has(&second, "Other THB chart");
    assert_lacks(&second, "Main THB chart");
}

#[test]
fn initial_stock_settings_switches_port_in_hosted_mode() {
    let (first, second) = render_switch(
        initial_settings_switch_root,
        switch_props(
            Fake::sample(),
            Fake::failing(ManufacturingError::Unauthorized),
            "",
            "",
        ),
    );
    assert_has(&first, "Record counted quantity and verified cost");
    assert_lacks(&first, "Sign-in required");
    assert_has(&second, "Sign-in required");
    assert_lacks(&second, "Record counted quantity and verified cost");
}

#[test]
fn resource_list_switches_port_in_hosted_mode() {
    let (first, second) = render_switch(
        resources_switch_root,
        switch_props(Fake::sample(), other_resources_fake(), "", ""),
    );
    assert_has(&first, "Mixer one");
    assert_lacks(&first, "Other mixer");
    assert_has(&second, "Other mixer");
    assert_lacks(&second, "Mixer one");
}

#[test]
fn posting_preparation_switches_port_in_hosted_mode() {
    let (first, second) = render_switch(
        prep_switch_root,
        switch_props(Fake::sample(), other_prep_fake(), "", ""),
    );
    assert_has(&first, "35.000");
    assert_lacks(&first, "36.500");
    assert_has(&second, "36.500");
    assert_lacks(&second, "35.000");
}

#[test]
fn existing_posting_setup_switches_port_in_hosted_mode() {
    let (first, second) = render_switch(
        existing_switch_root,
        switch_props(Fake::sample(), other_existing_fake(), "", ""),
    );
    assert_has(&first, "recv-1");
    assert_lacks(&first, "recv-2");
    assert_has(&second, "recv-2");
    assert_lacks(&second, "recv-1");
}

fn other_scenarios_fake() -> Fake {
    let mut fake = Fake::sample();
    fake.scenarios[0].id = "scn-other-ws".to_owned();
    fake
}

fn other_scenario_record_fake() -> Fake {
    let mut fake = Fake::sample();
    fake.scenarios[0].demand_quantity_milli = 40_000;
    fake.scenarios[0].due_date = "2026-10-02".to_owned();
    fake.recommendations[0].recommended_quantity_milli = 30_000;
    fake
}

fn two_scenarios_fake() -> Fake {
    let mut fake = Fake::sample();
    fake.scenarios.push(Scenario {
        id: "scn2".to_owned(),
        specification_id: "spec1".to_owned(),
        specification_version: 3,
        demand_quantity_milli: 10_000,
        due_date: "2026-09-05".to_owned(),
        capacity_minutes: 480,
        state: "calculated".to_owned(),
        version: 1,
        shortage_count: 0,
    });
    fake
}

fn other_order_list_fake() -> Fake {
    let mut fake = Fake::sample();
    fake.orders[0].specification_name = "Other Workspace Order Spec".to_owned();
    fake
}

fn other_initial_fake() -> Fake {
    let mut fake = Fake::sample();
    fake.flow.steps[0].primary_name = Some("Other Reviewer".to_owned());
    fake
}

#[test]
fn scenario_list_switches_port_in_hosted_mode() {
    let (first, second) = render_switch(
        scenario_list_switch_root,
        switch_props(Fake::sample(), other_scenarios_fake(), "", ""),
    );
    assert_has(&first, "scn1");
    assert_lacks(&first, "scn-other-ws");
    assert_has(&second, "scn-other-ws");
    assert_lacks(&second, "scn1");
}

#[test]
fn scenario_record_switches_port_in_hosted_mode() {
    let (first, second) = render_switch(
        scenario_record_switch_root,
        switch_props(Fake::sample(), other_scenario_record_fake(), "scn1", "scn1"),
    );
    assert_has(&first, "25.000");
    assert_has(&first, "2026-09-01");
    assert_lacks(&first, "40.000");
    assert_lacks(&first, "2026-10-02");
    assert_has(&second, "40.000");
    assert_has(&second, "2026-10-02");
    assert_lacks(&second, "25.000");
    assert_lacks(&second, "2026-09-01");
}

#[test]
fn scenario_record_switches_id_without_remount() {
    let shared = Port(two_scenarios_fake().arc());
    let (first, second) = render_switch(
        scenario_record_switch_root,
        SwitchProps {
            first: shared.clone(),
            second: shared,
            slug: "acme".to_owned(),
            first_id: "scn1".to_owned(),
            second_id: "scn2".to_owned(),
            gate: Arc::new(AtomicBool::new(false)),
        },
    );
    assert_has(&first, "2026-09-01");
    assert_lacks(&first, "2026-09-05");
    assert_has(&second, "2026-09-05");
    assert_lacks(&second, "2026-09-01");
}

#[test]
fn order_list_switches_port_in_hosted_mode() {
    let (first, second) = render_switch(
        order_list_switch_root,
        switch_props(Fake::sample(), other_order_list_fake(), "", ""),
    );
    assert_has(&first, "Widget A");
    assert_lacks(&first, "Other Workspace Order Spec");
    assert_has(&second, "Other Workspace Order Spec");
    assert_lacks(&second, "Widget A");
}

#[test]
fn initial_stock_record_switches_port_in_hosted_mode() {
    let (first, second) = render_switch(
        initial_record_switch_root,
        switch_props(Fake::sample(), other_initial_fake(), "cnt1", "cnt1"),
    );
    assert_has(&first, "Reviewer One");
    assert_lacks(&first, "Other Reviewer");
    assert_has(&second, "Other Reviewer");
    assert_lacks(&second, "Reviewer One");
}

#[test]
fn spec_record_delayed_first_response_never_overwrites_second_port() {
    let latch = Latch::new();
    let mut first_fake = Fake::sample();
    first_fake.specs[0].name = "Delayed First Spec".to_owned();
    first_fake.latch = Some(latch.clone());
    let props = switch_props(first_fake, other_specs_fake(), "spec1", "spec1");
    let gate = props.gate.clone();
    let mut dom = VirtualDom::new_with_props(spec_switch_root, props);
    let mut first = Rendered::default();
    collect(&mut first, &dom.rebuild_to_vec());
    settle(&mut dom, &mut first);
    assert_lacks(&first, "Delayed First Spec");
    gate.store(true, Ordering::Relaxed);
    dom.mark_all_dirty();
    let mut second = Rendered::default();
    settle(&mut dom, &mut second);
    assert_has(&second, "Other Workspace Spec");
    assert_lacks(&second, "Delayed First Spec");
    latch.release();
    settle(&mut dom, &mut second);
    assert_has(&second, "Other Workspace Spec");
    assert_lacks(&second, "Delayed First Spec");
}

#[test]
fn scenario_record_delayed_first_response_never_overwrites_second_port() {
    let latch = Latch::new();
    let mut first_fake = Fake::sample();
    first_fake.latch = Some(latch.clone());
    let props = switch_props(first_fake, other_scenario_record_fake(), "scn1", "scn1");
    let gate = props.gate.clone();
    let mut dom = VirtualDom::new_with_props(scenario_record_switch_root, props);
    let mut first = Rendered::default();
    collect(&mut first, &dom.rebuild_to_vec());
    settle(&mut dom, &mut first);
    assert_lacks(&first, "25.000");
    gate.store(true, Ordering::Relaxed);
    dom.mark_all_dirty();
    let mut second = Rendered::default();
    settle(&mut dom, &mut second);
    assert_has(&second, "40.000");
    assert_lacks(&second, "25.000");
    latch.release();
    settle(&mut dom, &mut second);
    assert_has(&second, "40.000");
    assert_lacks(&second, "25.000");
}

#[test]
fn spec_record_hides_previous_detail_while_second_port_pends() {
    let latch = Latch::new();
    let mut second_fake = other_specs_fake();
    second_fake.latch = Some(latch.clone());
    let props = switch_props(Fake::sample(), second_fake, "spec1", "spec1");
    let gate = props.gate.clone();
    let mut dom = VirtualDom::new_with_props(spec_switch_root, props);
    let mut first = Rendered::default();
    collect(&mut first, &dom.rebuild_to_vec());
    settle(&mut dom, &mut first);
    assert_has(&first, "Widget A");
    gate.store(true, Ordering::Relaxed);
    dom.mark_all_dirty();
    let mut pending = Rendered::default();
    settle(&mut dom, &mut pending);
    assert_has(&pending, "Loading…");
    assert_lacks(&pending, "Widget A");
    assert_lacks(&pending, "Other Workspace Spec");
    latch.release();
    let mut ready = Rendered::default();
    settle(&mut dom, &mut ready);
    assert_has(&ready, "Other Workspace Spec");
    assert_lacks(&ready, "Widget A");
}

#[test]
fn spec_record_denied_after_success_hides_previous_detail_and_recovers() {
    let props = switch_props(
        Fake::sample(),
        Fake::failing(ManufacturingError::Forbidden),
        "spec1",
        "spec1",
    );
    let gate = props.gate.clone();
    let mut dom = VirtualDom::new_with_props(spec_switch_root, props);
    let mut first = Rendered::default();
    collect(&mut first, &dom.rebuild_to_vec());
    settle(&mut dom, &mut first);
    assert_has(&first, "Widget A");
    assert_has(&first, "Retire specification");
    gate.store(true, Ordering::Relaxed);
    dom.mark_all_dirty();
    let mut denied = Rendered::default();
    settle(&mut dom, &mut denied);
    assert_has(&denied, "No permission");
    assert_has(&denied, "You don't have permission");
    for stale in [
        "Widget A",
        "Batch quantity",
        "9500 bps",
        "Review reason",
        "Retire specification",
    ] {
        assert_lacks(&denied, stale);
    }
    gate.store(false, Ordering::Relaxed);
    dom.mark_all_dirty();
    let mut recovered = Rendered::default();
    settle(&mut dom, &mut recovered);
    assert_has(&recovered, "Widget A");
    assert_has(&recovered, "9500 bps");
    assert_has(&recovered, "Retire specification");
    assert_lacks(&recovered, "No permission");
}

#[test]
fn order_record_denied_after_success_hides_previous_detail_and_recovers() {
    let mut denied_fake = Fake::sample();
    denied_fake.access = Access::none();
    let props = switch_props(Fake::sample(), denied_fake, "ord1", "ord1");
    let gate = props.gate.clone();
    let (mut dom, mut tree, mut first) = start(order_switch_root, props);
    assert_has(&first, "planned \u{b7} approved recommendation");
    assert_has(&first, "Reserve materials");
    assert_has(&first, "planner1");
    gate.store(true, Ordering::Relaxed);
    dom.mark_all_dirty();
    let mut denied = Rendered::default();
    pump(&mut dom, &mut tree, &mut denied);
    for stale in [
        "planned \u{b7} approved recommendation",
        "Reserve materials",
        "planner1",
        "Widget A",
        "Work order not found",
        "No permission",
        "Try again",
    ] {
        assert_lacks(&denied, stale);
    }
    let hidden = tree.text_of(0);
    assert!(
        hidden.contains("This record is unavailable in your current work scope."),
        "missing denied scope in denied final DOM: {hidden:?}"
    );
    for stale in [
        "planned \u{b7} approved recommendation",
        "Reserve materials",
        "planner1",
        "Widget A",
        "Work order not found",
        "No permission",
        "Try again",
    ] {
        assert!(
            !hidden.contains(stale),
            "unexpected {stale:?} in denied final DOM: {hidden:?}"
        );
    }
    gate.store(false, Ordering::Relaxed);
    dom.mark_all_dirty();
    let mut recovered = Rendered::default();
    pump(&mut dom, &mut tree, &mut recovered);
    assert_has(&recovered, "planned \u{b7} approved recommendation");
    assert_has(&recovered, "planner1");
    assert_lacks(
        &recovered,
        "This record is unavailable in your current work scope.",
    );
    let shown = tree.text_of(0);
    assert!(
        shown.contains("planned \u{b7} approved recommendation"),
        "missing detail in recovered final DOM: {shown:?}"
    );
    assert!(
        shown.contains("Reserve materials"),
        "missing reserve control in recovered final DOM: {shown:?}"
    );
    assert!(
        shown.contains("planner1"),
        "missing planner in recovered final DOM: {shown:?}"
    );
    assert!(
        !shown.contains("This record is unavailable in your current work scope."),
        "unexpected denied scope in recovered final DOM: {shown:?}"
    );
}

#[test]
fn order_record_access_error_after_success_hides_previous_detail_and_recovers() {
    let mut error_fake = Fake::sample();
    error_fake.access_fail = Some(ManufacturingError::Forbidden);
    let props = switch_props(Fake::sample(), error_fake, "ord1", "ord1");
    let gate = props.gate.clone();
    let (mut dom, mut tree, mut first) = start(order_switch_root, props);
    assert_has(&first, "planned \u{b7} approved recommendation");
    assert_has(&first, "Reserve materials");
    assert_has(&first, "planner1");
    gate.store(true, Ordering::Relaxed);
    dom.mark_all_dirty();
    let mut errored = Rendered::default();
    pump(&mut dom, &mut tree, &mut errored);
    for stale in [
        "planned \u{b7} approved recommendation",
        "Reserve materials",
        "planner1",
        "Widget A",
        "Work order not found",
        "This record is unavailable in your current work scope.",
    ] {
        assert_lacks(&errored, stale);
    }
    let hidden = tree.text_of(0);
    assert!(
        hidden.contains("No permission"),
        "missing fail block in error final DOM: {hidden:?}"
    );
    assert!(
        hidden.contains("You don't have permission"),
        "missing fail detail in error final DOM: {hidden:?}"
    );
    assert!(
        hidden.contains("Try again"),
        "missing retry in error final DOM: {hidden:?}"
    );
    for stale in [
        "planned \u{b7} approved recommendation",
        "Reserve materials",
        "planner1",
        "Widget A",
        "Work order not found",
        "This record is unavailable in your current work scope.",
    ] {
        assert!(
            !hidden.contains(stale),
            "unexpected {stale:?} in error final DOM: {hidden:?}"
        );
    }
    gate.store(false, Ordering::Relaxed);
    dom.mark_all_dirty();
    let mut recovered = Rendered::default();
    pump(&mut dom, &mut tree, &mut recovered);
    assert_has(&recovered, "planned \u{b7} approved recommendation");
    assert_has(&recovered, "planner1");
    assert_lacks(&recovered, "No permission");
    let shown = tree.text_of(0);
    assert!(
        shown.contains("planned \u{b7} approved recommendation"),
        "missing detail in recovered final DOM: {shown:?}"
    );
    assert!(
        shown.contains("Reserve materials"),
        "missing reserve control in recovered final DOM: {shown:?}"
    );
    assert!(
        shown.contains("planner1"),
        "missing planner in recovered final DOM: {shown:?}"
    );
    assert!(
        !shown.contains("No permission"),
        "unexpected fail block in recovered final DOM: {shown:?}"
    );
}

#[test]
fn order_record_access_retry_after_error_shows_detail() {
    let mut fake = Fake::sample();
    let fail = fake.access_fail_live.clone();
    *fail.lock().unwrap() = Some(ManufacturingError::Forbidden);
    let (mut dom, mut tree, mut out) = start(order, props(fake, "ord1"));
    let denied = live_text(&tree);
    assert!(denied.contains("No permission"), "{denied}");
    assert!(denied.contains("Try again"), "{denied}");
    assert!(!denied.contains("planner1"), "{denied}");
    assert!(!denied.contains("Reserve materials"), "{denied}");
    assert!(!denied.contains("Work order not found"), "{denied}");
    *fail.lock().unwrap() = None;
    press(&mut dom, &tree, "Try again");
    pump(&mut dom, &mut tree, &mut out);
    let shown = live_text(&tree);
    assert!(
        shown.contains("planned \u{b7} approved recommendation"),
        "{shown}"
    );
    assert!(shown.contains("planner1"), "{shown}");
    assert!(shown.contains("Reserve materials"), "{shown}");
    assert!(!shown.contains("No permission"), "{shown}");
}

#[test]
fn spec_list_hides_previous_rows_while_second_port_pends() {
    let latch = Latch::new();
    let mut second_fake = other_specs_fake();
    second_fake.latch = Some(latch.clone());
    let props = switch_props(Fake::sample(), second_fake, "", "");
    let gate = props.gate.clone();
    let mut dom = VirtualDom::new_with_props(spec_list_switch_root, props);
    let mut first = Rendered::default();
    collect(&mut first, &dom.rebuild_to_vec());
    settle(&mut dom, &mut first);
    assert_has(&first, "Widget A");
    gate.store(true, Ordering::Relaxed);
    dom.mark_all_dirty();
    let mut pending = Rendered::default();
    settle(&mut dom, &mut pending);
    assert_has(&pending, "Loading…");
    assert_lacks(&pending, "Widget A");
    assert_lacks(&pending, "Other Workspace Spec");
    latch.release();
    let mut ready = Rendered::default();
    settle(&mut dom, &mut ready);
    assert_has(&ready, "Other Workspace Spec");
    assert_lacks(&ready, "Widget A");
}

#[test]
fn scenario_record_hides_previous_detail_while_second_port_pends() {
    let latch = Latch::new();
    let mut second_fake = other_scenario_record_fake();
    second_fake.latch = Some(latch.clone());
    let props = switch_props(Fake::sample(), second_fake, "scn1", "scn1");
    let gate = props.gate.clone();
    let mut dom = VirtualDom::new_with_props(scenario_record_switch_root, props);
    let mut first = Rendered::default();
    collect(&mut first, &dom.rebuild_to_vec());
    settle(&mut dom, &mut first);
    assert_has(&first, "25.000");
    gate.store(true, Ordering::Relaxed);
    dom.mark_all_dirty();
    let mut pending = Rendered::default();
    settle(&mut dom, &mut pending);
    assert_has(&pending, "Loading…");
    assert_lacks(&pending, "25.000");
    assert_lacks(&pending, "2026-09-01");
    assert_lacks(&pending, "40.000");
    latch.release();
    let mut ready = Rendered::default();
    settle(&mut dom, &mut ready);
    assert_has(&ready, "40.000");
    assert_has(&ready, "2026-10-02");
    assert_lacks(&ready, "25.000");
    assert_lacks(&ready, "2026-09-01");
}

#[test]
fn home_hides_previous_tiles_while_second_port_pends() {
    let latch = Latch::new();
    let mut second_fake = Fake::sample();
    second_fake.latch = Some(latch.clone());
    let props = switch_props(Fake::sample(), second_fake, "", "");
    let gate = props.gate.clone();
    let mut dom = VirtualDom::new_with_props(home_switch_root, props);
    let mut first = Rendered::default();
    collect(&mut first, &dom.rebuild_to_vec());
    settle(&mut dom, &mut first);
    assert_has(&first, "25.000");
    gate.store(true, Ordering::Relaxed);
    dom.mark_all_dirty();
    let mut pending = Rendered::default();
    settle(&mut dom, &mut pending);
    assert_has(&pending, "Loading");
    assert_lacks(&pending, "25.000");
    assert_lacks(&pending, "Loaded");
    latch.release();
    let mut ready = Rendered::default();
    settle(&mut dom, &mut ready);
    assert_has(&ready, "Loaded");
    assert_has(&ready, "25.000");
}

#[test]
fn initial_record_delayed_old_error_never_presented_and_new_action_uses_new_port() {
    let latch = Latch::new();
    let mut first_fake = Fake::sample();
    first_fake.latch = Some(latch.clone());
    first_fake.fail = Some(ManufacturingError::Unavailable(
        "old session exploded".to_owned(),
    ));
    let old_keys = first_fake.decide_keys.clone();
    let mut second_fake = other_initial_fake();
    let new_keys = second_fake.decide_keys.clone();
    let props = switch_props(first_fake, second_fake, "cnt1", "cnt1");
    let gate = props.gate.clone();
    let (mut dom, mut tree, mut out) = start(initial_record_switch_root, props);
    assert_lacks(&out, "old session exploded");
    assert_lacks(&out, "Reviewer One");
    gate.store(true, Ordering::Relaxed);
    dom.mark_all_dirty();
    pump(&mut dom, &mut tree, &mut out);
    assert_has(&out, "Other Reviewer");
    assert_lacks(&out, "old session exploded");
    assert_lacks(&out, "Reviewer One");
    latch.release();
    pump(&mut dom, &mut tree, &mut out);
    assert_has(&out, "Other Reviewer");
    assert_lacks(&out, "old session exploded");
    assert_lacks(&out, "Reviewer One");
    choose(&mut dom, &mut tree, &mut out, "mfg-init-dec-action", "approve");
    type_text(
        &mut dom,
        &mut tree,
        &mut out,
        "mfg-init-dec-reason",
        "looks correct",
    );
    press(&mut dom, &tree, "Save count decision");
    pump(&mut dom, &mut tree, &mut out);
    assert_has(&out, "Count decision saved");
    assert!(
        old_keys.lock().unwrap().is_empty(),
        "decision after the switch must not reach the old port"
    );
    assert_eq!(
        new_keys.lock().unwrap().len(),
        1,
        "decision after the switch must reach the new port once"
    );
}

#[test]
fn recommendation_record_renders_authorized_detail_and_review() {
    let out = render(recommendation, props(Fake::sample(), "rec1"));
    for needle in [
        "Planning recommendation",
        "rec1",
        "scn1 · v2",
        "25.000",
        "300",
        "2026-08-20",
        "proposed",
        "Review reason",
        "Approve recommendation",
        "Reject recommendation",
    ] {
        assert_has(&out, needle);
    }
    assert_lacks(&out, "rec2");
    assert_lacks(&out, "cannot review it");
    assert_lacks(&out, "Planning recommendation not found");
}

#[test]
fn recommendation_record_readonly_hides_review_actions() {
    let out = render(recommendation, props(Fake::readonly(), "rec1"));
    assert_has(&out, "rec1");
    assert_has(&out, "2026-08-20");
    assert_has(&out, "cannot review it");
    assert_lacks(&out, "Approve recommendation");
    assert_lacks(&out, "Reject recommendation");
}

#[test]
fn recommendation_record_forbidden_suppresses_detail() {
    let out = render(
        recommendation,
        props(Fake::failing(ManufacturingError::Forbidden), "rec1"),
    );
    assert_has(&out, "No permission");
    assert_lacks(&out, "rec1");
    assert_lacks(&out, "2026-08-20");
    assert_lacks(&out, "Approve recommendation");
    assert_lacks(&out, "Reject recommendation");
}

#[test]
fn recommendation_record_switches_id_without_remount() {
    let shared = Port(Fake::sample().arc());
    let (first, second) = render_switch(
        recommendation_switch_root,
        SwitchProps {
            first: shared.clone(),
            second: shared,
            slug: "acme".to_owned(),
            first_id: "rec1".to_owned(),
            second_id: "rec2".to_owned(),
            gate: Arc::new(AtomicBool::new(false)),
        },
    );
    assert_has(&first, "rec1");
    assert_has(&first, "2026-08-20");
    assert_lacks(&first, "rec2");
    assert_lacks(&first, "2026-08-21");
    assert_has(&second, "rec2");
    assert_has(&second, "2026-08-21");
    assert_has(&second, "scn-other · v1");
    assert_lacks(&second, "rec1");
    assert_lacks(&second, "2026-08-20");
}

struct El {
    tag: String,
    text: String,
    attrs: Vec<(String, String)>,
    kids: Vec<usize>,
    parent: Option<usize>,
}

struct Tree {
    els: Vec<El>,
    by_id: HashMap<usize, usize>,
    stack: Vec<usize>,
}

impl Tree {
    fn new() -> Self {
        Self {
            els: vec![El {
                tag: String::new(),
                text: String::new(),
                attrs: Vec::new(),
                kids: Vec::new(),
                parent: None,
            }],
            by_id: HashMap::from([(0, 0)]),
            stack: Vec::new(),
        }
    }

    fn top(&self) -> usize {
        *self.stack.last().expect("mutation stack")
    }

    fn detach(&mut self, idx: usize) {
        if let Some(parent) = self.els[idx].parent.take() {
            self.els[parent].kids.retain(|kid| *kid != idx);
        }
    }

    fn insert(&mut self, parent: usize, at: usize, items: &[usize]) {
        for (offset, item) in items.iter().enumerate() {
            self.detach(*item);
            self.els[*item].parent = Some(parent);
            self.els[parent].kids.insert(at + offset, *item);
        }
    }

    fn clone_sub(&mut self, idx: usize) -> usize {
        let src = &self.els[idx];
        let copy = El {
            tag: src.tag.clone(),
            text: src.text.clone(),
            attrs: src.attrs.clone(),
            kids: Vec::new(),
            parent: None,
        };
        let at = self.els.len();
        self.els.push(copy);
        let kids = self.els[idx].kids.clone();
        for kid in kids {
            let kid_copy = self.clone_sub(kid);
            self.els[kid_copy].parent = Some(at);
            self.els[at].kids.push(kid_copy);
        }
        at
    }

    fn apply(&mut self, mutations: Mutations) {
        for edit in mutations.edits {
            match edit {
                Mutation::PushId { id } => {
                    let node = self.by_id[&id.raw()];
                    self.stack.push(node);
                }
                Mutation::SetId { id } => {
                    let node = self.top();
                    self.by_id.insert(id.raw(), node);
                }
                Mutation::Child { index } => {
                    let parent = self.top();
                    let kid = self.els[parent].kids[index];
                    *self.stack.last_mut().expect("mutation stack") = kid;
                }
                Mutation::Pop => {
                    self.stack.pop();
                }
                Mutation::CreateElement { tag, .. } => {
                    let at = self.els.len();
                    self.els.push(El {
                        tag,
                        text: String::new(),
                        attrs: Vec::new(),
                        kids: Vec::new(),
                        parent: None,
                    });
                    self.stack.push(at);
                }
                Mutation::CreateText { value } => {
                    let at = self.els.len();
                    self.els.push(El {
                        tag: String::new(),
                        text: value,
                        attrs: Vec::new(),
                        kids: Vec::new(),
                        parent: None,
                    });
                    self.stack.push(at);
                }
                Mutation::Clone => {
                    let node = self.top();
                    let copy = self.clone_sub(node);
                    *self.stack.last_mut().expect("mutation stack") = copy;
                }
                Mutation::AppendChildren { m } => {
                    let parent_at = self.stack.len() - m - 1;
                    let parent = self.stack[parent_at];
                    let items: Vec<usize> = self.stack.drain(parent_at + 1..).collect();
                    let at = self.els[parent].kids.len();
                    self.insert(parent, at, &items);
                }
                Mutation::ReplaceWith { m } => {
                    let target_at = self.stack.len() - m - 1;
                    let target = self.stack[target_at];
                    let items: Vec<usize> = self.stack.drain(target_at + 1..).collect();
                    self.stack.pop();
                    if let Some(parent) = self.els[target].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == target)
                            .expect("replace target");
                        self.detach(target);
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::InsertAfter { m } => {
                    let anchor_at = self.stack.len() - m - 1;
                    let anchor = self.stack[anchor_at];
                    let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                    if let Some(parent) = self.els[anchor].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert anchor")
                            + 1;
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::InsertBefore { m } => {
                    let anchor_at = self.stack.len() - m - 1;
                    let anchor = self.stack[anchor_at];
                    let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                    if let Some(parent) = self.els[anchor].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert before");
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::SetAttribute {
                    name, value, ..
                } => {
                    let node = self.top();
                    let text = match value {
                        AttributeValue::Text(found) => Some(found),
                        AttributeValue::Int(found) => Some(found.to_string()),
                        AttributeValue::Float(found) => Some(found.to_string()),
                        AttributeValue::Bool(found) => Some(found.to_string()),
                        AttributeValue::None | AttributeValue::Any(_) | AttributeValue::Listener(_) => {
                            None
                        }
                    };
                    self.els[node].attrs.retain(|(key, _)| *key != name);
                    if let Some(text) = text {
                        self.els[node].attrs.push((name, text));
                    }
                }
                Mutation::SetText { value } => {
                    let node = self.top();
                    self.els[node].text = value;
                }
                Mutation::NewEventListener { .. } | Mutation::RemoveEventListener { .. } => {}
                Mutation::Remove => {
                    if let Some(node) = self.stack.pop() {
                        self.detach(node);
                    }
                }
            }
        }
    }

    fn text_of(&self, idx: usize) -> String {
        let mut text = self.els[idx].text.clone();
        for kid in self.els[idx].kids.clone() {
            text.push_str(&self.text_of(kid));
        }
        text
    }

    fn live(&self) -> Vec<usize> {
        fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, out);
            }
        }
        let mut live = Vec::new();
        walk(self, 0, &mut live);
        live
    }

    fn id_of(&self, node: usize) -> ElementId {
        self.by_id
            .iter()
            .find(|(_, found)| **found == node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("element id")
    }

    fn button_id(&self, label: &str) -> ElementId {
        let node = self
            .live()
            .into_iter()
            .find(|idx| self.els[*idx].tag == "button" && self.text_of(*idx).trim() == label)
            .expect("button element");
        self.id_of(node)
    }

    fn attr_id(&self, name: &str) -> ElementId {
        let node = self
            .live()
            .into_iter()
            .find(|idx| {
                self.els[*idx]
                    .attrs
                    .iter()
                    .any(|(key, value)| key == "id" && value == name)
            })
            .expect("element by id attr");
        self.id_of(node)
    }
}

struct FormText {
    value: String,
}

impl dioxus::html::HasFileData for FormText {
    fn files(&self) -> Vec<dioxus::html::FileData> {
        Vec::new()
    }
}

impl dioxus::html::HasFormData for FormText {
    fn value(&self) -> String {
        self.value.clone()
    }

    fn valid(&self) -> bool {
        true
    }

    fn values(&self) -> Vec<(String, dioxus::html::FormValue)> {
        vec![(
            "value".to_owned(),
            dioxus::html::FormValue::Text(self.value.clone()),
        )]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct ClickData;

impl dioxus::html::InteractionLocation for ClickData {
    fn client_coordinates(&self) -> dioxus::html::geometry::ClientPoint {
        dioxus::html::geometry::ClientPoint::new(0.0, 0.0)
    }

    fn screen_coordinates(&self) -> dioxus::html::geometry::ScreenPoint {
        dioxus::html::geometry::ScreenPoint::new(0.0, 0.0)
    }

    fn page_coordinates(&self) -> dioxus::html::geometry::PagePoint {
        dioxus::html::geometry::PagePoint::new(0.0, 0.0)
    }
}

impl dioxus::html::InteractionElementOffset for ClickData {
    fn element_coordinates(&self) -> dioxus::html::geometry::ElementPoint {
        dioxus::html::geometry::ElementPoint::new(0.0, 0.0)
    }
}

impl dioxus::html::ModifiersInteraction for ClickData {
    fn modifiers(&self) -> dioxus::html::Modifiers {
        dioxus::html::Modifiers::empty()
    }
}

impl dioxus::html::PointerInteraction for ClickData {
    fn trigger_button(&self) -> Option<dioxus::html::input_data::MouseButton> {
        None
    }

    fn held_buttons(&self) -> dioxus::html::input_data::MouseButtonSet {
        dioxus::html::input_data::MouseButtonSet::empty()
    }
}

impl dioxus::html::HasMouseData for ClickData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct KeyData {
    key: dioxus::html::Key,
    code: dioxus::html::Code,
}

impl dioxus::html::ModifiersInteraction for KeyData {
    fn modifiers(&self) -> dioxus::html::Modifiers {
        dioxus::html::Modifiers::empty()
    }
}

impl dioxus::html::HasKeyboardData for KeyData {
    fn key(&self) -> dioxus::html::Key {
        self.key.clone()
    }

    fn code(&self) -> dioxus::html::Code {
        self.code
    }

    fn location(&self) -> dioxus::html::Location {
        dioxus::html::Location::Standard
    }

    fn is_auto_repeating(&self) -> bool {
        false
    }

    fn is_composing(&self) -> bool {
        false
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct Conv;

impl dioxus::html::HtmlEventConverter for Conv {
    fn convert_animation_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::AnimationData { panic!("unsupported") }
    fn convert_before_input_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::BeforeInputData { panic!("unsupported") }
    fn convert_cancel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CancelData { panic!("unsupported") }
    fn convert_clipboard_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ClipboardData { panic!("unsupported") }
    fn convert_composition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CompositionData { panic!("unsupported") }
    fn convert_drag_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::DragData { panic!("unsupported") }
    fn convert_focus_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::FocusData { panic!("unsupported") }
    fn convert_form_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::FormData {
        let data = e.downcast::<FormText>().expect("form events carry text");
        dioxus::html::FormData::new(FormText {
            value: data.value.clone(),
        })
    }
    fn convert_image_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ImageData { panic!("unsupported") }
    fn convert_keyboard_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::KeyboardData {
        let data = e.downcast::<KeyData>().expect("key events carry key data");
        dioxus::html::KeyboardData::new(KeyData {
            key: data.key.clone(),
            code: data.code,
        })
    }
    fn convert_media_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MediaData { panic!("unsupported") }
    fn convert_mounted_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MountedData { panic!("unsupported") }
    fn convert_mouse_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::MouseData {
        let _ = e.downcast::<ClickData>().expect("click events carry click data");
        dioxus::html::MouseData::new(ClickData)
    }
    fn convert_pointer_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::PointerData { panic!("unsupported") }
    fn convert_resize_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ResizeData { panic!("unsupported") }
    fn convert_scroll_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ScrollData { panic!("unsupported") }
    fn convert_selection_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::SelectionData { panic!("unsupported") }
    fn convert_toggle_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ToggleData { panic!("unsupported") }
    fn convert_touch_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::TouchData { panic!("unsupported") }
    fn convert_transition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::TransitionData { panic!("unsupported") }
    fn convert_visible_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::VisibleData { panic!("unsupported") }
    fn convert_wheel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::WheelData { panic!("unsupported") }
}

fn install() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| dioxus::html::set_event_converter(Box::new(Conv)));
}

fn pump(dom: &mut VirtualDom, tree: &mut Tree, out: &mut Rendered) {
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect(out, &mutations);
        tree.apply(mutations);
        if done {
            break;
        }
    }
}

fn start<P: Clone + PartialEq + 'static>(
    root: fn(P) -> Element,
    props: P,
) -> (VirtualDom, Tree, Rendered) {
    install();
    let mut dom = VirtualDom::new_with_props(root, props);
    let mut tree = Tree::new();
    let mut out = Rendered::default();
    let mutations = dom.rebuild_to_vec();
    collect(&mut out, &mutations);
    tree.apply(mutations);
    pump(&mut dom, &mut tree, &mut out);
    (dom, tree, out)
}

fn press(dom: &mut VirtualDom, tree: &Tree, label: &str) {
    let id = tree.button_id(label);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(ClickData))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "click", event, id);
}

fn enter(dom: &mut VirtualDom, tree: &Tree, label: &str) {
    let id = tree.button_id(label);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(KeyData {
            key: Key::Named(NamedKey::Enter),
            code: dioxus::html::Code::Enter,
        }))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "keydown", event, id);
}

fn choose(dom: &mut VirtualDom, tree: &mut Tree, out: &mut Rendered, attr: &str, value: &str) {
    let id = tree.attr_id(attr);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
            value: value.to_owned(),
        }))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "change", event, id);
    pump(dom, tree, out);
}

fn type_text(dom: &mut VirtualDom, tree: &mut Tree, out: &mut Rendered, attr: &str, value: &str) {
    let id = tree.attr_id(attr);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
            value: value.to_owned(),
        }))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "input", event, id);
    pump(dom, tree, out);
}

#[test]
fn initial_decision_pending_double_submit_reuses_one_key() {
    let mut fake = Fake::sample();
    let keys = fake.decide_keys.clone();
    let latch = Latch::new();
    fake.decide_latch = Some(latch.clone());
    let (mut dom, mut tree, mut out) = start(initial_record, props(fake, "cnt1"));
    assert_has(&out, "Save count decision");
    choose(&mut dom, &mut tree, &mut out, "mfg-init-dec-action", "approve");
    type_text(
        &mut dom,
        &mut tree,
        &mut out,
        "mfg-init-dec-reason",
        "looks correct",
    );
    press(&mut dom, &tree, "Save count decision");
    pump(&mut dom, &mut tree, &mut out);
    enter(&mut dom, &tree, "Save count decision");
    press(&mut dom, &tree, "Save count decision");
    pump(&mut dom, &mut tree, &mut out);
    let recorded = keys.lock().unwrap().clone();
    assert!(
        !recorded.is_empty(),
        "first submit must reach the port before the second submit"
    );
    assert!(
        recorded.iter().all(|key| key == &recorded[0]),
        "pending resubmit minted a second key: {recorded:?}"
    );
    latch.release();
    pump(&mut dom, &mut tree, &mut out);
    assert_has(&out, "Count decision saved");
    let recorded = keys.lock().unwrap().clone();
    assert!(
        !recorded.is_empty()
            && recorded.iter().all(|key| key == &recorded[0]),
        "settled decision used more than one key: {recorded:?}"
    );
}

#[test]
fn initial_decision_unknown_outcome_retry_reuses_held_key() {
    let mut fake = Fake::sample();
    let keys = fake.decide_keys.clone();
    let fail = fake.decide_fail.clone();
    *fail.lock().unwrap() = Some(ManufacturingError::Unavailable(
        "outcome unknown".to_owned(),
    ));
    let (mut dom, mut tree, mut out) = start(initial_record, props(fake, "cnt1"));
    choose(&mut dom, &mut tree, &mut out, "mfg-init-dec-action", "approve");
    type_text(
        &mut dom,
        &mut tree,
        &mut out,
        "mfg-init-dec-reason",
        "looks correct",
    );
    press(&mut dom, &tree, "Save count decision");
    pump(&mut dom, &mut tree, &mut out);
    assert_has(&out, "outcome unknown");
    let first = keys.lock().unwrap().clone();
    assert_eq!(first.len(), 1, "ambiguous failure must call the port once");
    type_text(
        &mut dom,
        &mut tree,
        &mut out,
        "mfg-init-dec-reason",
        "changed reason",
    );
    press(&mut dom, &tree, "Save count decision");
    pump(&mut dom, &mut tree, &mut out);
    assert_has(&out, "Retry the submitted change first");
    assert_eq!(
        keys.lock().unwrap().len(),
        1,
        "changed intent during unknown outcome must not call the port"
    );
    type_text(
        &mut dom,
        &mut tree,
        &mut out,
        "mfg-init-dec-reason",
        "looks correct",
    );
    *fail.lock().unwrap() = None;
    press(&mut dom, &tree, "Save count decision");
    pump(&mut dom, &mut tree, &mut out);
    assert_has(&out, "Count decision saved");
    let recorded = keys.lock().unwrap().clone();
    assert!(
        recorded.len() >= 2 && recorded.iter().all(|key| key == &first[0]),
        "explicit retry must reuse the held key: {recorded:?}"
    );
}

fn live_text(tree: &Tree) -> String {
    tree.text_of(0)
}

fn field_value(tree: &Tree, id: &str) -> Option<String> {
    tree.live().into_iter().find_map(|idx| {
        if tree
            .els[idx]
            .attrs
            .iter()
            .any(|(key, value)| key == "id" && value == id)
        {
            tree.els[idx]
                .attrs
                .iter()
                .find(|(key, _)| key == "value")
                .map(|(_, value)| value.clone())
        } else {
            None
        }
    })
}

fn reporting_fake() -> Fake {
    let mut fake = Fake::sample();
    fake.orders[0].status = "in_progress".to_owned();
    fake.orders[0].version = 3;
    fake.order_events = vec![OrderEvent {
        id: "e3".to_owned(),
        order_id: "ord1".to_owned(),
        version: 3,
        action: "issue".to_owned(),
        actor_id: "planner1".to_owned(),
        reason: "materials issued".to_owned(),
        status: "in_progress".to_owned(),
        created_at: 300,
        detail: Default::default(),
    }];
    fake
}

#[test]
fn order_record_report_output_reload_shows_persisted_output() {
    let fake = reporting_fake();
    let log = fake.report_log.clone();
    let (mut dom, mut tree, mut out) = start(order, props(fake, "ord1"));
    let before = live_text(&tree);
    assert!(before.contains("Production progress"), "{before}");
    assert!(before.contains("in_progress"), "{before}");
    assert!(before.contains("v3 \u{b7} issue"), "{before}");
    type_text(&mut dom, &mut tree, &mut out, "mfg-order-output", "12.5");
    type_text(&mut dom, &mut tree, &mut out, "mfg-order-scrap-qty", "0.5");
    type_text(
        &mut dom,
        &mut tree,
        &mut out,
        "mfg-order-labor-cost",
        "10.00",
    );
    type_text(
        &mut dom,
        &mut tree,
        &mut out,
        "mfg-order-overhead-cost",
        "2.50",
    );
    type_text(
        &mut dom,
        &mut tree,
        &mut out,
        "mfg-order-report-reason",
        "run finished",
    );
    press(&mut dom, &tree, "Report output");
    pump(&mut dom, &mut tree, &mut out);
    let recorded = log.lock().unwrap().clone();
    assert_eq!(recorded.len(), 1, "{recorded:?}");
    assert_eq!(recorded[0].output_quantity, "12.5");
    assert_eq!(recorded[0].scrap_quantity, "0.5");
    assert_eq!(recorded[0].labor_cost, "10.00");
    assert_eq!(recorded[0].overhead_cost, "2.50");
    let now = live_text(&tree);
    assert!(now.contains("Report output recorded"), "{now}");
    assert!(
        now.contains("Work order is now awaiting_qc at version 4"),
        "{now}"
    );
    press(&mut dom, &tree, "Reload progress");
    pump(&mut dom, &mut tree, &mut out);
    let reopened = live_text(&tree);
    assert!(reopened.contains("awaiting_qc"), "{reopened}");
    assert!(reopened.contains("v4 \u{b7} report"), "{reopened}");
    assert!(reopened.contains("run finished"), "{reopened}");
    assert!(!reopened.contains("Report output recorded"), "{reopened}");
    assert_eq!(field_value(&tree, "mfg-order-output"), None, "{reopened}");
}

#[test]
fn order_record_report_output_rejected_retains_draft_then_retries() {
    let mut fake = reporting_fake();
    let log = fake.report_log.clone();
    let fail = fake.report_fail.clone();
    *fail.lock().unwrap() = Some(ManufacturingError::Forbidden);
    let (mut dom, mut tree, mut out) = start(order, props(fake, "ord1"));
    type_text(&mut dom, &mut tree, &mut out, "mfg-order-output", "7.25");
    type_text(
        &mut dom,
        &mut tree,
        &mut out,
        "mfg-order-report-reason",
        "run finished",
    );
    press(&mut dom, &tree, "Report output");
    pump(&mut dom, &mut tree, &mut out);
    let denied = live_text(&tree);
    assert!(denied.contains("No permission"), "{denied}");
    assert!(denied.contains("in_progress"), "{denied}");
    assert!(!denied.contains("Report output recorded"), "{denied}");
    assert_eq!(
        field_value(&tree, "mfg-order-output").as_deref(),
        Some("7.25"),
        "{denied}"
    );
    assert_eq!(log.lock().unwrap().len(), 1);
    *fail.lock().unwrap() = None;
    press(&mut dom, &tree, "Report output");
    pump(&mut dom, &mut tree, &mut out);
    let done = live_text(&tree);
    assert!(done.contains("Report output recorded"), "{done}");
    let recorded = log.lock().unwrap().clone();
    assert_eq!(recorded.len(), 2, "{recorded:?}");
    assert_eq!(recorded[1].output_quantity, "7.25");
}
