use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_assets_product_ui::port::{
    AccountOption, Asset, AssetDetailView, AssetEvent, AssetWorkspaceView, AssetsError, AssetsPort,
    ChartOption, Consumption, DimensionOption, DimensionValueOption, FinanceOption, FinancialAsset,
    FinancialDepreciation, FinancialDetail, FinancialDetailView, FinancialDisposal, FinancialEvent,
    FinancialLink, FinancialPage, FinancialPrerequisites, Fut, LinkedFinance, MaintenanceReference,
    NodeOption, Occurrence, PeriodOption, PersonOption, Plan, PlanDetailView, PlanEvent, PlanPage,
    RateOption, SpareLotOption, SpareStockOption, Work, WorkAssetOption, WorkDetail,
    WorkDetailView, WorkEvent, WorkPage, WorkWorkspaceView,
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
            version: 3,
            owner_eligible: true,
            can_review: true,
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
        disposals: vec![FinancialDisposal {
            id: "d1".to_owned(),
            asset_id: "fa1".to_owned(),
            status: "prepared".to_owned(),
            version: 1,
            asset_version: 3,
            entry_date: "2026-02-01".to_owned(),
            proceeds_minor: 5_000,
            journal_id: None,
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

#[derive(Clone)]
struct Fake {
    assets: Vec<Asset>,
    work: Vec<Work>,
    plans: Vec<Plan>,
    fail: Option<AssetsError>,
    asset_detail: Option<AssetDetailView>,
    work_detail: Option<WorkDetailView>,
    plan_detail: Option<PlanDetailView>,
    financial_detail: Option<FinancialDetailView>,
    workspace: Option<AssetWorkspaceView>,
    work_workspace: Option<WorkWorkspaceView>,
    financial_page: Option<FinancialPage>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            assets: sample_assets(),
            work: sample_work(),
            plans: vec![sample_plan()],
            fail: None,
            asset_detail: Some(sample_asset_detail()),
            work_detail: Some(sample_work_detail()),
            plan_detail: Some(sample_plan_detail()),
            financial_detail: Some(sample_financial_detail()),
            workspace: Some(sample_workspace()),
            work_workspace: Some(sample_work_workspace()),
            financial_page: Some(sample_financial_page()),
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
    fn list_assets<'a>(&'a self) -> Fut<'a, erpx_assets_product_ui::port::AssetPage> {
        let page = erpx_assets_product_ui::port::AssetPage {
            items: self.assets.clone(),
        };
        let fail = self.fail.clone();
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

    fn get_workspace<'a>(&'a self) -> Fut<'a, AssetWorkspaceView> {
        let found = self.workspace.clone();
        let fail = self.fail.clone();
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
        let page = WorkPage {
            items: self.work.clone(),
        };
        let fail = self.fail.clone();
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
        let found = self
            .financial_detail
            .as_ref()
            .filter(|view| view.detail.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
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
fn asset_record_missing_shows_not_found() {
    let rendered = render(asset_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Asset not found");
    assert_has(&rendered, "It may belong to another workspace");
    assert_lacks(&rendered, "machinery");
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
    assert_has(&rendered, "AST-1 · Pump · high · open");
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
    assert_has(&rendered, "History");
    assert_has(&rendered, "Opened from register");
    assert_has(&rendered, "Spare parts issued");
    assert_has(&rendered, "Bearing");
    assert_has(&rendered, "posted");
    assert_lacks(&rendered, "No history yet.");
}

#[test]
fn work_record_missing_shows_not_found() {
    let rendered = render(work_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Work not found");
    assert_lacks(&rendered, "Spare parts issued");
    assert_lacks(&rendered, "Fix pump");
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
    assert_has(&rendered, "Preventive plan not found");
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
    assert_has(&rendered, "Physical register");
    assert_has(&rendered, "AST-1 · Pump");
    assert_has(&rendered, "History");
    assert_has(&rendered, "created");
}

#[test]
fn financial_record_missing_shows_not_found() {
    let rendered = render(financial_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Financial asset not found");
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
