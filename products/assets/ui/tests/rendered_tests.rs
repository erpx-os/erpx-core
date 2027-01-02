use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::prelude::*;
use erpx_assets_product_ui::port::{
    AccountOption, Asset, AssetDetailView, AssetEvent, AssetWorkspaceView, AssetsError, AssetsPort,
    ChartOption, Consumption, ConsumptionJournal, DimensionOption, DimensionValueOption, FinanceOption, FinancialAsset,
    FinancialDepreciation, FinancialDetail, FinancialDetailView, FinancialDisposal, FinancialEvent,
    FinancialLink, FinancialPage, FinancialPrerequisites, Fut, LinkedFinance, MaintenanceReference,
    NodeOption, Occurrence, PeriodOption, PersonOption, PlaceOutcome, PlaceRequest, Plan,
    PlanDetailView, PlanEvent, PlanPage, RateOption, SpareLotOption, SpareStockOption, Work,
    WorkAssetOption, WorkDetail, WorkDetailView, WorkEvent, WorkJournalView, WorkPage,
    WorkWorkspaceView,
};
use erpx_assets_product_ui::screens::{
    AssetList, AssetRecord, AssetsHome, AssetsStandalone, FinancialList, FinancialRecord, PlanList,
    PlanRecord, WorkList, WorkRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn AssetsPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq, Props)]
struct RootProps {
    port: Port,
    holding_slug: String,
    id: String,
}

fn home_root(props: RootProps) -> Element {
    AssetsHome(props.port.0, props.holding_slug)
}

fn asset_list_root(props: RootProps) -> Element {
    AssetList(props.port.0, props.holding_slug)
}

fn asset_record_root(props: RootProps) -> Element {
    AssetRecord(props.port.0, props.holding_slug, props.id)
}

fn work_list_root(props: RootProps) -> Element {
    WorkList(props.port.0, props.holding_slug)
}

fn work_record_root(props: RootProps) -> Element {
    WorkRecord(props.port.0, props.holding_slug, props.id)
}

fn plan_list_root(props: RootProps) -> Element {
    PlanList(props.port.0, props.holding_slug)
}

fn plan_record_root(props: RootProps) -> Element {
    PlanRecord(props.port.0, props.holding_slug, props.id)
}

fn financial_list_root(props: RootProps) -> Element {
    FinancialList(props.port.0, props.holding_slug)
}

fn financial_record_root(props: RootProps) -> Element {
    FinancialRecord(props.port.0, props.holding_slug, props.id)
}

fn standalone_root(props: RootProps) -> Element {
    AssetsStandalone(props.port.0, props.holding_slug)
}

#[derive(Clone)]
struct RecordSwitchProps {
    port: Port,
    slot: Arc<Mutex<Option<Signal<Port>>>>,
}

impl PartialEq for RecordSwitchProps {
    fn eq(&self, other: &Self) -> bool {
        self.port == other.port
    }
}

fn record_switch_root(props: RecordSwitchProps) -> Element {
    let current = use_signal(|| props.port.clone());
    *props.slot.lock().expect("record switch lock") = Some(current);
    let current_port = current.read().clone();
    AssetRecord(current_port.0, "acme".to_owned(), "ast1".to_owned())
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
        port: Port(Arc::new(fake)),
        holding_slug: "acme".to_owned(),
        id: id.to_owned(),
    }
}

fn sample_assets() -> Vec<Asset> {
    vec![
        Asset {
            id: "ast1".to_owned(),
            code: "AST-1".to_owned(),
            name: "Pump".to_owned(),
            category: "machinery".to_owned(),
            cost_minor: 186_400,
            currency: "THB".to_owned(),
            condition: "good".to_owned(),
            state: "in_service".to_owned(),
            placement: "Bangkok bay 1".to_owned(),
            custodian: "Nok".to_owned(),
        },
        Asset {
            id: "ast2".to_owned(),
            code: "AST-2".to_owned(),
            name: "Drill".to_owned(),
            category: "tools".to_owned(),
            cost_minor: 5_000,
            currency: "THB".to_owned(),
            condition: "degraded".to_owned(),
            state: "registered".to_owned(),
            placement: String::new(),
            custodian: String::new(),
        },
    ]
}

fn sample_finances() -> Vec<FinanceOption> {
    vec![FinanceOption {
        id: "fin1".to_owned(),
        asset_number: "FA-1".to_owned(),
        name: "Pump FA".to_owned(),
        currency: "THB".to_owned(),
        cost_minor: 186_400,
        version: 2,
        status: "in_service".to_owned(),
        activation_journal_id: Some("jrn-fin1".to_owned()),
    }]
}

fn sample_people() -> Vec<PersonOption> {
    vec![
        PersonOption {
            id: "u1".to_owned(),
            name: "Nok".to_owned(),
        },
        PersonOption {
            id: "u2".to_owned(),
            name: "Sam".to_owned(),
        },
    ]
}

fn sample_asset_detail() -> AssetDetailView {
    AssetDetailView {
        register_settle_existing: None,
        asset: sample_assets()[0].clone(),
        version: 3,
        custodian_id: "u1".to_owned(),
        can_create: true,
        can_review: true,
        can_link_finance: true,
        finance_asset_id: "fin1".to_owned(),
        finance_asset_version: Some(2),
        finance_options: sample_finances(),
        people: sample_people(),
        actor_id: "u9".to_owned(),
        retire_requester: String::new(),
        history: vec![AssetEvent {
            id: "ev3".to_owned(),
            asset_id: "ast1".to_owned(),
            version: 3,
            action: "retire-request".to_owned(),
            actor_id: "u9".to_owned(),
            reason: "End of life".to_owned(),
            condition: "degraded".to_owned(),
            lifecycle_status: "retirement_pending".to_owned(),
            placement: Some("Bangkok bay 1".to_owned()),
            custodian_id: Some("u1".to_owned()),
            created_at: 1_735_689_600_000,
        }],
        maintenance: vec![MaintenanceReference {
            id: "w1".to_owned(),
            title: "Fix pump".to_owned(),
            status: "completed".to_owned(),
            priority: "high".to_owned(),
            owner_id: "u2".to_owned(),
            scheduled_at: Some(1_735_689_600_000),
            version: 2,
        }],
        linked_finance: Some(LinkedFinance {
            id: "fin1".to_owned(),
            asset_number: "FA-1".to_owned(),
            name: Some("Pump FA".to_owned()),
            status: "in_service".to_owned(),
            currency: "THB".to_owned(),
            cost_minor: 186_400,
            accumulated_depreciation_minor: Some(93_100),
            version: 2,
            activation_journal_id: Some("jrn-fin1".to_owned()),
            has_posted_disposal: false,
        }),
    }
}

fn sample_workspace() -> AssetWorkspaceView {
    AssetWorkspaceView {
        items: sample_assets(),
        can_create: true,
        can_link_finance: true,
        nodes: vec![
            NodeOption {
                id: "b1".to_owned(),
                kind: "branch".to_owned(),
                display_name: "Bangkok".to_owned(),
                branch_id: None,
            },
            NodeOption {
                id: "d1".to_owned(),
                kind: "department".to_owned(),
                display_name: "Operations".to_owned(),
                branch_id: Some("b1".to_owned()),
            },
        ],
        finance_options: sample_finances(),
    }
}

fn sample_work() -> Vec<Work> {
    vec![Work {
        id: "w1".to_owned(),
        title: "Fix pump".to_owned(),
        asset_code: "AST-1".to_owned(),
        asset_name: "Pump".to_owned(),
        priority: "high".to_owned(),
        state: "open".to_owned(),
        owner: "Sam".to_owned(),
        scheduled_at: Some(1_735_689_600_000),
    }]
}

fn sample_work_assets() -> Vec<WorkAssetOption> {
    vec![WorkAssetOption {
        id: "ast1".to_owned(),
        code: "AST-1".to_owned(),
        name: "Pump".to_owned(),
        version: 4,
        condition: String::new(),
        lifecycle_status: String::new(),
    }]
}

fn sample_work_detail() -> WorkDetailView {
    WorkDetailView {
        maintenance_settle_existing: None,
        work: WorkDetail {
            id: "w1".to_owned(),
            title: "Fix pump".to_owned(),
            asset_id: "ast1".to_owned(),
            asset_code: "AST-1".to_owned(),
            asset_name: "Pump".to_owned(),
            priority: "high".to_owned(),
            state: "in_progress".to_owned(),
            owner: "Sam".to_owned(),
            owner_id: "u2".to_owned(),
            scheduled_at: Some(1_735_689_600_000),
            downtime_started_at: Some(1_735_689_600_000),
            downtime_ended_at: Some(1_735_776_000_000),
            version: 3,
            owner_eligible: true,
            can_review: true,
            blocked_reason: String::new(),
            completion_evidence: String::new(),
            resulting_condition: String::new(),
        },
        can_create: true,
        people: sample_people(),
        assets: sample_work_assets(),
        actor_id: "u2".to_owned(),
        history: vec![WorkEvent {
            action: "created".to_owned(),
            actor_id: "u2".to_owned(),
            reason: "Opened from register".to_owned(),
            status: "open".to_owned(),
            version: 1,
        }],
        stock: vec![SpareStockOption {
            warehouse_id: "wh1".to_owned(),
            warehouse_name: "Main store".to_owned(),
            product_id: "prod1".to_owned(),
            sku: "BRG-1".to_owned(),
            product_name: "Bearing".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "lot".to_owned(),
            available_milli: 5_000,
        }],
        lots: vec![SpareLotOption {
            lot_id: "lot1".to_owned(),
            warehouse_id: "wh1".to_owned(),
            product_id: "prod1".to_owned(),
            lot_code: "L-1".to_owned(),
            serial_number: String::new(),
            quantity_milli: 3_000,
            version: 2,
            expiry_date: Some("2026-12-31".to_owned()),
        }],
        consumptions: vec![Consumption {
            id: "c1".to_owned(),
            product_name: "Bearing".to_owned(),
            quantity_milli: 1_000,
            value_minor: 2_500,
            currency: "THB".to_owned(),
            journal_status: "posted".to_owned(),
        }],
    }
}

fn sample_work_workspace() -> WorkWorkspaceView {
    WorkWorkspaceView {
        can_create: true,
        people: sample_people(),
        assets: sample_work_assets(),
    }
}

fn sample_plan() -> Plan {
    Plan {
        id: "plan1".to_owned(),
        title: "Weekly inspection".to_owned(),
        asset_id: "ast1".to_owned(),
        asset_code: "AST-1".to_owned(),
        asset_name: "Pump".to_owned(),
        priority: "high".to_owned(),
        owner: "Sam".to_owned(),
        owner_id: "u2".to_owned(),
        interval_days: 7,
        time_zone: "Asia/Bangkok".to_owned(),
        first_due_local: "2026-01-05T09:00".to_owned(),
        next_due_local: "2026-01-05T09:00".to_owned(),
        next_due_at: 1_767_229_200_000,
        lead_days: 7,
        state: "draft".to_owned(),
        version: 2,
        created_by: "u9".to_owned(),
        edited_by: "u9".to_owned(),
        owner_eligible: true,
    }
}

fn sample_plan_detail() -> PlanDetailView {
    PlanDetailView {
        plan: sample_plan(),
        can_write: true,
        can_review: true,
        asset_version: Some(4),
        people: vec![PersonOption {
            id: "u2".to_owned(),
            name: "Sam".to_owned(),
        }],
        actor_id: "rev9".to_owned(),
        history: vec![PlanEvent {
            action: "create".to_owned(),
            actor_id: "u9".to_owned(),
            reason: "Routine care".to_owned(),
            version: 1,
        }],
        occurrences: vec![Occurrence {
            id: "occ1".to_owned(),
            work_order_id: "w1".to_owned(),
            due_local: "2026-01-05T09:00".to_owned(),
            due_at: 1_767_229_200_000,
            status: "generated".to_owned(),
            work_version: 1,
        }],
    }
}

fn sample_accounts() -> Vec<AccountOption> {
    vec![
        AccountOption {
            id: "acc1".to_owned(),
            chart_id: "ch1".to_owned(),
            code: "1400-01".to_owned(),
            name: "Pump asset".to_owned(),
            category: "asset".to_owned(),
            currency: Some("THB".to_owned()),
            control_kind: Some("none".to_owned()),
            status: Some("active".to_owned()),
        },
        AccountOption {
            id: "acc2".to_owned(),
            chart_id: "ch1".to_owned(),
            code: "1400-02".to_owned(),
            name: "Accumulated depreciation".to_owned(),
            category: "asset".to_owned(),
            currency: Some("THB".to_owned()),
            control_kind: Some("none".to_owned()),
            status: Some("active".to_owned()),
        },
    ]
}

fn sample_periods() -> Vec<PeriodOption> {
    vec![PeriodOption {
        id: "p1".to_owned(),
        name: "2026".to_owned(),
        start_date: "2026-01-01".to_owned(),
        end_date: "2026-12-31".to_owned(),
        state: "open".to_owned(),
        version: Some(1),
    }]
}

fn sample_prereq() -> FinancialPrerequisites {
    FinancialPrerequisites {
        available: true,
        context_key: Some("ctx-acme".to_owned()),
        unavailable_reason: None,
        can_create_chart: true,
        can_create_account: true,
        can_create_period: true,
        can_confirm_rate: true,
        charts: vec![ChartOption {
            id: "ch1".to_owned(),
            name: "Main chart".to_owned(),
            base_currency: "THB".to_owned(),
        }],
        accounts: sample_accounts(),
        periods: sample_periods(),
        rates: vec![RateOption {
            id: "r1".to_owned(),
            currency: "USD".to_owned(),
            effective_date: "2026-01-01".to_owned(),
            currency_per_usd: "35.50".to_owned(),
            confirmed_at: 1_735_689_600_000,
        }],
    }
}

fn sample_financial_item() -> FinancialAsset {
    FinancialAsset {
        id: "fa1".to_owned(),
        asset_number: "FA-901".to_owned(),
        name: "Pump financial".to_owned(),
        status: "draft".to_owned(),
        version: 3,
        currency: "THB".to_owned(),
        cost_minor: 186_400,
        book_value_minor: 170_000,
    }
}

fn sample_financial_page() -> FinancialPage {
    FinancialPage {
        available: true,
        context_key: Some("ctx-acme".to_owned()),
        unavailable_reason: None,
        can_create: true,
        can_read_physical_register: true,
        can_register_physical: true,
        items: vec![sample_financial_item()],
        accounts: sample_accounts(),
        periods: sample_periods(),
        dimensions: vec![DimensionOption {
            id: "dim1".to_owned(),
            code: "LOC".to_owned(),
            name: "Location".to_owned(),
            required: false,
        }],
        dimension_values: vec![DimensionValueOption {
            dimension_id: "dim1".to_owned(),
            code: "BKK".to_owned(),
            name: "Bangkok".to_owned(),
        }],
        prerequisites: sample_prereq(),
    }
}

fn sample_financial_detail() -> FinancialDetailView {
    FinancialDetailView {
        detail: FinancialDetail {
            id: "fa1".to_owned(),
            asset_number: "FA-901".to_owned(),
            name: "Pump financial".to_owned(),
            status: "draft".to_owned(),
            version: 3,
            currency: "THB".to_owned(),
            cost_minor: 186_400,
            book_value_minor: 170_000,
            chart_id: "ch1".to_owned(),
            account_id: "acc1".to_owned(),
            depreciation_account_id: Some("acc2".to_owned()),
            depreciation_expense_account_id: Some("acc2".to_owned()),
            residual_minor: 10_000,
            useful_life_months: 60,
            in_service_date: "2026-01-15".to_owned(),
            accumulated_depreciation_minor: 16_400,
            activation_journal_id: None,
            can_edit: true,
            can_cancel: true,
            can_recognize: true,
            can_prepare_disposal: true,
        },
        context_key: Some("ctx-acme".to_owned()),
        can_register_physical: true,
        disposals: vec![FinancialDisposal {
            id: "d1".to_owned(),
            asset_id: "fa1".to_owned(),
            status: "prepared".to_owned(),
            version: 1,
            asset_version: 3,
            entry_date: "2026-02-01".to_owned(),
            proceeds_minor: 5_000,
            journal_id: None,
            period_id: None,
            proceeds_account_id: None,
            evidence_ref: None,
            created_by: None,
            decided_by: None,
            can_post: false,
            can_cancel: true,
        }],
        events: vec![FinancialEvent {
            id: "e1".to_owned(),
            action: "created".to_owned(),
            asset_version: 1,
            created_at: 1_735_689_600_000,
        }],
        depreciations: vec![FinancialDepreciation {
            id: "dep1".to_owned(),
            month: "2026-01".to_owned(),
            entry_date: "2026-01-31".to_owned(),
            amount_minor: 2_733,
            journal_id: "j1".to_owned(),
        }],
        physical_links: vec![FinancialLink {
            id: "lnk1".to_owned(),
            code: "AST-1".to_owned(),
            name: "Pump".to_owned(),
            status: "in_service".to_owned(),
            version: 4,
        }],
        accounts: sample_accounts(),
        periods: sample_periods(),
        dimensions: vec![DimensionOption {
            id: "dim1".to_owned(),
            code: "LOC".to_owned(),
            name: "Location".to_owned(),
            required: false,
        }],
        dimension_values: vec![DimensionValueOption {
            dimension_id: "dim1".to_owned(),
            code: "BKK".to_owned(),
            name: "Bangkok".to_owned(),
        }],
        prerequisites: sample_prereq(),
    }
}

fn marked_detail(code: &str, name: &str) -> AssetDetailView {
    let mut detail = sample_asset_detail();
    detail.asset.code = code.to_owned();
    detail.asset.name = name.to_owned();
    detail
}

struct DetailGate {
    result: Mutex<Option<Result<Option<AssetDetailView>, AssetsError>>>,
    waker: Mutex<Option<Waker>>,
}

impl DetailGate {
    fn shut() -> Self {
        Self {
            result: Mutex::new(None),
            waker: Mutex::new(None),
        }
    }

    fn release(&self, value: Result<Option<AssetDetailView>, AssetsError>) {
        *self.result.lock().expect("gate lock") = Some(value);
        if let Some(wake) = self.waker.lock().expect("gate lock").take() {
            wake.wake();
        }
    }
}

struct DetailWait {
    gate: Arc<DetailGate>,
}

impl Future for DetailWait {
    type Output = Result<Option<AssetDetailView>, AssetsError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        if let Some(value) = self.gate.result.lock().expect("gate lock").take() {
            return Poll::Ready(value);
        }
        *self.gate.waker.lock().expect("gate lock") = Some(cx.waker().clone());
        if let Some(value) = self.gate.result.lock().expect("gate lock").take() {
            return Poll::Ready(value);
        }
        Poll::Pending
    }
}

#[derive(Clone)]
struct Fake {
    assets: Vec<Asset>,
    work: Vec<Work>,
    plans: Vec<Plan>,
    fail: Option<AssetsError>,
    assets_fail: Option<AssetsError>,
    work_fail: Option<AssetsError>,
    workspace_fail: Option<AssetsError>,
    home_pending: bool,
    asset_detail: Option<AssetDetailView>,
    work_detail: Option<WorkDetailView>,
    plan_detail: Option<PlanDetailView>,
    financial_detail: Option<FinancialDetailView>,
    workspace: Option<AssetWorkspaceView>,
    work_workspace: Option<WorkWorkspaceView>,
    financial_page: Option<FinancialPage>,
    place_calls: Arc<AtomicUsize>,
    place_pending: bool,
    place_first_error: Option<AssetsError>,
    stamp: String,
    detail_gate: Option<Arc<DetailGate>>,
    detail_calls: Arc<AtomicUsize>,
    financial_denied: Option<String>,
    financial_calls: Arc<AtomicUsize>,
    support_path: Option<String>,
    work_journals: Option<WorkJournalView>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            assets: sample_assets(),
            work: sample_work(),
            plans: vec![sample_plan()],
            fail: None,
            assets_fail: None,
            work_fail: None,
            workspace_fail: None,
            home_pending: false,
            asset_detail: Some(sample_asset_detail()),
            work_detail: Some(sample_work_detail()),
            plan_detail: Some(sample_plan_detail()),
            financial_detail: Some(sample_financial_detail()),
            workspace: Some(sample_workspace()),
            work_workspace: Some(sample_work_workspace()),
            financial_page: Some(sample_financial_page()),
            place_calls: Arc::new(AtomicUsize::new(0)),
            place_pending: false,
            place_first_error: None,
            stamp: String::new(),
            detail_gate: None,
            detail_calls: Arc::new(AtomicUsize::new(0)),
            financial_denied: None,
            financial_calls: Arc::new(AtomicUsize::new(0)),
            support_path: None,
            work_journals: None,
        }
    }

    fn failing(error: AssetsError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }

    fn empty() -> Self {
        let mut fake = Self::sample();
        fake.assets = Vec::new();
        fake.work = Vec::new();
        fake.plans = Vec::new();
        if let Some(page) = &mut fake.financial_page {
            page.items = Vec::new();
        }
        if let Some(view) = &mut fake.workspace {
            view.items = Vec::new();
        }
        fake
    }
}

impl AssetsPort for Fake {
    fn scope_stamp(&self) -> String {
        self.stamp.clone()
    }

    fn list_assets<'a>(&'a self) -> Fut<'a, erpx_assets_product_ui::port::AssetPage> {
        if self.home_pending {
            return Box::pin(async move {
                std::future::pending::<Result<erpx_assets_product_ui::port::AssetPage, AssetsError>>().await
            });
        }
        let page = erpx_assets_product_ui::port::AssetPage {
            items: self.assets.clone(),
        };
        let fail = self.assets_fail.clone().or_else(|| self.fail.clone());
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_asset<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Asset>> {
        let found = self.assets.iter().find(|asset| asset.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_asset_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<AssetDetailView>> {
        self.detail_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(gate) = &self.detail_gate {
            let gate = gate.clone();
            return Box::pin(async move { DetailWait { gate }.await });
        }
        let found = self
            .asset_detail
            .as_ref()
            .filter(|view| view.asset.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn support_issue_path<'a>(&'a self, id: &'a str, version: i64) -> Fut<'a, Option<String>> {
        let found = self
            .asset_detail
            .as_ref()
            .filter(|view| view.asset.id == id && view.version == version)
            .and_then(|_| self.support_path.clone());
        Box::pin(async move { Ok(found) })
    }

    fn place_asset<'a>(&'a self, _id: &'a str, _request: &'a PlaceRequest) -> Fut<'a, PlaceOutcome> {
        let call = self.place_calls.fetch_add(1, Ordering::SeqCst);
        if call == 0 {
            if let Some(error) = &self.place_first_error {
                let error = error.clone();
                return Box::pin(async move { Err(error) });
            }
        }
        if self.place_pending {
            Box::pin(async move {
                std::future::pending::<Result<PlaceOutcome, AssetsError>>().await
            })
        } else {
            Box::pin(async move {
                Err(AssetsError::Unavailable(
                    "Custody assignment is unavailable in this view.".to_owned(),
                ))
            })
        }
    }

    fn get_workspace<'a>(&'a self) -> Fut<'a, AssetWorkspaceView> {
        if self.home_pending {
            return Box::pin(async move {
                std::future::pending::<Result<AssetWorkspaceView, AssetsError>>().await
            });
        }
        let found = self.workspace.clone();
        let fail = self.workspace_fail.clone().or_else(|| self.fail.clone());
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(view) => Ok(view),
                None => Err(AssetsError::Unavailable(
                    "Asset workspace is unavailable in this fake".to_owned(),
                )),
            }
        })
    }

    fn list_work<'a>(&'a self) -> Fut<'a, WorkPage> {
        if self.home_pending {
            return Box::pin(async move {
                std::future::pending::<Result<WorkPage, AssetsError>>().await
            });
        }
        let page = WorkPage {
            items: self.work.clone(),
        };
        let fail = self.work_fail.clone().or_else(|| self.fail.clone());
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_work<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Work>> {
        let found = self.work.iter().find(|work| work.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_work_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<WorkDetailView>> {
        let found = self
            .work_detail
            .as_ref()
            .filter(|view| view.work.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_work_journals<'a>(&'a self, _id: &'a str) -> Fut<'a, WorkJournalView> {
        let found = self.work_journals.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found.unwrap_or(WorkJournalView {
                    can_read_finance: false,
                    journals: Vec::new(),
                })),
            }
        })
    }

    fn get_work_workspace<'a>(&'a self) -> Fut<'a, WorkWorkspaceView> {
        let found = self.work_workspace.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(view) => Ok(view),
                None => Err(AssetsError::Unavailable(
                    "Work workspace is unavailable in this fake".to_owned(),
                )),
            }
        })
    }

    fn list_plans<'a>(&'a self) -> Fut<'a, PlanPage> {
        let page = PlanPage {
            items: self.plans.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_plan_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<PlanDetailView>> {
        let found = self
            .plan_detail
            .as_ref()
            .filter(|view| view.plan.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_financial<'a>(&'a self) -> Fut<'a, FinancialPage> {
        let found = self.financial_page.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(page) => Ok(page),
                None => Err(AssetsError::Unavailable(
                    "Financial assets are unavailable in this fake".to_owned(),
                )),
            }
        })
    }

    fn get_financial_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<FinancialDetailView>> {
        self.financial_calls.fetch_add(1, Ordering::SeqCst);
        let denied = self.financial_denied.as_deref() == Some(id);
        let found = self
            .financial_detail
            .as_ref()
            .filter(|view| view.detail.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            if denied {
                return Err(AssetsError::Forbidden);
            }
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }
}

#[test]
fn asset_list_renders_rows_and_custody_chips() {
    let rendered = render(asset_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Assets · acme");
    assert_has(&rendered, "AST-1 · Pump");
    assert_has(&rendered, "AST-2 · Drill");
    assert_has(&rendered, "machinery · in_service");
    assert_has(&rendered, "tools · registered");
    assert_has(&rendered, "1,864.00 THB");
    assert_has(&rendered, "50.00 THB");
    assert_has(&rendered, "All ·");
    assert_has(&rendered, "Custodian named ·");
    assert_has(&rendered, "No custodian named ·");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn asset_list_empty_shows_empty_state() {
    let rendered = render(asset_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No assets yet");
    assert_lacks(&rendered, "AST-1 · Pump");
}

#[test]
fn asset_list_forbidden_shows_permission_message() {
    let rendered = render(
        asset_list_root,
        props(Fake::failing(AssetsError::Forbidden), ""),
    );
    assert_has(&rendered, "No permission");
    assert_has(&rendered, "permission to view assets");
    assert_lacks(&rendered, "AST-1 · Pump");
}

#[test]
fn asset_record_renders_detail_and_custody() {
    let rendered = render(asset_record_root, props(Fake::sample(), "ast1"));
    assert_has(&rendered, "AST-1");
    assert_has(&rendered, "Pump");
    assert_has(&rendered, "machinery");
    assert_has(&rendered, "good");
    assert_has(&rendered, "1,864.00 THB");
    assert_has(&rendered, "Custody and assignment");
    assert_has(&rendered, "Custodian named");
    assert_has(&rendered, "Nok");
    assert_has(&rendered, "Bangkok bay 1");
    assert_has(&rendered, "fin1");
    assert_has(&rendered, "Finance recognition");
    assert_has(&rendered, "FA-1");
    assert_has(&rendered, "931.00 THB");
    assert_has(&rendered, "Maintenance history");
    assert_has(&rendered, "completed");
    assert_has(&rendered, "Immutable asset history");
    assert_has(&rendered, "Version 3 · retire-request");
    assert_has(&rendered, "End of life");
    assert_lacks(&rendered, "No maintenance work.");
    assert_lacks(&rendered, "No history yet.");
}

#[test]
fn asset_record_opens_support_case_prefilled_and_shows_full_history() {
    let mut fake = Fake::sample();
    fake.support_path = Some(
        "/support?sourceKind=asset&sourceId=ast1&sourceVersion=5&new=1".to_owned(),
    );
    if let Some(detail) = &mut fake.asset_detail {
        detail.version = 5;
        detail.history = vec![
            AssetEvent {
                id: "ev2".to_owned(),
                asset_id: "ast1".to_owned(),
                version: 2,
                action: "place".to_owned(),
                actor_id: "u9".to_owned(),
                reason: "Placed in Bangkok bay 1".to_owned(),
                condition: "good".to_owned(),
                lifecycle_status: "in_service".to_owned(),
                placement: Some("Bangkok bay 1".to_owned()),
                custodian_id: Some("u1".to_owned()),
                created_at: 1_735_683_600_000,
            },
            AssetEvent {
                id: "ev3".to_owned(),
                asset_id: "ast1".to_owned(),
                version: 3,
                action: "condition".to_owned(),
                actor_id: "u1".to_owned(),
                reason: "Seal worn".to_owned(),
                condition: "degraded".to_owned(),
                lifecycle_status: "in_service".to_owned(),
                placement: Some("Bangkok bay 1".to_owned()),
                custodian_id: Some("u1".to_owned()),
                created_at: 1_735_687_200_000,
            },
            AssetEvent {
                id: "ev4".to_owned(),
                asset_id: "ast1".to_owned(),
                version: 5,
                action: "retire-request".to_owned(),
                actor_id: "u9".to_owned(),
                reason: "End of life".to_owned(),
                condition: "degraded".to_owned(),
                lifecycle_status: "retirement_pending".to_owned(),
                placement: Some("Bangkok bay 1".to_owned()),
                custodian_id: Some("u1".to_owned()),
                created_at: 1_735_689_600_000,
            },
        ];
    }
    let rendered = render(asset_record_root, props(fake, "ast1"));
    assert_has(&rendered, "Report an asset issue");
    assert_has(
        &rendered,
        "/holdings/acme/support?sourceKind=asset&sourceId=ast1&sourceVersion=5&new=1",
    );
    assert_has(&rendered, "Version 2 · place");
    assert_has(&rendered, "Placed in Bangkok bay 1");
    assert_has(&rendered, "Version 3 · condition");
    assert_has(&rendered, "Seal worn");
    assert_has(&rendered, "Version 5 · retire-request");
    let denied = render(asset_record_root, props(Fake::sample(), "ast1"));
    assert_lacks(&denied, "Report an asset issue");
}

#[test]
fn asset_record_missing_shows_not_found() {
    let rendered = render(asset_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Asset not found in this workspace");
    assert_has(&rendered, "It may belong to another workspace");
    assert_lacks(&rendered, "Retry");
    assert_lacks(&rendered, "machinery");
    assert_lacks(&rendered, "Pump");
    assert_lacks(&rendered, "AST-1");
    assert_lacks(&rendered, "1,864.00 THB");
    assert_lacks(&rendered, "Bangkok bay 1");
    assert_lacks(&rendered, "End of life");
    assert_lacks(&rendered, "FA-1");
    assert_lacks(&rendered, "Record assignment");
    assert_lacks(&rendered, "Send retirement request");
}

#[test]
fn assets_home_renders_tiles_and_custody_board() {
    let rendered = render(home_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Assets home");
    assert_has(&rendered, "Register");
    assert_has(&rendered, "Custody");
    assert_has(&rendered, "Maintenance work");
    assert_has(&rendered, "First page");
    assert_has(&rendered, "1 with no custodian named");
    assert_has(&rendered, "Custody board");
    assert_has(&rendered, "No custodian named");
    assert_has(&rendered, "Custodian named");
    assert_has(&rendered, "AST-2 · Drill");
    assert_has(&rendered, "AST-1 · Pump");
}

#[test]
fn assets_home_unauthorized_shows_sign_in_message() {
    let rendered = render(
        home_root,
        props(Fake::failing(AssetsError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "AST-1 · Pump");
}

#[test]
fn assets_home_workspace_forbidden_blocks_home_even_when_lists_succeed() {
    let mut fake = Fake::sample();
    fake.workspace_fail = Some(AssetsError::Forbidden);
    let live = Live::start_home(fake);
    assert!(live.showing("Assets home"), "{}", live.tree.text_of(0));
    assert!(live.showing("No permission"), "{}", live.tree.text_of(0));
    assert!(
        live.showing("permission to view assets"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("Custody board"), "{}", live.tree.text_of(0));
    assert!(!live.showing("AST-1 · Pump"), "{}", live.tree.text_of(0));
    assert!(
        !live.showing("Maintenance work"),
        "{}",
        live.tree.text_of(0)
    );
}

#[test]
fn assets_home_assets_forbidden_blocks_home_even_when_workspace_succeeds() {
    let mut fake = Fake::sample();
    fake.assets_fail = Some(AssetsError::Forbidden);
    let live = Live::start_home(fake);
    assert!(live.showing("No permission"), "{}", live.tree.text_of(0));
    assert!(
        live.showing("permission to view assets"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("Custody board"), "{}", live.tree.text_of(0));
    assert!(!live.showing("AST-1 · Pump"), "{}", live.tree.text_of(0));
    assert!(
        !live.showing("Maintenance work"),
        "{}",
        live.tree.text_of(0)
    );
}

#[test]
fn assets_home_workspace_unavailable_blocks_home_even_when_lists_succeed() {
    let mut fake = Fake::sample();
    fake.workspace_fail = Some(AssetsError::Unavailable(
        "Workspace read is down.".to_owned(),
    ));
    let live = Live::start_home(fake);
    assert!(
        live.showing("Workspace read is down."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(live.showing("Try again"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Custody board"), "{}", live.tree.text_of(0));
    assert!(!live.showing("AST-1 · Pump"), "{}", live.tree.text_of(0));
    assert!(
        !live.showing("Maintenance work"),
        "{}",
        live.tree.text_of(0)
    );
}

#[test]
fn assets_home_work_unavailable_shows_tile_retry_without_blocking_home() {
    let mut fake = Fake::sample();
    fake.work_fail = Some(AssetsError::Unavailable(
        "Maintenance read is down.".to_owned(),
    ));
    let rendered = render(home_root, props(fake, ""));
    assert_has(&rendered, "Maintenance work");
    assert_has(&rendered, "Maintenance read is down.");
    assert_has(&rendered, "Try again");
    assert_has(&rendered, "Custody board");
    assert_has(&rendered, "AST-1 · Pump");
    assert_lacks(&rendered, "No permission");
    assert_lacks(&rendered, "Sign-in required");
}

#[test]
fn assets_home_loading_shows_wait_tiles_without_retry_or_block() {
    let mut fake = Fake::sample();
    fake.home_pending = true;
    let rendered = render(home_root, props(fake, ""));
    assert_has(&rendered, "Register");
    assert_has(&rendered, "Maintenance work");
    assert_has(&rendered, "Loading");
    assert_has(&rendered, "Loading…");
    assert_lacks(&rendered, "Try again");
    assert_lacks(&rendered, "No permission");
    assert_lacks(&rendered, "AST-1 · Pump");
}

#[test]
fn financial_list_unauthorized_shows_sign_in_without_expiry() {
    let rendered = render(
        financial_list_root,
        props(Fake::failing(AssetsError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "Sign in to view financial assets");
    assert_lacks(&rendered, "session has expired");
    assert_lacks(&rendered, "expired");
}

#[test]
fn financial_record_unauthorized_shows_sign_in_without_expiry() {
    let rendered = render(
        financial_record_root,
        props(Fake::failing(AssetsError::Unauthorized), "fa1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "Sign in to view financial assets");
    assert_lacks(&rendered, "session has expired");
    assert_lacks(&rendered, "expired");
}

#[test]
fn financial_list_unavailable_shows_exact_message_not_sign_in() {
    let rendered = render(
        financial_list_root,
        props(
            Fake::failing(AssetsError::Unavailable(
                "The native Assets financial read is unavailable.".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "The native Assets financial read is unavailable.");
    assert_lacks(&rendered, "Sign-in required");
    assert_lacks(&rendered, "session has expired");
}

#[test]
fn financial_list_forbidden_shows_permission_not_sign_in() {
    let rendered = render(
        financial_list_root,
        props(Fake::failing(AssetsError::Forbidden), ""),
    );
    assert_has(&rendered, "permission");
    assert_lacks(&rendered, "Sign-in required");
    assert_lacks(&rendered, "session has expired");
}

#[test]
fn work_list_renders_rows() {
    let rendered = render(work_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Assets · acme");
    assert_has(&rendered, "Maintenance");
    assert_has(&rendered, "Fix pump");
    assert_has(&rendered, "AST-1 · Pump · high · open · 2025-01-01 00:00 UTC");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn work_list_empty_shows_empty_state() {
    let rendered = render(work_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No work yet");
    assert_lacks(&rendered, "Fix pump");
}

#[test]
fn work_record_renders_detail_history_and_spares() {
    let rendered = render(work_record_root, props(Fake::sample(), "w1"));
    assert_has(&rendered, "Fix pump");
    assert_has(&rendered, "AST-1 · Pump");
    assert_has(&rendered, "high");
    assert_has(&rendered, "in_progress");
    assert_has(&rendered, "Sam");
    assert_has(&rendered, "2025-01-01 00:00 UTC");
    assert_has(&rendered, "2025-01-01 00:00 UTC to 2025-01-02 00:00 UTC");
    assert_has(&rendered, "History");
    assert_has(&rendered, "Opened from register");
    assert_has(&rendered, "Spare parts issued");
    assert_has(&rendered, "Bearing");
    assert_has(&rendered, "posted");
    assert_lacks(&rendered, "No history yet.");
}

#[test]
fn asset_record_maintenance_shows_posted_spare_journal_links() {
    let mut fake = Fake::sample();
    if let Some(detail) = &mut fake.asset_detail {
        if let Some(reference) = detail.maintenance.first_mut() {
            reference.status = "scheduled".to_owned();
        }
    }
    if let Some(work) = &mut fake.work_detail {
        work.history.push(WorkEvent {
            action: "start".to_owned(),
            actor_id: "u2".to_owned(),
            reason: "Started from register".to_owned(),
            status: "in_progress".to_owned(),
            version: 3,
        });
    }
    fake.work_journals = Some(WorkJournalView {
        can_read_finance: true,
        journals: vec![ConsumptionJournal {
            consumption_id: "c1".to_owned(),
            journal_id: "j1".to_owned(),
        }],
    });
    let mut live = Live::start(fake);
    live.click_row("Fix pump");
    assert!(
        live.showing("Spare part accounting"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(live.showing("Open journal"), "{}", live.tree.text_of(0));
    let hrefs = live.hrefs();
    assert!(
        hrefs
            .iter()
            .any(|href| href == "/holdings/acme/finance/accounting/journals/j1"),
        "{hrefs:?}"
    );
}

#[test]
fn work_record_missing_shows_not_found() {
    let rendered = render(work_record_root, props(Fake::sample(), "gone"));
    assert_has(
        &rendered,
        "This record is unavailable in your current work scope.",
    );
    assert_lacks(&rendered, "Spare parts issued");
    assert_lacks(&rendered, "Fix pump");
}

#[test]
fn work_record_forbidden_hides_detail_and_actions() {
    let rendered = render(
        work_record_root,
        props(Fake::failing(AssetsError::Forbidden), "w1"),
    );
    assert_has(
        &rendered,
        "This record is unavailable in your current work scope.",
    );
    assert_has(&rendered, "It may belong to another workspace");
    assert_lacks(&rendered, "Fix pump");
    assert_lacks(&rendered, "AST-1 · Pump");
    assert_lacks(&rendered, "Opened from register");
    assert_lacks(&rendered, "Bearing");
    assert_lacks(&rendered, "Spare parts issued");
    assert_lacks(&rendered, "Work actions");
    assert_lacks(&rendered, "Block work");
    assert_lacks(&rendered, "Complete work");
    assert_lacks(&rendered, "Issue spare parts");
}

#[test]
fn plan_list_renders_rows() {
    let rendered = render(plan_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Preventive plans");
    assert_has(&rendered, "AST-1 · Weekly inspection");
    assert_has(
        &rendered,
        "Preventive · every 7 days · Asia/Bangkok · high · draft",
    );
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn plan_list_empty_shows_empty_state() {
    let rendered = render(plan_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No preventive plans yet");
    assert_lacks(&rendered, "Weekly inspection");
}

#[test]
fn plan_record_renders_detail_history_and_generated_work() {
    let rendered = render(plan_record_root, props(Fake::sample(), "plan1"));
    assert_has(&rendered, "Weekly inspection");
    assert_has(&rendered, "AST-1 · Pump");
    assert_has(&rendered, "Asia/Bangkok");
    assert_has(&rendered, "Every");
    assert_has(&rendered, "2026-01-05T09:00");
    assert_has(&rendered, "Routine care");
    assert_has(&rendered, "Generated work");
    assert_has(&rendered, "generated");
    assert_has(&rendered, "w1");
    assert_lacks(&rendered, "No history yet.");
    assert_lacks(&rendered, "No work generated yet.");
}

#[test]
fn plan_record_missing_shows_not_found() {
    let rendered = render(plan_record_root, props(Fake::sample(), "gone"));
    assert_has(
        &rendered,
        "This record is unavailable in your current work scope.",
    );
    assert_lacks(&rendered, "Weekly inspection");
    assert_lacks(&rendered, "Generated work");
}

#[test]
fn financial_list_renders_rows_and_posting_setup() {
    let rendered = render(financial_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Financial assets");
    assert_has(&rendered, "FA-901 · Pump financial");
    assert_has(&rendered, "draft · THB");
    assert_has(&rendered, "1,700.00 THB");
    assert_has(&rendered, "Charts of accounts");
    assert_has(&rendered, "Main chart · THB");
    assert_has(&rendered, "Accounts");
    assert_has(&rendered, "1400-01 · Pump asset");
    assert_has(&rendered, "Periods");
    assert_has(&rendered, "2026 · open");
    assert_has(&rendered, "Exchange rates");
    assert_has(&rendered, "USD · 2026-01-01");
}

#[test]
fn financial_list_empty_shows_empty_state() {
    let rendered = render(financial_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No financial assets yet");
    assert_lacks(&rendered, "FA-901 · Pump financial");
}

#[test]
fn financial_record_renders_detail() {
    let rendered = render(financial_record_root, props(Fake::sample(), "fa1"));
    assert_has(&rendered, "FA-901");
    assert_has(&rendered, "Pump financial");
    assert_has(&rendered, "draft");
    assert_has(&rendered, "1,864.00 THB");
    assert_has(&rendered, "1,700.00 THB");
    assert_has(&rendered, "100.00 THB");
    assert_has(&rendered, "Useful life");
    assert_has(&rendered, "months");
    assert_has(&rendered, "2026-01-15");
    assert_has(&rendered, "Disposals");
    assert_has(&rendered, "prepared · 2026-02-01");
    assert_has(&rendered, "50.00");
    assert_has(&rendered, "Depreciation history");
    assert_has(&rendered, "2026-01 · j1");
    assert_has(&rendered, "Linked physical records");
    assert_has(&rendered, "AST-1 · Pump");
    assert_has(&rendered, "History");
    assert_has(&rendered, "created");
}

#[test]
fn financial_record_missing_shows_not_found() {
    let rendered = render(financial_record_root, props(Fake::sample(), "gone"));
    assert_has(
        &rendered,
        "This record is unavailable in your current work scope.",
    );
    assert_lacks(&rendered, "Useful life");
    assert_lacks(&rendered, "Pump financial");
}

#[test]
fn assets_standalone_renders_main_sections() {
    let rendered = render(standalone_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Assets home");
    assert_has(&rendered, "AST-1 · Pump");
    assert_has(&rendered, "Fix pump");
    assert_has(&rendered, "AST-1 · Weekly inspection");
    assert_has(&rendered, "FA-901 · Pump financial");
}

#[test]
fn asset_list_load_next_page_affordance() {
    let mut fake = Fake::sample();
    fake.assets = (0..26)
        .map(|i| Asset {
            id: format!("ast-{i}"),
            code: format!("AST-{i}"),
            name: format!("Asset {i}"),
            category: "machinery".to_owned(),
            cost_minor: 100,
            currency: "THB".to_owned(),
            condition: "good".to_owned(),
            state: "in_service".to_owned(),
            placement: String::new(),
            custodian: String::new(),
        })
        .collect();
    let rendered = render(asset_list_root, props(fake, ""));
    assert_has(&rendered, "AST-0 · Asset 0");
    assert_has(&rendered, "AST-24 · Asset 24");
    assert_lacks(&rendered, "AST-25 · Asset 25");
    assert_has(&rendered, "Load next page");
    assert_has(&rendered, "Showing 25 of 26");
    let rendered = render(work_list_root, props(Fake::sample(), ""));
    assert_lacks(&rendered, "Load next page");
}

#[test]
fn work_list_load_next_page_affordance() {
    let mut fake = Fake::sample();
    fake.work = (0..26)
        .map(|i| Work {
            id: format!("w-{i}"),
            title: format!("Work {i}"),
            asset_code: format!("AST-{i}"),
            asset_name: format!("Asset {i}"),
            priority: "normal".to_owned(),
            state: "open".to_owned(),
            owner: "Sam".to_owned(),
            scheduled_at: None,
        })
        .collect();
    let rendered = render(work_list_root, props(fake, ""));
    assert_has(&rendered, "Work 0");
    assert_has(&rendered, "Work 24");
    assert_lacks(&rendered, "Work 25");
    assert_has(&rendered, "Load next page");
    assert_has(&rendered, "Showing 25 of 26");
}

#[test]
fn plan_list_load_next_page_affordance() {
    let mut fake = Fake::sample();
    fake.plans = (0..26)
        .map(|i| Plan {
            id: format!("p-{i}"),
            title: format!("Plan {i}"),
            asset_id: format!("ast-{i}"),
            asset_code: format!("AST-{i}"),
            asset_name: format!("Asset {i}"),
            priority: "normal".to_owned(),
            owner: "Sam".to_owned(),
            owner_id: "u2".to_owned(),
            interval_days: 7,
            time_zone: "Asia/Bangkok".to_owned(),
            first_due_local: "2026-01-05T09:00".to_owned(),
            next_due_local: "2026-01-05T09:00".to_owned(),
            next_due_at: 1_767_229_200_000,
            lead_days: 7,
            state: "draft".to_owned(),
            version: 1,
            created_by: "u9".to_owned(),
            edited_by: "u9".to_owned(),
            owner_eligible: false,
        })
        .collect();
    let rendered = render(plan_list_root, props(fake, ""));
    assert_has(&rendered, "AST-0 · Plan 0");
    assert_has(&rendered, "AST-24 · Plan 24");
    assert_lacks(&rendered, "Plan 25");
    assert_has(&rendered, "Load next page");
    assert_has(&rendered, "Showing 25 of 26");
}

#[test]
fn asset_list_denied_has_no_load_next_page() {
    let rendered = render(
        asset_list_root,
        props(Fake::failing(AssetsError::Forbidden), ""),
    );
    assert_has(&rendered, "permission to view assets");
    assert_lacks(&rendered, "Load next page");
}

#[test]
fn asset_record_denied_role_hides_protected_actions() {
    let mut fake = Fake::sample();
    if let Some(view) = &mut fake.asset_detail {
        view.can_create = false;
        view.can_review = false;
        view.can_link_finance = false;
    }
    let rendered = render(asset_record_root, props(fake, "ast1"));
    assert_has(&rendered, "permission to assign custody in this workspace");
    assert_has(&rendered, "permission to record condition in this workspace");
    assert_has(&rendered, "permission to request retirement in this workspace");
    assert_has(
        &rendered,
        "permission to link a Finance asset in this workspace",
    );
    assert_lacks(&rendered, "Record assignment");
    assert_lacks(&rendered, "Placing this asset records");
    assert_lacks(&rendered, "Send retirement request");
    assert_lacks(&rendered, "Requesting retirement starts review");
    assert_lacks(&rendered, "Recording condition updates");
    assert_lacks(&rendered, "Linking records a recognized Finance asset");
}

#[test]
fn asset_record_forbidden_hides_sensitive_detail() {
    let rendered = render(
        asset_record_root,
        props(Fake::failing(AssetsError::Forbidden), "ast1"),
    );
    assert_has(
        &rendered,
        "This record is unavailable in your current work scope.",
    );
    assert_lacks(&rendered, "1,864.00 THB");
    assert_lacks(&rendered, "Bangkok bay 1");
    assert_lacks(&rendered, "End of life");
    assert_lacks(&rendered, "FA-1");
    assert_lacks(&rendered, "Record assignment");
    assert_lacks(&rendered, "Send retirement request");
}

#[test]
fn asset_record_authorized_renders_protected_actions() {
    let rendered = render(asset_record_root, props(Fake::sample(), "ast1"));
    assert_has(&rendered, "Record assignment");
    assert_has(
        &rendered,
        "Placing this asset records the custodian and placement.",
    );
    assert_has(&rendered, "Send retirement request");
    assert_has(&rendered, "Requesting retirement starts review of this asset.");
    assert_has(
        &rendered,
        "Recording condition updates this asset's condition",
    );
}

#[test]
fn financial_record_authorized_shows_open_register_record_link() {
    let rendered = render(financial_record_root, props(Fake::sample(), "fa1"));
    assert_has(&rendered, "Linked physical records");
    assert_has(&rendered, "AST-1 · Pump · in_service");
    assert_has(&rendered, "v4");
    assert_has(&rendered, "Open register record");
    assert_has(
        &rendered,
        "/holdings/acme/services/assets/register/lnk1",
    );
    assert_lacks(
        &rendered,
        "No physical asset is linked in this workspace.",
    );
    assert_lacks(
        &rendered,
        "Register and select this recognized asset with original register authority",
    );
}

#[test]
fn financial_record_forbidden_hides_linked_register_record() {
    let rendered = render(
        financial_record_root,
        props(Fake::failing(AssetsError::Forbidden), "fa1"),
    );
    assert_has(
        &rendered,
        "This record is unavailable in your current work scope.",
    );
    assert_lacks(&rendered, "Linked physical records");
    assert_lacks(&rendered, "AST-1 · Pump");
    assert_lacks(&rendered, "Open register record");
    assert_lacks(
        &rendered,
        "/holdings/acme/services/assets/register/lnk1",
    );
    assert_lacks(&rendered, "Pump financial");
}

#[test]
fn financial_record_journal_evidence_shows_canonical_links_in_final_dom() {
    let mut fake = Fake::sample();
    if let Some(view) = &mut fake.financial_detail {
        view.detail.activation_journal_id = Some("j-act".to_owned());
        if let Some(disposal) = view.disposals.first_mut() {
            disposal.journal_id = Some("j-disp".to_owned());
        }
        if let Some(depreciation) = view.depreciations.first_mut() {
            depreciation.journal_id = "j-dep".to_owned();
        }
    }
    let live = Live::start_financial_record(fake, "fa1");
    assert!(live.showing("Journal evidence"), "{}", live.tree.text_of(0));
    assert!(
        live.showing("Acquisition journal evidence"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(
        live.showing("Disposal journal evidence"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(live.showing("Open journal"), "{}", live.tree.text_of(0));
    let hrefs = live.hrefs();
    let journals: Vec<String> = hrefs
        .into_iter()
        .filter(|href| href.contains("/finance/accounting/journals/"))
        .collect();
    assert_eq!(
        journals,
        vec![
            "/holdings/acme/finance/accounting/journals/j-act".to_owned(),
            "/holdings/acme/finance/accounting/journals/j-disp".to_owned(),
            "/holdings/acme/finance/accounting/journals/j-dep".to_owned(),
        ]
    );
}

#[test]
fn financial_record_journal_evidence_hidden_in_final_dom_on_forbidden() {
    let live = Live::start_financial_record(Fake::failing(AssetsError::Forbidden), "fa1");
    assert!(
        live.showing("This record is unavailable in your current work scope."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("Journal evidence"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Open journal"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Pump financial"), "{}", live.tree.text_of(0));
    let hrefs = live.hrefs();
    assert!(
        hrefs.iter().all(|href| !href.contains("/finance/accounting/journals/")),
        "{hrefs:?}"
    );
}

#[test]
fn financial_record_journal_evidence_hidden_in_final_dom_on_invalid_ids() {
    let mut fake = Fake::sample();
    if let Some(view) = &mut fake.financial_detail {
        view.detail.activation_journal_id = Some("a/b".to_owned());
        if let Some(disposal) = view.disposals.first_mut() {
            disposal.journal_id = Some("  ".to_owned());
        }
        if let Some(depreciation) = view.depreciations.first_mut() {
            depreciation.journal_id = "x?y".to_owned();
        }
    }
    let live = Live::start_financial_record(fake, "fa1");
    assert!(live.showing("Pump financial"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Journal evidence"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Open journal"), "{}", live.tree.text_of(0));
    assert!(
        !live.showing("Acquisition journal evidence"),
        "{}",
        live.tree.text_of(0)
    );
    let hrefs = live.hrefs();
    assert!(
        hrefs.iter().all(|href| !href.contains("/finance/accounting/journals/")),
        "{hrefs:?}"
    );
}

#[test]
fn financial_record_standalone_prompt_shown_when_register_authorized_unlinked() {
    let mut fake = Fake::sample();
    if let Some(view) = &mut fake.financial_detail {
        view.can_register_physical = true;
        view.detail.status = "in_service".to_owned();
        view.physical_links.clear();
    }
    let rendered = render(financial_record_root, props(fake, "fa1"));
    assert_has(&rendered, "Pump financial");
    assert_has(
        &rendered,
        "No physical asset is linked in this workspace.",
    );
    assert_has(
        &rendered,
        "Register and select this recognized asset with original register authority",
    );
    assert_has(&rendered, "/holdings/acme/services/assets/register");
    assert_lacks(&rendered, "Open register record");
}

#[test]
fn financial_record_standalone_prompt_hidden_when_register_denied() {
    let mut fake = Fake::sample();
    if let Some(view) = &mut fake.financial_detail {
        view.can_register_physical = false;
        view.detail.status = "in_service".to_owned();
        view.physical_links.clear();
    }
    let rendered = render(financial_record_root, props(fake, "fa1"));
    assert_has(&rendered, "Pump financial");
    assert_has(
        &rendered,
        "No physical asset is linked in this workspace.",
    );
    assert_lacks(
        &rendered,
        "Register and select this recognized asset with original register authority",
    );
    assert_lacks(&rendered, "/holdings/acme/services/assets/register");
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

struct Click;

impl dioxus::html::InteractionLocation for Click {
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

impl dioxus::html::InteractionElementOffset for Click {
    fn element_coordinates(&self) -> dioxus::html::geometry::ElementPoint {
        dioxus::html::geometry::ElementPoint::new(0.0, 0.0)
    }
}

impl dioxus::html::ModifiersInteraction for Click {
    fn modifiers(&self) -> dioxus::html::Modifiers {
        dioxus::html::Modifiers::empty()
    }
}

impl dioxus::html::PointerInteraction for Click {
    fn trigger_button(&self) -> Option<dioxus::html::input_data::MouseButton> {
        None
    }

    fn held_buttons(&self) -> dioxus::html::input_data::MouseButtonSet {
        dioxus::html::input_data::MouseButtonSet::empty()
    }
}

impl dioxus::html::HasMouseData for Click {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct KeyData {
    key: dioxus::html::Key,
    code: dioxus::html::Code,
    shift: bool,
}

impl dioxus::html::ModifiersInteraction for KeyData {
    fn modifiers(&self) -> dioxus::html::Modifiers {
        if self.shift {
            dioxus::html::Modifiers::SHIFT
        } else {
            dioxus::html::Modifiers::empty()
        }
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

struct TestConverter;

impl dioxus::html::HtmlEventConverter for TestConverter {
    fn convert_animation_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::AnimationData { panic!("unsupported") }
    fn convert_before_input_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::BeforeInputData { panic!("unsupported") }
    fn convert_cancel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CancelData { panic!("unsupported") }
    fn convert_clipboard_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ClipboardData { panic!("unsupported") }
    fn convert_composition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CompositionData { panic!("unsupported") }
    fn convert_drag_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::DragData { panic!("unsupported") }
    fn convert_focus_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::FocusData { panic!("unsupported") }
    fn convert_form_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::FormData {
        let data = e.downcast::<FormText>().expect("form text events carry text");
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
            shift: data.shift,
        })
    }
    fn convert_media_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MediaData { panic!("unsupported") }
    fn convert_mounted_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MountedData { panic!("unsupported") }
    fn convert_mouse_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::MouseData {
        let _ = e.downcast::<Click>().expect("click events carry click data");
        dioxus::html::MouseData::new(Click)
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

fn install_converter() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| dioxus::html::set_event_converter(Box::new(TestConverter)));
}

struct TreeEl {
    tag: String,
    text: String,
    attrs: Vec<(String, String)>,
    kids: Vec<usize>,
    parent: Option<usize>,
}

struct Tree {
    els: Vec<TreeEl>,
    by_id: HashMap<usize, usize>,
    stack: Vec<usize>,
}

impl Tree {
    fn new() -> Self {
        Self {
            els: vec![TreeEl {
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
        let copy = TreeEl {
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
                    self.els.push(TreeEl {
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
                    self.els.push(TreeEl {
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
                            .expect("insert anchor");
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::SetAttribute { name, value, .. } => {
                    let node = self.top();
                    let text = match value {
                        AttributeValue::Text(found) => Some(found),
                        AttributeValue::Int(found) => Some(found.to_string()),
                        AttributeValue::Float(found) => Some(found.to_string()),
                        AttributeValue::Bool(found) => Some(found.to_string()),
                        AttributeValue::None | AttributeValue::Any(_) | AttributeValue::Listener(_) => None,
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

    fn live(&self) -> Vec<usize> {
        fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, out);
            }
        }
        let mut out = Vec::new();
        walk(self, 0, &mut out);
        out
    }

    fn id_of(&self, node: usize) -> ElementId {
        self.by_id
            .iter()
            .find(|(_, found)| **found == node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("element id")
    }

    fn field_id(&self, html_id: &str) -> ElementId {
        let node = self
            .live()
            .into_iter()
            .find(|idx| {
                self.els[*idx]
                    .attrs
                    .iter()
                    .any(|(key, value)| key == "id" && value == html_id)
            })
            .expect("field element");
        self.id_of(node)
    }

    fn text_of(&self, idx: usize) -> String {
        let mut text = self.els[idx].text.clone();
        for kid in self.els[idx].kids.clone() {
            text.push_str(&self.text_of(kid));
        }
        text
    }

    fn buttons(&self, label: &str) -> Vec<usize> {
        self.live()
            .into_iter()
            .filter(|idx| {
                self.els[*idx].tag == "button" && self.text_of(*idx).trim() == label
            })
            .collect()
    }

    fn button_id(&self, label: &str) -> ElementId {
        let node = *self.buttons(label).first().expect("button element");
        self.id_of(node)
    }

    fn panel(&self, label: &str) -> usize {
        self.live()
            .into_iter()
            .find(|idx| {
                self.els[*idx].attrs.iter().any(|(key, value)| {
                    (key == "aria-label" || key == "aria_label") && value == label
                })
            })
            .expect("panel element")
    }

    fn panel_scope(&self, label: &str) -> Vec<usize> {
        fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, out);
            }
        }
        let mut out = Vec::new();
        walk(self, self.panel(label), &mut out);
        out
    }

    fn panel_text(&self, label: &str) -> String {
        self.text_of(self.panel(label))
    }

    fn panel_buttons(&self, panel: &str, label: &str) -> Vec<usize> {
        self.panel_scope(panel)
            .into_iter()
            .filter(|idx| {
                self.els[*idx].tag == "button" && self.text_of(*idx).trim() == label
            })
            .collect()
    }

    fn panel_button_count(&self, panel: &str, label: &str) -> usize {
        self.panel_buttons(panel, label).len()
    }

    fn panel_button_disabled(&self, panel: &str, label: &str) -> bool {
        let node = *self
            .panel_buttons(panel, label)
            .first()
            .expect("panel button");
        self.els[node]
            .attrs
            .iter()
            .any(|(key, value)| key == "disabled" && value == "true")
    }
}

struct Live {
    dom: VirtualDom,
    tree: Tree,
    slot: Option<Arc<Mutex<Option<Signal<Port>>>>>,
    seen: Vec<String>,
}

impl Live {
    fn start(fake: Fake) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(asset_record_root, props(fake, "ast1")),
            tree: Tree::new(),
            slot: None,
            seen: Vec::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        let mut scratch = Rendered::default();
        collect(&mut scratch, &mutations);
        live.seen.extend(scratch.texts);
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_record_switch(fake: Fake) -> Self {
        install_converter();
        let slot: Arc<Mutex<Option<Signal<Port>>>> = Arc::new(Mutex::new(None));
        let mut live = Self {
            dom: VirtualDom::new_with_props(
                record_switch_root,
                RecordSwitchProps {
                    port: Port(Arc::new(fake)),
                    slot: slot.clone(),
                },
            ),
            tree: Tree::new(),
            slot: Some(slot),
            seen: Vec::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        let mut scratch = Rendered::default();
        collect(&mut scratch, &mutations);
        live.seen.extend(scratch.texts);
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_financial_list(fake: Fake) -> Self {
        Self::start_list(financial_list_root, fake)
    }

    fn start_list(root: fn(RootProps) -> Element, fake: Fake) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(root, props(fake, "")),
            tree: Tree::new(),
            slot: None,
            seen: Vec::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        let mut scratch = Rendered::default();
        collect(&mut scratch, &mutations);
        live.seen.extend(scratch.texts);
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_home(fake: Fake) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(home_root, props(fake, "")),
            tree: Tree::new(),
            slot: None,
            seen: Vec::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        let mut scratch = Rendered::default();
        collect(&mut scratch, &mutations);
        live.seen.extend(scratch.texts);
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_financial_record(fake: Fake, id: &str) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(financial_record_root, props(fake, id)),
            tree: Tree::new(),
            slot: None,
            seen: Vec::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        let mut scratch = Rendered::default();
        collect(&mut scratch, &mutations);
        live.seen.extend(scratch.texts);
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn switch_to(&mut self, fake: Fake) {
        let slot = self.slot.clone().expect("record switch slot");
        self.dom.in_runtime(move || {
            let mut signal = slot
                .lock()
                .expect("record switch lock")
                .expect("record switch signal");
            signal.set(Port(Arc::new(fake)));
        });
        self.settle();
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }

    fn hrefs(&self) -> Vec<String> {
        self.tree
            .live()
            .into_iter()
            .filter_map(|idx| {
                self.tree.els[idx]
                    .attrs
                    .iter()
                    .find(|(key, _)| key == "href")
                    .map(|(_, value)| value.clone())
            })
            .collect()
    }

    fn seen_since(&self, from: usize, needle: &str) -> bool {
        self.seen[from..].iter().any(|text| text.contains(needle))
    }

    fn settle(&mut self) {
        for _ in 0..48 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            let mut scratch = Rendered::default();
            collect(&mut scratch, &mutations);
            self.seen.extend(scratch.texts);
            self.tree.apply(mutations);
            if done {
                break;
            }
        }
    }

    fn send(&mut self, name: &str, data: Box<dyn Any>, id: ElementId) {
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(data)) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, name, event, id);
        self.settle();
    }

    fn fill(&mut self) {
        let placement = self.tree.field_id("ast-placement");
        self.send(
            "input",
            Box::new(FormText {
                value: "Bay 2".to_owned(),
            }),
            placement,
        );
        let custodian = self.tree.field_id("ast-custodian");
        self.send(
            "change",
            Box::new(FormText {
                value: "u1".to_owned(),
            }),
            custodian,
        );
        let reason = self.tree.field_id("ast-reason");
        self.send(
            "input",
            Box::new(FormText {
                value: "Receiving pump".to_owned(),
            }),
            reason,
        );
    }

    fn click_button(&mut self, label: &str) {
        let id = self.tree.button_id(label);
        self.send("click", Box::new(Click), id);
    }

    fn click_row(&mut self, needle: &str) {
        let node = self
            .tree
            .live()
            .into_iter()
            .find(|idx| {
                self.tree.els[*idx].tag == "button" && self.tree.text_of(*idx).contains(needle)
            })
            .expect("row button");
        let id = self.tree.id_of(node);
        self.send("click", Box::new(Click), id);
    }

    fn click_button_if_enabled(&mut self, panel: &str, label: &str) -> bool {
        if self.tree.panel_button_disabled(panel, label) {
            return false;
        }
        self.click_button(label);
        true
    }

    fn enter_on_button(&mut self, label: &str) {
        let id = self.tree.button_id(label);
        self.send(
            "keydown",
            Box::new(KeyData {
                key: dioxus::html::Key::Named(dioxus::html::NamedKey::Enter),
                code: dioxus::html::Code::Enter,
                shift: false,
            }),
            id,
        );
    }

    fn enter_on_field(&mut self, html_id: &str) {
        let id = self.tree.field_id(html_id);
        self.send(
            "keydown",
            Box::new(KeyData {
                key: dioxus::html::Key::Named(dioxus::html::NamedKey::Enter),
                code: dioxus::html::Code::Enter,
                shift: false,
            }),
            id,
        );
    }
}

#[test]
fn asset_record_assign_custody_pending_blocks_second_submission_and_keyboard() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut fake = Fake::sample();
    fake.place_calls = calls.clone();
    fake.place_pending = true;
    let mut live = Live::start(fake);
    live.fill();
    live.click_button("Record assignment");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(live
        .tree
        .panel_button_disabled("Assign custody", "Recording…"));
    live.click_button("Recording…");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    live.enter_on_button("Recording…");
    live.enter_on_field("ast-placement");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(live
        .tree
        .panel_button_disabled("Assign custody", "Recording…"));
}

#[test]
fn asset_record_assign_custody_unknown_outcome_disables_submit_without_retry() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut fake = Fake::sample();
    fake.place_calls = calls.clone();
    let mut live = Live::start(fake);
    live.fill();
    live.click_button("Record assignment");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(live
        .tree
        .panel_text("Assign custody")
        .contains("Custody assignment is unavailable in this view."));
    assert_eq!(
        live.tree.panel_button_count("Assign custody", "Try again"),
        0
    );
    assert_eq!(
        live.tree
            .panel_button_count("Assign custody", "Refresh record"),
        1
    );
    assert!(live
        .tree
        .panel_button_disabled("Assign custody", "Record assignment"));
    live.enter_on_button("Record assignment");
    live.enter_on_field("ast-reason");
    assert!(!live.click_button_if_enabled("Assign custody", "Record assignment"));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn asset_record_assign_custody_denied_retry_resends_once_and_blocks_while_pending() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut fake = Fake::sample();
    fake.place_calls = calls.clone();
    fake.place_pending = true;
    fake.place_first_error = Some(AssetsError::Conflict("version changed".to_owned()));
    let mut live = Live::start(fake);
    live.fill();
    live.click_button("Record assignment");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(live
        .tree
        .panel_text("Assign custody")
        .contains("version changed"));
    assert_eq!(
        live.tree.panel_button_count("Assign custody", "Try again"),
        1
    );
    assert!(!live
        .tree
        .panel_button_disabled("Assign custody", "Try again"));
    live.click_button("Try again");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(live
        .tree
        .panel_button_disabled("Assign custody", "Recording…"));
    let try_again = live.tree.panel_button_count("Assign custody", "Try again");
    assert!(
        try_again == 0 || live.tree.panel_button_disabled("Assign custody", "Try again"),
        "enabled Try again while retry pending"
    );
    live.click_button("Recording…");
    live.enter_on_button("Recording…");
    live.enter_on_field("ast-placement");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn asset_record_assign_custody_refresh_preserves_input_without_resending() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut fake = Fake::sample();
    fake.place_calls = calls.clone();
    fake.place_first_error = Some(AssetsError::Conflict("version changed".to_owned()));
    let mut live = Live::start(fake);
    live.fill();
    live.click_button("Record assignment");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        live.tree.panel_button_count("Assign custody", "Try again"),
        1
    );
    live.click_button("Refresh record");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        live.tree.panel_button_count("Assign custody", "Try again"),
        0
    );
    assert!(!live
        .tree
        .panel_button_disabled("Assign custody", "Record assignment"));
    for (id, value) in [
        ("ast-placement", "Bay 2"),
        ("ast-custodian", "u1"),
        ("ast-reason", "Receiving pump"),
    ] {
        let node = live
            .tree
            .live()
            .into_iter()
            .find(|idx| {
                live.tree.els[*idx]
                    .attrs
                    .iter()
                    .any(|(key, found)| key == "id" && found == id)
            })
            .expect("field element");
        let found = live.tree.els[node]
            .attrs
            .iter()
            .find(|(key, _)| key == "value")
            .map(|(_, found)| found.as_str());
        assert_eq!(found, Some(value), "{id}");
    }
    live.click_button("Record assignment");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

struct StaleSwitch {
    live: Live,
    gate: Arc<DetailGate>,
    seen_at: usize,
    old_detail: Arc<AtomicUsize>,
    new_detail: Arc<AtomicUsize>,
    old_place: Arc<AtomicUsize>,
    new_place: Arc<AtomicUsize>,
}

fn stale_switch() -> StaleSwitch {
    let gate = Arc::new(DetailGate::shut());
    let old_detail = Arc::new(AtomicUsize::new(0));
    let old_place = Arc::new(AtomicUsize::new(0));
    let new_detail = Arc::new(AtomicUsize::new(0));
    let new_place = Arc::new(AtomicUsize::new(0));
    let mut old = Fake::sample();
    old.stamp = "co1|u-1".to_owned();
    old.detail_gate = Some(gate.clone());
    old.detail_calls = old_detail.clone();
    old.place_calls = old_place.clone();
    let mut live = Live::start_record_switch(old);
    assert!(live.showing("Loading…"), "{}", live.tree.text_of(0));
    assert!(!live.showing("AST-OLD"));
    assert!(!live.showing("AST-NEW"));
    assert_eq!(old_detail.load(Ordering::SeqCst), 1);
    let seen_at = live.seen.len();
    let mut new = Fake::sample();
    new.stamp = "co1|u-2".to_owned();
    new.asset_detail = Some(marked_detail("AST-NEW", "NewScopePump"));
    new.detail_calls = new_detail.clone();
    new.place_calls = new_place.clone();
    live.switch_to(new);
    assert!(live.showing("AST-NEW"), "{}", live.tree.text_of(0));
    assert!(live.showing("NewScopePump"), "{}", live.tree.text_of(0));
    assert!(!live.showing("AST-OLD"), "{}", live.tree.text_of(0));
    assert_eq!(old_detail.load(Ordering::SeqCst), 1);
    assert_eq!(new_detail.load(Ordering::SeqCst), 1);
    StaleSwitch {
        live,
        gate,
        seen_at,
        old_detail,
        new_detail,
        old_place,
        new_place,
    }
}

impl StaleSwitch {
    fn assert_absent(&self, needle: &str) {
        assert!(
            !self.live.showing(needle),
            "{}",
            self.live.tree.text_of(0)
        );
        assert!(
            !self.live.seen_since(self.seen_at, needle),
            "{needle:?} presented after switch"
        );
    }

    fn act_on_new_scope(&mut self) {
        self.live.fill();
        self.live.click_button("Record assignment");
        assert_eq!(self.new_place.load(Ordering::SeqCst), 1);
        assert_eq!(self.old_place.load(Ordering::SeqCst), 0);
        assert_eq!(self.old_detail.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn asset_record_stale_session_success_after_actor_switch_never_presented() {
    let mut stale = stale_switch();
    stale
        .gate
        .release(Ok(Some(marked_detail("AST-OLD", "OldScopePump"))));
    stale.live.settle();
    stale.assert_absent("AST-OLD");
    stale.assert_absent("OldScopePump");
    assert!(stale.live.showing("AST-NEW"), "{}", stale.live.tree.text_of(0));
    assert_eq!(stale.old_detail.load(Ordering::SeqCst), 1);
    assert_eq!(stale.new_detail.load(Ordering::SeqCst), 1);
    stale.act_on_new_scope();
}

#[test]
fn asset_record_stale_session_error_after_actor_switch_never_presented() {
    let mut stale = stale_switch();
    stale.gate.release(Err(AssetsError::Unavailable(
        "OLD-SESSION-ERROR".to_owned(),
    )));
    stale.live.settle();
    stale.assert_absent("OLD-SESSION-ERROR");
    assert!(stale.live.showing("AST-NEW"), "{}", stale.live.tree.text_of(0));
    assert_eq!(stale.old_detail.load(Ordering::SeqCst), 1);
    assert_eq!(stale.new_detail.load(Ordering::SeqCst), 1);
    stale.act_on_new_scope();
}

#[test]
fn asset_record_anonymous_switch_shows_sign_in_action_without_stale_record() {
    let mut signed_in = Fake::sample();
    signed_in.stamp = "co1|u-1".to_owned();
    signed_in.asset_detail = Some(marked_detail("AST-NEW", "NewScopePump"));
    let mut live = Live::start_record_switch(signed_in);
    assert!(live.showing("AST-NEW"), "{}", live.tree.text_of(0));
    assert!(live.showing("NewScopePump"), "{}", live.tree.text_of(0));
    let seen_at = live.seen.len();
    let mut anonymous = Fake::failing(AssetsError::Unauthorized);
    anonymous.stamp = "co1|anon".to_owned();
    live.switch_to(anonymous);
    assert!(live.showing("Sign-in required"), "{}", live.tree.text_of(0));
    assert!(live.showing("session has expired"), "{}", live.tree.text_of(0));
    let links: Vec<usize> = live
        .tree
        .live()
        .into_iter()
        .filter(|idx| {
            live.tree.els[*idx].tag == "a" && live.tree.text_of(*idx).trim() == "Sign in"
        })
        .collect();
    assert_eq!(links.len(), 1, "{}", live.tree.text_of(0));
    assert!(
        live.tree.els[links[0]]
            .attrs
            .iter()
            .any(|(key, value)| key == "href" && value == "/login"),
        "{:?}",
        live.tree.els[links[0]].attrs
    );
    assert!(!live.showing("AST-NEW"), "{}", live.tree.text_of(0));
    assert!(!live.showing("NewScopePump"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Custody and assignment"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Record assignment"), "{}", live.tree.text_of(0));
    assert!(!live.seen_since(seen_at, "AST-NEW"));
    assert!(!live.seen_since(seen_at, "NewScopePump"));
}

#[test]
fn financial_list_rejection_after_previous_selection_clears_stale_detail() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut fake = Fake::sample();
    fake.financial_denied = Some("fa2".to_owned());
    fake.financial_calls = calls.clone();
    if let Some(page) = &mut fake.financial_page {
        page.items.push(FinancialAsset {
            id: "fa2".to_owned(),
            asset_number: "FA-902".to_owned(),
            name: "Drill financial".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            currency: "THB".to_owned(),
            cost_minor: 5_000,
            book_value_minor: 4_000,
        });
    }
    let mut live = Live::start_financial_list(fake);
    assert!(live.showing("FA-901 · Pump financial"));
    assert!(live.showing("FA-902 · Drill financial"));
    assert!(!live.showing("60 months"));
    live.click_row("FA-901 · Pump financial");
    assert!(live.showing("60 months"), "{}", live.tree.text_of(0));
    assert!(live.showing("1,864.00 THB"), "{}", live.tree.text_of(0));
    assert!(live.showing("Linked physical records"));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let seen_at = live.seen.len();
    live.click_row("FA-902 · Drill financial");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(
        live.showing("This record is unavailable in your current work scope."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(live.showing("FA-901 · Pump financial"));
    assert!(live.showing("FA-902 · Drill financial"));
    assert!(!live.showing("60 months"), "{}", live.tree.text_of(0));
    assert!(!live.showing("1,864.00 THB"), "{}", live.tree.text_of(0));
    assert!(!live.showing("100.00 THB"), "{}", live.tree.text_of(0));
    assert!(!live.showing("2026-01-15"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Disposals"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Depreciation history"));
    assert!(!live.showing("Linked physical records"));
    assert!(!live.seen_since(seen_at, "60 months"));
    assert!(!live.seen_since(seen_at, "1,864.00 THB"));
}

#[test]
fn asset_record_forbidden_switch_after_success_clears_detail_and_recovers_without_wrong_record_action(
) {
    let initial_place = Arc::new(AtomicUsize::new(0));
    let mut signed_in = Fake::sample();
    signed_in.stamp = "co1|u-1".to_owned();
    signed_in.asset_detail = Some(marked_detail("AST-NEW", "NewScopePump"));
    signed_in.place_calls = initial_place.clone();
    let mut live = Live::start_record_switch(signed_in);
    assert!(live.showing("AST-NEW"), "{}", live.tree.text_of(0));
    assert!(live.showing("NewScopePump"), "{}", live.tree.text_of(0));
    assert_eq!(live.tree.buttons("Record assignment").len(), 1);
    let seen_at = live.seen.len();
    let denied_detail = Arc::new(AtomicUsize::new(0));
    let denied_place = Arc::new(AtomicUsize::new(0));
    let mut denied = Fake::failing(AssetsError::Forbidden);
    denied.stamp = "co1|u-denied".to_owned();
    denied.asset_detail = Some(marked_detail("AST-DENIED", "DeniedPump"));
    denied.detail_calls = denied_detail.clone();
    denied.place_calls = denied_place.clone();
    live.switch_to(denied);
    assert!(
        live.showing("This record is unavailable in your current work scope."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(denied_detail.load(Ordering::SeqCst) >= 1);
    for needle in [
        "AST-NEW",
        "NewScopePump",
        "AST-DENIED",
        "DeniedPump",
        "Bangkok bay 1",
        "End of life",
        "FA-1",
        "Custody and assignment",
    ] {
        assert!(!live.showing(needle), "{needle}: {}", live.tree.text_of(0));
        assert!(!live.seen_since(seen_at, needle), "{needle}");
    }
    assert!(live.tree.buttons("Record assignment").is_empty());
    assert!(live.tree.buttons("Send retirement request").is_empty());
    assert_eq!(initial_place.load(Ordering::SeqCst), 0);
    assert_eq!(denied_place.load(Ordering::SeqCst), 0);
    let recovered_place = Arc::new(AtomicUsize::new(0));
    let mut recovered = Fake::sample();
    recovered.stamp = "co1|u-1".to_owned();
    recovered.asset_detail = Some(marked_detail("AST-RECOVERED", "RecoveredPump"));
    recovered.place_calls = recovered_place.clone();
    live.switch_to(recovered);
    assert!(live.showing("AST-RECOVERED"), "{}", live.tree.text_of(0));
    assert!(live.showing("RecoveredPump"), "{}", live.tree.text_of(0));
    assert!(!live.showing("AST-NEW"), "{}", live.tree.text_of(0));
    assert!(!live.showing("AST-DENIED"), "{}", live.tree.text_of(0));
    assert_eq!(live.tree.buttons("Record assignment").len(), 1);
    live.fill();
    live.click_button("Record assignment");
    assert_eq!(recovered_place.load(Ordering::SeqCst), 1);
    assert_eq!(initial_place.load(Ordering::SeqCst), 0);
    assert_eq!(denied_place.load(Ordering::SeqCst), 0);
}

#[test]
fn register_row_opens_custody_without_typing_an_id() {
    let mut live = Live::start_list(asset_list_root, Fake::sample());
    assert!(!live.showing("Custody and assignment"));
    live.click_row("AST-1 · Pump");
    assert!(live.showing("Asset ast1"));
    assert!(live.showing("Custody and assignment"));
    assert!(live.showing("Nok"));
}

#[test]
fn work_row_opens_history_without_typing_an_id() {
    let mut live = Live::start_list(work_list_root, Fake::sample());
    assert!(!live.showing("Opened from register"));
    live.click_row("Fix pump");
    assert!(live.showing("Opened from register"));
    assert!(live.showing("in_progress"));
}
