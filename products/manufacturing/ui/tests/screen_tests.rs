use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use dioxus::dioxus_vdom;
use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::{Element, Props, VirtualDom};
use erpx_client::{Context, Transport, TransportResponse};
use erpx_manufacturing_product_ui::port::{
    Access, CalculateScenario, CalendarCommand, CalendarDay, CompleteOperation, CreateSpec,
    ExistingConfirmInput, ExistingPreview, ExistingSales, ExistingView, FlowAssign, Fut,
    HttpManufacturingPort, InitialBranch, InitialDecision, InitialFlow, InitialFlowStep,
    InitialProduct, InitialReadiness, InitialReceipt, InitialRecord, InitialSelection,
    InitialView, InitialWarehouse, ManufacturingError, ManufacturingPort, MasterProduct,
    MasterWarehouse, MaterialAllocation, Order, OrderDetail, OrderEvent, OrderEventPage, OrderPage,
    OutputAllocation, PostingAccount, PostingChart, PostingCommand, PostingConfig,
    PostingDefaults, PostingInput, PostingView, PrepAccountInput, PrepAccountReceipt,
    PrepChartInput, PrepChartReceipt, PrepCommand, PrepDecisionInput, PrepPeriod, PrepPeriodInput,
    PrepPeriodReceipt, PrepProfileInput, PrepRate, PrepRateInput, PrepRateReceipt, PrepView,
    PrepareInitial, Profile, ProfileAccount, ProfileView, Recommendation, RecommendationPage,
    ReportOrder, Resource, ResourceCommand, ResourceInput, ResourcePage, SaveCalendar, Scenario,
    ScenarioComparison, ScenarioPage, Spec, SpecLine, SpecOp, SpecPage,
};
use erpx_manufacturing_product_ui::screens::{
    Pick, POSTING_ROLES, PREP_CATEGORIES, PREP_CONTROLS, PrepDone, PrepIntent, ScenarioRecord,
    ScenarioRecordSection,
    active_resource_count, allowed_order_actions, approved_specs, calendar_expected, calendar_for,
    calendar_receipt_ok, can_cancel, can_cancel_order, can_discard, can_scrap_order, create_note,
    date_ok,
    draft_calculate, draft_calendar, draft_complete, draft_decide, draft_existing_confirm,
    draft_flow_assign, draft_initial_allocations, draft_master_product, draft_master_warehouse,
    draft_material_allocations, draft_output_allocations, draft_posting, draft_prep_account,
    draft_prep_chart, draft_prep_decision, draft_prep_period, draft_prep_profile, draft_prep_rate,
    draft_prepare, draft_report, draft_resource, draft_spec, error_line, existing_account_name,
    existing_note, existing_receipt_ok, find_order, find_recommendation, find_resource,
    find_scenario, find_spec,
    initial_action_label, initial_actions, initial_decide_receipt_ok, initial_expected_status,
    initial_can_prepare_section, initial_flow_receipt_ok, initial_master_receipt_ok, initial_note,
    initial_prepare_note,
    initial_prepare_receipt_ok, open_order_count, order_access_ok, order_action_label,
    order_actions, order_actions_for, order_current, order_event_rows, order_expected_status,
    order_note, order_record_data_visible, order_record_denied, order_record_matches,
    order_record_section, order_rows, pick_order,
    pick_recommendation, pick_resource, pick_scenario,
    pick_spec,
    posting_account_name, posting_config_value, posting_note, posting_options, posting_receipt_ok,
    posting_refs_note, posting_seed, posting_seed_same_company, posting_seed_stale,
    prep_note, prep_receipt_ok, profile_decision_actions, profile_options, profiles_note,
    proposed_count, qty, qty_text_ok, reason_ok, rec_review_actions, rec_review_note,
    HOLD_BLOCKED_TEXT, HoldDecision, ambiguous, hold_decision, reserve_expiry, resource_access_ok,
    resource_create_receipt_ok, resource_note, resource_rows,
    comparison_choices, comparison_pick_ok, comparison_text,
    resource_update_receipt_ok, retryable, review_access_ok, review_actions, scenario_cancel_note,
    scenario_detail_denied, scenario_record_denied, scenario_record_matches,
    scenario_record_section, scenario_rows, scenario_totals, selection_draft, spec_detail_denied,
    spec_record_section, spec_review_note,
    spec_rows, panel_uncertain,
};

fn run<T>(future: impl Future<Output = T>) -> T {
    let mut future = Box::pin(future);
    let waker = Waker::noop();
    let mut cx = TaskContext::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}

#[derive(Clone)]
struct Rec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    reply: Arc<Result<(u16, String), String>>,
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
        }
    }

    fn down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err(message.to_owned())),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for Rec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        match self.reply.as_ref() {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        match self.reply.as_ref() {
            Ok((status, reply_body)) => Ok(TransportResponse {
                status: *status,
                body: reply_body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("PATCH {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        match self.reply.as_ref() {
            Ok((status, reply_body)) => Ok(TransportResponse {
                status: *status,
                body: reply_body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
    }
}

struct Mock {
    specs: Vec<Spec>,
    scenarios: Vec<Scenario>,
    recommendations: Vec<Recommendation>,
    orders: Vec<Order>,
    order_events: Vec<OrderEvent>,
    posting: PostingView,
    prep: PrepView,
    profiles: ProfileView,
    existing: ExistingView,
    initial: InitialView,
    flow: InitialFlow,
    access: Access,
    fail: Option<ManufacturingError>,
}

fn prep_sample() -> PrepView {
    PrepView {
        company_id: "co1".to_owned(),
        available: true,
        configured: Some(false),
        functional_currency: "THB".to_owned(),
        context_key: Some("a".repeat(64)),
        unavailable_reason: None,
        unsupported_existing_mapping: false,
        can_create_chart: true,
        can_create_account: true,
        can_create_period: true,
        can_confirm_rate: true,
        charts: vec![
            PostingChart {
                id: "chart1".to_owned(),
                name: "Main THB chart".to_owned(),
                base_currency: "THB".to_owned(),
            },
            PostingChart {
                id: "chart2".to_owned(),
                name: "USD chart".to_owned(),
                base_currency: "USD".to_owned(),
            },
        ],
        accounts: vec![PostingAccount {
            id: "acct1".to_owned(),
            chart_id: "chart1".to_owned(),
            code: "1001".to_owned(),
            name: "Receivable".to_owned(),
            category: "asset".to_owned(),
            currency: "THB".to_owned(),
            control_kind: "receivable".to_owned(),
        }],
        periods: vec![PrepPeriod {
            id: "per1".to_owned(),
            name: "2026".to_owned(),
            start_date: "2026-01-01".to_owned(),
            end_date: "2026-12-31".to_owned(),
            state: "open".to_owned(),
            version: 0,
        }],
        rates: vec![PrepRate {
            id: "rate1".to_owned(),
            currency: "EUR".to_owned(),
            effective_date: "2026-01-01".to_owned(),
            currency_per_usd: "36.50".to_owned(),
            confirmed_at: 100,
        }],
        access: Access {
            read: true,
            write: true,
            review: true,
            role: Some("finance".to_owned()),
        },
    }
}

fn profile_account(id: &str, code: &str, name: &str, category: &str) -> ProfileAccount {
    ProfileAccount {
        id: id.to_owned(),
        chart_id: "chart1".to_owned(),
        code: code.to_owned(),
        name: name.to_owned(),
        category: category.to_owned(),
        currency: "THB".to_owned(),
        control_kind: "none".to_owned(),
        status: "active".to_owned(),
    }
}

fn profiles_sample() -> ProfileView {
    ProfileView {
        company_id: "co1".to_owned(),
        available: true,
        context_key: Some("a".repeat(64)),
        can_prepare: true,
        unsupported_existing_mapping: false,
        currency: Some("THB".to_owned()),
        chart_id: Some("chart1".to_owned()),
        unavailable_reason: None,
        charts: vec![PostingChart {
            id: "chart1".to_owned(),
            name: "Main THB chart".to_owned(),
            base_currency: "THB".to_owned(),
        }],
        accounts: vec![
            profile_account("acct-inv", "1101", "Inventory", "asset"),
            profile_account("acct-wip", "1102", "WIP", "asset"),
            profile_account("acct-labor", "2101", "Labor", "liability"),
            profile_account("acct-overhead", "5101", "Overhead", "expense"),
            profile_account("acct-scrap", "5102", "Scrap", "expense"),
        ],
        profiles: vec![Profile {
            id: "prof1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            currency: "THB".to_owned(),
            chart_id: "chart1".to_owned(),
            inventory_account_id: "acct-inv".to_owned(),
            wip_account_id: "acct-wip".to_owned(),
            labor_account_id: "acct-labor".to_owned(),
            overhead_account_id: "acct-overhead".to_owned(),
            scrap_account_id: "acct-scrap".to_owned(),
            can_approve: true,
            can_reject: true,
            can_retire: false,
        }],
        access: Access {
            read: true,
            write: true,
            review: true,
            role: Some("finance".to_owned()),
        },
    }
}

fn existing_sample() -> ExistingView {
    ExistingView {
        company_id: "co1".to_owned(),
        available: true,
        schema_available: true,
        configured: Some(true),
        confirmed: Some(false),
        version: Some(0),
        can_confirm: true,
        context_key: Some("a".repeat(64)),
        configuration: Some(PostingConfig {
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
        }),
        preview_chart: Some(PostingChart {
            id: "chart1".to_owned(),
            name: "Main THB chart".to_owned(),
            base_currency: "THB".to_owned(),
        }),
        preview_accounts: vec![ExistingPreview {
            id: "acct1".to_owned(),
            code: "1001".to_owned(),
            name: "Receivable".to_owned(),
            currency: "THB".to_owned(),
        }],
        effective_sales: Some(ExistingSales {
            chart_id: "chart1".to_owned(),
            currency: "THB".to_owned(),
            receivable_account_id: "acct1".to_owned(),
            revenue_account_id: "acct3".to_owned(),
            output_tax_account_id: None,
        }),
        expected_sales_defaults: Some(PostingDefaults {
            id: "defaults1".to_owned(),
            version: 2,
        }),
        unavailable_reason: None,
        access: Access {
            read: true,
            write: true,
            review: false,
            role: Some("finance".to_owned()),
        },
    }
}

fn initial_record_sample() -> InitialRecord {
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

fn initial_sample() -> InitialView {
    InitialView {
        company_id: "co1".to_owned(),
        available: true,
        currency: Some("THB".to_owned()),
        document_currency: Some("THB".to_owned()),
        context_key: Some("a".repeat(64)),
        unavailable_reason: None,
        can_prepare: true,
        can_create_warehouse: true,
        can_create_product: true,
        selection: InitialSelection {
            warehouse_id: Some("wh1".to_owned()),
            product_id: Some("prod1".to_owned()),
            count_date: Some("2026-09-01".to_owned()),
        },
        readiness: InitialReadiness {
            schema_available: true,
            posting_configured: true,
            variance_account_available: true,
            posting_period_available: true,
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
        products: vec![
            InitialProduct {
                id: "prod1".to_owned(),
                sku: "SKU-1".to_owned(),
                name: "Widget A".to_owned(),
                unit: "each".to_owned(),
                tracking_mode: "none".to_owned(),
            },
            InitialProduct {
                id: "prod2".to_owned(),
                sku: "SKU-2".to_owned(),
                name: "Widget B".to_owned(),
                unit: "each".to_owned(),
                tracking_mode: "lot".to_owned(),
            },
        ],
        record: None,
        access: Access {
            read: true,
            write: true,
            review: true,
            role: Some("planner".to_owned()),
        },
    }
}

fn initial_flow_sample() -> InitialFlow {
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

impl Mock {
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
            posting: posting_sample(),
            prep: prep_sample(),
            profiles: profiles_sample(),
            existing: existing_sample(),
            initial: initial_sample(),
            flow: initial_flow_sample(),
            access: Access {
                read: true,
                write: true,
                review: true,
                role: Some("planner".to_owned()),
            },
            fail: None,
        }
    }
}

fn posting_sample() -> PostingView {
    let mut accounts = Vec::new();
    for (index, (_, _, category, control)) in POSTING_ROLES.iter().enumerate() {
        accounts.push(PostingAccount {
            id: format!("acct{}", index + 1),
            chart_id: "chart1".to_owned(),
            code: format!("10{:02}", index + 1),
            name: format!("Account {}", index + 1),
            category: (*category).to_owned(),
            currency: "THB".to_owned(),
            control_kind: (*control).to_owned(),
        });
    }
    accounts.push(PostingAccount {
        id: "acct-eur".to_owned(),
        chart_id: "chart1".to_owned(),
        code: "1009".to_owned(),
        name: "EUR receivable".to_owned(),
        category: "asset".to_owned(),
        currency: "EUR".to_owned(),
        control_kind: "receivable".to_owned(),
    });
    accounts.push(PostingAccount {
        id: "acct-other-chart".to_owned(),
        chart_id: "chart2".to_owned(),
        code: "1010".to_owned(),
        name: "Other chart receivable".to_owned(),
        category: "asset".to_owned(),
        currency: "THB".to_owned(),
        control_kind: "receivable".to_owned(),
    });
    PostingView {
        company_id: "co1".to_owned(),
        available: true,
        configured: Some(false),
        version: Some(0),
        can_configure: true,
        context_key: Some("a".repeat(64)),
        configuration: None,
        charts: vec![
            PostingChart {
                id: "chart1".to_owned(),
                name: "Main THB chart".to_owned(),
                base_currency: "THB".to_owned(),
            },
            PostingChart {
                id: "chart2".to_owned(),
                name: "USD chart".to_owned(),
                base_currency: "USD".to_owned(),
            },
        ],
        accounts,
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

fn posting_account_ids() -> Vec<String> {
    (1..=9).map(|index| format!("acct{index}")).collect()
}

fn posting_draft() -> PostingInput {
    draft_posting(
        &posting_sample(),
        "chart1",
        "THB",
        "initial production posting",
        &posting_account_ids(),
    )
    .expect("posting draft")
}

impl ManufacturingPort for Mock {
    fn access<'a>(&'a self) -> Fut<'a, Access> {
        let access = self.access.clone();
        Box::pin(async move { Ok(access) })
    }

    fn list_specs<'a>(&'a self) -> Fut<'a, SpecPage> {
        let page = SpecPage {
            items: self.specs.clone(),
            access: self.access.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_spec<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Spec>> {
        let found = self.specs.iter().find(|spec| spec.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_scenarios<'a>(&'a self) -> Fut<'a, ScenarioPage> {
        let page = ScenarioPage {
            items: self.scenarios.clone(),
            access: self.access.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_scenario<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Scenario>> {
        let found = self
            .scenarios
            .iter()
            .find(|scenario| scenario.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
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
        let access = self.access.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(RecommendationPage { items, access }),
            }
        })
    }

    fn list_order_events<'a>(&'a self, order_id: &'a str) -> Fut<'a, OrderEventPage> {
        let items: Vec<OrderEvent> = self
            .order_events
            .iter()
            .filter(|event| event.order_id == order_id)
            .cloned()
            .collect();
        let access = self.access.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(OrderEventPage { items, access }),
            }
        })
    }

    fn get_recommendation<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Recommendation>> {
        let found = self
            .recommendations
            .iter()
            .find(|rec| rec.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_orders<'a>(&'a self) -> Fut<'a, OrderPage> {
        let page = OrderPage {
            items: self.orders.clone(),
            access: self.access.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_order<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Order>> {
        let found = self.orders.iter().find(|order| order.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn order_detail<'a>(&'a self, id: &'a str) -> Fut<'a, OrderDetail> {
        let found = self.orders.iter().find(|order| order.id == id).cloned();
        let items: Vec<OrderEvent> = self
            .order_events
            .iter()
            .filter(|event| event.order_id == id)
            .cloned()
            .collect();
        let access = self.access.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            let order = found.ok_or(ManufacturingError::NotFound)?;
            if !access.read {
                return Err(ManufacturingError::Forbidden);
            }
            Ok(OrderDetail {
                order,
                events: items,
                access,
            })
        })
    }

    fn posting_view<'a>(&'a self) -> Fut<'a, PostingView> {
        let page = self.posting.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn init_posting<'a>(&'a self, input: &'a PostingInput, _key: &'a str) -> Fut<'a, PostingCommand> {
        let done = PostingCommand {
            id: input.company_id.clone(),
            status: "configured".to_owned(),
            version: 1,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(done),
            }
        })
    }

    fn prep_view<'a>(&'a self) -> Fut<'a, PrepView> {
        let page = self.prep.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn create_prep_chart<'a>(
        &'a self,
        input: &'a PrepChartInput,
        _key: &'a str,
    ) -> Fut<'a, PrepChartReceipt> {
        let done = PrepChartReceipt {
            id: "chart9".to_owned(),
            company_id: input.company_id.clone(),
            name: input.name.trim().to_owned(),
            base_currency: input.base_currency.trim().to_uppercase(),
            accounting_basis: input.accounting_basis.trim().to_owned(),
            version: 1,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(done),
            }
        })
    }

    fn create_prep_account<'a>(
        &'a self,
        input: &'a PrepAccountInput,
        _key: &'a str,
    ) -> Fut<'a, PrepAccountReceipt> {
        let done = PrepAccountReceipt {
            id: "acct9".to_owned(),
            company_id: input.company_id.clone(),
            chart_id: input.chart_id.trim().to_owned(),
            code: input.code.trim().to_owned(),
            name: input.name.trim().to_owned(),
            category: input.category.clone(),
            currency: input.currency.clone(),
            is_control: input.is_control,
            control_kind: input.control_kind.clone(),
            version: 1,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(done),
            }
        })
    }

    fn create_prep_period<'a>(
        &'a self,
        input: &'a PrepPeriodInput,
        _key: &'a str,
    ) -> Fut<'a, PrepPeriodReceipt> {
        let done = PrepPeriodReceipt {
            id: "per9".to_owned(),
            company_id: input.company_id.clone(),
            name: input.name.trim().to_owned(),
            start_date: input.start_date.trim().to_owned(),
            end_date: input.end_date.trim().to_owned(),
            state: "open".to_owned(),
            version: 0,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(done),
            }
        })
    }

    fn confirm_prep_rate<'a>(
        &'a self,
        input: &'a PrepRateInput,
        _key: &'a str,
    ) -> Fut<'a, PrepRateReceipt> {
        let done = PrepRateReceipt {
            id: "rate9".to_owned(),
            currency: input.currency.clone(),
            effective_date: input.effective_date.trim().to_owned(),
            currency_per_usd: input.currency_per_usd.trim().to_owned(),
            confirmed_at: 200,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(done),
            }
        })
    }

    fn profiles_view<'a>(&'a self) -> Fut<'a, ProfileView> {
        let page = self.profiles.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn create_prep_profile<'a>(
        &'a self,
        _input: &'a PrepProfileInput,
        key: &'a str,
    ) -> Fut<'a, PrepCommand> {
        let done = PrepCommand {
            id: format!("mfg-accounting-{key}"),
            status: "draft".to_owned(),
            version: 1,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(done),
            }
        })
    }

    fn decide_prep_profile<'a>(
        &'a self,
        id: &'a str,
        input: &'a PrepDecisionInput,
        _key: &'a str,
    ) -> Fut<'a, PrepCommand> {
        let done = PrepCommand {
            id: id.to_owned(),
            status: match input.action.as_str() {
                "approve" => "approved",
                "reject" => "rejected",
                _ => "retired",
            }
            .to_owned(),
            version: input.expected_version + 1,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(done),
            }
        })
    }

    fn existing_view<'a>(&'a self) -> Fut<'a, ExistingView> {
        let page = self.existing.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn confirm_existing<'a>(
        &'a self,
        input: &'a ExistingConfirmInput,
        _key: &'a str,
    ) -> Fut<'a, PrepCommand> {
        let done = PrepCommand {
            id: input.company_id.clone(),
            status: "confirmed-existing".to_owned(),
            version: 1,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(done),
            }
        })
    }

    fn initial_view<'a>(&'a self, _selection: &'a InitialSelection) -> Fut<'a, InitialView> {
        let page = self.initial.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn initial_record<'a>(&'a self, id: &'a str) -> Fut<'a, InitialView> {
        let mut page = self.initial.clone();
        if id == "cnt1" {
            page.record = Some(initial_record_sample());
        }
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn initial_flow<'a>(&'a self, _id: &'a str) -> Fut<'a, InitialFlow> {
        let flow = self.flow.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(flow),
            }
        })
    }

    fn prepare_initial<'a>(
        &'a self,
        _input: &'a PrepareInitial,
        key: &'a str,
    ) -> Fut<'a, InitialReceipt> {
        let done = InitialReceipt {
            id: format!("count-{key}"),
            status: Some("draft".to_owned()),
            version: 1,
            journal_id: None,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(done),
            }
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
        let done = InitialReceipt {
            id: id.to_owned(),
            status: initial_expected_status(action).map(str::to_owned),
            version: expected_version + 1,
            journal_id: None,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(done),
            }
        })
    }

    fn create_master_warehouse<'a>(
        &'a self,
        _input: &'a MasterWarehouse,
        key: &'a str,
    ) -> Fut<'a, InitialReceipt> {
        let done = InitialReceipt {
            id: format!("warehouses-{key}"),
            status: None,
            version: 1,
            journal_id: None,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(done),
            }
        })
    }

    fn create_master_product<'a>(
        &'a self,
        _input: &'a MasterProduct,
        key: &'a str,
    ) -> Fut<'a, InitialReceipt> {
        let done = InitialReceipt {
            id: format!("products-{key}"),
            status: None,
            version: 1,
            journal_id: None,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(done),
            }
        })
    }

    fn assign_initial_flow<'a>(
        &'a self,
        id: &'a str,
        input: &'a FlowAssign,
        _key: &'a str,
    ) -> Fut<'a, InitialReceipt> {
        let done = InitialReceipt {
            id: id.to_owned(),
            status: None,
            version: input.expected_version + 1,
            journal_id: None,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(done),
            }
        })
    }
}

#[test]
fn mock_spec_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_specs()).expect("spec page");
    let rows = spec_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Widget A");
    assert_eq!(rows[0].sub, "make · approved");
    assert_eq!(rows[0].amount, "10.000");
    assert_eq!(pick_spec(&page, "spec2"), Pick::Show("spec2".to_owned()));
    assert_eq!(
        pick_spec(&page, "gone"),
        Pick::Missing("gone".to_owned())
    );
    let found = run(mock.get_spec("spec2")).expect("spec read");
    assert_eq!(found.map(|spec| spec.name), Some("Widget B".to_owned()));
    let absent = run(mock.get_spec("gone")).expect("missing read");
    assert_eq!(absent, None);
    assert!(find_spec(&page, "spec1").is_some());
}

#[test]
fn mock_scenario_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_scenarios()).expect("scenario page");
    let rows = scenario_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "scn1");
    assert_eq!(rows[0].sub, "calculated · 2026-09-01");
    assert_eq!(rows[0].amount, "25.000");
    assert_eq!(pick_scenario(&page, "scn1"), Pick::Show("scn1".to_owned()));
    assert_eq!(
        pick_scenario(&page, "nope"),
        Pick::Missing("nope".to_owned())
    );
    assert!(find_scenario(&page, "scn1").is_some());
    let found = run(mock.get_scenario("scn1")).expect("scenario read");
    assert_eq!(
        found.map(|scenario| scenario.specification_id),
        Some("spec1".to_owned())
    );
    assert_eq!(run(mock.get_scenario("nope")).expect("missing read"), None);
}

#[test]
fn mock_scenario_recommendations_scope_to_scenario() {
    let mock = Mock::sample();
    let page = run(mock.list_scenario_recommendations("scn1")).expect("recommendation page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, "rec1");
    let found = run(mock.get_recommendation("rec2")).expect("recommendation read");
    assert_eq!(
        found.map(|rec| rec.scenario_id),
        Some("scn-other".to_owned())
    );
    assert_eq!(run(mock.get_recommendation("gone")).expect("missing read"), None);
}

#[test]
fn mock_recommendation_selection_denies_foreign_and_empty_identity() {
    let mock = Mock::sample();
    let page = run(mock.list_scenario_recommendations("scn1")).expect("recommendation page");
    assert_eq!(
        pick_recommendation(&page, "rec1"),
        Pick::Show("rec1".to_owned())
    );
    assert_eq!(
        pick_recommendation(&page, "rec2"),
        Pick::Missing("rec2".to_owned())
    );
    assert_eq!(
        pick_recommendation(&page, ""),
        Pick::Missing(String::new())
    );
    let found = find_recommendation(&page, "rec1").expect("scoped recommendation");
    assert_eq!(found.scenario_id, "scn1");
    assert!(find_recommendation(&page, "rec2").is_none());
    let restored = run(mock.get_recommendation("rec1")).expect("recommendation read");
    assert_eq!(
        restored.map(|rec| (rec.id, rec.scenario_id)),
        Some(("rec1".to_owned(), "scn1".to_owned()))
    );
    let empty = RecommendationPage {
        items: Vec::new(),
        access: Access::none(),
    };
    assert_eq!(
        pick_recommendation(&empty, "rec1"),
        Pick::Missing("rec1".to_owned())
    );
}

#[test]
fn empty_pages_have_no_rows() {
    let specs = SpecPage {
        items: Vec::new(),
        access: Access::none(),
    };
    let scenarios = ScenarioPage {
        items: Vec::new(),
        access: Access::none(),
    };
    assert!(spec_rows(&specs).is_empty());
    assert!(scenario_rows(&scenarios).is_empty());
    assert_eq!(pick_spec(&specs, "x"), Pick::Missing("x".to_owned()));
    assert_eq!(pick_scenario(&scenarios, "x"), Pick::Missing("x".to_owned()));
}

#[test]
fn qty_formats_milli_units() {
    assert_eq!(qty(10_000), "10.000");
    assert_eq!(qty(0), "0.000");
    assert_eq!(qty(5), "0.005");
    assert_eq!(qty(-500), "-0.500");
    assert_eq!(qty(1_234_567_890), "1,234,567.890");
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&ManufacturingError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&ManufacturingError::Unauthorized));
    assert_eq!(
        error_line(&ManufacturingError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&ManufacturingError::NotFound));
    assert_eq!(
        error_line(&ManufacturingError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&ManufacturingError::Unavailable("down".to_owned())));
    assert!(!retryable(&ManufacturingError::Invalid("bad".to_owned())));
    assert!(error_line(&ManufacturingError::Forbidden).contains("permission"));
    assert!(!error_line(&ManufacturingError::Forbidden).contains("Sign-in required"));
    assert!(retryable(&ManufacturingError::Forbidden));
}

#[test]
fn ambiguous_errors_hold_the_submitted_change() {
    assert!(ambiguous(&ManufacturingError::Unavailable("down".to_owned())));
    assert!(!ambiguous(&ManufacturingError::Unauthorized));
    assert!(!ambiguous(&ManufacturingError::Forbidden));
    assert!(!ambiguous(&ManufacturingError::NotFound));
    assert!(!ambiguous(&ManufacturingError::Invalid("bad".to_owned())));
    assert!(!ambiguous(&ManufacturingError::Conflict("version".to_owned())));
    assert!(!HOLD_BLOCKED_TEXT.contains("discard"));
    assert!(HOLD_BLOCKED_TEXT.contains("definite"));
}

#[test]
fn hold_decision_retry_holds_and_deterministic_errors_release() {
    let prior = Some("draft-a".to_owned());
    let lost = ManufacturingError::Unavailable("lost".to_owned());
    assert_eq!(
        hold_decision(&prior, &"draft-a".to_owned(), "key-1", ambiguous(&lost)),
        HoldDecision::Reuse
    );
    assert_eq!(
        hold_decision(&prior, &"draft-b".to_owned(), "key-1", ambiguous(&lost)),
        HoldDecision::Blocked
    );
    assert_eq!(
        hold_decision(&prior, &"draft-a".to_owned(), "", ambiguous(&lost)),
        HoldDecision::Blocked
    );
    let refused = ManufacturingError::Forbidden;
    assert_eq!(
        hold_decision(&prior, &"draft-a".to_owned(), "key-1", ambiguous(&refused)),
        HoldDecision::Fresh
    );
    assert_eq!(
        hold_decision(&prior, &"draft-b".to_owned(), "key-1", ambiguous(&refused)),
        HoldDecision::Fresh
    );
    assert_eq!(
        hold_decision(&None::<String>, &"draft-a".to_owned(), "key-1", ambiguous(&lost)),
        HoldDecision::Fresh
    );
}

#[test]
fn discard_waits_for_definite_answer_before_new_key() {
    let prior = Some("draft-a".to_owned());
    let lost = ManufacturingError::Unavailable("lost".to_owned());
    assert!(!can_discard(Some(&lost), false));
    assert!(!can_discard(Some(&lost), true));
    assert!(!can_discard(None, false));
    assert_eq!(
        hold_decision(&prior, &"draft-a".to_owned(), "key-1", ambiguous(&lost)),
        HoldDecision::Reuse
    );
    assert_eq!(
        hold_decision(&prior, &"draft-b".to_owned(), "key-1", ambiguous(&lost)),
        HoldDecision::Blocked
    );
    for refused in [
        ManufacturingError::Unauthorized,
        ManufacturingError::Forbidden,
        ManufacturingError::NotFound,
        ManufacturingError::Invalid("bad".to_owned()),
        ManufacturingError::Conflict("version".to_owned()),
    ] {
        assert!(can_discard(Some(&refused), false));
        assert!(!can_discard(Some(&refused), true));
        assert_eq!(
            hold_decision(&prior, &"draft-b".to_owned(), "key-1", ambiguous(&refused)),
            HoldDecision::Fresh
        );
    }
}

#[test]
fn failed_mutation_retry_reuses_key_and_keeps_selection_after_permission_loss() {
    let draft = spec_draft();
    let (port, down) = down_port();
    let err = run(port.create_spec(&draft, "key-retry-2001")).expect_err("lost mutation");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    assert!(ambiguous(&err));
    let uncertain = panel_uncertain(false, false, Some(&err));
    assert!(uncertain);
    let prior = Some(draft.clone());
    assert_eq!(
        hold_decision(&prior, &draft, "key-retry-2001", uncertain),
        HoldDecision::Reuse
    );
    let mut changed = draft.clone();
    changed.name = "Widget B".to_owned();
    assert_eq!(
        hold_decision(&prior, &changed, "key-retry-2001", uncertain),
        HoldDecision::Blocked
    );
    assert!(!can_discard(Some(&err), false));
    let (port, retried) =
        ok_port(r#"{"data":{"id":"mfg-spec-key-retry-2001","status":"draft","version":1},"context":{}}"#);
    let done = run(port.create_spec(&draft, "key-retry-2001")).expect("retry with held key");
    assert_eq!(done.id, "mfg-spec-key-retry-2001");
    let lost_calls = down.calls();
    let retry_calls = retried.calls();
    assert_eq!(lost_calls.len(), 1);
    assert_eq!(retry_calls.len(), 1);
    assert_eq!(lost_calls[0].0, retry_calls[0].0);
    assert_eq!(
        header(&retry_calls[0].2, "idempotency-key"),
        Some("key-retry-2001")
    );
    let (port, refused_calls) = err_port(403, "FORBIDDEN", "No access");
    let refused = run(port.create_spec(&draft, "key-retry-2001")).expect_err("refused mutation");
    assert_eq!(refused, ManufacturingError::Forbidden);
    assert!(retryable(&refused));
    assert!(!ambiguous(&refused));
    assert_eq!(refused_calls.calls().len(), 1);
    let released = panel_uncertain(false, false, Some(&refused));
    assert!(!released);
    assert_eq!(
        hold_decision(&prior, &draft, "key-retry-2001", released),
        HoldDecision::Fresh
    );
    assert!(can_discard(Some(&refused), false));
    let mut mock = Mock::sample();
    let page = run(mock.list_specs()).expect("spec page before permission loss");
    assert_eq!(
        pick_spec(&page, "spec1"),
        Pick::Show("spec1".to_owned())
    );
    mock.access = Access::none();
    let after = run(mock.list_specs()).expect("spec page after permission loss");
    assert!(!after.access.write);
    assert_eq!(
        pick_spec(&after, "spec1"),
        Pick::Show("spec1".to_owned())
    );
    assert!(find_spec(&after, "spec1").is_some());
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(ManufacturingError::Unavailable("down".to_owned()));
    let err = run(mock.list_specs()).expect_err("page must fail");
    assert_eq!(err, ManufacturingError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpManufacturingPort<Rec> {
    HttpManufacturingPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            ),
        ],
        transport,
    )
    .with_context(ctx())
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

#[test]
fn http_list_specs_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"specifications":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_specs()).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/specifications"
    );
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment"),
        Some("asg1")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-revision"), Some("7"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment-version"),
        Some("3")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-department"), None);
}

#[test]
fn http_list_specs_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"specifications":[{"id":"spec1","name":"Widget A","mode":"make","output_product_id":"prod1","batch_quantity_milli":10000,"expected_yield_bps":9500,"status":"approved","version":3,"lines":[{"id":"l1"},{"id":"l2"}],"operations":[{"id":"o1"}]}]},"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_specs()).expect("page");
    assert_eq!(page.items.len(), 1);
    let spec = &page.items[0];
    assert_eq!(spec.id, "spec1");
    assert_eq!(spec.name, "Widget A");
    assert_eq!(spec.mode, "make");
    assert_eq!(spec.output_product_id, "prod1");
    assert_eq!(spec.batch_quantity_milli, 10_000);
    assert_eq!(spec.expected_yield_bps, 9_500);
    assert_eq!(spec.state, "approved");
    assert_eq!(spec.version, 3);
    assert_eq!(spec.line_count, 2);
    assert_eq!(spec.operation_count, 1);
}

#[test]
fn http_list_scenarios_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"scenarios":[{"id":"scn1","specification_id":"spec1","specification_version":3,"demand_quantity_milli":25000,"due_date":"2026-09-01","capacity_minutes":480,"status":"calculated","version":2,"shortages":[{"id":"s1"}]}],"recommendations":[],"resources":[],"calendar":[],"allocations":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_scenarios()).expect("page");
    assert_eq!(page.items.len(), 1);
    let scenario = &page.items[0];
    assert_eq!(scenario.id, "scn1");
    assert_eq!(scenario.specification_id, "spec1");
    assert_eq!(scenario.specification_version, 3);
    assert_eq!(scenario.demand_quantity_milli, 25_000);
    assert_eq!(scenario.due_date, "2026-09-01");
    assert_eq!(scenario.capacity_minutes, 480);
    assert_eq!(scenario.state, "calculated");
    assert_eq!(scenario.version, 2);
    assert_eq!(scenario.shortage_count, 1);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/workspace"
    );
}

#[test]
fn http_get_spec_reads_record_by_id() {
    let rec = Rec::new(
        200,
        r#"{"data":{"specifications":[{"id":"spec2","name":"Widget B","mode":"make","output_product_id":"prod2","batch_quantity_milli":2500,"expected_yield_bps":9000,"status":"draft","version":1,"lines":[],"operations":[]}]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let found = run(port.get_spec("spec2")).expect("spec record");
    let spec = found.expect("picked spec must be present");
    assert_eq!(spec.id, "spec2");
    assert_eq!(spec.name, "Widget B");
    assert_eq!(spec.output_product_id, "prod2");
    assert_eq!(spec.batch_quantity_milli, 2_500);
    assert_eq!(spec.state, "draft");
    assert_eq!(spec.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/specifications?specification=spec2"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_get_scenario_reads_record_by_id() {
    let rec = Rec::new(
        200,
        r#"{"data":{"scenarios":[{"id":"scn2","specification_id":"spec2","specification_version":1,"demand_quantity_milli":1000,"due_date":"2026-09-02","capacity_minutes":60,"status":"calculated","version":1,"shortages":[]},{"id":"scn1","specification_id":"spec1","specification_version":3,"demand_quantity_milli":25000,"due_date":"2026-09-01","capacity_minutes":480,"status":"calculated","version":2,"shortages":[{"id":"s1"}]}],"recommendations":[],"resources":[],"calendar":[],"allocations":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let found = run(port.get_scenario("scn1")).expect("scenario record");
    let scenario = found.expect("picked scenario must be present");
    assert_eq!(scenario.id, "scn1");
    assert_eq!(scenario.specification_id, "spec1");
    assert_eq!(scenario.specification_version, 3);
    assert_eq!(scenario.demand_quantity_milli, 25_000);
    assert_eq!(scenario.due_date, "2026-09-01");
    assert_eq!(scenario.capacity_minutes, 480);
    assert_eq!(scenario.state, "calculated");
    assert_eq!(scenario.shortage_count, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/workspace"
    );
}

#[test]
fn http_get_recommendation_reads_record_by_id() {
    let rec = Rec::new(
        200,
        r#"{"data":{"scenarios":[],"recommendations":[{"id":"rec2","scenario_id":"scn2","scenario_version":1,"recommended_quantity_milli":1000,"required_minutes":10,"feasible_date":"2026-08-21","status":"proposed","version":1},{"id":"rec1","scenario_id":"scn1","scenario_version":2,"recommended_quantity_milli":25000,"required_minutes":300,"feasible_date":"2026-08-20","status":"proposed","version":1}],"resources":[],"calendar":[],"allocations":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let found = run(port.get_recommendation("rec1")).expect("recommendation record");
    let recommendation = found.expect("picked recommendation must be present");
    assert_eq!(recommendation.id, "rec1");
    assert_eq!(recommendation.scenario_id, "scn1");
    assert_eq!(recommendation.scenario_version, 2);
    assert_eq!(recommendation.recommended_quantity_milli, 25_000);
    assert_eq!(recommendation.required_minutes, 300);
    assert_eq!(recommendation.feasible_date, "2026-08-20");
    assert_eq!(recommendation.state, "proposed");
    assert_eq!(recommendation.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/workspace"
    );
}

#[test]
fn http_list_scenario_recommendations_reads_by_scenario() {
    let rec = Rec::new(
        200,
        r#"{"data":{"scenarios":[{"id":"scn1","specification_id":"spec1","specification_version":3,"demand_quantity_milli":25000,"due_date":"2026-09-01","capacity_minutes":480,"status":"calculated","version":2,"shortages":[]}],"recommendations":[{"id":"rec2","scenario_id":"scn2","scenario_version":1,"recommended_quantity_milli":1000,"required_minutes":10,"feasible_date":"2026-08-21","status":"proposed","version":1},{"id":"rec1","scenario_id":"scn1","scenario_version":2,"recommended_quantity_milli":25000,"required_minutes":300,"feasible_date":"2026-08-20","status":"proposed","version":1}],"resources":[],"calendar":[],"allocations":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_scenario_recommendations("scn1")).expect("recommendation page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, "rec1");
    assert_eq!(page.items[0].scenario_id, "scn1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/workspace"
    );
}

#[test]
fn http_record_reads_escape_selector_ids() {
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_spec("spec/1")).expect("escaped spec read"),
        None
    );
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/specifications?specification=spec%2F1"
    );
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_recommendation("rec/1")).expect("escaped recommendation read"),
        None
    );
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/workspace"
    );
}

#[test]
fn http_get_records_missing_id_is_none() {
    let not_found = || {
        http(Rec::new(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        ))
    };
    assert_eq!(
        run(not_found().get_spec("gone")).expect("missing spec"),
        None
    );
    assert_eq!(
        run(not_found().get_scenario("gone")).expect("missing scenario"),
        None
    );
    assert_eq!(
        run(not_found().get_recommendation("gone")).expect("missing recommendation"),
        None
    );
    let err = run(not_found().list_scenario_recommendations("gone"))
        .expect_err("missing scenario recommendations must fail");
    assert_eq!(err, ManufacturingError::NotFound);
}

#[test]
fn http_exact_id_reads_missing_in_workspace_are_none() {
    let rec = Rec::new(
        200,
        r#"{"data":{"scenarios":[],"recommendations":[],"resources":[],"calendar":[],"allocations":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_scenario("gone")).expect("missing scenario in workspace"),
        None
    );
    assert_eq!(
        run(port.get_recommendation("gone")).expect("missing recommendation in workspace"),
        None
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/workspace"
    );
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/workspace"
    );
}

#[test]
fn http_get_records_transport_failure_is_error() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_spec("spec1")).expect_err("spec transport must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_scenario("scn1")).expect_err("scenario transport must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_recommendation("rec1")).expect_err("recommendation transport must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_scenario_recommendations("scn1"))
        .expect_err("scenario recommendations transport must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"UNAVAILABLE","message":"Reload the current BOM."}}"#,
    ));
    let err = run(port.get_spec("spec1")).expect_err("spec 503 must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("Reload the current BOM.".to_owned())
    );
}

#[test]
fn http_unauthorized_and_forbidden_map_distinctly() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_specs()).expect_err("must be unauthorized");
    assert_eq!(err, ManufacturingError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.list_scenarios()).expect_err("must be forbidden");
    assert_eq!(err, ManufacturingError::Forbidden);
}

#[test]
fn http_not_found_list_maps_to_error() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.list_specs()).expect_err("list 404 must fail");
    assert_eq!(err, ManufacturingError::NotFound);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.list_scenarios()).expect_err("list 404 must fail");
    assert_eq!(err, ManufacturingError::NotFound);
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_scenarios()).expect_err("must be unavailable");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"MANUFACTURING_BOM_SOURCE_INVALID","message":"Reload the current BOM."}}"#,
    ));
    let err = run(port.list_specs()).expect_err("must be unavailable");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("Reload the current BOM.".to_owned())
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpManufacturingPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_specs()).expect_err("empty slug must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("holding slug is required".to_owned())
    );
    let err = run(port.get_spec("spec1")).expect_err("empty slug must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_spec("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("specification id is required".to_owned())
    );
    let err = run(port.get_scenario("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("planning scenario id is required".to_owned())
    );
    let err = run(port.get_recommendation("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("recommendation id is required".to_owned())
    );
    let err = run(port.list_scenario_recommendations("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("planning scenario id is required".to_owned())
    );
}

#[test]
fn http_missing_collection_is_unavailable() {
    let port = http(Rec::new(200, r#"{"data":{},"context":{}}"#));
    let err = run(port.list_specs()).expect_err("missing specifications must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("missing specifications list".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"specifications":{}},"context":{}}"#,
    ));
    let err = run(port.list_specs()).expect_err("non-array specifications must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("missing specifications list".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"recommendations":[],"resources":[],"calendar":[],"allocations":[]},"context":{}}"#,
    ));
    let err = run(port.list_scenarios()).expect_err("missing scenarios must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("missing scenarios list".to_owned())
    );
    let port = http(Rec::new(200, r#"{"data":{},"context":{}}"#));
    let err = run(port.get_spec("spec1")).expect_err("derived spec must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("missing specifications list".to_owned())
    );
}

#[test]
fn http_malformed_rows_are_unavailable() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"specifications":[{"id":"spec1","name":"Widget A","mode":"make","output_product_id":"prod1","batch_quantity_milli":10000,"expected_yield_bps":9500,"status":"approved","version":3,"operations":[]}]},"context":{}}"#,
    ));
    let err = run(port.list_specs()).expect_err("spec without lines must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("malformed specification row".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"specifications":[{"name":"Widget A","mode":"make","output_product_id":"prod1","batch_quantity_milli":10000,"expected_yield_bps":9500,"status":"approved","version":3,"lines":[],"operations":[]}]},"context":{}}"#,
    ));
    let err = run(port.get_spec("spec1")).expect_err("derived spec without id must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("malformed specification row".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"specifications":[{"id":"spec1","name":"Widget A","mode":"make","output_product_id":"prod1","batch_quantity_milli":"10000","expected_yield_bps":9500,"status":"approved","version":3,"lines":[],"operations":[]}]},"context":{}}"#,
    ));
    let err = run(port.list_specs()).expect_err("string quantity must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("malformed specification row".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"scenarios":[{"id":"scn1","specification_id":"spec1","specification_version":3,"demand_quantity_milli":25000,"due_date":"2026-09-01","capacity_minutes":480,"status":"calculated","version":2}]},"context":{}}"#,
    ));
    let err = run(port.list_scenarios()).expect_err("scenario without shortages must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("malformed scenario row".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"scenarios":[{"id":"scn1","specification_id":"spec1","specification_version":3,"demand_quantity_milli":25000,"capacity_minutes":480,"status":"calculated","version":2,"shortages":[]}]},"context":{}}"#,
    ));
    let err = run(port.get_scenario("scn1")).expect_err("derived scenario without due date must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("malformed scenario row".to_owned())
    );
}

#[test]
fn http_get_records_denied_is_error_not_none() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.get_spec("spec1")).expect_err("denied spec read must fail");
    assert_eq!(err, ManufacturingError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_scenario("scn1")).expect_err("denied scenario read must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_recommendation("rec1")).expect_err("denied recommendation read must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_scenario_recommendations("scn1"))
        .expect_err("denied scenario recommendations must fail");
    assert_eq!(err, ManufacturingError::Unauthorized);
}

#[test]
fn http_scenario_detail_denied_and_stale_id_never_return_shortages() {
    let workspace = r#"{"data":{"scenarios":[{"id":"scn1","specification_id":"spec1","specification_version":3,"demand_quantity_milli":25000,"due_date":"2026-09-01","capacity_minutes":480,"status":"calculated","version":2,"shortages":[{"product_id":"mat1","required_milli":5000,"available_milli":2000,"incoming_milli":1000,"shortage_milli":2000}]}]}}"#;
    let port = http(Rec::new(200, workspace));
    let detail = run(port.scenario_detail("scn1")).expect("current scenario detail");
    assert_eq!(detail.scenario_id, "scn1");
    assert_eq!(detail.shortages.len(), 1);
    assert_eq!(detail.shortages[0].product_id, "mat1");
    let port = http(Rec::new(200, workspace));
    let stale = run(port.scenario_detail("scn-old"))
        .expect_err("stale scenario detail must fail");
    assert_eq!(stale, ManufacturingError::NotFound);
    assert!(!scenario_detail_denied(&stale));
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let denied = run(port.scenario_detail("scn1"))
        .expect_err("unauthorized scenario detail must fail");
    assert_eq!(denied, ManufacturingError::Unauthorized);
    assert!(scenario_detail_denied(&denied));
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let forbidden = run(port.scenario_detail("scn1"))
        .expect_err("forbidden scenario detail must fail");
    assert_eq!(forbidden, ManufacturingError::Forbidden);
    assert!(scenario_detail_denied(&forbidden));
    let port = http(Rec::down("connection refused"));
    let down = run(port.scenario_detail("scn1"))
        .expect_err("failed scenario detail reload must fail");
    assert_eq!(
        down,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    assert!(!scenario_detail_denied(&down));
}

#[test]
fn http_spec_detail_denied_and_stale_id_never_return_lines() {
    let workspace = r#"{"data":{"specifications":[{"id":"spec1","name":"Widget A","mode":"make","output_product_id":"prod1","batch_quantity_milli":10000,"expected_yield_bps":9500,"status":"approved","version":3,"lines":[{"specification_id":"spec1","product_id":"mat1","quantity_milli":5000,"substitution_group":null,"ordinal":0}],"operations":[]}]}}"#;
    let port = http(Rec::new(200, workspace));
    let detail = run(port.spec_detail("spec1")).expect("current spec detail");
    assert_eq!(detail.specification_id, "spec1");
    assert_eq!(detail.lines.len(), 1);
    assert_eq!(detail.lines[0].product_id, "mat1");
    assert_eq!(detail.lines[0].quantity_milli, 5000);
    let port = http(Rec::new(200, workspace));
    let stale = run(port.spec_detail("spec-old"))
        .expect_err("stale spec detail must fail");
    assert_eq!(
        stale,
        ManufacturingError::Unavailable("specification id mismatch".to_owned())
    );
    assert!(!spec_detail_denied(&stale));
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let denied = run(port.spec_detail("spec1"))
        .expect_err("unauthorized spec detail must fail");
    assert_eq!(denied, ManufacturingError::Unauthorized);
    assert!(spec_detail_denied(&denied));
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let forbidden = run(port.spec_detail("spec1"))
        .expect_err("forbidden spec detail must fail");
    assert_eq!(forbidden, ManufacturingError::Forbidden);
    assert!(spec_detail_denied(&forbidden));
    let port = http(Rec::down("connection refused"));
    let down = run(port.spec_detail("spec1"))
        .expect_err("failed spec detail reload must fail");
    assert_eq!(
        down,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    assert!(!spec_detail_denied(&down));
}

#[test]
fn http_record_reads_reject_mismatched_or_wrong_count_records() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"specifications":[{"id":"spec9","name":"Widget B","mode":"make","output_product_id":"prod2","batch_quantity_milli":2500,"expected_yield_bps":9000,"status":"draft","version":1,"lines":[],"operations":[]}]},"context":{}}"#,
    ));
    let err = run(port.get_spec("spec2")).expect_err("mismatched spec must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("specification id mismatch".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"specifications":[]},"context":{}}"#,
    ));
    let err = run(port.get_spec("spec2")).expect_err("empty spec record must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("malformed specification record".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"scenarios":[{"id":"scn9","specification_id":"spec1","specification_version":3,"demand_quantity_milli":25000,"due_date":"2026-09-01","capacity_minutes":480,"status":"calculated","version":2,"shortages":[]}]},"context":{}}"#,
    ));
    assert_eq!(
        run(port.get_scenario("scn1")).expect("foreign-only scenario is missing"),
        None
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"scenarios":[{"id":"scn1","specification_id":"spec1","specification_version":3,"demand_quantity_milli":25000,"due_date":"2026-09-01","capacity_minutes":480,"status":"calculated","version":2,"shortages":[]},{"id":"scn1","specification_id":"spec1","specification_version":3,"demand_quantity_milli":25000,"due_date":"2026-09-01","capacity_minutes":480,"status":"calculated","version":2,"shortages":[]}]},"context":{}}"#,
    ));
    let err = run(port.get_scenario("scn1")).expect_err("duplicate scenario must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("duplicate planning scenario record".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"recommendations":[{"id":"rec9","scenario_id":"scn1","scenario_version":2,"recommended_quantity_milli":25000,"required_minutes":300,"feasible_date":"2026-08-20","status":"proposed","version":1},{"id":"rec1","scenario_id":"scn1","scenario_version":2,"recommended_quantity_milli":25000,"required_minutes":300,"feasible_date":"2026-08-20","status":"proposed","version":1}]},"context":{}}"#,
    ));
    let found = run(port.get_recommendation("rec1")).expect("exact recommendation among others");
    assert_eq!(found.expect("picked recommendation").id, "rec1");
    let port = http(Rec::new(
        200,
        r#"{"data":{"recommendations":[{"id":"rec1","scenario_id":"scn1","scenario_version":2,"recommended_quantity_milli":25000,"required_minutes":300,"feasible_date":"2026-08-20","status":"proposed","version":1},{"id":"rec1","scenario_id":"scn1","scenario_version":2,"recommended_quantity_milli":25000,"required_minutes":300,"feasible_date":"2026-08-20","status":"proposed","version":1}]},"context":{}}"#,
    ));
    let err = run(port.get_recommendation("rec1")).expect_err("duplicate recommendation must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("duplicate recommendation record".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"scenarios":[{"id":"scn1","specification_id":"spec1","specification_version":3,"demand_quantity_milli":25000,"due_date":"2026-09-01","capacity_minutes":480,"status":"calculated","version":2,"shortages":[]}],"recommendations":[{"id":"rec1","scenario_id":"scn-other","scenario_version":2,"recommended_quantity_milli":25000,"required_minutes":300,"feasible_date":"2026-08-20","status":"proposed","version":1}]},"context":{}}"#,
    ));
    let page = run(port.list_scenario_recommendations("scn1"))
        .expect("foreign recommendations are filtered out");
    assert!(page.items.is_empty());
    let err = run(port.list_scenario_recommendations("gone"))
        .expect_err("missing scenario recommendations must fail");
    assert_eq!(err, ManufacturingError::NotFound);
}

#[test]
fn http_list_order_events_rejects_foreign_order_rows() {
    let port = http(Rec::new(
        200,
        r#"{"data":[{"id":"e1","order_id":"ord1","version":1,"action":"release","actor_id":"u1","reason":"planned","status":"planned","created_at":10}],"context":{}}"#,
    ));
    let page = run(port.list_order_events("ord1")).expect("matching order events");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].order_id, "ord1");
    let port = http(Rec::new(
        200,
        r#"{"data":[{"id":"e1","order_id":"ord2","version":1,"action":"release","actor_id":"u1","reason":"planned","status":"planned","created_at":10}],"context":{}}"#,
    ));
    let err = run(port.list_order_events("ord1")).expect_err("foreign order event must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("production event order mismatch".to_owned())
    );
}

#[test]
fn draft_spec_validates_and_builds_command() {
    let good = draft_spec(
        "Widget A", "bom", "prod1", "12.5", "9500", "prod2", "2.25", "", "", "", "", "",
    )
    .expect("valid spec draft");
    assert_eq!(good.name, "Widget A");
    assert_eq!(good.mode, "bom");
    assert_eq!(good.output_product_id, "prod1");
    assert_eq!(good.batch_quantity, "12.5");
    assert_eq!(good.expected_yield_bps, 9500);
    assert_eq!(good.lines.len(), 1);
    assert_eq!(good.lines[0].product_id, "prod2");
    assert_eq!(good.lines[0].quantity, "2.25");
    assert_eq!(good.lines[0].substitution_group, None);
    assert!(good.operations.is_empty());
    let with_op = draft_spec(
        "Widget A", "formula", "prod1", "10", "10000", "prod2", "1", "alt", "res1", "Mix",
        "15", "30",
    )
    .expect("valid spec draft with operation");
    assert_eq!(with_op.operations.len(), 1);
    assert_eq!(with_op.operations[0].resource_id, "res1");
    assert_eq!(with_op.operations[0].setup_minutes, 15);
    assert_eq!(with_op.operations[0].run_minutes_per_batch, 30);
    assert_eq!(with_op.lines[0].substitution_group.as_deref(), Some("alt"));
    let cases: Vec<[&str; 12]> = vec![
        ["A", "bom", "prod1", "10", "9500", "prod2", "1", "", "", "", "", ""],
        ["Widget", "other", "prod1", "10", "9500", "prod2", "1", "", "", "", "", ""],
        ["Widget", "bom", "", "10", "9500", "prod2", "1", "", "", "", "", ""],
        ["Widget", "bom", "prod1", "0", "9500", "prod2", "1", "", "", "", "", ""],
        ["Widget", "bom", "prod1", "10.0001", "9500", "prod2", "1", "", "", "", "", ""],
        ["Widget", "bom", "prod1", "10", "0", "prod2", "1", "", "", "", "", ""],
        ["Widget", "bom", "prod1", "10", "20001", "prod2", "1", "", "", "", "", ""],
        ["Widget", "bom", "prod1", "10", "9500", "prod1", "1", "", "", "", "", ""],
        ["Widget", "bom", "prod1", "10", "9500", "prod2", "x", "", "", "", "", ""],
        ["Widget", "bom", "prod1", "10", "9500", "prod2", "1", "", "res1", "", "", ""],
        ["Widget", "bom", "prod1", "10", "9500", "prod2", "1", "", "res1", "Mix", "-1", "30"],
        ["Widget", "bom", "prod1", "10", "9500", "prod2", "1", "", "res1", "Mix", "0", "0"],
    ];
    for case in cases {
        assert!(
            draft_spec(
                case[0], case[1], case[2], case[3], case[4], case[5], case[6], case[7], case[8],
                case[9], case[10], case[11],
            )
            .is_err(),
            "draft must fail for {case:?}"
        );
    }
}

#[test]
fn draft_calculate_validates_dates_quantities_and_capacity() {
    let good = draft_calculate("wh1", "spec1", 3, "25.5", "2026-09-01", "2026-08-01", "480", "")
        .expect("valid calculate draft");
    assert_eq!(good.comparison_scenario_id, None);
    assert_eq!(good.warehouse_id, "wh1");
    assert_eq!(good.specification_id, "spec1");
    assert_eq!(good.specification_version, 3);
    assert_eq!(good.demand_quantity, "25.5");
    assert_eq!(good.due_date, "2026-09-01");
    assert_eq!(good.start_date.as_deref(), Some("2026-08-01"));
    assert_eq!(good.capacity_minutes, 480);
    let minimal = draft_calculate("wh1", "spec1", 1, "1", "2024-02-29", "", "", "")
        .expect("leap day and empty optionals must pass");
    assert_eq!(minimal.capacity_minutes, 0);
    assert_eq!(minimal.start_date, None);
    assert!(date_ok("2024-02-29"));
    assert!(!date_ok("2026-02-29"));
    assert!(!date_ok("2026-13-01"));
    assert!(!date_ok("01-09-2026"));
    assert!(qty_text_ok("0.001"));
    assert!(!qty_text_ok("0"));
    assert!(!qty_text_ok("1.0001"));
    assert!(!qty_text_ok("-1"));
    assert!(reason_ok("ok reason"));
    assert!(!reason_ok("ab"));
    let bad: Vec<(&str, &str, i64, &str, &str, &str, &str)> = vec![
        ("", "spec1", 3, "10", "2026-09-01", "", ""),
        ("wh1", "", 3, "10", "2026-09-01", "", ""),
        ("wh1", "spec1", 0, "10", "2026-09-01", "", ""),
        ("wh1", "spec1", 3, "0", "2026-09-01", "", ""),
        ("wh1", "spec1", 3, "10", "2026-02-30", "", ""),
        ("wh1", "spec1", 3, "10", "2026-09-01", "2026-09-02", ""),
        ("wh1", "spec1", 3, "10", "2026-09-01", "", "-5"),
        ("wh1", "spec1", 3, "10", "2026-09-01", "", "x"),
    ];
    for case in bad {
        assert!(
            draft_calculate(
                case.0, case.1, case.2, case.3, case.4, case.5, case.6, "",
            )
            .is_err(),
            "calculate draft must fail for {case:?}"
        );
    }
}

#[test]
fn qty_text_rejects_trailing_dot_quantities() {
    assert!(!qty_text_ok("12."));
    assert!(!qty_text_ok("1."));
    assert!(!qty_text_ok("0."));
    assert!(!qty_text_ok(".5"));
    assert!(qty_text_ok("12"));
    assert!(qty_text_ok("12.5"));
    assert!(qty_text_ok("12.500"));
    assert!(draft_spec(
        "Widget A", "bom", "prod1", "12.", "9500", "prod2", "2.25", "", "", "", "", "",
    )
    .is_err());
    assert!(draft_spec(
        "Widget A", "bom", "prod1", "12.5", "9500", "prod2", "2.", "", "", "", "", "",
    )
    .is_err());
    assert!(
        draft_calculate("wh1", "spec1", 3, "25.", "2026-09-01", "", "", "").is_err()
    );
}

#[test]
fn state_gating_helpers_match_server_transitions() {
    assert_eq!(review_actions("draft"), vec!["approve", "reject"]);
    assert_eq!(review_actions("approved"), vec!["retire"]);
    assert!(review_actions("rejected").is_empty());
    assert!(review_actions("retired").is_empty());
    assert_eq!(rec_review_actions("proposed"), vec!["approve", "reject"]);
    assert!(rec_review_actions("approved").is_empty());
    assert!(can_cancel("calculated"));
    assert!(!can_cancel("cancelled"));
    assert!(can_cancel_order("planned"));
    assert!(can_cancel_order("reserved"));
    assert!(can_cancel_order("in_progress"));
    assert!(!can_cancel_order("awaiting_qc"));
    assert!(!can_cancel_order("in_production"));
    assert!(can_scrap_order("qc_failed"));
    assert!(!can_scrap_order("planned"));
    let page = SpecPage {
        items: vec![
            Spec {
                id: "s1".to_owned(),
                name: "A".to_owned(),
                mode: "bom".to_owned(),
                output_product_id: "p1".to_owned(),
                batch_quantity_milli: 1000,
                expected_yield_bps: 9000,
                state: "approved".to_owned(),
                version: 2,
                line_count: 1,
                operation_count: 0,
            },
            Spec {
                id: "s2".to_owned(),
                name: "B".to_owned(),
                mode: "bom".to_owned(),
                output_product_id: "p2".to_owned(),
                batch_quantity_milli: 1000,
                expected_yield_bps: 9000,
                state: "draft".to_owned(),
                version: 1,
                line_count: 1,
                operation_count: 0,
            },
        ],
        access: Access::none(),
    };
    let approved = approved_specs(&page);
    assert_eq!(approved.len(), 1);
    assert_eq!(approved[0].id, "s1");
}

#[test]
fn totals_and_order_event_helpers_use_loaded_rows() {
    let page = ScenarioPage {
        items: vec![
            Scenario {
                id: "s1".to_owned(),
                specification_id: "spec1".to_owned(),
                specification_version: 1,
                demand_quantity_milli: 10_000,
                due_date: "2026-09-01".to_owned(),
                capacity_minutes: 60,
                state: "calculated".to_owned(),
                version: 1,
                shortage_count: 2,
            },
            Scenario {
                id: "s2".to_owned(),
                specification_id: "spec1".to_owned(),
                specification_version: 1,
                demand_quantity_milli: 2500,
                due_date: "2026-09-02".to_owned(),
                capacity_minutes: 60,
                state: "calculated".to_owned(),
                version: 1,
                shortage_count: 1,
            },
        ],
        access: Access::none(),
    };
    assert_eq!(scenario_totals(&page), Some((12_500, 3)));
    let recs = RecommendationPage {
        items: vec![
            Recommendation {
                id: "r1".to_owned(),
                scenario_id: "s1".to_owned(),
                scenario_version: 1,
                recommended_quantity_milli: 1000,
                required_minutes: 10,
                feasible_date: "2026-08-01".to_owned(),
                state: "proposed".to_owned(),
                version: 1,
            },
            Recommendation {
                id: "r2".to_owned(),
                scenario_id: "s1".to_owned(),
                scenario_version: 1,
                recommended_quantity_milli: 1000,
                required_minutes: 10,
                feasible_date: "2026-08-01".to_owned(),
                state: "approved".to_owned(),
                version: 2,
            },
        ],
        access: Access::none(),
    };
    assert_eq!(proposed_count(&recs), 1);
    let events = OrderEventPage {
        items: vec![
            OrderEvent {
                id: "e2".to_owned(),
                order_id: "o1".to_owned(),
                version: 2,
                action: "reserve".to_owned(),
                actor_id: "u1".to_owned(),
                reason: "ready".to_owned(),
                status: "reserved".to_owned(),
                created_at: 20,
            detail: Default::default(),
            },
            OrderEvent {
                id: "e1".to_owned(),
                order_id: "o1".to_owned(),
                version: 1,
                action: "create".to_owned(),
                actor_id: "u1".to_owned(),
                reason: "planned".to_owned(),
                status: "planned".to_owned(),
                created_at: 10,
            detail: Default::default(),
            },
        ],
        access: Access::none(),
    };
    let current = order_current(&events).expect("current event");
    assert_eq!(current.id, "e2");
    assert_eq!(current.status, "reserved");
    let rows = order_event_rows(&events);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].id, "e1");
    assert_eq!(rows[1].id, "e2");
}

#[test]
fn http_create_and_calculate_post_real_commands() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"mfg-spec-key-create-0001","status":"draft","version":1},"context":{}}"#,
    );
    let port = http(rec.clone());
    let draft = CreateSpec {
        name: "Widget A".to_owned(),
        mode: "bom".to_owned(),
        output_product_id: "prod1".to_owned(),
        batch_quantity: "12.5".to_owned(),
        expected_yield_bps: 9500,
        lines: vec![SpecLine {
            product_id: "prod2".to_owned(),
            quantity: "2.25".to_owned(),
            substitution_group: Some("alt".to_owned()),
        }],
        operations: vec![SpecOp {
            resource_id: "res1".to_owned(),
            name: "Mix".to_owned(),
            setup_minutes: 15,
            run_minutes_per_batch: 30,
        }],
    };
    let done = run(port.create_spec(&draft, "key-create-0001")).expect("create spec");
    assert_eq!(done.id, "mfg-spec-key-create-0001");
    assert_eq!(done.status, "draft");
    assert_eq!(done.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""outputProductId":"prod1""#));
    assert!(calls[0].0.contains(r#""substitutionGroup":"alt""#));
    assert!(calls[0].0.contains(r#""runMinutesPerBatch":30"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/specifications"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("key-create-0001")
    );
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"plan-key-calc-00001","recommendationId":"plan-recommendation-key-calc-00001","status":"calculated","version":1,"feasibleDate":"2026-08-20","requiredMinutes":300,"shortages":[{"id":"x1"}]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let calc = CalculateScenario {
        warehouse_id: "wh1".to_owned(),
        specification_id: "spec1".to_owned(),
        specification_version: 3,
        demand_quantity: "25.5".to_owned(),
        due_date: "2026-09-01".to_owned(),
        start_date: Some("2026-08-01".to_owned()),
        capacity_minutes: 480,
        comparison_scenario_id: None,
    };
    let done = run(port.calculate_scenario(&calc, "key-calc-00001")).expect("calculate");
    assert_eq!(done.id, "plan-key-calc-00001");
    assert_eq!(done.recommendation_id, "plan-recommendation-key-calc-00001");
    assert_eq!(done.shortage_count, 1);
    assert_eq!(done.required_minutes, 300);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/scenarios"
    );
    assert!(calls[0].0.contains(r#""specificationVersion":3"#));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-calc-00001"));
}

#[test]
fn http_review_cancel_and_scrap_bind_receipts() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"rec1","status":"approved","version":2,"orderId":"ord1"},"context":{}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.review_recommendation("rec1", "approve", 1, "checked plan", "key-rec-000001"))
        .expect("review recommendation");
    assert_eq!(done.status, "approved");
    assert_eq!(done.order_id.as_deref(), Some("ord1"));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/recommendations/rec1"
    );
    assert!(calls[0].0.contains(r#""expectedVersion":1"#));
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"cancelled","version":3,"journalId":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.cancel_order("ord1", 2, "plan changed", "key-ord-000001"))
        .expect("cancel order");
    assert_eq!(done.version, 3);
    assert_eq!(done.journal_id, None);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/orders/ord1/cancel"
    );
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"cancelled","version":4,"journalId":"jr1"},"context":{}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.scrap_order("ord1", 3, "qc failed batch", "key-ord-000002"))
        .expect("scrap order");
    assert_eq!(done.journal_id.as_deref(), Some("jr1"));
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/orders/ord1/scrap"
    );
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"cancelled","version":9,"journalId":null},"context":{}}"#,
    );
    let port = http(rec);
    let err = run(port.cancel_order("ord1", 2, "plan changed", "key-ord-000003"))
        .expect_err("version mismatch must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable(
            "work order command result does not match the submitted change".to_owned()
        )
    );
}

#[test]
fn http_command_validation_stays_local() {
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.review_spec("spec1", "approve", 1, "ok", "key-valid-0001"))
        .expect_err("short reason must fail locally");
    assert!(matches!(err, ManufacturingError::Invalid(_)));
    let err = run(port.review_spec("spec1", "publish", 1, "good reason", "key-valid-0001"))
        .expect_err("bad action must fail locally");
    assert!(matches!(err, ManufacturingError::Invalid(_)));
    let err = run(port.review_spec("spec1", "approve", 0, "good reason", "key-valid-0001"))
        .expect_err("zero version must fail locally");
    assert!(matches!(err, ManufacturingError::Invalid(_)));
    let err = run(port.review_spec("spec1", "approve", 1, "good reason", "bad key!"))
        .expect_err("bad idempotency key must fail locally");
    assert!(matches!(err, ManufacturingError::Invalid(_)));
    let err = run(port.cancel_scenario("scn1", 1, "ab", "key-valid-0001"))
        .expect_err("short cancel reason must fail locally");
    assert!(matches!(err, ManufacturingError::Invalid(_)));
    let err = run(port.scrap_order("ord1", 1, "good reason", ""))
        .expect_err("empty idempotency key must fail locally");
    assert!(matches!(err, ManufacturingError::Invalid(_)));
    assert!(rec.calls().is_empty());
}

#[test]
fn css_uses_horizon_pulse_tokens_and_reduced_motion() {
    let css = include_str!("../src/manufacturing.css");
    assert!(css.contains("var(--ui-brand"));
    assert!(css.contains("var(--ui-card"));
    assert!(css.contains("var(--ui-line"));
    assert!(css.contains("var(--ui-muted"));
    assert!(css.contains("var(--ui-ink-strong"));
    assert!(css.contains("var(--ui-control-height"));
    assert!(css.contains("prefers-reduced-motion"));
    assert!(css.contains(":focus-visible"));
    assert!(!css.contains(".mfg-tile{cursor:pointer"));
    assert!(css.contains("button.mfg-row{cursor:pointer}"));
    assert!(css.contains("div.mfg-row{cursor:default}"));
    assert!(css.contains("var(--ui-radius-lg,12px)"));
    assert!(css.contains("var(--ui-radius-md,8px)"));
    assert!(css.contains("var(--ui-scrim,rgba(23,32,43,.45))"));
    assert!(css.contains("var(--ui-shadow-drawer,-8px 0 24px rgba(23,32,43,.25))"));
    assert!(!css.contains("border-radius:12px;"));
    assert!(!css.contains("border-radius:8px;"));
    assert!(!css.contains("background:rgba(23,32,43,.45);z-index:40"));
    assert!(!css.contains("box-shadow:-8px 0 24px rgba(23,32,43,.25);"));
}

#[test]
fn drawer_markup_is_modal_and_keyboard_operable() {
    let src = include_str!("../src/screens.rs");
    assert_eq!(src.matches("role: \"dialog\"").count(), 2);
    assert_eq!(src.matches("aria_modal: \"true\"").count(), 2);
    assert_eq!(src.matches("Key::Named(NamedKey::Escape)").count(), 4);
    assert_eq!(src.matches("class: \"mfg-scrim\"").count(), 2);
    assert!(src.contains("aria_label: \"Close new specification\""));
    assert!(src.contains("aria_label: \"Close new planning scenario\""));
    assert!(!src.contains("aria_hidden: \"true\""));
}

#[test]
fn http_without_context_sends_no_company_or_branch_headers() {
    let rec = Rec::new(200, r#"{"data":{"specifications":[]},"context":{}}"#);
    let port = HttpManufacturingPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
            ("x-erpx-workspace-branch".to_owned(), "staleb".to_owned()),
            ("x-erpx-workspace-department".to_owned(), "staled".to_owned()),
        ],
        rec.clone(),
    );
    let page = run(port.list_specs()).expect("page without context");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-revision"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment-version"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-department"), None);
    let rec = Rec::new(200, r#"{"data":{"specifications":[]},"context":{}}"#);
    let port = HttpManufacturingPort::new("", "acme", vec![], rec.clone());
    let page = run(port.list_specs()).expect("relative page without context");
    assert!(page.items.is_empty());
    assert_eq!(
        rec.calls()[0].1,
        "/api/v1/holdings/acme/manufacturing/specifications"
    );
}

#[test]
fn http_context_sends_branch_and_department() {
    let rec = Rec::new(200, r#"{"data":{"specifications":[]},"context":{}}"#);
    let context = Context::new(
        "co9",
        "asg9",
        11,
        5,
        Some("hnl".to_owned()),
        Some("plant-1".to_owned()),
    )
    .expect("full context");
    let port = HttpManufacturingPort::new("http://127.0.0.1:4100", "acme", vec![], rec.clone())
        .with_context(context);
    let page = run(port.list_specs()).expect("page with full context");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co9"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), Some("asg9"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-revision"), Some("11"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment-version"),
        Some("5")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("hnl"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-workspace-department"),
        Some("plant-1")
    );
}

#[test]
fn http_contexts_do_not_leak_between_ports() {
    let empty = r#"{"data":{"specifications":[]},"context":{}}"#;
    let rec_a = Rec::new(200, empty);
    let rec_b = Rec::new(200, empty);
    let port_a = HttpManufacturingPort::new("http://127.0.0.1:4100", "acme", vec![], rec_a.clone())
        .with_context(
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), Some("ops".to_owned()))
                .expect("context a"),
        );
    let port_b = HttpManufacturingPort::new("http://127.0.0.1:4100", "acme", vec![], rec_b.clone())
        .with_context(
            Context::new("co2", "asg2", 8, 4, Some("sin".to_owned()), Some("fin".to_owned()))
                .expect("context b"),
        );
    assert!(run(port_a.list_specs()).expect("page a").items.is_empty());
    assert!(run(port_b.list_specs()).expect("page b").items.is_empty());
    let head_a = &rec_a.calls()[0].2;
    let head_b = &rec_b.calls()[0].2;
    assert_eq!(header(head_a, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(head_a, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(header(head_a, "x-erpx-workspace-department"), Some("ops"));
    assert_eq!(header(head_b, "x-erpx-context-company"), Some("co2"));
    assert_eq!(header(head_b, "x-erpx-workspace-branch"), Some("sin"));
    assert_eq!(header(head_b, "x-erpx-workspace-department"), Some("fin"));
    assert_eq!(rec_a.calls()[0].1, rec_b.calls()[0].1);
}

#[test]
fn http_window_switch_rebinds_context_and_invalid_window_sends_nothing() {
    let rec = Rec::new(200, r#"{"data":{"specifications":[]},"context":{}}"#);
    let stale = || {
        vec![
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
            ("x-erpx-workspace-branch".to_owned(), "stale-b".to_owned()),
            ("x-erpx-workspace-department".to_owned(), "stale-d".to_owned()),
            ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
        ]
    };
    let win_a = HttpManufacturingPort::new("http://127.0.0.1:4100", "acme", stale(), rec.clone())
        .with_context(
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), Some("ops".to_owned()))
                .expect("window a context"),
        )
        .with_context_user("u-win-a");
    let win_b =
        HttpManufacturingPort::new("http://127.0.0.1:4100", "northstar", stale(), rec.clone())
            .with_context(
                Context::new("co2", "asg2", 8, 4, None, Some("fin".to_owned()))
                    .expect("window b context"),
            )
            .with_context_user("u-win-b");
    let invalid = HttpManufacturingPort::new("http://127.0.0.1:4100", "", stale(), rec.clone())
        .with_context(
            Context::new("co3", "asg3", 9, 5, Some("sin".to_owned()), Some("fin".to_owned()))
                .expect("invalid window context"),
        );
    assert!(run(win_a.list_specs()).expect("window a page").items.is_empty());
    assert!(run(win_b.list_specs()).expect("window b page").items.is_empty());
    let err = run(invalid.list_specs()).expect_err("empty holding slug must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("holding slug is required".to_owned())
    );
    assert_eq!(rec.calls().len(), 2);
    assert!(run(win_a.list_specs()).expect("window a revisit").items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    for (call, company, assignment, revision, version, branch, dept, user, slug) in [
        (
            &calls[0],
            "co1",
            "asg1",
            "7",
            "3",
            Some("bkk"),
            Some("ops"),
            "u-win-a",
            "acme",
        ),
        (
            &calls[1],
            "co2",
            "asg2",
            "8",
            "4",
            None,
            Some("fin"),
            "u-win-b",
            "northstar",
        ),
        (
            &calls[2],
            "co1",
            "asg1",
            "7",
            "3",
            Some("bkk"),
            Some("ops"),
            "u-win-a",
            "acme",
        ),
    ] {
        assert_eq!(
            call.1,
            format!(
                "http://127.0.0.1:4100/api/v1/holdings/{slug}/manufacturing/specifications"
            )
        );
        assert_eq!(header(&call.2, "x-erpx-context-company"), Some(company));
        assert_eq!(header(&call.2, "x-erpx-context-assignment"), Some(assignment));
        assert_eq!(header(&call.2, "x-erpx-context-revision"), Some(revision));
        assert_eq!(
            header(&call.2, "x-erpx-context-assignment-version"),
            Some(version)
        );
        assert_eq!(header(&call.2, "x-erpx-workspace-branch"), branch);
        assert_eq!(header(&call.2, "x-erpx-workspace-department"), dept);
        assert_eq!(
            call.2
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                .count(),
            1
        );
        assert_eq!(header(&call.2, "x-erpx-context-user"), Some(user));
    }
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"reserved","version":2,"journalId":null},"context":{}}"#,
    );
    let win_b = HttpManufacturingPort::new("http://127.0.0.1:4100", "northstar", stale(), rec.clone())
        .with_context(
            Context::new("co2", "asg2", 8, 4, None, Some("fin".to_owned()))
                .expect("window b write context"),
        )
        .with_context_user("u-win-b");
    let done = run(win_b.reserve_order(
        "ord1",
        1,
        1_900_000_000_000,
        "hold materials",
        None,
        "key-reserve-001",
    ))
    .expect("window b reserve");
    assert_eq!(done.status, "reserved");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/production"
    );
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""entity":"order""#));
    assert!(calls[0].0.contains(r#""action":"reserve""#));
    assert!(calls[0].0.contains(r#""expiresAt":1900000000000"#));
    for (name, value) in [
        ("x-erpx-context-company", Some("co2")),
        ("x-erpx-context-assignment", Some("asg2")),
        ("x-erpx-context-revision", Some("8")),
        ("x-erpx-context-assignment-version", Some("4")),
        ("x-erpx-workspace-branch", None),
        ("x-erpx-workspace-department", Some("fin")),
        ("x-erpx-context-user", Some("u-win-b")),
    ] {
        assert_eq!(
            calls[0]
                .2
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .count(),
            usize::from(value.is_some()),
            "{name} must appear exactly once or not at all"
        );
        assert_eq!(header(&calls[0].2, name), value, "{name} scope value");
    }
    assert!(
        !calls[0]
            .2
            .iter()
            .any(|(_, value)| matches!(value.as_str(), "stale" | "stale-b" | "stale-d" | "stale-user")),
        "no stale window header may leak into the reserve post"
    );
}

#[test]
fn http_context_user_stamp_reaches_specs_get_and_reserve_post_once() {
    let rec = Rec::new(200, r#"{"data":{"specifications":[]},"context":{}}"#);
    let port = HttpManufacturingPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-1");
    assert!(run(port.list_specs()).expect("page").items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0]
            .2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .count(),
        1
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u-1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"reserved","version":2,"journalId":null},"context":{}}"#,
    );
    let port = HttpManufacturingPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-1");
    let done = run(port.reserve_order(
        "ord1",
        1,
        1_900_000_000_000,
        "hold materials",
        None,
        "key-reserve-001",
    ))
    .expect("reserve order");
    assert_eq!(done.status, "reserved");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0]
            .2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .count(),
        1
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u-1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production"
    );
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""entity":"order""#));
    assert!(calls[0].0.contains(r#""action":"reserve""#));
    assert!(calls[0].0.contains(r#""expiresAt":1900000000000"#));
    for (name, value) in [
        ("x-erpx-context-company", Some("co1")),
        ("x-erpx-context-assignment", Some("asg1")),
        ("x-erpx-context-revision", Some("7")),
        ("x-erpx-context-assignment-version", Some("3")),
        ("x-erpx-workspace-branch", Some("bkk")),
        ("x-erpx-workspace-department", None),
        ("x-erpx-context-user", Some("u-1")),
    ] {
        assert_eq!(
            calls[0]
                .2
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .count(),
            usize::from(value.is_some()),
            "{name} must appear exactly once or not at all"
        );
        assert_eq!(header(&calls[0].2, name), value, "{name} scope value");
    }
    assert!(
        !calls[0]
            .2
            .iter()
            .any(|(_, value)| value == "stale-user"),
        "no stale user header may leak into the reserve post"
    );
    let rec = Rec::new(200, r#"{"data":{"specifications":[]},"context":{}}"#);
    let port = HttpManufacturingPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("");
    assert!(run(port.list_specs()).expect("page").items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0]
            .2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .count(),
        0
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), None);
    assert!(
        !calls[0]
            .2
            .iter()
            .any(|(_, value)| value == "stale-user"),
        "stale user must be removed when no valid replacement is stamped"
    );
}

#[test]
fn http_mixed_case_stale_context_user_absent_without_valid_replacement() {
    let empty = r#"{"data":{"specifications":[]},"context":{}}"#;
    let replacements: [Option<String>; 5] = [
        None,
        Some(String::new()),
        Some("bad\tuser".to_owned()),
        Some("usér".to_owned()),
        Some("a".repeat(257)),
    ];
    for replacement in replacements {
        let rec = Rec::new(200, empty);
        let mut port = HttpManufacturingPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("X-ErpX-ConText-User".to_owned(), "stale-user".to_owned())],
            rec.clone(),
        )
        .with_context(ctx());
        if let Some(user) = replacement {
            port = port.with_context_user(user);
        }
        assert!(run(port.list_specs()).expect("page").items.is_empty());
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0]
                .2
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                .count(),
            0
        );
        assert_eq!(header(&calls[0].2, "x-erpx-context-user"), None);
    }
    let rec = Rec::new(200, empty);
    let port = HttpManufacturingPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("X-ErpX-ConText-User".to_owned(), "stale-user".to_owned())],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-fresh");
    assert!(run(port.list_specs()).expect("page").items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0]
            .2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .count(),
        1
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u-fresh"));
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"reserved","version":2,"journalId":null},"context":{}}"#,
    );
    let port = HttpManufacturingPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("X-ErpX-ConText-User".to_owned(), "stale-user".to_owned())],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-fresh");
    let done = run(port.reserve_order(
        "ord1",
        1,
        1_900_000_000_000,
        "hold materials",
        None,
        "key-reserve-001",
    ))
    .expect("reserve order");
    assert_eq!(done.status, "reserved");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0]
            .2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .count(),
        1
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u-fresh"));
}

#[test]
fn http_sequential_user_switch_invalid_clears_then_valid_c_once() {
    let rec = Rec::new(200, r#"{"data":{"specifications":[]},"context":{}}"#);
    let port = HttpManufacturingPort::new("http://127.0.0.1:4100", "acme", vec![], rec.clone())
        .with_context(ctx())
        .with_context_user("actor-a")
        .with_context_user("bad\tuser");
    assert!(
        run(port.list_specs())
            .expect("page after invalid switch")
            .items
            .is_empty()
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0]
            .2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .count(),
        0
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let port = port.with_context_user("actor-c");
    assert!(
        run(port.list_specs())
            .expect("page after valid switch")
            .items
            .is_empty()
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[1]
            .2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .count(),
        1
    );
    assert_eq!(header(&calls[1].2, "x-erpx-context-user"), Some("actor-c"));
    assert_eq!(header(&calls[1].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_reserve_and_issue_post_real_commands() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"reserved","version":2,"journalId":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.reserve_order(
        "ord1",
        1,
        1_900_000_000_000,
        "hold materials",
        None,
        "key-reserve-001",
    ))
    .expect("reserve order");
    assert_eq!(done.status, "reserved");
    assert_eq!(done.version, 2);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production"
    );
    assert!(calls[0].0.contains(r#""entity":"order""#));
    assert!(calls[0].0.contains(r#""action":"reserve""#));
    assert!(calls[0].0.contains(r#""expiresAt":1900000000000"#));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-reserve-001"));
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"in_progress","version":3,"journalId":"jr-issue"},"context":{}}"#,
    );
    let port = http(rec.clone());
    let allocations = vec![MaterialAllocation {
        product_id: "prod1".to_owned(),
        lot_id: "lot1".to_owned(),
        quantity: "2.5".to_owned(),
        balance_version: 4,
    }];
    let done = run(port.issue_order(
        "ord1",
        2,
        "issue materials",
        Some("2026-12-18"),
        &allocations,
        "key-issue-00001",
    ))
    .expect("issue order");
    assert_eq!(done.status, "in_progress");
    assert_eq!(done.journal_id.as_deref(), Some("jr-issue"));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/orders/ord1/issue"
    );
    assert!(calls[0].0.contains(r#""materialLotAllocations":["#));
    assert!(calls[0].0.contains(r#""productId":"prod1""#));
    assert!(calls[0].0.contains(r#""lotId":"lot1""#));
    assert!(calls[0].0.contains(r#""quantity":"2.5""#));
    assert!(calls[0].0.contains(r#""balanceVersion":4"#));
    assert!(calls[0].0.contains(r#""entryDate":"2026-12-18""#));
}

#[test]
fn http_report_qc_rework_complete_post_real_commands() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"awaiting_qc","version":4,"journalId":"jr-report"},"context":{}}"#,
    );
    let port = http(rec.clone());
    let report = ReportOrder {
        output_quantity: "12.5".to_owned(),
        scrap_quantity: "0.25".to_owned(),
        labor_cost: "30.00".to_owned(),
        overhead_cost: "5.5".to_owned(),
    };
    let done = run(port.report_order("ord1", 3, "run finished", None, &report, "key-report-001"))
        .expect("report order");
    assert_eq!(done.status, "awaiting_qc");
    assert_eq!(done.journal_id.as_deref(), Some("jr-report"));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production"
    );
    assert!(calls[0].0.contains(r#""action":"report""#));
    assert!(calls[0].0.contains(r#""outputQuantity":"12.5""#));
    assert!(calls[0].0.contains(r#""laborCost":"30.00""#));
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"completed","version":5,"journalId":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    let allocations = vec![OutputAllocation {
        quantity: "12.5".to_owned(),
        lot_code: Some("FG-1".to_owned()),
        serial_number: None,
        expiry_date: Some("2027-06-30".to_owned()),
    }];
    let done = run(port.pass_qc_order(
        "ord1",
        4,
        "qc passed",
        None,
        &allocations,
        "key-passqc-0001",
    ))
    .expect("pass qc");
    assert_eq!(done.status, "completed");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/orders/ord1/pass-qc"
    );
    assert!(calls[0].0.contains(r#""outputLotAllocations":["#));
    assert!(calls[0].0.contains(r#""quantity":"12.5""#));
    assert!(calls[0].0.contains(r#""lotCode":"FG-1""#));
    assert!(calls[0].0.contains(r#""expiryDate":"2027-06-30""#));
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"qc_failed","version":5,"journalId":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.fail_qc_order("ord1", 4, "surface defects", None, "key-failqc-0001"))
        .expect("fail qc");
    assert_eq!(done.status, "qc_failed");
    assert!(rec.calls()[0].0.contains(r#""action":"fail-qc""#));
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"in_progress","version":6,"journalId":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.rework_order("ord1", 5, "rework defects", None, "key-rework-0001"))
        .expect("rework order");
    assert_eq!(done.status, "in_progress");
    assert!(rec.calls()[0].0.contains(r#""action":"rework""#));
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"in_progress","version":4,"journalId":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    let operation = CompleteOperation {
        operation_id: "op1".to_owned(),
        labor_minutes: 45,
        machine_minutes: 60,
    };
    let done = run(port.complete_order_operation(
        "ord1",
        3,
        "mixing done",
        None,
        &operation,
        "key-complete-01",
    ))
    .expect("complete operation");
    assert_eq!(done.status, "in_progress");
    let calls = rec.calls();
    assert!(calls[0].0.contains(r#""action":"complete-operation""#));
    assert!(calls[0].0.contains(r#""operationId":"op1""#));
    assert!(calls[0].0.contains(r#""laborMinutes":45"#));
    assert!(calls[0].0.contains(r#""machineMinutes":60"#));
}

#[test]
fn http_order_execution_receipts_bind_status_version_and_id() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"reserved","version":3,"journalId":null},"context":{}}"#,
    );
    let port = http(rec);
    let err = run(port.issue_order("ord1", 2, "issue materials", None, &[], "key-issue-00002"))
        .expect_err("wrong status must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable(
            "work order command result does not match the submitted change".to_owned()
        )
    );
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"other","status":"in_progress","version":3,"journalId":null},"context":{}}"#,
    );
    let port = http(rec);
    let err = run(port.issue_order("ord1", 2, "issue materials", None, &[], "key-issue-00003"))
        .expect_err("wrong id must fail");
    assert!(matches!(err, ManufacturingError::Unavailable(_)));
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"in_progress","version":3,"journalId":null},"context":{}}"#,
    );
    let port = http(rec);
    let err = run(port.issue_order("ord1", 2, "issue materials", None, &[], "key-issue-00006"))
        .expect_err("issue without journal must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable(
            "work order command result does not match the submitted change".to_owned()
        )
    );
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"awaiting_qc","version":9,"journalId":null},"context":{}}"#,
    );
    let port = http(rec);
    let report = ReportOrder {
        output_quantity: "1".to_owned(),
        scrap_quantity: "0".to_owned(),
        labor_cost: "0".to_owned(),
        overhead_cost: "0".to_owned(),
    };
    let err = run(port.report_order("ord1", 3, "run finished", None, &report, "key-report-002"))
        .expect_err("wrong version must fail");
    assert!(matches!(err, ManufacturingError::Unavailable(_)));
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"awaiting_qc","version":4,"journalId":"jr-report"},"context":{}}"#,
    );
    let port = http(rec);
    let err = run(port.report_order("ord1", 3, "run finished", None, &report, "key-report-9001"))
        .expect_err("journaled production receipt must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable(
            "work order command result does not match the submitted change".to_owned()
        )
    );
    let rec = Rec::new(403, r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#);
    let port = http(rec);
    let err = run(port.pass_qc_order("ord1", 4, "qc passed", None, &[], "key-passqc-0002"))
        .expect_err("denied pass must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
}

#[test]
fn http_reserve_order_rejects_stale_version_response() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"reserved","version":1,"journalId":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.reserve_order(
        "ord1",
        1,
        1_900_000_000_000,
        "hold materials",
        None,
        "key-reserve-9001",
    ))
    .expect_err("stale version must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable(
            "work order command result does not match the submitted change".to_owned()
        )
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_order_execution_validation_stays_local() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"reserved","version":2,"journalId":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    assert!(matches!(
        run(port.reserve_order("ord1", 1, 0, "hold materials", None, "key-reserve-002")),
        Err(ManufacturingError::Invalid(_))
    ));
    assert!(matches!(
        run(port.reserve_order("ord1", 0, 1_900_000_000_000, "hold materials", None, "key-reserve-003")),
        Err(ManufacturingError::Invalid(_))
    ));
    assert!(matches!(
        run(port.reserve_order("ord1", 1, 1_900_000_000_000, "no", None, "key-reserve-004")),
        Err(ManufacturingError::Invalid(_))
    ));
    let bad_allocations = vec![MaterialAllocation {
        product_id: "prod1".to_owned(),
        lot_id: "lot1".to_owned(),
        quantity: "2.5".to_owned(),
        balance_version: 0,
    }];
    assert!(matches!(
        run(port.issue_order("ord1", 1, "issue materials", None, &bad_allocations, "key-issue-00004")),
        Err(ManufacturingError::Invalid(_))
    ));
    let zero_report = ReportOrder {
        output_quantity: "0".to_owned(),
        scrap_quantity: "0".to_owned(),
        labor_cost: "0".to_owned(),
        overhead_cost: "0".to_owned(),
    };
    assert!(matches!(
        run(port.report_order("ord1", 1, "run finished", None, &zero_report, "key-report-003")),
        Err(ManufacturingError::Invalid(_))
    ));
    let bad_cost = ReportOrder {
        output_quantity: "1".to_owned(),
        scrap_quantity: "0".to_owned(),
        labor_cost: "1.234".to_owned(),
        overhead_cost: "0".to_owned(),
    };
    assert!(matches!(
        run(port.report_order("ord1", 1, "run finished", None, &bad_cost, "key-report-004")),
        Err(ManufacturingError::Invalid(_))
    ));
    let bad_operation = CompleteOperation {
        operation_id: "op1".to_owned(),
        labor_minutes: -1,
        machine_minutes: 0,
    };
    assert!(matches!(
        run(port.complete_order_operation("ord1", 1, "step done", None, &bad_operation, "key-complete-02")),
        Err(ManufacturingError::Invalid(_))
    ));
    assert!(matches!(
        run(port.fail_qc_order("ord1", 1, "qc failed", Some("2026-02-30"), "key-failqc-0002")),
        Err(ManufacturingError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn order_actions_labels_and_statuses_match_server() {
    assert_eq!(order_actions("planned"), vec!["reserve", "cancel"]);
    assert_eq!(order_actions("reserved"), vec!["issue", "cancel"]);
    assert_eq!(
        order_actions("in_progress"),
        vec!["complete-operation", "report", "cancel"]
    );
    assert_eq!(order_actions("awaiting_qc"), vec!["pass-qc", "fail-qc"]);
    assert_eq!(order_actions("qc_failed"), vec!["rework", "scrap"]);
    assert!(order_actions("completed").is_empty());
    assert!(order_actions("cancelled").is_empty());
    assert!(order_actions("unknown").is_empty());
    assert_eq!(order_action_label("reserve"), "Reserve materials");
    assert_eq!(order_action_label("issue"), "Issue materials");
    assert_eq!(order_action_label("pass-qc"), "Pass QC");
    assert_eq!(order_expected_status("reserve"), Some("reserved"));
    assert_eq!(order_expected_status("issue"), Some("in_progress"));
    assert_eq!(order_expected_status("report"), Some("awaiting_qc"));
    assert_eq!(order_expected_status("pass-qc"), Some("completed"));
    assert_eq!(order_expected_status("fail-qc"), Some("qc_failed"));
    assert_eq!(order_expected_status("rework"), Some("in_progress"));
    assert_eq!(
        order_expected_status("complete-operation"),
        Some("in_progress")
    );
    assert_eq!(order_expected_status("cancel"), Some("cancelled"));
    assert_eq!(order_expected_status("scrap"), Some("cancelled"));
    assert_eq!(order_expected_status("bogus"), None);
    assert!(can_cancel_order("planned"));
    assert!(can_cancel_order("in_progress"));
    assert!(!can_cancel_order("awaiting_qc"));
    assert!(can_scrap_order("qc_failed"));
    assert!(!can_scrap_order("awaiting_qc"));
}

#[test]
fn draft_report_complete_and_allocations_validate() {
    let report = draft_report("12.5", "0", "30.00", "5.5").expect("valid report");
    assert_eq!(report.output_quantity, "12.5");
    assert_eq!(report.scrap_quantity, "0");
    assert!(draft_report("0", "0", "0", "0").is_err());
    assert!(draft_report("1.", "0", "0", "0").is_err());
    assert!(draft_report("1", "1.2345", "0", "0").is_err());
    assert!(draft_report("1", "0", "1.234", "0").is_err());
    assert!(draft_report("1", "0", "0", "-1").is_err());
    let operation = draft_complete("op1", "45", "60").expect("valid operation");
    assert_eq!(operation.labor_minutes, 45);
    assert!(draft_complete("", "0", "0").is_err());
    assert!(draft_complete("op1", "-1", "0").is_err());
    assert!(draft_complete("op1", "1.5", "0").is_err());
    let materials = draft_material_allocations("prod1, lot1, 2.5, 4\nprod2,lot2,1,2\n")
        .expect("valid material lines");
    assert_eq!(materials.len(), 2);
    assert_eq!(materials[0].balance_version, 4);
    assert!(draft_material_allocations("").expect("empty lines").is_empty());
    assert!(draft_material_allocations("prod1,lot1,2.5").is_err());
    assert!(draft_material_allocations("prod1,lot1,0,4").is_err());
    assert!(draft_material_allocations("prod1,lot1,2.5,0").is_err());
    let outputs = draft_output_allocations("12.5, FG-1, , 2027-06-30\n1, , SN-9, \n")
        .expect("valid output lines");
    assert_eq!(outputs.len(), 2);
    assert_eq!(outputs[0].lot_code.as_deref(), Some("FG-1"));
    assert_eq!(outputs[0].expiry_date.as_deref(), Some("2027-06-30"));
    assert_eq!(outputs[1].serial_number.as_deref(), Some("SN-9"));
    assert_eq!(outputs[1].expiry_date, None);
    assert!(draft_output_allocations("").expect("empty output").is_empty());
    assert!(draft_output_allocations("12.5,FG-1,,2027-02-30").is_err());
    assert!(draft_output_allocations("0,FG-1,,").is_err());
}

#[test]
fn reserve_expiry_bounds_hold_minutes() {
    assert_eq!(reserve_expiry(1_000_000, 60), Some(1_000_000 + 3_600_000));
    assert_eq!(reserve_expiry(1_000_000, 1), Some(1_060_000));
    assert_eq!(reserve_expiry(0, 0), None);
    assert_eq!(reserve_expiry(0, -5), None);
    assert_eq!(reserve_expiry(0, 14_401), None);
    assert_eq!(reserve_expiry(i64::MAX, 1), None);
}

#[test]
fn mock_default_execution_is_unavailable() {
    let mock = Mock::sample();
    let err = run(mock.reserve_order("ord1", 1, 1_900_000_000_000, "hold materials", None, "key-reserve-005"))
        .expect_err("default reserve must refuse");
    assert_eq!(
        err,
        ManufacturingError::Invalid("work order reservation is unavailable here".to_owned())
    );
    let err = run(mock.issue_order("ord1", 1, "issue materials", None, &[], "key-issue-00005"))
        .expect_err("default issue must refuse");
    assert_eq!(
        err,
        ManufacturingError::Invalid("work order issue is unavailable here".to_owned())
    );
}

#[test]
fn http_pages_carry_context_permissions_and_role() {
    let rec = Rec::new(
        200,
        r#"{"data":{"specifications":[]},"context":{"permissions":["records.read","records.write"],"role":"planner"}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_specs()).expect("page");
    assert!(page.access.read);
    assert!(page.access.can_write());
    assert!(!page.access.can_review());
    assert_eq!(page.access.role.as_deref(), Some("planner"));
    let seen = run(port.access()).expect("cached access");
    assert_eq!(seen, page.access);
    let rec = Rec::new(
        200,
        r#"{"data":{"scenarios":[],"recommendations":[],"resources":[],"calendar":[],"allocations":[]},"context":{"permissions":["records.read","records.review"],"role":"reviewer"}}"#,
    );
    let port = http(rec);
    let page = run(port.list_scenarios()).expect("scenario page");
    assert!(page.access.can_review());
    assert!(!page.access.can_write());
    assert_eq!(page.access.role.as_deref(), Some("reviewer"));
}

#[test]
fn http_access_defaults_to_none_without_permissions() {
    let rec = Rec::new(200, r#"{"data":{"specifications":[]},"context":{}}"#);
    let port = http(rec.clone());
    let page = run(port.list_specs()).expect("page");
    assert_eq!(page.access, Access::none());
    let error = run(port.access()).expect_err("empty context access");
    assert!(matches!(error, ManufacturingError::Unavailable(_)));
    let retry = run(port.access()).expect_err("empty context retry");
    assert!(matches!(retry, ManufacturingError::Unavailable(_)));
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/specifications"
    );
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/orders"
    );
    assert_eq!(calls[2].0, "GET");
    assert_eq!(
        calls[2].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/orders"
    );
    let rec = Rec::new(
        200,
        r#"{"data":{"specifications":[]},"context":{"role":"planner"}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_specs()).expect("page without permissions");
    assert_eq!(page.access, Access::none());
    let error = run(port.access()).expect_err("role only access");
    assert!(matches!(error, ManufacturingError::Unavailable(_)));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/orders"
    );
}

#[test]
fn http_access_does_not_leak_between_ports() {
    let rec_a = Rec::new(
        200,
        r#"{"data":{"specifications":[]},"context":{"permissions":["records.write"],"role":"planner"}}"#,
    );
    let rec_b = Rec::new(
        200,
        r#"{"data":{"orders":[]},"context":{"permissions":["records.review"],"role":"reviewer"}}"#,
    );
    let port_a = http(rec_a.clone());
    let port_b = http(rec_b.clone());
    let stamp_a = Access {
        read: false,
        write: true,
        review: false,
        role: Some("planner".to_owned()),
    };
    let page_a = run(port_a.list_specs()).expect("page a");
    assert_eq!(page_a.access, stamp_a);
    assert!(page_a.access.can_write());
    assert!(!page_a.access.read);
    let stamp_b = Access {
        read: false,
        write: false,
        review: true,
        role: Some("reviewer".to_owned()),
    };
    assert_eq!(
        run(port_b.access()).expect("fresh port b primes own orders"),
        stamp_b
    );
    assert!(!stamp_b.read);
    let calls_b = rec_b.calls();
    assert_eq!(calls_b.len(), 1);
    assert_eq!(calls_b[0].0, "GET");
    assert_eq!(
        calls_b[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/orders"
    );
    assert_eq!(run(port_a.access()).expect("port a warm"), stamp_a);
    assert_eq!(rec_a.calls().len(), 1);
    assert_eq!(run(port_b.access()).expect("port b warm"), stamp_b);
    assert_eq!(rec_b.calls().len(), 1);
}

#[test]
fn access_gating_helpers_follow_server_permissions() {
    let none = Access::none();
    assert!(!none.can_write() && !none.can_review());
    assert!(create_note(&none, "specifications").is_some());
    assert!(spec_review_note(&none, "draft").is_some());
    assert!(spec_review_note(&none, "retired").is_none());
    assert!(spec_review_note(&none, "approved").is_some());
    assert!(rec_review_note(&none, "proposed").is_some());
    assert!(rec_review_note(&none, "approved").is_none());
    assert!(scenario_cancel_note(&none, "calculated").is_some());
    assert!(scenario_cancel_note(&none, "cancelled").is_none());
    assert!(allowed_order_actions(&none, "planned").is_empty());
    assert!(allowed_order_actions(&none, "awaiting_qc").is_empty());
    assert!(order_note(&none, "pass-qc")
        .expect("pass note")
        .contains("records.review"));
    assert!(order_note(&none, "reserve")
        .expect("reserve note")
        .contains("records.write"));
    let writer = Access {
        read: true,
        write: true,
        review: false,
        role: None,
    };
    assert!(create_note(&writer, "specifications").is_none());
    assert!(!review_access_ok(&writer));
    assert!(spec_review_note(&writer, "draft")
        .expect("writer spec review note")
        .contains("records.review"));
    assert!(rec_review_note(&writer, "proposed")
        .expect("writer rec review note")
        .contains("records.write"));
    assert_eq!(
        allowed_order_actions(&writer, "planned"),
        vec!["reserve", "cancel"]
    );
    assert!(allowed_order_actions(&writer, "awaiting_qc").is_empty());
    assert!(allowed_order_actions(&writer, "qc_failed").contains(&"rework"));
    assert!(!allowed_order_actions(&writer, "qc_failed").contains(&"scrap"));
    assert!(order_access_ok(&writer, "issue"));
    assert!(!order_access_ok(&writer, "pass-qc"));
    assert!(!order_access_ok(&writer, "fail-qc"));
    assert!(!order_access_ok(&writer, "scrap"));
    assert!(order_note(&writer, "fail-qc")
        .expect("fail note")
        .contains("records.review"));
    let reviewer = Access {
        read: true,
        write: false,
        review: true,
        role: None,
    };
    assert_eq!(
        allowed_order_actions(&reviewer, "awaiting_qc"),
        vec!["pass-qc", "fail-qc"]
    );
    assert_eq!(allowed_order_actions(&reviewer, "qc_failed"), vec!["scrap"]);
    assert!(allowed_order_actions(&reviewer, "planned").is_empty());
    assert!(order_access_ok(&reviewer, "fail-qc"));
    assert!(order_note(&reviewer, "reserve").is_some());
    assert!(order_note(&reviewer, "pass-qc").is_none());
    assert!(order_note(&reviewer, "fail-qc").is_none());
    assert!(create_note(&reviewer, "planning scenarios").is_some());
    assert!(!review_access_ok(&reviewer));
    assert!(spec_review_note(&reviewer, "draft").is_some());
    assert!(rec_review_note(&reviewer, "proposed").is_some());
    let full = Access {
        read: true,
        write: true,
        review: true,
        role: Some("admin".to_owned()),
    };
    assert_eq!(
        allowed_order_actions(&full, "in_progress"),
        vec!["complete-operation", "report", "cancel"]
    );
    assert!(order_note(&full, "scrap").is_none());
    assert!(scenario_cancel_note(&full, "calculated").is_none());
    assert!(review_access_ok(&full));
    assert!(spec_review_note(&full, "draft").is_none());
    assert!(rec_review_note(&full, "proposed").is_none());
}

#[test]
fn mock_access_and_pages_carry_sample_access() {
    let mock = Mock::sample();
    let access = run(mock.access()).expect("mock access");
    assert!(access.can_write() && access.can_review());
    assert_eq!(access.role.as_deref(), Some("planner"));
    let page = run(mock.list_specs()).expect("mock specs");
    assert_eq!(page.access, access);
}

fn order_page(status: &str, access: Access) -> OrderEventPage {
    OrderEventPage {
        items: vec![OrderEvent {
            id: "e9".to_owned(),
            order_id: "ord9".to_owned(),
            version: 4,
            action: "report".to_owned(),
            actor_id: "op1".to_owned(),
            reason: "output ready".to_owned(),
            status: status.to_owned(),
            created_at: 42,
        detail: Default::default(),
        }],
        access,
    }
}

#[test]
fn order_actions_for_gates_page_by_current_status_and_role() {
    let writer = Access {
        read: true,
        write: true,
        review: false,
        role: None,
    };
    let reviewer = Access {
        read: true,
        write: false,
        review: true,
        role: None,
    };
    let full = Access {
        read: true,
        write: true,
        review: true,
        role: Some("admin".to_owned()),
    };
    assert_eq!(
        order_actions_for(&order_page("planned", writer.clone())),
        vec!["reserve", "cancel"]
    );
    assert!(order_actions_for(&order_page("planned", reviewer.clone())).is_empty());
    assert_eq!(
        order_actions_for(&order_page("awaiting_qc", reviewer.clone())),
        vec!["pass-qc", "fail-qc"]
    );
    assert!(order_actions_for(&order_page("awaiting_qc", writer.clone())).is_empty());
    assert_eq!(
        order_actions_for(&order_page("qc_failed", full.clone())),
        vec!["rework", "scrap"]
    );
    assert!(order_actions_for(&order_page("completed", full.clone())).is_empty());
    assert!(order_actions_for(&order_page("planned", Access::none())).is_empty());
    let mut multi = order_page("awaiting_qc", full.clone());
    multi.items.push(OrderEvent {
        id: "e10".to_owned(),
        order_id: "ord9".to_owned(),
        version: 5,
        action: "fail-qc".to_owned(),
        actor_id: "qc1".to_owned(),
        reason: "defect found".to_owned(),
        status: "qc_failed".to_owned(),
        created_at: 43,
    detail: Default::default(),
    });
    assert_eq!(order_actions_for(&multi), vec!["rework", "scrap"]);
    let empty = OrderEventPage {
        items: Vec::new(),
        access: full,
    };
    assert!(order_actions_for(&empty).is_empty());
}

#[test]
fn mock_order_events_feed_record_panel_actions() {
    let mock = Mock::sample();
    let page = run(mock.list_order_events("ord1")).expect("order events");
    assert_eq!(page.items.len(), 1);
    let current = order_current(&page).expect("current event");
    assert_eq!(current.status, "planned");
    assert_eq!(current.version, 1);
    assert_eq!(order_actions_for(&page), vec!["reserve", "cancel"]);
    let missing = run(mock.list_order_events("ord-gone")).expect("missing order events");
    assert!(missing.items.is_empty());
    assert!(order_current(&missing).is_none());
    assert!(order_actions_for(&missing).is_empty());
}

#[test]
fn http_order_events_carry_review_only_access_gate() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"e1","order_id":"ord1","version":2,"action":"report","actor_id":"op1","reason":"output ready","status":"awaiting_qc","created_at":10}],"context":{"permissions":["records.read","records.review"],"role":"inspector"}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_order_events("ord1")).expect("order events");
    assert!(page.access.can_review());
    assert!(!page.access.can_write());
    assert_eq!(page.access.role.as_deref(), Some("inspector"));
    assert_eq!(order_actions_for(&page), vec!["pass-qc", "fail-qc"]);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/orders/ord1/events"
    );
}

fn ok_port(body: &str) -> (HttpManufacturingPort<Rec>, Rec) {
    let rec = Rec::new(200, body);
    let port = http(rec.clone());
    (port, rec)
}

fn err_port(status: u16, code: &str, message: &str) -> (HttpManufacturingPort<Rec>, Rec) {
    let rec = Rec::new(
        status,
        &format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#),
    );
    let port = http(rec.clone());
    (port, rec)
}

fn down_port() -> (HttpManufacturingPort<Rec>, Rec) {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    (port, rec)
}

#[derive(Clone)]
struct SeqRec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    replies: Arc<Mutex<Vec<(u16, String)>>>,
}

impl SeqRec {
    fn new(replies: Vec<(u16, &str)>) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            replies: Arc::new(Mutex::new(
                replies
                    .into_iter()
                    .map(|(status, body)| (status, body.to_owned()))
                    .collect(),
            )),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }

    fn next_reply(&self) -> Result<TransportResponse, String> {
        let mut replies = self.replies.lock().expect("replies lock");
        if replies.is_empty() {
            return Err("no scripted reply".to_owned());
        }
        let (status, body) = replies.remove(0);
        Ok(TransportResponse { status, body })
    }

    fn log_call(&self, tag: String, url: &str, headers: &[(String, String)]) {
        self.log
            .lock()
            .expect("log lock")
            .push((tag, url.to_owned(), headers.to_vec()));
    }
}

impl Transport for SeqRec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log_call("GET".to_owned(), url, headers);
        self.next_reply()
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log_call(format!("POST {body}"), url, headers);
        self.next_reply()
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log_call(format!("PATCH {body}"), url, headers);
        self.next_reply()
    }
}

fn seq_http(transport: SeqRec) -> HttpManufacturingPort<SeqRec> {
    HttpManufacturingPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            ),
        ],
        transport,
    )
    .with_context(ctx())
}

fn spec_draft() -> CreateSpec {
    CreateSpec {
        name: "Widget A".to_owned(),
        mode: "bom".to_owned(),
        output_product_id: "prod1".to_owned(),
        batch_quantity: "12.5".to_owned(),
        expected_yield_bps: 9500,
        lines: vec![SpecLine {
            product_id: "prod2".to_owned(),
            quantity: "2.25".to_owned(),
            substitution_group: Some("alt".to_owned()),
        }],
        operations: vec![SpecOp {
            resource_id: "res1".to_owned(),
            name: "Mix".to_owned(),
            setup_minutes: 15,
            run_minutes_per_batch: 30,
        }],
    }
}

fn calc_draft() -> CalculateScenario {
    CalculateScenario {
        warehouse_id: "wh1".to_owned(),
        specification_id: "spec1".to_owned(),
        specification_version: 3,
        demand_quantity: "25.5".to_owned(),
        due_date: "2026-09-01".to_owned(),
        start_date: Some("2026-08-01".to_owned()),
        capacity_minutes: 480,
        comparison_scenario_id: None,
    }
}

fn report_draft() -> ReportOrder {
    ReportOrder {
        output_quantity: "12.5".to_owned(),
        scrap_quantity: "0.25".to_owned(),
        labor_cost: "30.00".to_owned(),
        overhead_cost: "5.5".to_owned(),
    }
}

fn op_draft() -> CompleteOperation {
    CompleteOperation {
        operation_id: "op1".to_owned(),
        labor_minutes: 45,
        machine_minutes: 60,
    }
}

fn mat_allocs() -> Vec<MaterialAllocation> {
    vec![MaterialAllocation {
        product_id: "prod1".to_owned(),
        lot_id: "lot1".to_owned(),
        quantity: "2.5".to_owned(),
        balance_version: 4,
    }]
}

fn out_allocs() -> Vec<OutputAllocation> {
    vec![OutputAllocation {
        quantity: "12.5".to_owned(),
        lot_code: Some("FG-1".to_owned()),
        serial_number: Some("SN-1".to_owned()),
        expiry_date: Some("2027-06-30".to_owned()),
    }]
}

#[test]
fn http_create_spec_write_paths() {
    let draft = spec_draft();
    let (port, rec) = ok_port(r#"{"data":{"id":"mfg-spec-key-create-1001","status":"draft","version":1},"context":{}}"#);
    let done = run(port.create_spec(&draft, "key-create-1001")).expect("create spec");
    assert_eq!(done.id, "mfg-spec-key-create-1001");
    assert_eq!(done.status, "draft");
    assert_eq!(done.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""name":"Widget A""#));
    assert!(calls[0].0.contains(r#""mode":"bom""#));
    assert!(calls[0].0.contains(r#""outputProductId":"prod1""#));
    assert!(calls[0].0.contains(r#""batchQuantity":"12.5""#));
    assert!(calls[0].0.contains(r#""expectedYieldBps":9500"#));
    assert!(calls[0].0.contains(r#""productId":"prod2""#));
    assert!(calls[0].0.contains(r#""quantity":"2.25""#));
    assert!(calls[0].0.contains(r#""substitutionGroup":"alt""#));
    assert!(calls[0].0.contains(r#""resourceId":"res1""#));
    assert!(calls[0].0.contains(r#""setupMinutes":15"#));
    assert!(calls[0].0.contains(r#""runMinutesPerBatch":30"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/specifications"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-create-1001"));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    let (port, rec) = err_port(422, "VALIDATION", "batch quantity is required");
    let err = run(port.create_spec(&draft, "key-create-1002")).expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("batch quantity is required".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.create_spec(&draft, "key-create-1003")).expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.create_spec(&draft, "key-create-1004")).expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-create-1004"));
    let (port, rec) = ok_port("{}");
    let err = run(port.create_spec(&draft, "bad key!")).expect_err("bad key must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("Use a valid Idempotency-Key for this action.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_review_spec_write_paths() {
    let (port, rec) =
        ok_port(r#"{"data":{"id":"spec2","status":"approved","version":2},"context":{}}"#);
    let done = run(port.review_spec("spec2", "approve", 1, "looks correct", "key-review-1001"))
        .expect("review spec");
    assert_eq!(done.id, "spec2");
    assert_eq!(done.status, "approved");
    assert_eq!(done.version, 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""action":"approve""#));
    assert!(calls[0].0.contains(r#""expectedVersion":1"#));
    assert!(calls[0].0.contains(r#""reason":"looks correct""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/specifications/spec2"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-review-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "specification is not reviewable");
    let err = run(port.review_spec("spec2", "approve", 1, "looks correct", "key-review-1002"))
        .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("specification is not reviewable".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.review_spec("spec2", "approve", 1, "looks correct", "key-review-1003"))
        .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.review_spec("spec2", "approve", 1, "looks correct", "key-review-1004"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-review-1004"));
    let (port, rec) =
        ok_port(r#"{"data":{"id":"spec2","status":"rejected","version":2},"context":{}}"#);
    let done = run(port.review_spec("spec2", "reject", 1, "needs rework", "key-review-1006"))
        .expect("reject spec");
    assert_eq!(done.id, "spec2");
    assert_eq!(done.status, "rejected");
    assert_eq!(done.version, 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""action":"reject""#));
    assert!(calls[0].0.contains(r#""expectedVersion":1"#));
    assert!(calls[0].0.contains(r#""reason":"needs rework""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/specifications/spec2"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-review-1006"));
    let (port, rec) = err_port(409, "CONFLICT", "specification version changed");
    let err = run(port.review_spec("spec2", "approve", 1, "looks correct", "key-review-1007"))
        .expect_err("409 must fail");
    assert_eq!(
        err,
        ManufacturingError::Conflict("specification version changed".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some("key-review-1007")
    );
    let (port, rec) = ok_port("{}");
    let err = run(port.review_spec("", "approve", 1, "looks correct", "key-review-1005"))
        .expect_err("empty id must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("specification id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_calculate_scenario_write_paths() {
    let calc = calc_draft();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"plan-key-calc-1001","recommendationId":"plan-recommendation-key-calc-1001","status":"calculated","version":1,"feasibleDate":"2026-08-20","requiredMinutes":300,"shortages":[{"id":"x1"},{"id":"x2"}]},"context":{}}"#,
    );
    let done = run(port.calculate_scenario(&calc, "key-calc-1001")).expect("calculate scenario");
    assert_eq!(done.id, "plan-key-calc-1001");
    assert_eq!(done.recommendation_id, "plan-recommendation-key-calc-1001");
    assert_eq!(done.status, "calculated");
    assert_eq!(done.version, 1);
    assert_eq!(done.feasible_date, "2026-08-20");
    assert_eq!(done.required_minutes, 300);
    assert_eq!(done.shortage_count, 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""warehouseId":"wh1""#));
    assert!(calls[0].0.contains(r#""specificationId":"spec1""#));
    assert!(calls[0].0.contains(r#""specificationVersion":3"#));
    assert!(calls[0].0.contains(r#""demandQuantity":"25.5""#));
    assert!(calls[0].0.contains(r#""dueDate":"2026-09-01""#));
    assert!(calls[0].0.contains(r#""startDate":"2026-08-01""#));
    assert!(calls[0].0.contains(r#""capacityMinutes":480"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/scenarios"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-calc-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "specification is not approved");
    let err = run(port.calculate_scenario(&calc, "key-calc-1002")).expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("specification is not approved".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.calculate_scenario(&calc, "key-calc-1003")).expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.calculate_scenario(&calc, "key-calc-1004")).expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-calc-1004"));
    let mut bad = calc_draft();
    bad.capacity_minutes = -1;
    let (port, rec) = ok_port("{}");
    let err = run(port.calculate_scenario(&bad, "key-calc-1005"))
        .expect_err("negative capacity must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("capacity minutes must be zero or more".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn comparison_draft_choices_and_wire_are_scoped() {
    let with = draft_calculate("wh1", "spec1", 3, "25.5", "2026-09-01", "", "480", "scn1")
        .expect("valid comparison draft");
    assert_eq!(with.comparison_scenario_id.as_deref(), Some("scn1"));
    assert!(
        draft_calculate("wh1", "spec1", 3, "25.5", "2026-09-01", "", "480", "scn 1").is_err(),
        "comparison id with whitespace must fail"
    );
    let scenario = |id: &str, specification_id: &str| Scenario {
        id: id.to_owned(),
        specification_id: specification_id.to_owned(),
        specification_version: 3,
        demand_quantity_milli: 25_000,
        due_date: "2026-09-01".to_owned(),
        capacity_minutes: 480,
        state: "calculated".to_owned(),
        version: 2,
        shortage_count: 1,
    };
    let page = ScenarioPage {
        items: vec![scenario("scn1", "spec1"), scenario("scn2", "spec2")],
        access: Access::none(),
    };
    let choices: Vec<&str> = comparison_choices(&page, "spec1")
        .iter()
        .map(|item| item.id.as_str())
        .collect();
    assert_eq!(choices, vec!["scn1"]);
    assert!(comparison_choices(&page, "").is_empty());
    assert!(comparison_pick_ok(&page, "spec1", ""));
    assert!(comparison_pick_ok(&page, "spec1", "scn1"));
    assert!(!comparison_pick_ok(&page, "spec1", "scn2"));
    assert!(!comparison_pick_ok(&page, "spec1", "gone"));
    let mut calc = calc_draft();
    calc.comparison_scenario_id = Some("scn1".to_owned());
    let (port, rec) = ok_port(
        r#"{"data":{"id":"plan-key-calc-2001","recommendationId":"plan-recommendation-key-calc-2001","status":"calculated","version":1,"feasibleDate":"2026-08-25","requiredMinutes":330,"shortages":[],"context":{"comparisonScenarioId":"scn1","comparison":{"scenarioId":"scn1","sourceVersion":2,"shortageDeltaMilli":-1500,"requiredMinutesDelta":30,"feasibleDate":"2026-08-20","currentFeasibleDate":"2026-08-25"}}},"context":{}}"#,
    );
    let done = run(port.calculate_scenario(&calc, "key-calc-2001")).expect("calculate with comparison");
    assert!(rec.calls()[0]
        .0
        .contains(r#""comparisonScenarioId":"scn1""#));
    let comparison = done.comparison.expect("persisted comparison");
    assert_eq!(
        comparison_text(&comparison),
        "Compared with scn1 · v2: shortage change -1.500 · required-minutes change +30 · feasible 2026-08-20 to 2026-08-25."
    );
    let compared = ScenarioComparison {
        scenario_id: "scn1".to_owned(),
        source_version: 2,
        shortage_delta_milli: -1500,
        required_minutes_delta: 30,
        feasible_date: "2026-08-20".to_owned(),
        current_feasible_date: "2026-08-25".to_owned(),
    };
    assert_eq!(comparison, compared);
    let (port, rec) = ok_port(
        r#"{"data":{"id":"plan-key-calc-2002","recommendationId":"plan-recommendation-key-calc-2002","status":"calculated","version":1,"feasibleDate":"2026-08-20","requiredMinutes":300,"shortages":[]},"context":{}}"#,
    );
    let done =
        run(port.calculate_scenario(&calc_draft(), "key-calc-2002")).expect("calculate without comparison");
    assert!(!rec.calls()[0].0.contains("comparisonScenarioId"));
    assert_eq!(done.comparison, None);
}

#[test]
fn calculate_comparison_reply_must_match_request_exactly() {
    let reply = |key: &str, context: &str| {
        format!(
            r#"{{"data":{{"id":"plan-{key}","recommendationId":"plan-recommendation-{key}","status":"calculated","version":1,"feasibleDate":"2026-08-25","requiredMinutes":330,"shortages":[],"context":{context}}},"context":{{}}}}"#
        )
    };
    let comparison = |id: &str| {
        format!(
            r#"{{"scenarioId":"{id}","sourceVersion":2,"shortageDeltaMilli":-1500,"requiredMinutesDelta":30,"feasibleDate":"2026-08-20","currentFeasibleDate":"2026-08-25"}}"#
        )
    };
    let mut requested = calc_draft();
    requested.comparison_scenario_id = Some("scn1".to_owned());
    let (port, _) = ok_port(&reply("key-calc-2003", "{}"));
    assert!(matches!(
        run(port.calculate_scenario(&requested, "key-calc-2003")),
        Err(ManufacturingError::Unavailable(_))
    ));
    let scn1 = comparison("scn1");
    let (port, _) = ok_port(&reply(
        "key-calc-2004",
        &format!(r#"{{"comparisonScenarioId":"scn1","comparison":{scn1}}}"#),
    ));
    assert!(matches!(
        run(port.calculate_scenario(&calc_draft(), "key-calc-2004")),
        Err(ManufacturingError::Unavailable(_))
    ));
    let scn9 = comparison("scn9");
    let (port, _) = ok_port(&reply(
        "key-calc-2005",
        &format!(r#"{{"comparisonScenarioId":"scn9","comparison":{scn9}}}"#),
    ));
    assert!(matches!(
        run(port.calculate_scenario(&requested, "key-calc-2005")),
        Err(ManufacturingError::Unavailable(_))
    ));
}

#[test]
fn http_cancel_scenario_write_paths() {
    let (port, rec) =
        ok_port(r#"{"data":{"id":"scn1","status":"cancelled","version":3},"context":{}}"#);
    let done = run(port.cancel_scenario("scn1", 2, "plan abandoned", "key-cancel-1001"))
        .expect("cancel scenario");
    assert_eq!(done.id, "scn1");
    assert_eq!(done.status, "cancelled");
    assert_eq!(done.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""action":"cancel""#));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert!(calls[0].0.contains(r#""reason":"plan abandoned""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/scenarios/scn1"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-cancel-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "scenario already cancelled");
    let err = run(port.cancel_scenario("scn1", 2, "plan abandoned", "key-cancel-1002"))
        .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("scenario already cancelled".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.cancel_scenario("scn1", 2, "plan abandoned", "key-cancel-1003"))
        .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.cancel_scenario("scn1", 2, "plan abandoned", "key-cancel-1004"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-cancel-1004"));
    let (port, rec) = ok_port("{}");
    let err = run(port.cancel_scenario("scn1", 0, "plan abandoned", "key-cancel-1005"))
        .expect_err("zero version must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("reload the planning scenario before cancelling".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_review_recommendation_write_paths() {
    let (port, rec) = ok_port(
        r#"{"data":{"id":"rec1","status":"approved","version":2,"orderId":"ord9"},"context":{}}"#,
    );
    let done =
        run(port.review_recommendation("rec1", "approve", 1, "checked plan", "key-rec-1001"))
            .expect("approve recommendation");
    assert_eq!(done.id, "rec1");
    assert_eq!(done.status, "approved");
    assert_eq!(done.version, 2);
    assert_eq!(done.order_id.as_deref(), Some("ord9"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""action":"approve""#));
    assert!(calls[0].0.contains(r#""expectedVersion":1"#));
    assert!(calls[0].0.contains(r#""reason":"checked plan""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/recommendations/rec1"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-rec-1001"));
    let (port, rec) = ok_port(
        r#"{"data":{"id":"rec1","status":"rejected","version":2,"orderId":null},"context":{}}"#,
    );
    let done =
        run(port.review_recommendation("rec1", "reject", 1, "not feasible", "key-rec-1002"))
            .expect("reject recommendation");
    assert_eq!(done.status, "rejected");
    assert_eq!(done.order_id, None);
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(422, "VALIDATION", "recommendation already reviewed");
    let err = run(port.review_recommendation("rec1", "approve", 1, "checked plan", "key-rec-1003"))
        .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("recommendation already reviewed".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.review_recommendation("rec1", "approve", 1, "checked plan", "key-rec-1004"))
        .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.review_recommendation("rec1", "approve", 1, "checked plan", "key-rec-1005"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-rec-1005"));
    let (port, rec) = err_port(409, "CONFLICT", "recommendation version changed");
    let err = run(port.review_recommendation("rec1", "approve", 1, "checked plan", "key-rec-1007"))
        .expect_err("409 must fail");
    assert_eq!(
        err,
        ManufacturingError::Conflict("recommendation version changed".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some("key-rec-1007")
    );
    let (port, rec) = ok_port("{}");
    let err = run(port.review_recommendation("rec1", "retire", 1, "checked plan", "key-rec-1006"))
        .expect_err("bad action must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("choose approve or reject".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_review_recommendation_denies_foreign_scoped_reply() {
    let (port, rec) = ok_port(
        r#"{"data":{"id":"rec2","status":"approved","version":2,"orderId":"ord9"},"context":{}}"#,
    );
    let err = run(port.review_recommendation("rec1", "approve", 1, "checked plan", "key-rec-2001"))
        .expect_err("foreign recommendation reply must be denied");
    assert_eq!(
        err,
        ManufacturingError::Unavailable(
            "recommendation command result does not match the submitted change".to_owned()
        )
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""expectedVersion":1"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/recommendations/rec1"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-rec-2001"));
}

#[test]
fn http_cancel_order_write_paths() {
    let rec = SeqRec::new(vec![
        (
            200,
            r#"{"data":{"id":"ord1","status":"cancelled","version":3,"journalId":null},"context":{}}"#,
        ),
        (
            200,
            r#"{"data":[{"id":"mfg-event-key-ocancel-1001","order_id":"ord1","version":3,"action":"cancel","actor_id":"planner1","reason":"plan changed","status":"cancelled","created_at":10}],"context":{}}"#,
        ),
    ]);
    let port = seq_http(rec.clone());
    let done = run(port.cancel_order("ord1", 2, "plan changed", "key-ocancel-1001"))
        .expect("cancel order");
    assert_eq!(done.id, "ord1");
    assert_eq!(done.status, "cancelled");
    assert_eq!(done.version, 3);
    assert_eq!(done.journal_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert!(calls[0].0.contains(r#""reason":"plan changed""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/orders/ord1/cancel"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-ocancel-1001"));
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/orders/ord1/events"
    );
    let (port, rec) = err_port(422, "VALIDATION", "order already started");
    let err = run(port.cancel_order("ord1", 2, "plan changed", "key-ocancel-1002"))
        .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("order already started".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.cancel_order("ord1", 2, "plan changed", "key-ocancel-1003"))
        .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.cancel_order("ord1", 2, "plan changed", "key-ocancel-1004"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-ocancel-1004"));
    let (port, rec) = ok_port("{}");
    let err = run(port.cancel_order("", 2, "plan changed", "key-ocancel-1005"))
        .expect_err("empty id must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("work order id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let rec = SeqRec::new(vec![
        (
            200,
            r#"{"data":{"id":"ord1","status":"cancelled","version":4,"journalId":"jr7"},"context":{}}"#,
        ),
        (
            200,
            r#"{"data":[{"id":"mfg-event-key-ocancel-1006","order_id":"ord1","version":4,"action":"cancel","actor_id":"planner1","reason":"released run abandoned","status":"cancelled","created_at":11}],"context":{}}"#,
        ),
    ]);
    let port = seq_http(rec.clone());
    let done = run(port.cancel_order("ord1", 3, "released run abandoned", "key-ocancel-1006"))
        .expect("released cancel order");
    assert_eq!(done.id, "ord1");
    assert_eq!(done.status, "cancelled");
    assert_eq!(done.version, 4);
    assert_eq!(done.journal_id.as_deref(), Some("jr7"));
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn http_cancel_order_unverified_when_stored_reason_differs() {
    let rec = SeqRec::new(vec![
        (
            200,
            r#"{"data":{"id":"ord1","status":"cancelled","version":3,"journalId":null},"context":{}}"#,
        ),
        (
            200,
            r#"{"data":[{"id":"mfg-event-key-ocancel-2001","order_id":"ord1","version":3,"action":"cancel","actor_id":"planner1","reason":"other reason","status":"cancelled","created_at":10}],"context":{}}"#,
        ),
    ]);
    let port = seq_http(rec.clone());
    let err = run(port.cancel_order("ord1", 2, "plan changed", "key-ocancel-2001"))
        .expect_err("stored reason mismatch must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable(
            "work order command result does not match the submitted change".to_owned()
        )
    );
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn http_scrap_order_write_paths() {
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"cancelled","version":4,"journalId":"jr9"},"context":{}}"#,
    );
    let done = run(port.scrap_order("ord1", 3, "qc failed batch", "key-oscrap-1001"))
        .expect("scrap order");
    assert_eq!(done.id, "ord1");
    assert_eq!(done.status, "cancelled");
    assert_eq!(done.version, 4);
    assert_eq!(done.journal_id.as_deref(), Some("jr9"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""expectedVersion":3"#));
    assert!(calls[0].0.contains(r#""reason":"qc failed batch""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/orders/ord1/scrap"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-oscrap-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "order is not scrappable");
    let err = run(port.scrap_order("ord1", 3, "qc failed batch", "key-oscrap-1002"))
        .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("order is not scrappable".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.scrap_order("ord1", 3, "qc failed batch", "key-oscrap-1003"))
        .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.scrap_order("ord1", 3, "qc failed batch", "key-oscrap-1004"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-oscrap-1004"));
    let (port, rec) = ok_port("{}");
    let err = run(port.scrap_order("ord1", 3, "no", "key-oscrap-1005"))
        .expect_err("short reason must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("give a scrap reason of at least 3 characters".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_reserve_order_write_paths() {
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"reserved","version":2,"journalId":null},"context":{}}"#,
    );
    let done = run(port.reserve_order(
        "ord1",
        1,
        1_900_000_000_000,
        "hold materials",
        Some("2026-12-18"),
        "key-reserve-1001",
    ))
    .expect("reserve order");
    assert_eq!(done.id, "ord1");
    assert_eq!(done.status, "reserved");
    assert_eq!(done.version, 2);
    assert_eq!(done.journal_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""entity":"order""#));
    assert!(calls[0].0.contains(r#""action":"reserve""#));
    assert!(calls[0].0.contains(r#""expectedVersion":1"#));
    assert!(calls[0].0.contains(r#""expiresAt":1900000000000"#));
    assert!(calls[0].0.contains(r#""entryDate":"2026-12-18""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-reserve-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "insufficient stock to reserve");
    let err = run(port.reserve_order(
        "ord1",
        1,
        1_900_000_000_000,
        "hold materials",
        None,
        "key-reserve-1002",
    ))
    .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("insufficient stock to reserve".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.reserve_order(
        "ord1",
        1,
        1_900_000_000_000,
        "hold materials",
        None,
        "key-reserve-1003",
    ))
    .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.reserve_order(
        "ord1",
        1,
        1_900_000_000_000,
        "hold materials",
        None,
        "key-reserve-1004",
    ))
    .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-reserve-1004"));
    let (port, rec) = ok_port("{}");
    let err = run(port.reserve_order(
        "ord1",
        1,
        1_900_000_000_000,
        "hold materials",
        Some("2026-02-30"),
        "key-reserve-1005",
    ))
    .expect_err("bad entry date must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("use a valid entry date such as 2026-12-31".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_issue_order_write_paths() {
    let allocs = mat_allocs();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"in_progress","version":3,"journalId":"jr-issue"},"context":{}}"#,
    );
    let done = run(port.issue_order("ord1", 2, "issue materials", None, &allocs, "key-issue-1001"))
        .expect("issue order");
    assert_eq!(done.id, "ord1");
    assert_eq!(done.status, "in_progress");
    assert_eq!(done.version, 3);
    assert_eq!(done.journal_id.as_deref(), Some("jr-issue"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert!(calls[0].0.contains(r#""materialLotAllocations":["#));
    assert!(calls[0].0.contains(r#""productId":"prod1""#));
    assert!(calls[0].0.contains(r#""lotId":"lot1""#));
    assert!(calls[0].0.contains(r#""quantity":"2.5""#));
    assert!(calls[0].0.contains(r#""balanceVersion":4"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/orders/ord1/issue"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-issue-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "lot balance has changed");
    let err = run(port.issue_order("ord1", 2, "issue materials", None, &allocs, "key-issue-1002"))
        .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("lot balance has changed".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.issue_order("ord1", 2, "issue materials", None, &allocs, "key-issue-1003"))
        .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.issue_order("ord1", 2, "issue materials", None, &allocs, "key-issue-1004"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-issue-1004"));
    let bad = vec![MaterialAllocation {
        product_id: "prod1".to_owned(),
        lot_id: "lot1".to_owned(),
        quantity: "0".to_owned(),
        balance_version: 4,
    }];
    let (port, rec) = ok_port("{}");
    let err = run(port.issue_order("ord1", 2, "issue materials", None, &bad, "key-issue-1005"))
        .expect_err("zero quantity must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid(
            "give each material lot a product, lot, positive quantity and current balance version"
                .to_owned()
        )
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_report_order_write_paths() {
    let report = report_draft();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"awaiting_qc","version":4,"journalId":"jr-report"},"context":{}}"#,
    );
    let done = run(port.report_order("ord1", 3, "run finished", None, &report, "key-report-1001"))
        .expect("report order");
    assert_eq!(done.id, "ord1");
    assert_eq!(done.status, "awaiting_qc");
    assert_eq!(done.version, 4);
    assert_eq!(done.journal_id.as_deref(), Some("jr-report"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""entity":"order""#));
    assert!(calls[0].0.contains(r#""action":"report""#));
    assert!(calls[0].0.contains(r#""outputQuantity":"12.5""#));
    assert!(calls[0].0.contains(r#""scrapQuantity":"0.25""#));
    assert!(calls[0].0.contains(r#""laborCost":"30.00""#));
    assert!(calls[0].0.contains(r#""overheadCost":"5.5""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-report-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "output exceeds planned quantity");
    let err = run(port.report_order("ord1", 3, "run finished", None, &report, "key-report-1002"))
        .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("output exceeds planned quantity".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.report_order("ord1", 3, "run finished", None, &report, "key-report-1003"))
        .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.report_order("ord1", 3, "run finished", None, &report, "key-report-1004"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-report-1004"));
    let bad = ReportOrder {
        output_quantity: "12.5".to_owned(),
        scrap_quantity: "-1".to_owned(),
        labor_cost: "30.00".to_owned(),
        overhead_cost: "5.5".to_owned(),
    };
    let (port, rec) = ok_port("{}");
    let err = run(port.report_order("ord1", 3, "run finished", None, &bad, "key-report-1005"))
        .expect_err("negative scrap must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("report a positive output quantity and valid scrap and costs".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_pass_qc_order_write_paths() {
    let allocs = out_allocs();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"completed","version":5,"journalId":null},"context":{}}"#,
    );
    let done = run(port.pass_qc_order("ord1", 4, "qc passed", None, &allocs, "key-passqc-1001"))
        .expect("pass qc order");
    assert_eq!(done.id, "ord1");
    assert_eq!(done.status, "completed");
    assert_eq!(done.version, 5);
    assert_eq!(done.journal_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""expectedVersion":4"#));
    assert!(calls[0].0.contains(r#""outputLotAllocations":["#));
    assert!(calls[0].0.contains(r#""quantity":"12.5""#));
    assert!(calls[0].0.contains(r#""lotCode":"FG-1""#));
    assert!(calls[0].0.contains(r#""serialNumber":"SN-1""#));
    assert!(calls[0].0.contains(r#""expiryDate":"2027-06-30""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/orders/ord1/pass-qc"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-passqc-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "output lot already received");
    let err = run(port.pass_qc_order("ord1", 4, "qc passed", None, &allocs, "key-passqc-1002"))
        .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("output lot already received".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.pass_qc_order("ord1", 4, "qc passed", None, &allocs, "key-passqc-1003"))
        .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.pass_qc_order("ord1", 4, "qc passed", None, &allocs, "key-passqc-1004"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-passqc-1004"));
    let bad = vec![OutputAllocation {
        quantity: "0".to_owned(),
        lot_code: Some("FG-1".to_owned()),
        serial_number: None,
        expiry_date: None,
    }];
    let (port, rec) = ok_port("{}");
    let err = run(port.pass_qc_order("ord1", 4, "qc passed", None, &bad, "key-passqc-1005"))
        .expect_err("zero output quantity must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid(
            "give each output lot a positive quantity and a valid lot identity and expiry"
                .to_owned()
        )
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_fail_qc_order_write_paths() {
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"qc_failed","version":5,"journalId":null},"context":{}}"#,
    );
    let done = run(port.fail_qc_order("ord1", 4, "surface defects", None, "key-failqc-1001"))
        .expect("fail qc order");
    assert_eq!(done.id, "ord1");
    assert_eq!(done.status, "qc_failed");
    assert_eq!(done.version, 5);
    assert_eq!(done.journal_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""entity":"order""#));
    assert!(calls[0].0.contains(r#""action":"fail-qc""#));
    assert!(calls[0].0.contains(r#""expectedVersion":4"#));
    assert!(calls[0].0.contains(r#""reason":"surface defects""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-failqc-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "order is not awaiting qc");
    let err = run(port.fail_qc_order("ord1", 4, "surface defects", None, "key-failqc-1002"))
        .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("order is not awaiting qc".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.fail_qc_order("ord1", 4, "surface defects", None, "key-failqc-1003"))
        .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.fail_qc_order("ord1", 4, "surface defects", None, "key-failqc-1004"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-failqc-1004"));
    let (port, rec) = ok_port("{}");
    let err = run(port.fail_qc_order("ord1", 4, "no", None, "key-failqc-1005"))
        .expect_err("short reason must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("give a reason of at least 3 characters".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_rework_order_write_paths() {
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"in_progress","version":6,"journalId":null},"context":{}}"#,
    );
    let done = run(port.rework_order(
        "ord1",
        5,
        "rework defects",
        Some("2026-12-19"),
        "key-rework-1001",
    ))
    .expect("rework order");
    assert_eq!(done.id, "ord1");
    assert_eq!(done.status, "in_progress");
    assert_eq!(done.version, 6);
    assert_eq!(done.journal_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""entity":"order""#));
    assert!(calls[0].0.contains(r#""action":"rework""#));
    assert!(calls[0].0.contains(r#""expectedVersion":5"#));
    assert!(calls[0].0.contains(r#""entryDate":"2026-12-19""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-rework-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "order has not failed qc");
    let err = run(port.rework_order("ord1", 5, "rework defects", None, "key-rework-1002"))
        .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("order has not failed qc".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.rework_order("ord1", 5, "rework defects", None, "key-rework-1003"))
        .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.rework_order("ord1", 5, "rework defects", None, "key-rework-1004"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-rework-1004"));
    let (port, rec) = ok_port("{}");
    let err = run(port.rework_order("ord1", 0, "rework defects", None, "key-rework-1005"))
        .expect_err("zero version must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("reload the work order before continuing".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_order_evidence_write_paths() {
    let report = report_draft();
    let evidence = vec!["set-1".to_owned(), "set-2".to_owned()];
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"awaiting_qc","version":4,"journalId":"jr-report"},"context":{}}"#,
    );
    let done = run(port.report_order_evidence(
        "ord1",
        3,
        "run finished",
        None,
        &report,
        &evidence,
        "key-report-ev01",
    ))
    .expect("report with evidence");
    assert_eq!(done.status, "awaiting_qc");
    assert_eq!(done.version, 4);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0]
        .0
        .contains(r#""attachmentSetIds":["set-1","set-2"]"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-report-ev01"));
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"completed","version":5,"journalId":null},"context":{}}"#,
    );
    let allocs = out_allocs();
    let done = run(port.pass_qc_order_evidence(
        "ord1",
        4,
        "qc passed",
        None,
        &allocs,
        "none",
        &evidence,
        "key-passqc-ev01",
    ))
    .expect("pass qc with evidence");
    assert_eq!(done.status, "completed");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0]
        .0
        .contains(r#""attachmentSetIds":["set-1","set-2"]"#));
    assert!(calls[0].1.ends_with("/manufacturing/orders/ord1/pass-qc"));
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"qc_failed","version":5,"journalId":null},"context":{}}"#,
    );
    let done = run(port.fail_qc_order_evidence(
        "ord1",
        4,
        "surface defects",
        None,
        &evidence,
        "key-failqc-ev01",
    ))
    .expect("fail qc with evidence");
    assert_eq!(done.status, "qc_failed");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0]
        .0
        .contains(r#""attachmentSetIds":["set-1","set-2"]"#));
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"in_progress","version":6,"journalId":null},"context":{}}"#,
    );
    let done = run(port.rework_order_evidence(
        "ord1",
        5,
        "rework defects",
        None,
        &evidence,
        "key-rework-ev01",
    ))
    .expect("rework with evidence");
    assert_eq!(done.status, "in_progress");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0]
        .0
        .contains(r#""attachmentSetIds":["set-1","set-2"]"#));
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"awaiting_qc","version":4,"journalId":"jr-report"},"context":{}}"#,
    );
    let _done = run(port.report_order_evidence(
        "ord1",
        3,
        "run finished",
        None,
        &report,
        &[],
        "key-report-ev02",
    ))
    .expect("report without evidence");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(!calls[0].0.contains("attachmentSetIds"));
    let eleven = (1..=11)
        .map(|index| format!("set-{index}"))
        .collect::<Vec<String>>();
    let (port, rec) = ok_port("{}");
    let err = run(port.report_order_evidence(
        "ord1",
        3,
        "run finished",
        None,
        &report,
        &eleven,
        "key-report-ev03",
    ))
    .expect_err("eleven evidence sets must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("give at most ten clean evidence attachment sets".to_owned())
    );
    assert!(rec.calls().is_empty());
    let (port, rec) = ok_port("{}");
    let err = run(port.fail_qc_order_evidence(
        "ord1",
        4,
        "surface defects",
        None,
        &["bad id".to_owned()],
        "key-failqc-ev02",
    ))
    .expect_err("whitespace evidence id must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("give at most ten clean evidence attachment sets".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_complete_order_operation_write_paths() {
    let operation = op_draft();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"in_progress","version":4,"journalId":null},"context":{}}"#,
    );
    let done = run(port.complete_order_operation(
        "ord1",
        3,
        "mixing done",
        None,
        &operation,
        "key-complete-1001",
    ))
    .expect("complete order operation");
    assert_eq!(done.id, "ord1");
    assert_eq!(done.status, "in_progress");
    assert_eq!(done.version, 4);
    assert_eq!(done.journal_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""entity":"order""#));
    assert!(calls[0].0.contains(r#""action":"complete-operation""#));
    assert!(calls[0].0.contains(r#""operationId":"op1""#));
    assert!(calls[0].0.contains(r#""laborMinutes":45"#));
    assert!(calls[0].0.contains(r#""machineMinutes":60"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-complete-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "operation already completed");
    let err = run(port.complete_order_operation(
        "ord1",
        3,
        "mixing done",
        None,
        &operation,
        "key-complete-1002",
    ))
    .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("operation already completed".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.complete_order_operation(
        "ord1",
        3,
        "mixing done",
        None,
        &operation,
        "key-complete-1003",
    ))
    .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.complete_order_operation(
        "ord1",
        3,
        "mixing done",
        None,
        &operation,
        "key-complete-1004",
    ))
    .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-complete-1004"));
    let bad = CompleteOperation {
        operation_id: "".to_owned(),
        labor_minutes: 45,
        machine_minutes: 60,
    };
    let (port, rec) = ok_port("{}");
    let err = run(port.complete_order_operation(
        "ord1",
        3,
        "mixing done",
        None,
        &bad,
        "key-complete-1005",
    ))
    .expect_err("empty operation id must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid(
            "give the routing operation and nonnegative labor and machine minutes".to_owned()
        )
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn mock_order_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_orders()).expect("order page");
    let rows = order_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Widget A");
    assert_eq!(rows[0].sub, "planned · spec1");
    assert_eq!(rows[0].amount, "25.000");
    assert_eq!(rows[1].title, "Widget B");
    assert_eq!(rows[1].sub, "completed · spec2");
    assert_eq!(open_order_count(&page), 1);
    assert_eq!(pick_order(&page, "ord2"), Pick::Show("ord2".to_owned()));
    assert_eq!(
        pick_order(&page, "gone"),
        Pick::Missing("gone".to_owned())
    );
    let found = run(mock.get_order("ord1")).expect("order read");
    assert_eq!(
        found.map(|order| order.specification_name),
        Some("Widget A".to_owned())
    );
    let absent = run(mock.get_order("gone")).expect("missing read");
    assert_eq!(absent, None);
    assert!(find_order(&page, "ord1").is_some());
    assert!(page.access.read && page.access.write && page.access.review);
}

#[test]
fn mock_order_list_forbidden_role_gate() {
    let mut mock = Mock::sample();
    mock.access = Access::none();
    let page = run(mock.list_orders()).expect("order page");
    assert!(!page.access.can_write());
    assert!(!page.access.can_review());
    assert!(allowed_order_actions(&page.access, "planned").is_empty());
    assert!(allowed_order_actions(&page.access, "awaiting_qc").is_empty());
    mock.fail = Some(ManufacturingError::Forbidden);
    let err = run(mock.list_orders()).expect_err("forbidden list must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert_eq!(
        error_line(&err),
        "You don't have permission to do this in this workspace. Ask an administrator if you need access."
    );
}

#[test]
fn http_list_orders_request_shape_and_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"ord1","specification_id":"spec1","specification_version":3,"specification_name":"Widget A","planned_quantity_milli":25000,"status":"planned","version":1,"warehouse_id":"wh1","updated_at":1700000000000},{"id":"ord2","specification_id":"spec2","specification_version":1,"specification_name":"Widget B","planned_quantity_milli":5000,"status":"completed","version":6,"warehouse_id":"wh1","updated_at":1700000100000}],"context":{"permissions":["records.read","records.write"],"role":"planner"}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_orders()).expect("page");
    assert_eq!(page.items.len(), 2);
    let order = &page.items[0];
    assert_eq!(order.id, "ord1");
    assert_eq!(order.specification_id, "spec1");
    assert_eq!(order.specification_version, 3);
    assert_eq!(order.specification_name, "Widget A");
    assert_eq!(order.planned_quantity_milli, 25_000);
    assert_eq!(order.status, "planned");
    assert_eq!(order.version, 1);
    assert_eq!(order.warehouse_id, "wh1");
    assert_eq!(order.updated_at, 1_700_000_000_000);
    assert_eq!(page.items[1].id, "ord2");
    assert_eq!(page.items[1].status, "completed");
    assert_eq!(page.items[1].version, 6);
    assert!(page.access.read && page.access.write && !page.access.review);
    assert_eq!(page.access.role.as_deref(), Some("planner"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/orders"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
}

#[test]
fn http_list_orders_empty_is_empty_page() {
    let port = http(Rec::new(
        200,
        r#"{"data":[],"context":{"permissions":["records.read"],"role":"planner"}}"#,
    ));
    let page = run(port.list_orders()).expect("empty page");
    assert!(page.items.is_empty());
    assert!(page.access.read);
}

#[test]
fn http_list_orders_missing_list_is_unavailable() {
    for body in [
        r#"{"data":{"scenarios":[],"recommendations":[],"resources":[],"calendar":[],"allocations":[]},"context":{}}"#,
        r#"{"data":{"orders":[]},"context":{}}"#,
        r#"{"data":{},"context":{}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.list_orders()).expect_err("missing orders list must fail closed");
        assert_eq!(
            err,
            ManufacturingError::Unavailable("missing orders list".to_owned())
        );
    }
    let port = http(Rec::new(200, r#"{"context":{}}"#));
    let err = run(port.list_orders()).expect_err("missing data must fail closed");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("missing data envelope".to_owned())
    );
}

#[test]
fn http_list_orders_malformed_rows_are_unavailable() {
    let mut bodies = vec![
        r#"{"data":[{"id":"ord1","specification_id":"spec1","specification_version":3,"planned_quantity_milli":25000,"status":"planned","version":1,"warehouse_id":"wh1","updated_at":1}],"context":{}}"#.to_owned(),
        r#"{"data":[{"id":"ord1","specification_id":"spec1","specification_version":3,"specification_name":"Widget A","planned_quantity_milli":25000,"status":"mystery","version":1,"warehouse_id":"wh1","updated_at":1}],"context":{}}"#.to_owned(),
        r#"{"data":[{"id":"ord1","specification_id":"spec1","specification_version":0,"specification_name":"Widget A","planned_quantity_milli":25000,"status":"planned","version":1,"warehouse_id":"wh1","updated_at":1}],"context":{}}"#.to_owned(),
        r#"{"data":[{"id":"ord1","specification_id":"spec1","specification_version":3,"specification_name":"Widget A","planned_quantity_milli":0,"status":"planned","version":1,"warehouse_id":"wh1","updated_at":1}],"context":{}}"#.to_owned(),
        r#"{"data":[{"id":"ord1","specification_id":"spec1","specification_version":3,"specification_name":"Widget A","planned_quantity_milli":25000,"status":"planned","version":0,"warehouse_id":"wh1","updated_at":1}],"context":{}}"#.to_owned(),
        r#"{"data":[{"id":"ord1","specification_id":"spec1","specification_version":3,"specification_name":"Widget A","planned_quantity_milli":25000,"status":"planned","version":1,"warehouse_id":"wh1","updated_at":-1}],"context":{}}"#.to_owned(),
        r#"{"data":[{"id":"ord1","specification_id":"spec1","specification_version":3,"specification_name":" Widget A ","planned_quantity_milli":25000,"status":"planned","version":1,"warehouse_id":"wh1","updated_at":1}],"context":{}}"#.to_owned(),
        r#"{"data":[{"id":"ord1","specification_id":"spec1","specification_version":3,"specification_name":"Widget A","planned_quantity_milli":9007199254740992,"status":"planned","version":1,"warehouse_id":"wh1","updated_at":1}],"context":{}}"#.to_owned(),
        r#"{"data":[{"id":"ord1","specification_id":"spec1","specification_version":3,"specification_name":"Widget A","planned_quantity_milli":"25000","status":"planned","version":1,"warehouse_id":"wh1","updated_at":1}],"context":{}}"#.to_owned(),
        r#"{"data":[null],"context":{}}"#.to_owned(),
        r#"{"data":[{"id":"bad\u0001id","specification_id":"spec1","specification_version":3,"specification_name":"Widget A","planned_quantity_milli":25000,"status":"planned","version":1,"warehouse_id":"wh1","updated_at":1}],"context":{}}"#.to_owned(),
    ];
    bodies.push(format!(
        r#"{{"data":[{{"id":"{}","specification_id":"spec1","specification_version":3,"specification_name":"Widget A","planned_quantity_milli":25000,"status":"planned","version":1,"warehouse_id":"wh1","updated_at":1}}],"context":{{}}}}"#,
        "x".repeat(201)
    ));
    for body in bodies {
        let port = http(Rec::new(200, &body));
        let err = run(port.list_orders()).expect_err("malformed row must fail closed");
        assert_eq!(
            err,
            ManufacturingError::Unavailable("malformed work order row".to_owned())
        );
    }
}

#[test]
fn http_get_order_reads_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord2","specification_id":"spec2","specification_version":1,"specification_name":"Widget B","planned_quantity_milli":5000,"status":"completed","version":6,"warehouse_id":"wh1","updated_at":1700000100000},"context":{"permissions":["records.read"],"role":"planner"}}"#,
    );
    let port = http(rec.clone());
    let found = run(port.get_order("ord2")).expect("order record");
    let order = found.expect("detail must be present");
    assert_eq!(order.id, "ord2");
    assert_eq!(order.specification_id, "spec2");
    assert_eq!(order.specification_version, 1);
    assert_eq!(order.specification_name, "Widget B");
    assert_eq!(order.planned_quantity_milli, 5000);
    assert_eq!(order.status, "completed");
    assert_eq!(order.version, 6);
    assert_eq!(order.warehouse_id, "wh1");
    assert_eq!(order.updated_at, 1_700_000_100_000);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/orders/ord2"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
}

#[test]
fn http_get_order_missing_is_none() {
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"MANUFACTURING_ORDER_NOT_FOUND","message":"Order not found."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(run(port.get_order("gone")).expect("missing order"), None);
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_order_mismatched_or_malformed_is_unavailable() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"ord1","specification_id":"spec1","specification_version":3,"specification_name":"Widget A","planned_quantity_milli":25000,"status":"planned","version":1,"warehouse_id":"wh1","updated_at":1},"context":{}}"#,
    ));
    let err = run(port.get_order("ord2")).expect_err("mismatched id must fail closed");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("work order id mismatch".to_owned())
    );
    for body in [
        r#"{"data":[],"context":{}}"#,
        r#"{"data":{"id":"ord1","specification_id":"spec1","specification_version":3,"specification_name":"Widget A","planned_quantity_milli":25000,"status":"mystery","version":1,"warehouse_id":"wh1","updated_at":1},"context":{}}"#,
        r#"{"context":{}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.get_order("ord1")).expect_err("malformed detail must fail closed");
        assert!(matches!(err, ManufacturingError::Unavailable(_)));
    }
}

#[test]
fn http_order_reads_denial_stays_closed() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.list_orders()).expect_err("403 list must fail"),
        ManufacturingError::Forbidden
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_order("ord1")).expect_err("403 order read must fail"),
        ManufacturingError::Forbidden
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.list_orders()).expect_err("401 list must fail"),
        ManufacturingError::Unauthorized
    );
    let port = http(Rec::new(
        409,
        r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"Work context changed."}}"#,
    ));
    assert_eq!(
        run(port.get_order("ord1")).expect_err("409 order read must fail"),
        ManufacturingError::Conflict("Work context changed.".to_owned())
    );
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"MANUFACTURING_ORDER_READ_REQUEST_INVALID","message":"Use one bounded Manufacturing production order read."}}"#,
    ));
    assert_eq!(
        run(port.list_orders()).expect_err("422 list must fail"),
        ManufacturingError::Invalid(
            "Use one bounded Manufacturing production order read.".to_owned()
        )
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"MANUFACTURING_ORDER_READ_SOURCE_INVALID","message":"The current manufacturing order source is invalid."}}"#,
    ));
    assert_eq!(
        run(port.get_order("ord1")).expect_err("503 order read must fail"),
        ManufacturingError::Unavailable(
            "The current manufacturing order source is invalid.".to_owned()
        )
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.list_orders()).expect_err("down list must fail"),
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_order_reads_validation_stays_local() {
    let rec = Rec::new(200, r#"{"data":{},"context":{}}"#);
    let port = http(rec.clone());
    let err = run(port.get_order("")).expect_err("empty order id must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("work order id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::new(200, r#"{"data":{},"context":{}}"#);
    let port = HttpManufacturingPort::new(
        "http://127.0.0.1:4100",
        "",
        Vec::new(),
        rec.clone(),
    );
    let err = run(port.list_orders()).expect_err("empty holding slug must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("holding slug is required".to_owned())
    );
    let err = run(port.get_order("ord1")).expect_err("empty holding slug must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn order_record_view_exposes_only_the_routed_order_in_scope() {
    let mock = Mock::sample();
    let loaded = run(mock.get_order("ord1"))
        .expect("order read")
        .expect("routed order present");
    assert!(order_record_matches(Some(loaded.id.as_str()), "ord1"));
    let stale = run(mock.get_order("ord2"))
        .expect("previous order read")
        .expect("previous order present");
    assert!(!order_record_matches(Some(stale.id.as_str()), "ord1"));
    assert!(!order_record_matches(Some(loaded.id.as_str()), ""));
    let missing = run(mock.get_order("gone")).expect("missing read");
    assert!(!order_record_matches(
        missing.as_ref().map(|order| order.id.as_str()),
        "ord1"
    ));
    let denied_port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let denied = run(denied_port.get_order("ord1")).expect_err("403 order read must fail");
    assert!(order_record_denied(&denied));
    let expired_port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let expired = run(expired_port.get_order("ord1")).expect_err("401 order read must fail");
    assert!(!order_record_denied(&expired));
    let down_port = http(Rec::down("connection refused"));
    let down = run(down_port.get_order("ord1")).expect_err("down order read must fail");
    assert!(!order_record_denied(&down));
}

#[test]
fn http_get_order_rejects_reply_without_read_grant() {
    let granted = r#"{"data":{"id":"ord1","specification_id":"spec1","specification_version":3,"specification_name":"Widget A","planned_quantity_milli":25000,"status":"planned","version":1,"warehouse_id":"wh1","updated_at":1700000000000},"context":{"permissions":["records.read"],"role":"planner"}}"#;
    let port = http(Rec::new(200, granted));
    let found = run(port.get_order("ord1"))
        .expect("granted order read")
        .expect("order present with read grant");
    assert_eq!(found.id, "ord1");
    let ungranted = r#"{"data":{"id":"ord1","specification_id":"spec1","specification_version":3,"specification_name":"Widget A","planned_quantity_milli":25000,"status":"planned","version":1,"warehouse_id":"wh1","updated_at":1700000000000},"context":{"permissions":["records.write"],"role":"planner"}}"#;
    let port = http(Rec::new(200, ungranted));
    let err = run(port.get_order("ord1"))
        .expect_err("reply without read grant must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert!(order_record_denied(&err));
}

fn posting_data(key: &str) -> String {
    format!(
        r#"{{"companyId":"co1","available":true,"configured":false,"version":0,"canConfigure":true,"contextKey":"{key}","configuration":null,"charts":[{{"id":"chart1","name":"Main THB chart","baseCurrency":"THB"}}],"accounts":[{{"id":"acct1","chartId":"chart1","code":"1001","name":"Receivable","category":"asset","currency":"THB","controlKind":"receivable"}}],"expectedSalesDefaults":{{"id":"defaults1","version":2}},"requiresApprovedDefaults":true,"unsupportedExistingMapping":false,"unavailableReason":null}}"#
    )
}

fn posting_envelope(data: &str) -> String {
    format!(r#"{{"data":{data}}}"#)
}

fn posting_configured_body() -> String {
    let key = "a".repeat(64);
    let data = posting_data(&key)
        .replace(r#""configured":false,"version":0,"canConfigure":true"#, r#""configured":true,"version":1,"canConfigure":false"#)
        .replace(
            r#""configuration":null"#,
            r#""configuration":{"chartId":"chart1","currency":"THB","receivableAccountId":"acct1","payableAccountId":"acct2","revenueAccountId":"acct3","inventoryAccountId":"acct4","clearingAccountId":"acct5","cogsAccountId":"acct6","inputTaxAccountId":"acct7","outputTaxAccountId":"acct8","cashAccountId":"acct9"}"#,
        );
    posting_envelope(&data)
}

#[test]
fn http_posting_view_parses_unconfigured_page() {
    let (port, rec) = ok_port(&posting_envelope(&posting_data(&"a".repeat(64))));
    let page = run(port.posting_view()).expect("posting view");
    assert_eq!(page.company_id, "co1");
    assert!(page.available);
    assert_eq!(page.configured, Some(false));
    assert_eq!(page.version, Some(0));
    assert!(page.can_configure);
    assert_eq!(page.context_key.as_deref(), Some("a".repeat(64).as_str()));
    assert!(page.configuration.is_none());
    assert_eq!(page.charts.len(), 1);
    assert_eq!(page.charts[0].base_currency, "THB");
    assert_eq!(page.accounts[0].control_kind, "receivable");
    assert_eq!(page.expected_sales_defaults.as_ref().map(|d| d.id.as_str()), Some("defaults1"));
    assert_eq!(page.expected_sales_defaults.as_ref().map(|d| d.version), Some(2));
    assert!(page.requires_approved_defaults);
    assert!(page.access.read);
    assert!(page.access.can_write());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/posting-setup"
    );
}

#[test]
fn http_posting_view_parses_configured_and_unavailable_pages() {
    let (port, _) = ok_port(&posting_configured_body());
    let page = run(port.posting_view()).expect("configured posting view");
    assert_eq!(page.configured, Some(true));
    assert_eq!(page.version, Some(1));
    assert!(!page.can_configure);
    assert!(!page.access.can_write());
    let config = page.configuration.expect("saved configuration");
    assert_eq!(config.chart_id, "chart1");
    assert_eq!(config.currency, "THB");
    assert_eq!(config.cash_account_id, "acct9");
    let unavailable = posting_envelope(
        r#"{"companyId":"co1","available":false,"configured":null,"version":null,"canConfigure":false,"contextKey":null,"configuration":null,"charts":[],"accounts":[],"expectedSalesDefaults":null,"requiresApprovedDefaults":false,"unsupportedExistingMapping":false,"unavailableReason":"authority-required"}"#,
    );
    let (port, _) = ok_port(&unavailable);
    let page = run(port.posting_view()).expect("unavailable posting view");
    assert!(!page.available);
    assert_eq!(page.unavailable_reason.as_deref(), Some("authority-required"));
    assert!(!page.access.read);
    assert!(!page.access.can_write());
}

#[test]
fn http_posting_view_malformed_is_unavailable() {
    let key = "a".repeat(64);
    let base = posting_data(&key);
    let cases = vec![
        "{}".to_owned(),
        posting_envelope(&base.replace(&key, &"A".repeat(64))),
        posting_envelope(&base.replace(r#""configured":false,"version":0"#, r#""configured":true,"version":0"#)),
        posting_envelope(&base.replace(r#""unavailableReason":null"#, r#""unavailableReason":"history-requires-review""#)),
        posting_envelope(&base.replace(r#""controlKind":"receivable""#, r#""controlKind":"""#)),
        posting_envelope(
            &base.replacen(
                r#""charts":[{"id":"chart1","name":"Main THB chart","baseCurrency":"THB"}],"#,
                "",
                1,
            ),
        ),
        posting_envelope(
            r#"{"companyId":"co1","available":false,"configured":null,"version":null,"canConfigure":false,"contextKey":null,"configuration":null,"charts":[{"id":"chart1","name":"Main","baseCurrency":"THB"}],"accounts":[],"expectedSalesDefaults":null,"requiresApprovedDefaults":false,"unsupportedExistingMapping":false,"unavailableReason":"authority-required"}"#,
        ),
        posting_envelope(&base.replace(r#""expectedSalesDefaults":{"id":"defaults1","version":2}"#, r#""expectedSalesDefaults":{"id":"defaults1","version":0}"#)),
    ];
    for body in cases {
        let (port, rec) = ok_port(&body);
        let err = run(port.posting_view()).expect_err("malformed posting view must fail closed");
        assert!(
            matches!(err, ManufacturingError::Unavailable(_)),
            "expected Unavailable, got {err:?} for {body}"
        );
        assert_eq!(rec.calls().len(), 1);
    }
    let (port, _) = ok_port(&posting_envelope(&base.replace(&key, &"A".repeat(64))));
    let err = run(port.posting_view()).expect_err("uppercase context key must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("malformed manufacturing posting setup".to_owned())
    );
}

#[test]
fn http_posting_view_forbidden_unauthorized_and_down() {
    let (port, rec) = err_port(403, "PERMISSION_REQUIRED", "finance authority required");
    assert_eq!(
        run(port.posting_view()).expect_err("403 posting view must fail"),
        ManufacturingError::Forbidden
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(401, "UNAUTHENTICATED", "sign in");
    assert_eq!(
        run(port.posting_view()).expect_err("401 posting view must fail"),
        ManufacturingError::Unauthorized
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, _) = down_port();
    assert_eq!(
        run(port.posting_view()).expect_err("down posting view must fail"),
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_init_posting_posts_real_command_and_replay() {
    let draft = posting_draft();
    let (port, rec) = ok_port(r#"{"data":{"id":"co1","status":"configured","version":1}}"#);
    let done = run(port.init_posting(&draft, "key-posting-1001")).expect("init posting");
    assert_eq!(done.id, "co1");
    assert_eq!(done.status, "configured");
    assert_eq!(done.version, 1);
    assert!(posting_receipt_ok(&draft, &done));
    let replay = run(port.init_posting(&draft, "key-posting-1001")).expect("replay posting");
    assert_eq!(replay, done);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert!(calls[0].0.starts_with("POST "));
    for needle in [
        r#""expectedVersion":0"#,
        r#""chartId":"chart1""#,
        r#""currency":"THB""#,
        r#""reason":"initial production posting""#,
        r#""receivableAccountId":"acct1""#,
        r#""payableAccountId":"acct2""#,
        r#""revenueAccountId":"acct3""#,
        r#""inventoryAccountId":"acct4""#,
        r#""clearingAccountId":"acct5""#,
        r#""cogsAccountId":"acct6""#,
        r#""inputTaxAccountId":"acct7""#,
        r#""outputTaxAccountId":"acct8""#,
        r#""cashAccountId":"acct9""#,
        r#""expectedSalesDefaults":{"id":"defaults1","version":2}"#,
    ] {
        assert!(calls[0].0.contains(needle), "missing {needle} in {}", calls[0].0);
    }
    assert!(calls[0].0.contains(&format!(r#""contextKey":"{}""#, "a".repeat(64))));
    assert!(!calls[0].0.contains("companyId"));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/posting-setup"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-posting-1001"));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
}

#[test]
fn http_init_posting_validation_stays_local() {
    let receipt = r#"{"data":{"id":"co1","status":"configured","version":1}}"#;
    let mut drafts = Vec::new();
    let mut draft = posting_draft();
    draft.company_id = String::new();
    drafts.push(draft);
    let mut draft = posting_draft();
    draft.context_key = "xyz".to_owned();
    drafts.push(draft);
    let mut draft = posting_draft();
    draft.currency = "thb".to_owned();
    drafts.push(draft);
    let mut draft = posting_draft();
    draft.reason = "no".to_owned();
    drafts.push(draft);
    let mut draft = posting_draft();
    draft.cash_account_id = String::new();
    drafts.push(draft);
    let mut draft = posting_draft();
    draft.expected_sales_defaults = Some(PostingDefaults {
        id: "defaults1".to_owned(),
        version: 0,
    });
    drafts.push(draft);
    for draft in &drafts {
        let (port, rec) = ok_port(receipt);
        let err = run(port.init_posting(draft, "key-posting-2001"))
            .expect_err("invalid posting input must fail locally");
        assert!(
            matches!(err, ManufacturingError::Invalid(_)),
            "expected Invalid, got {err:?}"
        );
        assert!(rec.calls().is_empty());
    }
    let (port, rec) = ok_port(receipt);
    let err = run(port.init_posting(&posting_draft(), "bad key!"))
        .expect_err("bad key must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("Use a valid Idempotency-Key for this action.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let (port, rec) = err_port(403, "PERMISSION_REQUIRED", "finance.write required");
    assert_eq!(
        run(port.init_posting(&posting_draft(), "key-posting-2002"))
            .expect_err("403 init must fail"),
        ManufacturingError::Forbidden
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_init_posting_receipt_fail_closed() {
    let draft = posting_draft();
    for body in [
        r#"{"data":{"id":"other","status":"configured","version":1}}"#,
        r#"{"data":{"id":"co1","status":"pending","version":1}}"#,
        r#"{"data":{"id":"co1","status":"configured","version":2}}"#,
        r#"{"data":{"id":"co1","version":1}}"#,
        r#"{}"#,
    ] {
        let (port, rec) = ok_port(body);
        let err = run(port.init_posting(&draft, "key-posting-3001"))
            .expect_err("mismatched receipt must fail closed");
        assert!(
            matches!(err, ManufacturingError::Unavailable(_)),
            "expected Unavailable, got {err:?} for {body}"
        );
        assert_eq!(rec.calls().len(), 1);
    }
    let (port, _) = ok_port(r#"{"data":{"id":"other","status":"configured","version":1}}"#);
    let err = run(port.init_posting(&draft, "key-posting-3002"))
        .expect_err("foreign receipt must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable(
            "manufacturing posting receipt does not match the submitted setup".to_owned()
        )
    );
}

#[test]
fn draft_posting_validates_against_view() {
    let view = posting_sample();
    let draft = draft_posting(&view, "chart1", "THB", "initial production posting", &posting_account_ids())
        .expect("valid draft");
    assert_eq!(draft.company_id, "co1");
    assert_eq!(draft.chart_id, "chart1");
    assert_eq!(draft.currency, "THB");
    assert_eq!(draft.receivable_account_id, "acct1");
    assert_eq!(draft.cash_account_id, "acct9");
    assert_eq!(
        draft.expected_sales_defaults,
        Some(PostingDefaults { id: "defaults1".to_owned(), version: 2 })
    );
    let ids = posting_account_ids();
    let expect_err = |view: &PostingView, chart: &str, currency: &str, reason: &str, accounts: &[String]| {
        draft_posting(view, chart, currency, reason, accounts).expect_err("draft must fail")
    };
    assert_eq!(
        expect_err(&view, "chart2", "THB", "initial production posting", &ids),
        "Choose an active THB chart."
    );
    assert_eq!(
        expect_err(&view, "missing", "THB", "initial production posting", &ids),
        "Choose an actual chart."
    );
    assert_eq!(
        expect_err(&view, "chart1", "thb", "initial production posting", &ids),
        "Document currency must be three uppercase letters."
    );
    assert_eq!(
        expect_err(&view, "chart1", "THB", "no", &ids),
        "Give a setup reason of at least 3 characters."
    );
    let mut wrong_role = ids.clone();
    wrong_role[0] = "acct3".to_owned();
    assert_eq!(
        expect_err(&view, "chart1", "THB", "initial production posting", &wrong_role),
        "Choose an actual Receivable account."
    );
    let mut wrong_chart = ids.clone();
    wrong_chart[0] = "acct-other-chart".to_owned();
    assert_eq!(
        expect_err(&view, "chart1", "THB", "initial production posting", &wrong_chart),
        "Choose an actual Receivable account."
    );
    assert_eq!(
        expect_err(&view, "chart1", "THB", "initial production posting", &ids[..8]),
        "Choose an actual account for every posting role."
    );
    let mut blocked = view.clone();
    blocked.can_configure = false;
    assert_eq!(
        expect_err(&blocked, "chart1", "THB", "initial production posting", &ids),
        "Reload the posting setup. This Company cannot be configured from here now."
    );
    let mut no_defaults = view.clone();
    no_defaults.expected_sales_defaults = None;
    no_defaults.requires_approved_defaults = true;
    assert_eq!(
        expect_err(&no_defaults, "chart1", "THB", "initial production posting", &ids),
        "Restore or independently approve current Sales defaults before continuing."
    );
}

#[test]
fn posting_helpers_match_server_rules() {
    let view = posting_sample();
    let ids = |accounts: Vec<PostingAccount>| accounts.into_iter().map(|a| a.id).collect::<Vec<_>>();
    assert_eq!(
        ids(posting_options(&view, "chart1", "THB", "receivableAccountId")),
        vec!["acct1".to_owned()]
    );
    assert_eq!(
        ids(posting_options(&view, "chart1", "EUR", "receivableAccountId")),
        vec!["acct1".to_owned(), "acct-eur".to_owned()]
    );
    assert_eq!(
        ids(posting_options(&view, "chart1", "THB", "revenueAccountId")),
        vec!["acct3".to_owned()]
    );
    assert!(posting_options(&view, "chart2", "THB", "receivableAccountId").is_empty());
    assert!(posting_options(&view, "chart1", "THB", "unknownField").is_empty());
    assert!(posting_note(&view).is_none());
    let mut authority = view.clone();
    authority.available = false;
    authority.unavailable_reason = Some("authority-required".to_owned());
    assert!(posting_note(&authority)
        .expect("authority note")
        .contains("finance.read"));
    let mut purchase = view.clone();
    purchase.available = false;
    purchase.unavailable_reason = Some("purchase-required".to_owned());
    assert!(posting_note(&purchase)
        .expect("purchase note")
        .contains("purchase is required"));
    let mut history = view.clone();
    history.can_configure = false;
    history.unavailable_reason = Some("history-requires-review".to_owned());
    assert!(posting_note(&history)
        .expect("history note")
        .contains("history requires owner review"));
    let mut defaults = view.clone();
    defaults.can_configure = false;
    defaults.unavailable_reason = Some("sales-defaults-required".to_owned());
    assert!(posting_note(&defaults)
        .expect("defaults note")
        .contains("Sales defaults"));
    let config = PostingConfig {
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
    };
    assert_eq!(posting_config_value(&config, "receivableAccountId"), "acct1");
    assert_eq!(posting_config_value(&config, "outputTaxAccountId"), "acct8");
    assert_eq!(posting_config_value(&config, "cashAccountId"), "acct9");
    assert_eq!(posting_account_name(&view, "acct1"), "Account 1");
    assert_eq!(posting_account_name(&view, "missing"), "missing");
    let draft = posting_draft();
    assert!(posting_receipt_ok(
        &draft,
        &PostingCommand { id: "co1".to_owned(), status: "configured".to_owned(), version: 1 }
    ));
    assert!(!posting_receipt_ok(
        &draft,
        &PostingCommand { id: "other".to_owned(), status: "configured".to_owned(), version: 1 }
    ));
    assert!(!posting_receipt_ok(
        &draft,
        &PostingCommand { id: "co1".to_owned(), status: "configured".to_owned(), version: 2 }
    ));
}

#[test]
fn mock_posting_view_and_init_paths() {
    let mock = Mock::sample();
    let page = run(mock.posting_view()).expect("mock posting view");
    assert!(page.can_configure);
    assert_eq!(page.charts.len(), 2);
    let draft = posting_draft();
    let done = run(mock.init_posting(&draft, "key-posting-4001")).expect("mock init posting");
    assert!(posting_receipt_ok(&draft, &done));
    let replay = run(mock.init_posting(&draft, "key-posting-4001")).expect("mock replay posting");
    assert_eq!(replay, done);
    let mut denied = Mock::sample();
    denied.fail = Some(ManufacturingError::Forbidden);
    assert_eq!(
        run(denied.posting_view()).expect_err("denied posting view must fail"),
        ManufacturingError::Forbidden
    );
    assert_eq!(
        run(denied.init_posting(&draft, "key-posting-4002")).expect_err("denied init must fail"),
        ManufacturingError::Forbidden
    );
}

fn initial_envelope(data: &str) -> String {
    format!(r#"{{"data":{data}}}"#)
}

fn initial_data() -> String {
    let key = "a".repeat(64);
    format!(
        r#"{{"companyId":"co1","available":true,"currency":"THB","documentCurrency":"THB","contextKey":"{key}","unavailableReason":null,"canPrepare":true,"canCreateWarehouse":true,"canCreateProduct":true,"selection":{{"warehouseId":"wh1","productId":"prod1","countDate":"2026-09-01"}},"readiness":{{"schemaAvailable":true,"postingConfigured":true,"varianceAccountAvailable":true,"postingPeriodAvailable":true}},"warehouses":[{{"id":"wh1","name":"Main warehouse","branchId":"br1"}}],"branches":[{{"id":"br1","name":"Bangkok branch"}}],"products":[{{"id":"prod1","sku":"SKU-1","name":"Widget A","unit":"each","trackingMode":"none"}}],"record":null}}"#
    )
}

fn initial_record_data() -> String {
    let data = initial_data();
    let record = r#"{"sourceKind":"manufacturing-initial-physical-stock-count","id":"cnt1","number":"IC-1","status":"submitted","version":2,"countDate":"2026-09-01","reason":"opening physical count","warehouseId":"wh1","warehouseName":"Main warehouse","productId":"prod1","sku":"SKU-1","productName":"Widget A","unit":"each","trackingMode":"none","countedQuantity":"25","countedValue":"250.00","unitCost":"10.00","lots":[],"journalId":null,"canSubmit":false,"canApprove":true,"canPost":false,"canReject":true,"canCancel":false,"decisions":[{"action":"submit","reason":null,"actorName":"Planner One","createdAt":100}]}"#;
    data.replace(r#""record":null"#, &format!(r#""record":{record}"#))
}

fn prepare_draft() -> PrepareInitial {
    draft_prepare(
        &initial_sample(),
        "wh1",
        "prod1",
        "2026-09-01",
        "opening physical count",
        "25",
        "10.00",
        "",
    )
    .expect("prepare draft")
}

#[test]
fn http_initial_view_query_and_parse() {
    let (port, rec) = ok_port(&initial_envelope(&initial_data()));
    let selection = InitialSelection {
        warehouse_id: Some("wh1".to_owned()),
        product_id: Some("prod1".to_owned()),
        count_date: Some("2026-09-01".to_owned()),
    };
    let page = run(port.initial_view(&selection)).expect("initial view");
    assert_eq!(page.company_id, "co1");
    assert!(page.available);
    assert!(page.can_prepare);
    assert_eq!(page.context_key.as_deref(), Some("a".repeat(64).as_str()));
    assert_eq!(page.warehouses[0].name, "Main warehouse");
    assert_eq!(page.products[0].sku, "SKU-1");
    assert!(page.readiness.posting_configured);
    assert!(page.record.is_none());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/initial-physical-stock?warehouseId=wh1&productId=prod1&countDate=2026-09-01"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
}

#[test]
fn http_initial_record_and_malformed_fail_closed() {
    let (port, rec) = ok_port(&initial_envelope(&initial_record_data()));
    let page = run(port.initial_record("cnt1")).expect("initial record view");
    let record = page.record.expect("record present");
    assert_eq!(record.number, "IC-1");
    assert_eq!(record.status, "submitted");
    assert!(record.can_approve);
    assert!(!record.can_submit);
    assert_eq!(record.decisions.len(), 1);
    assert_eq!(rec.calls()[0].1, "http://127.0.0.1:4100/api/v1/holdings/acme/production/initial-physical-stock/cnt1");
    let wrong_kind = initial_envelope(
        &initial_record_data().replace(
            "manufacturing-initial-physical-stock-count",
            "initial-physical-stock-count",
        ),
    );
    let (port, _) = ok_port(&wrong_kind);
    assert!(matches!(
        run(port.initial_record("cnt1")).expect_err("wrong source kind must fail"),
        ManufacturingError::Unavailable(_)
    ));
    let bad_key = initial_envelope(&initial_data().replace(&"a".repeat(64), &"A".repeat(64)));
    let (port, _) = ok_port(&bad_key);
    assert!(matches!(
        run(port.initial_view(&InitialSelection::default()))
            .expect_err("uppercase context key must fail"),
        ManufacturingError::Unavailable(_)
    ));
    let (port, rec) = err_port(403, "PERMISSION_REQUIRED", "inventory authority required");
    assert_eq!(
        run(port.initial_view(&InitialSelection::default())).expect_err("403 must fail"),
        ManufacturingError::Forbidden
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_initial_prepare_posts_and_replays() {
    let draft = prepare_draft();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"count-key-initial-2001","status":"draft","version":1,"journalId":null}}"#,
    );
    let done = run(port.prepare_initial(&draft, "key-initial-2001")).expect("prepare initial");
    assert_eq!(done.id, "count-key-initial-2001");
    assert_eq!(done.status.as_deref(), Some("draft"));
    assert_eq!(done.version, 1);
    assert!(initial_prepare_receipt_ok(&draft, "key-initial-2001", &done));
    let replay = run(port.prepare_initial(&draft, "key-initial-2001")).expect("replay prepare");
    assert_eq!(replay, done);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    for needle in [
        r#""expectedVersion":0"#,
        r#""warehouseId":"wh1""#,
        r#""countDate":"2026-09-01""#,
        r#""reason":"opening physical count""#,
        r#""productId":"prod1""#,
        r#""countedQuantity":"25""#,
        r#""unitCost":"10.00""#,
        r#""allocations":[]"#,
    ] {
        assert!(calls[0].0.contains(needle), "missing {needle} in {}", calls[0].0);
    }
    assert!(calls[0].0.contains(&format!(r#""contextKey":"{}""#, "a".repeat(64))));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/initial-physical-stock"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-initial-2001"));
    let (port, _) = ok_port(r#"{"data":{"id":"count-other","status":"draft","version":1}}"#);
    assert!(matches!(
        run(port.prepare_initial(&draft, "key-initial-2001"))
            .expect_err("foreign receipt must fail closed"),
        ManufacturingError::Unavailable(_)
    ));
}

#[test]
fn http_initial_decide_submit_and_approve_bind_receipts() {
    let attachments = vec!["set1".to_owned()];
    let (port, rec) = ok_port(
        r#"{"data":{"id":"cnt1","status":"submitted","version":3,"journalId":null}}"#,
    );
    let done = run(port.decide_initial("cnt1", "submit", 2, None, &attachments, "key-initial-2002"))
        .expect("submit count");
    assert_eq!(done.status.as_deref(), Some("submitted"));
    assert_eq!(done.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert!(calls[0].0.contains(r#""attachmentSetIds":["set1"]"#));
    assert!(!calls[0].0.contains(r#""reason":""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/initial-physical-stock/cnt1/submit"
    );
    let (port, rec) = ok_port(r#"{"data":{"id":"cnt1","status":"approved","version":2}}"#);
    assert!(matches!(
        run(port.decide_initial("cnt1", "approve", 2, Some("independent review"), &[], "key-initial-2003"))
            .expect_err("stale receipt version must fail"),
        ManufacturingError::Unavailable(_)
    ));
    let calls = rec.calls();
    assert!(calls[0].0.contains(r#""reason":"independent review"#));
    assert!(!calls[0].0.contains("attachmentSetIds"));
}

#[test]
fn http_initial_masters_and_flow_paths() {
    let warehouse = MasterWarehouse {
        code: "WH2".to_owned(),
        name: "Second warehouse".to_owned(),
        branch_id: "br1".to_owned(),
    };
    let (port, rec) = ok_port(r#"{"data":{"id":"warehouses-key-initial-2004","version":1}}"#);
    let done = run(port.create_master_warehouse(&warehouse, "key-initial-2004"))
        .expect("create warehouse");
    assert!(initial_master_receipt_ok("warehouses", "key-initial-2004", &done));
    let calls = rec.calls();
    assert!(calls[0].0.contains(r#""code":"WH2""#));
    assert!(calls[0].0.contains(r#""status":"active""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/initial-physical-stock/masters/warehouses"
    );
    let product = MasterProduct {
        sku: "SKU-9".to_owned(),
        name: "Widget Nine".to_owned(),
        unit: "each".to_owned(),
        price: "12.50".to_owned(),
        tracking_mode: "lot".to_owned(),
        tax_bps: 700,
    };
    let (port, rec) = ok_port(r#"{"data":{"id":"products-key-initial-2005","version":1}}"#);
    let done = run(port.create_master_product(&product, "key-initial-2005"))
        .expect("create product");
    assert!(initial_master_receipt_ok("products", "key-initial-2005", &done));
    let calls = rec.calls();
    assert!(calls[0].0.contains(r#""itemType":"stock""#));
    assert!(calls[0].0.contains(r#""taxBps":700"#));
    let flow_body = r#"{"data":{"kind":"stock_count","recordId":"cnt1","recordVersion":2,"version":1,"canAct":true,"canManage":true,"blocker":null,"steps":[{"key":"review","action":"Review count","primary":{"name":"Reviewer One"},"blocker":null}]}}"#;
    let (port, rec) = ok_port(flow_body);
    let flow = run(port.initial_flow("cnt1")).expect("initial flow");
    assert_eq!(flow.version, 1);
    assert!(flow.can_manage);
    assert_eq!(flow.steps[0].primary_name.as_deref(), Some("Reviewer One"));
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/initial-physical-stock/cnt1/flow"
    );
    let assign = FlowAssign {
        step_key: "review".to_owned(),
        user_id: "user1".to_owned(),
        expected_version: 1,
        record_version: 2,
        reason: "reviewer assigned".to_owned(),
    };
    let (port, rec) = ok_port(r#"{"data":{"id":"cnt1","version":2}}"#);
    let done = run(port.assign_initial_flow("cnt1", &assign, "key-initial-2006"))
        .expect("assign flow");
    assert!(initial_flow_receipt_ok(1, "cnt1", &done));
    let calls = rec.calls();
    assert!(calls[0].0.contains(r#""stepKey":"review""#));
    assert!(calls[0].0.contains(r#""saveDefault":false"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/initial-physical-stock/cnt1/flow"
    );
}

#[test]
fn http_assign_initial_flow_first_assignment_wire_scope_and_denials() {
    let assign = FlowAssign {
        step_key: "approve".to_owned(),
        user_id: "user-2".to_owned(),
        expected_version: 0,
        record_version: 2,
        reason: "hand to approver please".to_owned(),
    };
    let (port, rec) = ok_port(r#"{"data":{"id":"cnt1","version":2}}"#);
    let done = run(port.assign_initial_flow("cnt1", &assign, "key-initial-2008"))
        .expect("first flow assignment");
    assert_eq!(done.id, "cnt1");
    assert_eq!(done.version, 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    for needle in [
        r#""stepKey":"approve""#,
        r#""userId":"user-2""#,
        r#""expectedVersion":0"#,
        r#""recordVersion":2"#,
        r#""reason":"hand to approver please""#,
        r#""saveDefault":false"#,
    ] {
        assert!(calls[0].0.contains(needle), "missing {needle} in {}", calls[0].0);
    }
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/initial-physical-stock/cnt1/flow"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-initial-2008"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    let (port, rec) = ok_port(r#"{"data":{"id":"cnt2","version":2}}"#);
    let err = run(port.assign_initial_flow("cnt1", &assign, "key-initial-2009"))
        .expect_err("foreign flow receipt must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable(
            "malformed initial physical stock flow receipt".to_owned()
        )
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.assign_initial_flow("cnt1", &assign, "key-initial-2010"))
        .expect_err("down write outcome must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/initial-physical-stock/cnt1/flow"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-initial-2010"));
}

#[test]
fn http_initial_validation_stays_local() {
    let receipt = r#"{"data":{"id":"count-key-initial-2007","status":"draft","version":1}}"#;
    let mut draft = prepare_draft();
    draft.context_key = "A".repeat(64);
    let (port, rec) = ok_port(receipt);
    assert!(matches!(
        run(port.prepare_initial(&draft, "key-initial-2007")).expect_err("bad context key must fail"),
        ManufacturingError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
    let mut two_lines = prepare_draft();
    two_lines.lines.push(two_lines.lines[0].clone());
    let (port, rec) = ok_port(receipt);
    assert!(matches!(
        run(port.prepare_initial(&two_lines, "key-initial-2007"))
            .expect_err("two lines must fail"),
        ManufacturingError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
    let (port, rec) = ok_port(receipt);
    assert!(matches!(
        run(port.decide_initial("cnt1", "approve", 0, Some("independent review"), &[], "key-initial-2007"))
            .expect_err("zero expected version must fail"),
        ManufacturingError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
    let product = MasterProduct {
        sku: "SKU-9".to_owned(),
        name: "Widget Nine".to_owned(),
        unit: "each".to_owned(),
        price: "12.50".to_owned(),
        tracking_mode: "lot".to_owned(),
        tax_bps: 10_001,
    };
    let (port, rec) = ok_port(receipt);
    assert!(matches!(
        run(port.create_master_product(&product, "key-initial-2007"))
            .expect_err("bad tax must fail"),
        ManufacturingError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn initial_drafts_and_role_gates_match_server() {
    let view = initial_sample();
    assert!(initial_note(&view).is_none());
    assert!(initial_prepare_note(&view).is_none());
    let draft = prepare_draft();
    assert_eq!(draft.lines[0].counted_quantity, "25");
    assert_eq!(draft.lines[0].unit_cost.as_deref(), Some("10.00"));
    assert!(draft_prepare(
        &view, "wh1", "prod1", "2026-09-02", "opening physical count", "25", "10.00", ""
    )
    .is_err());
    assert!(draft_prepare(
        &view, "wh1", "prod1", "2026-09-01", "tiny", "25", "10.00", ""
    )
    .is_err());
    assert!(draft_prepare(
        &view, "wh1", "prod1", "2026-09-01", "opening physical count", "25.0001", "10.00", ""
    )
    .is_err());
    let mut readonly = initial_sample();
    readonly.can_prepare = false;
    readonly.context_key = None;
    readonly.selection = InitialSelection::default();
    assert_eq!(
        initial_prepare_note(&readonly).as_deref(),
        Some(
            "Your role can review physical-count sources but cannot prepare one. Preparing needs the inventory.prepare permission."
        )
    );
    assert!(draft_prepare(
        &readonly, "wh1", "prod1", "2026-09-01", "opening physical count", "25", "10.00", ""
    )
    .is_err());
    let mut unavailable = initial_sample();
    unavailable.available = false;
    unavailable.unavailable_reason = Some("prior-stock-history".to_owned());
    assert_eq!(
        initial_note(&unavailable).as_deref(),
        Some("Use a current Stock assignment for the actual Company and branch scope.")
    );
    let mut history = initial_sample();
    history.unavailable_reason = Some("prior-stock-history".to_owned());
    assert!(initial_note(&history)
        .expect("history note")
        .contains("already has stock history"));
}

#[test]
fn initial_tracked_prepare_sums_lots() {
    let mut view = initial_sample();
    view.selection.product_id = Some("prod2".to_owned());
    let lots = "LOT-1,,2026-01-01,2027-01-01,2.5,10.00\nLOT-2,,2026-01-01,,1.25,10";
    let draft = draft_prepare(
        &view,
        "wh1",
        "prod2",
        "2026-09-01",
        "opening physical count",
        "",
        "",
        lots,
    )
    .expect("tracked prepare draft");
    assert_eq!(draft.lines[0].counted_quantity, "3.750");
    assert_eq!(draft.lines[0].allocations.len(), 2);
    assert_eq!(draft.lines[0].allocations[0].lot_code.as_deref(), Some("LOT-1"));
    assert!(draft_prepare(
        &view, "wh1", "prod2", "2026-09-01", "opening physical count", "", "", "LOT-1,only-two"
    )
    .is_err());
    assert!(draft_prepare(
        &view,
        "wh1",
        "prod2",
        "2026-09-01",
        "opening physical count",
        "",
        "",
        ",SN-1,,,1,10"
    )
    .is_err());
    let allocations = draft_initial_allocations(lots).expect("lot lines parse");
    assert_eq!(allocations.len(), 2);
    assert_eq!(allocations[1].expiry_date, "");
    view.products.push(InitialProduct {
        id: "prod3".to_owned(),
        sku: "SKU-3".to_owned(),
        name: "Widget C".to_owned(),
        unit: "each".to_owned(),
        tracking_mode: "serial".to_owned(),
    });
    view.selection.product_id = Some("prod3".to_owned());
    assert!(draft_prepare(
        &view, "wh1", "prod3", "2026-09-01", "opening physical count", "", "", ",SN-1,,,2,10"
    )
    .is_err());
    assert!(draft_prepare(
        &view, "wh1", "prod3", "2026-09-01", "opening physical count", "", "", ",SN-1,,,0.5,10"
    )
    .is_err());
    assert!(draft_prepare(
        &view, "wh1", "prod3", "2026-09-01", "opening physical count", "", "", ",SN-1,,,0,10"
    )
    .is_err());
    let serial = draft_prepare(
        &view,
        "wh1",
        "prod3",
        "2026-09-01",
        "opening physical count",
        "",
        "",
        ",SN-1,,,1,10\n,SN-2,,,1.000,10",
    )
    .expect("serial prepare draft");
    assert_eq!(serial.lines[0].counted_quantity, "2.000");
    assert_eq!(serial.lines[0].allocations.len(), 2);
}

#[test]
fn initial_decide_master_and_flow_drafts_gate_by_server_flags() {
    let record = initial_record_sample();
    assert_eq!(initial_actions(&record), vec!["approve", "reject"]);
    assert_eq!(initial_action_label("approve"), "Approve count");
    assert_eq!(initial_expected_status("post"), Some("posted"));
    assert_eq!(initial_expected_status("bogus"), None);
    let approve = draft_decide(&record, "approve", "independent review", "").expect("approve draft");
    assert_eq!(approve.expected_version, 2);
    assert_eq!(approve.reason.as_deref(), Some("independent review"));
    assert!(draft_decide(&record, "submit", "", "set1").is_err());
    assert!(draft_decide(&record, "approve", "no", "").is_err());
    let mut draft_record = initial_record_sample();
    draft_record.can_submit = true;
    let submit = draft_decide(&draft_record, "submit", "", "set1, set2").expect("submit draft");
    assert_eq!(submit.attachments, vec!["set1".to_owned(), "set2".to_owned()]);
    assert!(initial_decide_receipt_ok(
        &approve,
        "cnt1",
        &InitialReceipt {
            id: "cnt1".to_owned(),
            status: Some("approved".to_owned()),
            version: 3,
            journal_id: None,
        }
    ));
    assert!(!initial_decide_receipt_ok(
        &approve,
        "cnt1",
        &InitialReceipt {
            id: "cnt1".to_owned(),
            status: Some("approved".to_owned()),
            version: 2,
            journal_id: None,
        }
    ));
    let warehouse = draft_master_warehouse("WH2", "Second warehouse", "br1").expect("warehouse draft");
    assert_eq!(warehouse.branch_id, "br1");
    assert!(draft_master_warehouse("W", "Second warehouse", "br1").is_err());
    assert!(draft_master_warehouse("WH2", "Second warehouse", "").is_err());
    let product = draft_master_product("SKU-9", "Widget Nine", "each", "12.50", "lot", "700")
        .expect("product draft");
    assert_eq!(product.tax_bps, 700);
    assert!(draft_master_product("SKU-9", "Widget Nine", "each", "12.505", "lot", "700").is_err());
    assert!(draft_master_product("SKU-9", "Widget Nine", "each", "12.50", "serial", "10001").is_err());
    let flow = initial_flow_sample();
    let assign = draft_flow_assign(&flow, "review", "user1", "reviewer assigned")
        .expect("flow assign draft");
    assert_eq!(assign.expected_version, 1);
    assert_eq!(assign.record_version, 2);
    let mut closed_flow = initial_flow_sample();
    closed_flow.can_manage = false;
    assert!(draft_flow_assign(&closed_flow, "review", "user1", "reviewer assigned").is_err());
    let selection = selection_draft("wh1", "prod1", "2026-09-01").expect("selection draft");
    assert_eq!(selection.count_date.as_deref(), Some("2026-09-01"));
    assert!(selection_draft("wh1", "prod1", "2026-13-01").is_err());
}

#[test]
fn mock_initial_paths_and_forbidden_gate() {
    let mock = Mock::sample();
    let page = run(mock.initial_view(&InitialSelection::default())).expect("mock initial view");
    assert!(page.can_prepare);
    assert_eq!(page.warehouses.len(), 1);
    let record_page = run(mock.initial_record("cnt1")).expect("mock initial record");
    assert_eq!(record_page.record.expect("record").number, "IC-1");
    let draft = prepare_draft();
    let done = run(mock.prepare_initial(&draft, "key-initial-3001")).expect("mock prepare");
    assert!(initial_prepare_receipt_ok(&draft, "key-initial-3001", &done));
    let replay = run(mock.prepare_initial(&draft, "key-initial-3001")).expect("mock replay prepare");
    assert_eq!(replay, done);
    let decided = run(mock.decide_initial("cnt1", "approve", 2, Some("independent review"), &[], "key-initial-3002"))
        .expect("mock decide");
    assert_eq!(decided.status.as_deref(), Some("approved"));
    let mut denied = Mock::sample();
    denied.fail = Some(ManufacturingError::Forbidden);
    assert_eq!(
        run(denied.initial_view(&InitialSelection::default())).expect_err("denied view must fail"),
        ManufacturingError::Forbidden
    );
    assert_eq!(
        run(denied.prepare_initial(&draft, "key-initial-3003")).expect_err("denied prepare must fail"),
        ManufacturingError::Forbidden
    );
}

fn resource_workspace_body() -> String {
    r#"{"data":{"scenarios":[],"recommendations":[],"resources":[{"id":"res1","company_id":"co1","branch_id":"br1","code":"LINE-1","name":"Assembly line","daily_minutes":480,"work_weekdays":[1,2,3,4,5],"status":"active","version":2,"created_by":"u1","created_at":1,"updated_at":2},{"id":"res2","company_id":"co1","branch_id":"br1","code":"LINE-2","name":"Packing line","daily_minutes":300,"work_weekdays":[1,2,3,4,5,6],"status":"archived","version":1,"created_by":"u1","created_at":1,"updated_at":2}],"calendar":[{"resource_id":"res1","work_date":"2026-09-01","available_minutes":240,"reason":"public holiday","version":3,"updated_by":"u1","updated_at":5}],"allocations":[]},"context":{"permissions":["records.read","records.write","records.review"],"role":"planner"}}"#.to_owned()
}

fn resource_input_sample() -> ResourceInput {
    draft_resource("br1", "LINE-3", "Finishing line", "360", "1,2,3,4,5", "active")
        .expect("resource draft")
}

fn calendar_input_sample() -> SaveCalendar {
    draft_calendar("2026-09-02", "200", "planned maintenance", 2, 0).expect("calendar draft")
}

#[test]
fn http_list_resources_parse_populated_page() {
    let rec = Rec::new(200, &resource_workspace_body());
    let port = http(rec.clone());
    let page = run(port.list_resources()).expect("resource page");
    assert_eq!(page.items.len(), 2);
    let first = &page.items[0];
    assert_eq!(first.id, "res1");
    assert_eq!(first.branch_id, "br1");
    assert_eq!(first.code, "LINE-1");
    assert_eq!(first.name, "Assembly line");
    assert_eq!(first.daily_minutes, 480);
    assert_eq!(first.work_weekdays, vec![1, 2, 3, 4, 5]);
    assert_eq!(first.status, "active");
    assert_eq!(first.version, 2);
    assert_eq!(page.calendar.len(), 1);
    assert_eq!(page.calendar[0].resource_id, "res1");
    assert_eq!(page.calendar[0].work_date, "2026-09-01");
    assert_eq!(page.calendar[0].available_minutes, 240);
    assert_eq!(page.calendar[0].version, 3);
    assert!(page.access.read);
    assert!(resource_access_ok(&page.access));
    assert!(resource_note(&page.access).is_none());
    assert_eq!(active_resource_count(&page), 1);
    assert_eq!(calendar_expected(&page, "res1", "2026-09-01"), 3);
    assert_eq!(calendar_expected(&page, "res1", "2026-09-02"), 0);
    assert_eq!(calendar_for(&page, "res2").len(), 0);
    let rows = resource_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].id, "res1");
    assert_eq!(rows[0].title, "Assembly line");
    assert_eq!(rows[0].amount, "480 min/day");
    assert_eq!(pick_resource(&page, "res2"), Pick::Show("res2".to_owned()));
    assert_eq!(pick_resource(&page, "missing"), Pick::Missing("missing".to_owned()));
    assert!(find_resource(&page, "res1").is_some());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/workspace"
    );
}

#[test]
fn http_list_resources_missing_and_malformed_fail_closed() {
    let (port, rec) = ok_port(r#"{"data":{"resources":[]},"context":{}}"#);
    let err = run(port.list_resources()).expect_err("missing calendar key must fail");
    assert!(matches!(err, ManufacturingError::Unavailable(_)));
    assert_eq!(rec.calls().len(), 1);
    let (port, _) = ok_port(
        r#"{"data":{"resources":[{"id":"res1","branch_id":"br1","code":"L1","name":"Line","daily_minutes":0,"work_weekdays":[1],"status":"active","version":1}],"calendar":[]},"context":{}}"#,
    );
    let err = run(port.list_resources()).expect_err("zero daily minutes must fail");
    assert!(matches!(err, ManufacturingError::Unavailable(_)));
    let (port, _) = ok_port(
        r#"{"data":{"resources":[],"calendar":[{"resource_id":"ghost","work_date":"2026-09-01","available_minutes":10,"reason":"holiday closure","version":1}]},"context":{}}"#,
    );
    let err = run(port.list_resources()).expect_err("orphan calendar row must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("planning calendar resource mismatch".to_owned())
    );
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    assert_eq!(
        run(port.list_resources()).expect_err("403 list must fail"),
        ManufacturingError::Forbidden
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, _) = down_port();
    assert!(matches!(
        run(port.list_resources()).expect_err("down list must fail"),
        ManufacturingError::Unavailable(_)
    ));
}

#[test]
fn http_get_resource_reads_from_list_and_missing_is_none() {
    let rec = Rec::new(200, &resource_workspace_body());
    let port = http(rec.clone());
    let found = run(port.get_resource("res1")).expect("resource record");
    assert_eq!(found.expect("res1 present").code, "LINE-1");
    let rec = Rec::new(200, &resource_workspace_body());
    let port = http(rec);
    assert!(run(port.get_resource("missing")).expect("missing record").is_none());
    let (port, rec) = ok_port("{}");
    let err = run(port.get_resource("")).expect_err("empty id must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("planning resource id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn draft_resource_and_calendar_validate_inputs() {
    let draft = resource_input_sample();
    assert_eq!(draft.branch_id, "br1");
    assert_eq!(draft.code, "LINE-3");
    assert_eq!(draft.daily_minutes, 360);
    assert_eq!(draft.work_weekdays, vec![1, 2, 3, 4, 5]);
    let shuffled = draft_resource("br1", "LINE-3", "Finishing line", "360", "5,1, 3,3", "archived")
        .expect("shuffled weekdays draft");
    assert_eq!(shuffled.work_weekdays, vec![1, 3, 5]);
    assert!(draft_resource("", "LINE-3", "Finishing line", "360", "1,2", "active").is_err());
    assert!(draft_resource("br1", "L", "Finishing line", "360", "1,2", "active").is_err());
    assert!(draft_resource("br1", "LINE-3", "F", "360", "1,2", "active").is_err());
    assert!(draft_resource("br1", "LINE-3", "Finishing line", "0", "1,2", "active").is_err());
    assert!(draft_resource("br1", "LINE-3", "Finishing line", "1441", "1,2", "active").is_err());
    assert!(draft_resource("br1", "LINE-3", "Finishing line", "abc", "1,2", "active").is_err());
    assert!(draft_resource("br1", "LINE-3", "Finishing line", "360", "", "active").is_err());
    assert!(draft_resource("br1", "LINE-3", "Finishing line", "360", "7", "active").is_err());
    assert!(draft_resource("br1", "LINE-3", "Finishing line", "360", "1,,2", "active").is_err());
    assert!(draft_resource("br1", "LINE-3", "Finishing line", "360", "1,2,3,4,5,6,0,1", "active").is_err());
    assert!(draft_resource("br1", "LINE-3", "Finishing line", "360", "1,2", "paused").is_err());
    let cal = calendar_input_sample();
    assert_eq!(cal.work_date, "2026-09-02");
    assert_eq!(cal.available_minutes, 200);
    assert_eq!(cal.resource_version, 2);
    assert_eq!(cal.expected_version, 0);
    assert!(draft_calendar("2026-13-01", "200", "planned maintenance", 2, 0).is_err());
    assert!(draft_calendar("2026-9-2", "200", "planned maintenance", 2, 0).is_err());
    assert!(draft_calendar("2026-09-02", "-1", "planned maintenance", 2, 0).is_err());
    assert!(draft_calendar("2026-09-02", "1441", "planned maintenance", 2, 0).is_err());
    assert!(draft_calendar("2026-09-02", "200", "no", 2, 0).is_err());
    assert!(draft_calendar("2026-09-02", "200", "planned maintenance", 0, 0).is_err());
    assert!(draft_calendar("2026-09-02", "200", "planned maintenance", 2, -1).is_err());
    let zero = draft_calendar("2026-09-02", "0", "planned shutdown", 2, 3).expect("zero minutes");
    assert_eq!(zero.available_minutes, 0);
    assert_eq!(zero.expected_version, 3);
}

#[test]
fn resource_role_gate_needs_write_and_review() {
    let both = Access {
        read: true,
        write: true,
        review: true,
        role: Some("planner".to_owned()),
    };
    assert!(resource_access_ok(&both));
    assert!(resource_note(&both).is_none());
    let write_only = Access {
        read: true,
        write: true,
        review: false,
        role: Some("planner".to_owned()),
    };
    assert!(!resource_access_ok(&write_only));
    let note = resource_note(&write_only).expect("write-only note");
    assert!(note.contains("records.write"));
    assert!(note.contains("records.review"));
    let review_only = Access {
        read: true,
        write: false,
        review: true,
        role: Some("reviewer".to_owned()),
    };
    assert!(!resource_access_ok(&review_only));
    assert!(resource_note(&review_only).is_some());
    assert!(!resource_access_ok(&Access::none()));
    assert!(resource_note(&Access::none()).is_some());
}

#[test]
fn http_create_resource_posts_real_command_and_replay() {
    let draft = resource_input_sample();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"production-resource-key-resource-1001","status":"active","version":1},"context":{}}"#,
    );
    let done = run(port.create_resource(&draft, "key-resource-1001")).expect("create resource");
    assert_eq!(done.id, "production-resource-key-resource-1001");
    assert_eq!(done.status, "active");
    assert_eq!(done.version, 1);
    assert!(resource_create_receipt_ok(&draft, "key-resource-1001", &done));
    let replay = run(port.create_resource(&draft, "key-resource-1001")).expect("replay create");
    assert_eq!(replay, done);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert!(calls[0].0.starts_with("POST "));
    for needle in [
        r#""branchId":"br1""#,
        r#""code":"LINE-3""#,
        r#""name":"Finishing line""#,
        r#""dailyMinutes":360"#,
        r#""workWeekdays":[1,2,3,4,5]"#,
        r#""status":"active""#,
    ] {
        assert!(calls[0].0.contains(needle), "missing {needle} in {}", calls[0].0);
    }
    assert!(!calls[0].0.contains("expectedVersion"));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/resources"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-resource-1001"));
}

#[test]
fn http_create_resource_validation_and_denial_stay_closed() {
    let good = resource_input_sample();
    let mut drafts = Vec::new();
    let mut draft = good.clone();
    draft.branch_id = String::new();
    drafts.push(draft);
    let mut draft = good.clone();
    draft.code = "L".to_owned();
    drafts.push(draft);
    let mut draft = good.clone();
    draft.name = "F".to_owned();
    drafts.push(draft);
    let mut draft = good.clone();
    draft.daily_minutes = 0;
    drafts.push(draft);
    let mut draft = good.clone();
    draft.daily_minutes = 1441;
    drafts.push(draft);
    let mut draft = good.clone();
    draft.work_weekdays = Vec::new();
    drafts.push(draft);
    let mut draft = good.clone();
    draft.work_weekdays = vec![7];
    drafts.push(draft);
    let mut draft = good.clone();
    draft.status = "paused".to_owned();
    drafts.push(draft);
    for draft in &drafts {
        let (port, rec) = ok_port("{}");
        let err = run(port.create_resource(draft, "key-resource-2001"))
            .expect_err("invalid resource input must fail locally");
        assert!(matches!(err, ManufacturingError::Invalid(_)), "got {err:?}");
        assert!(rec.calls().is_empty());
    }
    let (port, rec) = ok_port("{}");
    let err = run(port.create_resource(&good, "bad key!")).expect_err("bad key must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("Use a valid Idempotency-Key for this action.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let (port, rec) = err_port(403, "PLANNING_RESOURCE_SCOPE", "reviewer required");
    assert_eq!(
        run(port.create_resource(&good, "key-resource-2002")).expect_err("403 create must fail"),
        ManufacturingError::Forbidden
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(422, "VALIDATION", "resource code already exists");
    assert_eq!(
        run(port.create_resource(&good, "key-resource-2003")).expect_err("422 create must fail"),
        ManufacturingError::Invalid("resource code already exists".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_create_resource_receipt_fail_closed() {
    let draft = resource_input_sample();
    for body in [
        r#"{"data":{"id":"other","status":"active","version":1},"context":{}}"#,
        r#"{"data":{"id":"production-resource-key-resource-3001","status":"archived","version":1},"context":{}}"#,
        r#"{"data":{"id":"production-resource-key-resource-3001","status":"active","version":2},"context":{}}"#,
        r#"{"data":{"id":"production-resource-key-resource-3001","version":1},"context":{}}"#,
        r#"{}"#,
    ] {
        let (port, rec) = ok_port(body);
        let err = run(port.create_resource(&draft, "key-resource-3001"))
            .expect_err("mismatched receipt must fail closed");
        assert!(matches!(err, ManufacturingError::Unavailable(_)), "got {err:?} for {body}");
        assert_eq!(rec.calls().len(), 1);
    }
    let wrong = ResourceCommand {
        id: "production-resource-key-resource-3001".to_owned(),
        status: "archived".to_owned(),
        version: 1,
    };
    assert!(!resource_create_receipt_ok(&draft, "key-resource-3001", &wrong));
}

#[test]
fn http_update_resource_posts_bounded_command_and_replay() {
    let draft = resource_input_sample();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"res1","status":"active","version":3},"context":{}}"#,
    );
    let done = run(port.update_resource("res1", &draft, 2, "key-resource-4001"))
        .expect("update resource");
    assert_eq!(done.id, "res1");
    assert_eq!(done.status, "active");
    assert_eq!(done.version, 3);
    assert!(resource_update_receipt_ok("res1", &draft, 2, &done));
    let replay = run(port.update_resource("res1", &draft, 2, "key-resource-4001"))
        .expect("replay update");
    assert_eq!(replay, done);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert!(calls[0].0.contains(r#""code":"LINE-3""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/resources/res1"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-resource-4001"));
    let (port, rec) = ok_port("{}");
    let err = run(port.update_resource("res1", &draft, 0, "key-resource-4002"))
        .expect_err("zero version must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("reload the planning resource before updating".to_owned())
    );
    assert!(rec.calls().is_empty());
    let (port, rec) = err_port(409, "PLANNING_RESOURCE_CHANGED", "resource changed");
    assert_eq!(
        run(port.update_resource("res1", &draft, 2, "key-resource-4003"))
            .expect_err("409 update must fail"),
        ManufacturingError::Conflict("resource changed".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "PLANNING_ACCESS_CHANGED", "reviewer required");
    assert_eq!(
        run(port.update_resource("res1", &draft, 2, "key-resource-4004"))
            .expect_err("403 update must fail"),
        ManufacturingError::Forbidden
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_update_resource_receipt_fail_closed() {
    let draft = resource_input_sample();
    for body in [
        r#"{"data":{"id":"res2","status":"active","version":3},"context":{}}"#,
        r#"{"data":{"id":"res1","status":"archived","version":3},"context":{}}"#,
        r#"{"data":{"id":"res1","status":"active","version":2},"context":{}}"#,
        r#"{"data":{"id":"res1","status":"active","version":4},"context":{}}"#,
        r#"{}"#,
    ] {
        let (port, rec) = ok_port(body);
        let err = run(port.update_resource("res1", &draft, 2, "key-resource-5001"))
            .expect_err("mismatched receipt must fail closed");
        assert!(
            matches!(err, ManufacturingError::Unavailable(_)),
            "expected Unavailable, got {err:?} for {body}"
        );
        assert_eq!(rec.calls().len(), 1);
    }
    let stale = ResourceCommand {
        id: "res1".to_owned(),
        status: "active".to_owned(),
        version: 2,
    };
    assert!(!resource_update_receipt_ok("res1", &draft, 2, &stale));
}

#[test]
fn http_save_calendar_posts_bounded_command_and_replay() {
    let draft = calendar_input_sample();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"res1","workDate":"2026-09-02","version":1},"context":{}}"#,
    );
    let done = run(port.save_calendar("res1", &draft, "key-calendar-6001")).expect("save calendar");
    assert_eq!(done.id, "res1");
    assert_eq!(done.work_date, "2026-09-02");
    assert_eq!(done.version, 1);
    assert!(calendar_receipt_ok("res1", &draft, &done));
    let replay = run(port.save_calendar("res1", &draft, "key-calendar-6001"))
        .expect("replay calendar");
    assert_eq!(replay, done);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert!(calls[0].0.starts_with("POST "));
    for needle in [
        r#""expectedVersion":0"#,
        r#""resourceVersion":2"#,
        r#""workDate":"2026-09-02""#,
        r#""availableMinutes":200"#,
        r#""reason":"planned maintenance""#,
    ] {
        assert!(calls[0].0.contains(needle), "missing {needle} in {}", calls[0].0);
    }
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/resources/res1/calendar"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-calendar-6001"));
    let existing = SaveCalendar {
        expected_version: 3,
        ..calendar_input_sample()
    };
    let (port, _) = ok_port(
        r#"{"data":{"id":"res1","workDate":"2026-09-02","version":4},"context":{}}"#,
    );
    let done = run(port.save_calendar("res1", &existing, "key-calendar-6002"))
        .expect("save existing calendar day");
    assert_eq!(done.version, 4);
    assert!(calendar_receipt_ok("res1", &existing, &done));
}

#[test]
fn http_save_calendar_validation_denial_and_receipt_fail_closed() {
    let good = calendar_input_sample();
    let mut drafts = Vec::new();
    let mut draft = good.clone();
    draft.work_date = "2026-02-30".to_owned();
    drafts.push(draft);
    let mut draft = good.clone();
    draft.available_minutes = -1;
    drafts.push(draft);
    let mut draft = good.clone();
    draft.available_minutes = 1441;
    drafts.push(draft);
    let mut draft = good.clone();
    draft.reason = "no".to_owned();
    drafts.push(draft);
    let mut draft = good.clone();
    draft.resource_version = 0;
    drafts.push(draft);
    let mut draft = good.clone();
    draft.expected_version = -1;
    drafts.push(draft);
    for draft in &drafts {
        let (port, rec) = ok_port("{}");
        let err = run(port.save_calendar("res1", draft, "key-calendar-7001"))
            .expect_err("invalid calendar input must fail locally");
        assert!(matches!(err, ManufacturingError::Invalid(_)), "got {err:?}");
        assert!(rec.calls().is_empty());
    }
    let (port, rec) = err_port(403, "PLANNING_RESOURCE_SCOPE", "reviewer required");
    assert_eq!(
        run(port.save_calendar("res1", &good, "key-calendar-7002")).expect_err("403 must fail"),
        ManufacturingError::Forbidden
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(
        409,
        "PLANNING_CALENDAR_CAPACITY_EXCEEDED",
        "released capacity exceeds the override",
    );
    assert_eq!(
        run(port.save_calendar("res1", &good, "key-calendar-7003")).expect_err("409 must fail"),
        ManufacturingError::Conflict("released capacity exceeds the override".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    for body in [
        r#"{"data":{"id":"res2","workDate":"2026-09-02","version":1},"context":{}}"#,
        r#"{"data":{"id":"res1","workDate":"2026-09-03","version":1},"context":{}}"#,
        r#"{"data":{"id":"res1","workDate":"2026-09-02","version":2},"context":{}}"#,
        r#"{"data":{"id":"res1","version":1},"context":{}}"#,
        r#"{}"#,
    ] {
        let (port, rec) = ok_port(body);
        let err = run(port.save_calendar("res1", &good, "key-calendar-7004"))
            .expect_err("mismatched receipt must fail closed");
        assert!(
            matches!(err, ManufacturingError::Unavailable(_)),
            "expected Unavailable, got {err:?} for {body}"
        );
        assert_eq!(rec.calls().len(), 1);
    }
    let wrong = CalendarCommand {
        id: "res1".to_owned(),
        work_date: "2026-09-02".to_owned(),
        version: 2,
    };
    assert!(!calendar_receipt_ok("res1", &good, &wrong));
}

#[test]
fn resource_page_samples_carry_calendar_rows() {
    let page = ResourcePage {
        items: vec![Resource {
            id: "res1".to_owned(),
            branch_id: "br1".to_owned(),
            code: "LINE-1".to_owned(),
            name: "Assembly line".to_owned(),
            daily_minutes: 480,
            work_weekdays: vec![1, 2, 3, 4, 5],
            status: "active".to_owned(),
            version: 2,
        }],
        calendar: vec![CalendarDay {
            resource_id: "res1".to_owned(),
            work_date: "2026-09-01".to_owned(),
            available_minutes: 0,
            reason: "planned shutdown".to_owned(),
            version: 1,
        }],
        access: Access {
            read: true,
            write: true,
            review: false,
            role: Some("planner".to_owned()),
        },
    };
    assert_eq!(calendar_for(&page, "res1").len(), 1);
    assert_eq!(calendar_expected(&page, "res1", "2026-09-01"), 1);
    assert!(!resource_access_ok(&page.access));
    let mut full = page.clone();
    full.access.review = true;
    assert!(resource_access_ok(&full.access));
}

fn prep_data() -> String {
    let key = "a".repeat(64);
    format!(
        r#"{{"companyId":"co1","available":true,"configured":false,"contextKey":"{key}","canCreateChart":true,"canCreateAccount":true,"canCreatePeriod":true,"canConfirmRate":true,"functionalCurrency":"THB","unsupportedExistingMapping":false,"charts":[{{"id":"chart1","name":"Main THB chart","baseCurrency":"THB"}}],"accounts":[{{"id":"acct1","chartId":"chart1","code":"1001","name":"Receivable","category":"asset","currency":"THB","controlKind":"receivable"}}],"periods":[{{"id":"per1","name":"2026","startDate":"2026-01-01","endDate":"2026-12-31","state":"open","version":0}}],"rates":[{{"id":"rate1","currency":"EUR","effectiveDate":"2026-01-01","currencyPerUsd":"36.50","confirmedAt":100}}],"unavailableReason":null}}"#
    )
}

fn profiles_data() -> String {
    let key = "a".repeat(64);
    format!(
        r#"{{"companyId":"co1","available":true,"contextKey":"{key}","canPrepare":true,"unsupportedExistingMapping":false,"currency":"THB","chartId":"chart1","unavailableReason":null,"charts":[{{"id":"chart1","name":"Main THB chart","baseCurrency":"THB"}}],"accounts":[{{"id":"acct-inv","chartId":"chart1","code":"1101","name":"Inventory","category":"asset","currency":"THB","controlKind":"none","status":"active"}},{{"id":"acct-wip","chartId":"chart1","code":"1102","name":"WIP","category":"asset","currency":"THB","controlKind":"none","status":"active"}},{{"id":"acct-labor","chartId":"chart1","code":"2101","name":"Labor","category":"liability","currency":"THB","controlKind":"none","status":"active"}},{{"id":"acct-overhead","chartId":"chart1","code":"5101","name":"Overhead","category":"expense","currency":"THB","controlKind":"none","status":"active"}},{{"id":"acct-scrap","chartId":"chart1","code":"5102","name":"Scrap","category":"expense","currency":"THB","controlKind":"none","status":"active"}}],"profiles":[{{"id":"prof1","status":"draft","version":1,"currency":"THB","chartId":"chart1","inventoryAccountId":"acct-inv","wipAccountId":"acct-wip","laborAccountId":"acct-labor","overheadAccountId":"acct-overhead","scrapAccountId":"acct-scrap","canApprove":true,"canReject":true,"canRetire":false}}]}}"#
    )
}

fn existing_data() -> String {
    let key = "a".repeat(64);
    format!(
        r#"{{"companyId":"co1","available":true,"schemaAvailable":true,"configured":true,"confirmed":false,"version":0,"canConfirm":true,"contextKey":"{key}","configuration":{{"chartId":"chart1","currency":"THB","receivableAccountId":"acct1","payableAccountId":"acct2","revenueAccountId":"acct3","inventoryAccountId":"acct4","clearingAccountId":"acct5","cogsAccountId":"acct6","inputTaxAccountId":"acct7","outputTaxAccountId":"acct8","cashAccountId":"acct9"}},"previewChart":{{"id":"chart1","name":"Main THB chart","baseCurrency":"THB"}},"previewAccounts":[{{"id":"acct1","code":"1001","name":"Receivable","currency":"THB"}}],"effectiveSalesConfiguration":{{"chartId":"chart1","currency":"THB","receivableAccountId":"acct1","revenueAccountId":"acct3","outputTaxAccountId":null}},"expectedSalesDefaults":{{"id":"defaults1","version":2}},"unavailableReason":null}}"#
    )
}

fn prep_chart_draft() -> PrepChartInput {
    draft_prep_chart(&prep_sample(), "New chart", "IFRS").expect("chart draft")
}

fn prep_account_draft() -> PrepAccountInput {
    draft_prep_account(&prep_sample(), "chart1", "1009", "New account", "asset", "THB", "none")
        .expect("account draft")
}

fn prep_period_draft() -> PrepPeriodInput {
    draft_prep_period(&prep_sample(), "2027", "2027-01-01", "2027-12-31").expect("period draft")
}

fn prep_rate_draft() -> PrepRateInput {
    draft_prep_rate(&prep_sample(), "EUR", "2026-02-01", "36.75", "reviewed").expect("rate draft")
}

fn prep_profile_draft() -> PrepProfileInput {
    draft_prep_profile(
        &profiles_sample(),
        Some("acct-inv"),
        "chart1",
        "acct-inv",
        "acct-wip",
        "acct-labor",
        "acct-overhead",
        "acct-scrap",
    )
    .expect("profile draft")
}

#[test]
fn http_prep_view_parses_populated_and_unavailable() {
    let (port, rec) = ok_port(&posting_envelope(&prep_data()));
    let page = run(port.prep_view()).expect("prep view");
    assert_eq!(page.company_id, "co1");
    assert!(page.available);
    assert_eq!(page.configured, Some(false));
    assert_eq!(page.functional_currency, "THB");
    assert!(page.can_create_chart && page.can_create_account);
    assert!(page.can_create_period && page.can_confirm_rate);
    assert_eq!(page.charts.len(), 1);
    assert_eq!(page.accounts[0].control_kind, "receivable");
    assert_eq!(page.periods[0].state, "open");
    assert_eq!(page.rates[0].currency_per_usd, "36.50");
    assert!(page.access.can_write() && page.access.can_review());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/posting-setup/prerequisites"
    );
    let unavailable = posting_envelope(
        r#"{"companyId":"co1","available":false,"configured":null,"contextKey":null,"canCreateChart":false,"canCreateAccount":false,"canCreatePeriod":false,"canConfirmRate":false,"functionalCurrency":"THB","unsupportedExistingMapping":false,"charts":[],"accounts":[],"periods":[],"rates":[],"unavailableReason":"purchase-required"}"#,
    );
    let (port, _) = ok_port(&unavailable);
    let page = run(port.prep_view()).expect("unavailable prep view");
    assert!(!page.available);
    assert_eq!(page.unavailable_reason.as_deref(), Some("purchase-required"));
    assert!(!page.access.can_write());
}

#[test]
fn http_prep_and_profiles_views_malformed_and_denied_fail_closed() {
    let base = prep_data();
    let cases = vec![
        "{}".to_owned(),
        posting_envelope(&base.replace(&"a".repeat(64), &"A".repeat(64))),
        posting_envelope(&base.replace(r#""functionalCurrency":"THB""#, r#""functionalCurrency":"USD""#)),
        posting_envelope(&base.replace(r#""confirmedAt":100"#, r#""confirmedAt":"soon""#)),
        posting_envelope(&base.replace(r#""unavailableReason":null"#, r#""unavailableReason":"bogus""#)),
    ];
    for body in cases {
        let (port, rec) = ok_port(&body);
        let err = run(port.prep_view()).expect_err("malformed prep view must fail closed");
        assert!(
            matches!(err, ManufacturingError::Unavailable(_)),
            "expected Unavailable, got {err:?} for {body}"
        );
        assert_eq!(rec.calls().len(), 1);
    }
    let bad_profiles = posting_envelope(&profiles_data().replace(r#""status":"draft""#, r#""status":"pending""#));
    let (port, _) = ok_port(&bad_profiles);
    assert!(matches!(
        run(port.profiles_view()).expect_err("bad profile status must fail"),
        ManufacturingError::Unavailable(_)
    ));
    let (port, rec) = err_port(403, "PERMISSION_REQUIRED", "finance authority required");
    assert_eq!(
        run(port.prep_view()).expect_err("403 prep view must fail"),
        ManufacturingError::Forbidden
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, _) = err_port(401, "UNAUTHENTICATED", "sign in");
    assert_eq!(
        run(port.profiles_view()).expect_err("401 profiles view must fail"),
        ManufacturingError::Unauthorized
    );
    let (port, _) = down_port();
    assert_eq!(
        run(port.existing_view()).expect_err("down existing view must fail"),
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_profiles_and_existing_views_parse_populated() {
    let (port, rec) = ok_port(&posting_envelope(&profiles_data()));
    let page = run(port.profiles_view()).expect("profiles view");
    assert!(page.can_prepare);
    assert_eq!(page.currency.as_deref(), Some("THB"));
    assert_eq!(page.chart_id.as_deref(), Some("chart1"));
    assert_eq!(page.accounts.len(), 5);
    assert_eq!(page.profiles.len(), 1);
    assert_eq!(page.profiles[0].status, "draft");
    assert!(page.profiles[0].can_approve && !page.profiles[0].can_retire);
    assert!(page.access.can_write() && page.access.can_review());
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/posting-setup/profiles"
    );
    let unavailable = posting_envelope(
        r#"{"companyId":"co1","available":false,"contextKey":null,"canPrepare":false,"unsupportedExistingMapping":false,"currency":null,"chartId":null,"unavailableReason":"authority-required","charts":[],"accounts":[],"profiles":[]}"#,
    );
    let (port, _) = ok_port(&unavailable);
    let page = run(port.profiles_view()).expect("unavailable profiles view");
    assert!(!page.available && page.profiles.is_empty());
    let (port, rec) = ok_port(&posting_envelope(&existing_data()));
    let page = run(port.existing_view()).expect("existing view");
    assert!(page.can_confirm);
    assert_eq!(page.confirmed, Some(false));
    assert_eq!(page.version, Some(0));
    assert_eq!(page.configuration.expect("config").cash_account_id, "acct9");
    assert_eq!(page.preview_accounts[0].code, "1001");
    assert!(page.effective_sales.expect("sales").output_tax_account_id.is_none());
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/posting-setup/existing"
    );
    let bad_existing =
        posting_envelope(&existing_data().replace(r#""confirmed":false,"version":0"#, r#""confirmed":true,"version":0"#));
    let (port, _) = ok_port(&bad_existing);
    assert!(matches!(
        run(port.existing_view()).expect_err("confirmed version mismatch must fail"),
        ManufacturingError::Unavailable(_)
    ));
}

#[test]
fn http_prep_chart_account_period_rate_post_and_replay() {
    let chart = prep_chart_draft();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"chart9","companyId":"co1","name":"New chart","baseCurrency":"THB","accountingBasis":"IFRS","version":1}}"#,
    );
    let done = run(port.create_prep_chart(&chart, "key-prep-7001")).expect("create chart");
    assert_eq!(done.id, "chart9");
    assert!(prep_receipt_ok(
        &PrepIntent::Chart(chart.clone()),
        "key-prep-7001",
        &PrepDone::Chart(done.clone())
    ));
    let replay = run(port.create_prep_chart(&chart, "key-prep-7001")).expect("replay chart");
    assert_eq!(replay, done);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    for needle in [
        r#""expectedVersion":0"#,
        r#""name":"New chart""#,
        r#""baseCurrency":"THB""#,
        r#""accountingBasis":"IFRS""#,
    ] {
        assert!(calls[0].0.contains(needle), "missing {needle} in {}", calls[0].0);
    }
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/posting-setup/charts"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-prep-7001"));
    let account = prep_account_draft();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"acct9","companyId":"co1","chartId":"chart1","code":"1009","name":"New account","category":"asset","currency":"THB","isControl":false,"controlKind":"none","version":1}}"#,
    );
    let done = run(port.create_prep_account(&account, "key-prep-7002")).expect("create account");
    assert!(prep_receipt_ok(
        &PrepIntent::Account(account.clone()),
        "key-prep-7002",
        &PrepDone::Account(done.clone())
    ));
    let replay = run(port.create_prep_account(&account, "key-prep-7002")).expect("replay account");
    assert_eq!(replay, done);
    assert!(rec.calls()[0].1.ends_with("/production/posting-setup/accounts"));
    for needle in [r#""code":"1009""#, r#""isControl":false"#, r#""controlKind":"none""#] {
        assert!(rec.calls()[0].0.contains(needle));
    }
    let period = prep_period_draft();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"per9","companyId":"co1","name":"2027","startDate":"2027-01-01","endDate":"2027-12-31","state":"open","version":0}}"#,
    );
    let done = run(port.create_prep_period(&period, "key-prep-7003")).expect("create period");
    assert_eq!(done.version, 0);
    let replay = run(port.create_prep_period(&period, "key-prep-7003")).expect("replay period");
    assert_eq!(replay, done);
    assert!(rec.calls()[0].1.ends_with("/production/posting-setup/periods"));
    let rate = prep_rate_draft();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"rate9","currency":"EUR","effectiveDate":"2026-02-01","currencyPerUsd":"36.75","confirmedAt":200}}"#,
    );
    let done = run(port.confirm_prep_rate(&rate, "key-prep-7004")).expect("confirm rate");
    assert_eq!(done.confirmed_at, 200);
    let replay = run(port.confirm_prep_rate(&rate, "key-prep-7004")).expect("replay rate");
    assert_eq!(replay, done);
    assert!(rec.calls()[0].1.ends_with("/production/posting-setup/rates"));
    for needle in [r#""currency":"EUR""#, r#""currencyPerUsd":"36.75""#, r#""note":"reviewed""#] {
        assert!(rec.calls()[0].0.contains(needle));
    }
}

#[test]
fn http_prep_profile_decision_and_existing_post_and_replay() {
    let profile = prep_profile_draft();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"mfg-accounting-key-profile-7101","status":"draft","version":1}}"#,
    );
    let done = run(port.create_prep_profile(&profile, "key-profile-7101")).expect("create profile");
    assert!(prep_receipt_ok(
        &PrepIntent::Profile(profile.clone()),
        "key-profile-7101",
        &PrepDone::Profile(done.clone())
    ));
    let replay = run(port.create_prep_profile(&profile, "key-profile-7101")).expect("replay profile");
    assert_eq!(replay, done);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert!(calls[0].1.ends_with("/production/posting-setup/profiles"));
    for needle in [
        r#""chartId":"chart1""#,
        r#""wipAccountId":"acct-wip""#,
        r#""scrapAccountId":"acct-scrap""#,
    ] {
        assert!(calls[0].0.contains(needle), "missing {needle} in {}", calls[0].0);
    }
    assert!(!calls[0].0.contains("expectedVersion"));
    let (id, decision) =
        draft_prep_decision(&profiles_sample(), "prof1", "approve", "independent review").expect("decision draft");
    let (port, rec) = ok_port(r#"{"data":{"id":"prof1","status":"approved","version":2}}"#);
    let done = run(port.decide_prep_profile(&id, &decision, "key-decision-7102")).expect("decide profile");
    assert!(prep_receipt_ok(
        &PrepIntent::Decision(id.clone(), decision.clone()),
        "key-decision-7102",
        &PrepDone::Decision(done.clone())
    ));
    let replay = run(port.decide_prep_profile(&id, &decision, "key-decision-7102")).expect("replay decision");
    assert_eq!(replay, done);
    let calls = rec.calls();
    assert!(calls[0].1.ends_with("/production/posting-setup/profiles/prof1/decide"));
    for needle in [r#""expectedVersion":1"#, r#""action":"approve""#, r#""reason":"independent review""#] {
        assert!(calls[0].0.contains(needle), "missing {needle} in {}", calls[0].0);
    }
    let existing =
        draft_existing_confirm(&existing_sample(), "confirmed existing accounts").expect("existing draft");
    let (port, rec) = ok_port(r#"{"data":{"id":"co1","status":"confirmed-existing","version":1}}"#);
    let done = run(port.confirm_existing(&existing, "key-existing-7103")).expect("confirm existing");
    assert!(existing_receipt_ok(&existing, &done));
    let replay = run(port.confirm_existing(&existing, "key-existing-7103")).expect("replay existing");
    assert_eq!(replay, done);
    let calls = rec.calls();
    assert_eq!(calls[0], calls[1]);
    assert!(calls[0].1.ends_with("/production/posting-setup/existing/confirm"));
    for needle in [r#""expectedVersion":0"#, r#""reason":"confirmed existing accounts""#] {
        assert!(calls[0].0.contains(needle));
    }
}

#[test]
fn http_prep_writes_validation_and_denial_stay_local() {
    let mut bad_chart = prep_chart_draft();
    bad_chart.context_key = "xyz".to_owned();
    let mut bad_account = prep_account_draft();
    bad_account.is_control = true;
    let mut bad_period = prep_period_draft();
    bad_period.end_date = "2026-12-31".to_owned();
    let mut bad_rate = prep_rate_draft();
    bad_rate.currency = "USD".to_owned();
    let mut bad_profile = prep_profile_draft();
    bad_profile.wip_account_id = "acct-inv".to_owned();
    let mut bad_decision = draft_prep_decision(&profiles_sample(), "prof1", "approve", "independent review")
        .expect("decision draft")
        .1;
    bad_decision.reason = "no".to_owned();
    let mut bad_existing =
        draft_existing_confirm(&existing_sample(), "confirmed existing accounts").expect("existing draft");
    bad_existing.reason = "no".to_owned();
    let (port, rec) = ok_port(r#"{"data":{"id":"x","status":"draft","version":1}}"#);
    assert!(matches!(
        run(port.create_prep_chart(&bad_chart, "key-prep-7201")),
        Err(ManufacturingError::Invalid(_))
    ));
    assert!(matches!(
        run(port.create_prep_account(&bad_account, "key-prep-7202")),
        Err(ManufacturingError::Invalid(_))
    ));
    assert!(matches!(
        run(port.create_prep_period(&bad_period, "key-prep-7203")),
        Err(ManufacturingError::Invalid(_))
    ));
    assert!(matches!(
        run(port.confirm_prep_rate(&bad_rate, "key-prep-7204")),
        Err(ManufacturingError::Invalid(_))
    ));
    assert!(matches!(
        run(port.create_prep_profile(&bad_profile, "key-prep-7205")),
        Err(ManufacturingError::Invalid(_))
    ));
    assert!(matches!(
        run(port.decide_prep_profile("prof1", &bad_decision, "key-prep-7206")),
        Err(ManufacturingError::Invalid(_))
    ));
    assert!(matches!(
        run(port.confirm_existing(&bad_existing, "key-prep-7207")),
        Err(ManufacturingError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
    let (port, rec) = err_port(403, "PERMISSION_REQUIRED", "finance.write required");
    assert_eq!(
        run(port.create_prep_chart(&prep_chart_draft(), "key-prep-7208")).expect_err("403 chart must fail"),
        ManufacturingError::Forbidden
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "PERMISSION_REQUIRED", "finance.approve required");
    assert_eq!(
        run(port.confirm_prep_rate(&prep_rate_draft(), "key-prep-7209")).expect_err("403 rate must fail"),
        ManufacturingError::Forbidden
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_prep_receipts_fail_closed() {
    let chart = prep_chart_draft();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"chart9","companyId":"other","name":"New chart","baseCurrency":"THB","accountingBasis":"IFRS","version":1}}"#,
    );
    let err = run(port.create_prep_chart(&chart, "key-prep-7301")).expect_err("foreign chart receipt must fail");
    assert!(matches!(err, ManufacturingError::Unavailable(_)));
    assert_eq!(rec.calls().len(), 1);
    let account = prep_account_draft();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"acct9","companyId":"co1","chartId":"chart1","code":"1009","name":"New account","category":"liability","currency":"THB","isControl":false,"controlKind":"none","version":1}}"#,
    );
    let err = run(port.create_prep_account(&account, "key-prep-7302")).expect_err("wrong category receipt must fail");
    assert!(matches!(err, ManufacturingError::Unavailable(_)));
    assert_eq!(rec.calls().len(), 1);
    let period = prep_period_draft();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"per9","companyId":"co1","name":"2027","startDate":"2027-01-01","endDate":"2027-12-31","state":"closed","version":0}}"#,
    );
    let err = run(port.create_prep_period(&period, "key-prep-7303")).expect_err("closed period receipt must fail");
    assert!(matches!(err, ManufacturingError::Unavailable(_)));
    assert_eq!(rec.calls().len(), 1);
    let rate = prep_rate_draft();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"rate9","currency":"EUR","effectiveDate":"2026-02-01","currencyPerUsd":"36.50","confirmedAt":200}}"#,
    );
    let err = run(port.confirm_prep_rate(&rate, "key-prep-7304")).expect_err("wrong amount receipt must fail");
    assert!(matches!(err, ManufacturingError::Unavailable(_)));
    assert_eq!(rec.calls().len(), 1);
    let profile = prep_profile_draft();
    let (port, rec) = ok_port(r#"{"data":{"id":"other-profile","status":"draft","version":1}}"#);
    let err = run(port.create_prep_profile(&profile, "key-prep-7305")).expect_err("foreign profile receipt must fail");
    assert!(matches!(err, ManufacturingError::Unavailable(_)));
    assert_eq!(rec.calls().len(), 1);
    let (_, decision) =
        draft_prep_decision(&profiles_sample(), "prof1", "approve", "independent review").expect("draft");
    let (port, rec) = ok_port(r#"{"data":{"id":"prof1","status":"approved","version":3}}"#);
    let err = run(port.decide_prep_profile("prof1", &decision, "key-prep-7306")).expect_err("wrong version receipt must fail");
    assert!(matches!(err, ManufacturingError::Unavailable(_)));
    assert_eq!(rec.calls().len(), 1);
    let draft = draft_existing_confirm(&existing_sample(), "confirmed existing accounts").expect("draft");
    let (port, rec) = ok_port(r#"{"data":{"id":"co1","status":"configured","version":1}}"#);
    let err = run(port.confirm_existing(&draft, "key-prep-7307")).expect_err("wrong status receipt must fail");
    assert!(matches!(err, ManufacturingError::Unavailable(_)));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn prep_drafts_and_role_gates_match_server() {
    let prep = prep_sample();
    let chart = draft_prep_chart(&prep, "New chart", "IFRS").expect("chart draft");
    assert_eq!(chart.base_currency, "THB");
    assert_eq!(
        draft_prep_chart(&prep, "   ", "IFRS").expect_err("blank chart name must fail"),
        "Give the chart a name."
    );
    let mut no_chart = prep.clone();
    no_chart.can_create_chart = false;
    assert_eq!(
        draft_prep_chart(&no_chart, "New chart", "IFRS").expect_err("denied chart must fail"),
        "Reload the posting preparation. This Company cannot create a chart from here now."
    );
    let account = draft_prep_account(&prep, "chart1", "1009", "New account", "expense", "eur", "bank")
        .expect("account draft");
    assert!(account.is_control);
    assert_eq!(account.currency, "EUR");
    assert_eq!(
        draft_prep_account(&prep, "chart2", "1009", "New account", "asset", "THB", "none")
            .expect_err("USD chart must fail"),
        "Choose an active THB chart."
    );
    assert_eq!(
        draft_prep_account(&prep, "chart1", "1009", "New account", "bogus", "THB", "none")
            .expect_err("bad category must fail"),
        "Choose the actual account category."
    );
    assert_eq!(
        draft_prep_period(&prep, "2027", "2027-12-31", "2027-01-01").expect_err("reversed period must fail"),
        "Period start must be on or before its end date."
    );
    assert_eq!(
        draft_prep_rate(&prep, "USD", "2026-02-01", "36.75", "").expect_err("USD rate must fail"),
        "Choose a currency other than USD."
    );
    assert_eq!(
        draft_prep_rate(&prep, "EUR", "2026-02-01", "36.75.", "").expect_err("trailing dot must fail"),
        "Give the reviewed amount per USD."
    );
    let profiles = profiles_sample();
    assert_eq!(
        profile_options(&profiles, "chart1", "wipAccountId", Some("acct-inv"))
            .iter()
            .map(|account| account.id.as_str())
            .collect::<Vec<_>>(),
        vec!["acct-wip"]
    );
    assert_eq!(
        profile_options(&profiles, "chart1", "inventoryAccountId", Some("acct-inv"))
            .iter()
            .map(|account| account.id.as_str())
            .collect::<Vec<_>>(),
        vec!["acct-inv"]
    );
    assert_eq!(
        profile_options(&profiles, "chart1", "inventoryAccountId", None)
            .iter()
            .map(|account| account.id.as_str())
            .collect::<Vec<_>>(),
        vec!["acct-inv", "acct-wip", "acct-labor", "acct-overhead", "acct-scrap"]
    );
    assert_eq!(profile_options(&profiles, "chart1", "wipAccountId", None).len(), 2);
    assert_eq!(profile_options(&profiles, "chart1", "scrapAccountId", Some("acct-inv")).len(), 2);
    assert!(profile_options(&profiles, "missing", "wipAccountId", Some("acct-inv")).is_empty());
    let profile = draft_prep_profile(
        &profiles,
        Some("acct-inv"),
        "chart1",
        "acct-inv",
        "acct-wip",
        "acct-labor",
        "acct-overhead",
        "acct-scrap",
    )
    .expect("profile draft");
    assert_eq!(profile.wip_account_id, "acct-wip");
    assert_eq!(
        draft_prep_profile(&profiles, Some("acct-inv"), "chart1", "acct-wip", "acct-wip", "acct-labor", "acct-overhead", "acct-scrap")
            .expect_err("mapped inventory mismatch must fail"),
        "Inventory must match the saved Company mapping."
    );
    assert_eq!(
        draft_prep_profile(&profiles, Some("acct-inv"), "chart1", "acct-inv", "acct-inv", "acct-labor", "acct-overhead", "acct-scrap")
            .expect_err("mapped inventory as WIP must fail"),
        "Choose an actual WIP account."
    );
    assert_eq!(
        draft_prep_profile(&profiles, None, "chart1", "acct-inv", "acct-labor", "acct-labor", "acct-overhead", "acct-scrap")
            .expect_err("non-asset WIP must fail"),
        "Choose an actual WIP account."
    );
    assert_eq!(
        draft_prep_profile(&profiles, None, "chart1", "acct-inv", "acct-wip", "acct-wip", "acct-overhead", "acct-scrap")
            .expect_err("WIP repeat must fail"),
        "Choose an actual Labor account."
    );
    assert_eq!(
        profile_decision_actions(&profiles.profiles[0]),
        vec!["approve", "reject"]
    );
    let (id, decision) = draft_prep_decision(&profiles, "prof1", "reject", "needs another account")
        .expect("decision draft");
    assert_eq!(id, "prof1");
    assert_eq!(decision.expected_version, 1);
    assert_eq!(
        draft_prep_decision(&profiles, "prof1", "retire", "independent review").expect_err("retire on draft must fail"),
        "Reload the profile. This decision is not available for it."
    );
    let mut no_prepare = profiles.clone();
    no_prepare.can_prepare = false;
    assert_eq!(
        draft_prep_profile(&no_prepare, None, "chart1", "acct-inv", "acct-wip", "acct-labor", "acct-overhead", "acct-scrap")
            .expect_err("denied profile must fail"),
        "Reload the production account profiles. This Company cannot prepare one from here now."
    );
    let existing = existing_sample();
    let draft = draft_existing_confirm(&existing, "confirmed existing accounts").expect("existing draft");
    assert_eq!(draft.company_id, "co1");
    assert!(existing_receipt_ok(
        &draft,
        &PrepCommand {
            id: "co1".to_owned(),
            status: "confirmed-existing".to_owned(),
            version: 1,
        }
    ));
    assert_eq!(existing_account_name(&existing, "acct1"), "1001 · Receivable · THB");
    assert_eq!(existing_account_name(&existing, "missing"), "missing");
    let mut confirmed = existing.clone();
    confirmed.confirmed = Some(true);
    confirmed.can_confirm = false;
    assert_eq!(
        draft_existing_confirm(&confirmed, "confirmed existing accounts").expect_err("confirmed must fail"),
        "Reload the existing posting setup. This mapping cannot be confirmed from here now."
    );
    let mut unavailable = prep.clone();
    unavailable.available = false;
    unavailable.unavailable_reason = Some("purchase-required".to_owned());
    assert!(prep_note(&unavailable).expect("note").contains("purchases are required"));
    let mut mapping = profiles.clone();
    mapping.can_prepare = false;
    mapping.unavailable_reason = Some("posting-mapping-required".to_owned());
    assert!(profiles_note(&mapping).expect("note").contains("nine-role"));
    let mut schema = existing.clone();
    schema.can_confirm = false;
    schema.unavailable_reason = Some("schema-required".to_owned());
    assert!(existing_note(&schema).expect("note").contains("schema is missing"));
    assert!(PREP_CATEGORIES.contains(&"asset"));
    assert!(PREP_CONTROLS.contains(&"bank"));
}

#[test]
fn mock_prep_profiles_existing_paths_and_forbidden_gate() {
    let mock = Mock::sample();
    let prep = run(mock.prep_view()).expect("mock prep view");
    assert!(prep.can_create_chart);
    assert_eq!(prep.periods.len(), 1);
    let chart = prep_chart_draft();
    let done = run(mock.create_prep_chart(&chart, "key-mock-7401")).expect("mock chart");
    assert!(prep_receipt_ok(&PrepIntent::Chart(chart.clone()), "key-mock-7401", &PrepDone::Chart(done.clone())));
    let replay = run(mock.create_prep_chart(&chart, "key-mock-7401")).expect("mock chart replay");
    assert_eq!(replay, done);
    let profiles = run(mock.profiles_view()).expect("mock profiles view");
    assert_eq!(profiles.profiles.len(), 1);
    let profile = prep_profile_draft();
    let done = run(mock.create_prep_profile(&profile, "key-mock-7402")).expect("mock profile");
    assert_eq!(done.id, "mfg-accounting-key-mock-7402");
    let (id, decision) = draft_prep_decision(&profiles, "prof1", "approve", "independent review").expect("draft");
    let done = run(mock.decide_prep_profile(&id, &decision, "key-mock-7403")).expect("mock decision");
    assert_eq!(done.version, 2);
    let existing_page = run(mock.existing_view()).expect("mock existing view");
    assert!(existing_page.can_confirm);
    let draft = draft_existing_confirm(&existing_sample(), "confirmed existing accounts").expect("draft");
    let done = run(mock.confirm_existing(&draft, "key-mock-7404")).expect("mock existing");
    assert!(existing_receipt_ok(&draft, &done));
    let mut denied = Mock::sample();
    denied.fail = Some(ManufacturingError::Forbidden);
    assert_eq!(
        run(denied.prep_view()).expect_err("denied prep must fail"),
        ManufacturingError::Forbidden
    );
    assert_eq!(
        run(denied.create_prep_chart(&chart, "key-mock-7405")).expect_err("denied chart must fail"),
        ManufacturingError::Forbidden
    );
    assert_eq!(
        run(denied.confirm_existing(&draft, "key-mock-7406")).expect_err("denied existing must fail"),
        ManufacturingError::Forbidden
    );
}

#[test]
fn order_record_section_defaults_overview_and_visibility_fails_closed() {
    assert_eq!(order_record_section(None), Some("overview"));
    assert_eq!(order_record_section(Some("")), Some("overview"));
    assert_eq!(order_record_section(Some("overview")), Some("overview"));
    assert_eq!(order_record_section(Some("history")), None);
    assert_eq!(order_record_section(Some("Overview")), None);
    assert_eq!(order_record_section(Some(" overview")), None);
    let access = Access {
        read: true,
        write: true,
        review: true,
        role: Some("planner".to_owned()),
    };
    let granted = Ok(access);
    assert!(order_record_data_visible(true, Some(&granted), false));
    assert!(!order_record_data_visible(true, Some(&granted), true));
    assert!(!order_record_data_visible(true, None, false));
    let denied = Err(ManufacturingError::Forbidden);
    assert!(!order_record_data_visible(true, Some(&denied), false));
    let stale = order_record_matches(Some("ord1"), "ord2");
    assert!(!stale);
    assert!(!order_record_data_visible(stale, Some(&granted), false));
}

#[test]
fn spec_record_section_defaults_overview_and_forbidden_read_fails_closed() {
    assert_eq!(spec_record_section(None), Some("overview"));
    assert_eq!(spec_record_section(Some("")), Some("overview"));
    assert_eq!(spec_record_section(Some("overview")), Some("overview"));
    assert_eq!(spec_record_section(Some("composition")), None);
    assert_eq!(spec_record_section(Some("Overview")), None);
    assert_eq!(spec_record_section(Some("overview ")), None);
    let mock = Mock::sample();
    let loaded = run(mock.get_spec("spec2"))
        .expect("spec read")
        .expect("routed spec present");
    assert_eq!(loaded.id, "spec2");
    assert_ne!(loaded.id, "spec1");
    assert_eq!(run(mock.get_spec("")).expect("empty read"), None);
    let mut denied = Mock::sample();
    denied.fail = Some(ManufacturingError::Forbidden);
    assert_eq!(
        run(denied.get_spec("spec1")).expect_err("denied spec read must fail"),
        ManufacturingError::Forbidden
    );
}

#[test]
fn scenario_record_identity_section_and_denied_gate() {
    assert_eq!(scenario_record_section(None), Some("overview"));
    assert_eq!(scenario_record_section(Some("")), Some("overview"));
    assert_eq!(scenario_record_section(Some("overview")), Some("overview"));
    assert_eq!(scenario_record_section(Some("shortages")), None);
    assert_eq!(scenario_record_section(Some("Overview")), None);
    assert_eq!(scenario_record_section(Some(" overview")), None);
    assert!(scenario_record_matches(Some("scn1"), "scn1"));
    assert!(!scenario_record_matches(Some("scn1"), "scn2"));
    assert!(!scenario_record_matches(Some("scn1"), ""));
    assert!(!scenario_record_matches(None, "scn1"));
    assert!(scenario_record_denied(&ManufacturingError::Forbidden));
    assert!(!scenario_record_denied(&ManufacturingError::Unauthorized));
    assert!(!scenario_record_denied(&ManufacturingError::Unavailable(
        "down".to_owned()
    )));
    let mock = Mock::sample();
    let loaded = run(mock.get_scenario("scn1"))
        .expect("scenario read")
        .expect("routed scenario present");
    assert!(scenario_record_matches(Some(loaded.id.as_str()), "scn1"));
    assert!(!scenario_record_matches(Some(loaded.id.as_str()), "scn2"));
}

#[test]
fn initial_stock_record_identity_and_prepare_section_gate() {
    let mock = Mock::sample();
    let settings = run(mock.initial_view(&InitialSelection::default())).expect("settings view");
    assert!(settings.record.is_none());
    assert!(initial_can_prepare_section(&settings));
    let record_page = run(mock.initial_record("cnt1")).expect("record view");
    let record = record_page.record.clone().expect("routed record present");
    assert_eq!(record.id, "cnt1");
    assert!(!initial_can_prepare_section(&record_page));
    let flow = run(mock.initial_flow("cnt1")).expect("record flow");
    assert_eq!(flow.record_id, "cnt1");
    assert_ne!(flow.record_id, "cnt2");
    let other = run(mock.initial_record("gone")).expect("other record view");
    assert!(other.record.is_none());
    let mut denied = Mock::sample();
    denied.fail = Some(ManufacturingError::Forbidden);
    assert_eq!(
        run(denied.initial_record("cnt1")).expect_err("denied record read must fail"),
        ManufacturingError::Forbidden
    );
    assert_eq!(
        run(denied.initial_flow("cnt1")).expect_err("denied flow read must fail"),
        ManufacturingError::Forbidden
    );
}

#[test]
fn posting_settings_refs_and_seed_staleness_after_navigation() {
    let view = posting_sample();
    assert!(posting_refs_note(&view).is_none());
    let seed = posting_seed(&view);
    assert!(!posting_seed_stale(&seed, &view));
    assert!(posting_seed_same_company(&seed, &view));
    let mut incomplete = view.clone();
    incomplete.accounts.truncate(8);
    assert!(posting_refs_note(&incomplete)
        .expect("refs note")
        .contains("nine roles"));
    let mut no_charts = view.clone();
    no_charts.charts.clear();
    assert!(posting_refs_note(&no_charts).is_some());
    let mut unavailable = view.clone();
    unavailable.available = false;
    assert!(posting_refs_note(&unavailable).is_none());
    let mut navigated = view.clone();
    navigated.company_id = "co2".to_owned();
    assert!(posting_seed_stale(&seed, &navigated));
    assert!(!posting_seed_same_company(&seed, &navigated));
    let mut rescoped = view;
    rescoped.context_key = Some("b".repeat(64));
    assert!(posting_seed_stale(&seed, &rescoped));
    assert!(posting_seed_same_company(&seed, &rescoped));
    let mut denied = Mock::sample();
    denied.fail = Some(ManufacturingError::Forbidden);
    assert_eq!(
        run(denied.posting_view()).expect_err("denied posting settings must fail"),
        ManufacturingError::Forbidden
    );
}

#[derive(Clone)]
struct Port(Arc<dyn ManufacturingPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Props)]
struct ScnProps {
    port: Port,
    slug: String,
    first_id: String,
    second_id: String,
    first_section: Option<String>,
    second_section: Option<String>,
    gate: Arc<AtomicBool>,
}

impl PartialEq for ScnProps {
    fn eq(&self, other: &Self) -> bool {
        self.port == other.port
            && self.slug == other.slug
            && self.first_id == other.first_id
            && self.second_id == other.second_id
            && self.first_section == other.first_section
            && self.second_section == other.second_section
            && Arc::ptr_eq(&self.gate, &other.gate)
    }
}

fn flipped(props: &ScnProps) -> bool {
    props.gate.load(Ordering::Relaxed)
}

fn scn_root(props: ScnProps) -> Element {
    let id = if flipped(&props) {
        props.second_id.clone()
    } else {
        props.first_id.clone()
    };
    ScenarioRecord(props.port.0, props.slug.clone(), id)
}

fn scn_section_root(props: ScnProps) -> Element {
    let (id, section) = if flipped(&props) {
        (
            props.second_id.clone(),
            props.second_section.clone(),
        )
    } else {
        (
            props.first_id.clone(),
            props.first_section.clone(),
        )
    };
    ScenarioRecordSection(props.port.0, props.slug.clone(), id, section)
}

#[derive(Default)]
struct Shown {
    texts: Vec<String>,
}

impl Shown {
    fn has(&self, needle: &str) -> bool {
        self.texts.iter().any(|text| text.contains(needle))
    }
}

fn collect(out: &mut Shown, mutations: &Mutations) {
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => {
                out.texts.push(value.clone());
            }
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } => out.texts.push(value.clone()),
            _ => {}
        }
    }
}

fn settle(dom: &mut VirtualDom, out: &mut Shown) {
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

fn scn_props(
    mock: Mock,
    first_id: &str,
    second_id: &str,
    first_section: Option<&str>,
    second_section: Option<&str>,
) -> ScnProps {
    ScnProps {
        port: Port(Arc::new(mock) as Arc<dyn ManufacturingPort>),
        slug: "acme".to_owned(),
        first_id: first_id.to_owned(),
        second_id: second_id.to_owned(),
        first_section: first_section.map(|section| section.to_owned()),
        second_section: second_section.map(|section| section.to_owned()),
        gate: Arc::new(AtomicBool::new(false)),
    }
}

fn show(root: fn(ScnProps) -> Element, props: ScnProps) -> Shown {
    let mut dom = VirtualDom::new_with_props(root, props);
    let mut out = Shown::default();
    collect(&mut out, &dom.rebuild_to_vec());
    settle(&mut dom, &mut out);
    out
}

fn play(root: fn(ScnProps) -> Element, props: ScnProps) -> (Shown, Shown) {
    let gate = props.gate.clone();
    let mut dom = VirtualDom::new_with_props(root, props);
    let mut first = Shown::default();
    collect(&mut first, &dom.rebuild_to_vec());
    settle(&mut dom, &mut first);
    gate.store(true, Ordering::Relaxed);
    dom.mark_all_dirty();
    let mut second = Shown::default();
    settle(&mut dom, &mut second);
    (first, second)
}

fn two_scenarios() -> Mock {
    let mut mock = Mock::sample();
    mock.scenarios.push(Scenario {
        id: "scn2".to_owned(),
        specification_id: "spec1".to_owned(),
        specification_version: 3,
        demand_quantity_milli: 2_500,
        due_date: "2026-09-05".to_owned(),
        capacity_minutes: 240,
        state: "calculated".to_owned(),
        version: 1,
        shortage_count: 0,
    });
    mock
}

#[test]
fn scenario_record_forbidden_shows_scope_alert_without_detail() {
    let mut mock = Mock::sample();
    mock.fail = Some(ManufacturingError::Forbidden);
    let shown = show(scn_root, scn_props(mock, "scn1", "scn1", None, None));
    assert!(
        shown.has("This record is unavailable in your current work scope."),
        "texts {:?}",
        shown.texts
    );
    for needle in [
        "Demand quantity",
        "2026-09-01",
        "Planning scenario not found",
        "No permission",
        "Cancel scenario",
    ] {
        assert!(!shown.has(needle), "unexpected {needle:?} in {:?}", shown.texts);
    }
}

#[test]
fn scenario_section_forbidden_and_navigation_drop_stale_detail() {
    let mut denied = Mock::sample();
    denied.fail = Some(ManufacturingError::Forbidden);
    let shown = show(
        scn_section_root,
        scn_props(denied, "scn1", "scn1", Some("overview"), Some("overview")),
    );
    assert!(
        shown.has("This record is unavailable in your current work scope."),
        "texts {:?}",
        shown.texts
    );
    assert!(!shown.has("Demand quantity"), "texts {:?}", shown.texts);
    assert!(!shown.has("Planning scenario not found"), "texts {:?}", shown.texts);
    let (first, second) = play(
        scn_section_root,
        scn_props(
            two_scenarios(),
            "scn1",
            "scn1",
            Some("overview"),
            Some("history"),
        ),
    );
    assert!(
        first.has("Demand quantity") && first.has("2026-09-01") && first.has("spec1 · v3"),
        "texts {:?}",
        first.texts
    );
    assert!(!first.has("Planning scenario not found"), "texts {:?}", first.texts);
    assert!(second.has("Planning scenario not found"), "texts {:?}", second.texts);
    assert!(!second.has("Demand quantity"), "texts {:?}", second.texts);
    assert!(!second.has("2026-09-01"), "texts {:?}", second.texts);
    let (first, second) = play(
        scn_section_root,
        scn_props(
            two_scenarios(),
            "scn1",
            "scn2",
            Some("overview"),
            Some("overview"),
        ),
    );
    assert!(first.has("2026-09-01"), "texts {:?}", first.texts);
    assert!(second.has("2026-09-05"), "texts {:?}", second.texts);
    assert!(!second.has("2026-09-01"), "texts {:?}", second.texts);
}
