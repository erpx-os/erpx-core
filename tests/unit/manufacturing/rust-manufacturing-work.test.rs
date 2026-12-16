//! Native Manufacturing work-queue port tests (public surface).
//!
//! Registration note for the lead: this file (and its PostgreSQL
//! sibling) need `[[test]]` entries in
//! `modules/manufacturing/server/Cargo.toml` — e.g.
//! `name = "manufacturing_work"`,
//! `path = "../../../tests/unit/manufacturing/rust-manufacturing-work.test.rs"`,
//! and `name = "manufacturing_work_postgres"` for the integration
//! file. The manifest is outside this slice's claimed scope.
use erpx_manufacturing_server::public::bom::BomActor;
use erpx_manufacturing_server::public::manufacturing_work::{
    ManufacturingOrderPurchase, ManufacturingWorkFuture, ManufacturingWorkPurchases,
    ManufacturingWorkRead, ManufacturingWorkRow, WORK_QUEUE, WORK_RELATIONSHIP, WORK_TYPE,
    filter_purchase_visible, manufacturing_work, manufacturing_work_items, purchase_visible,
};
use erpx_manufacturing_server::public::native_command::{PLAN_OPEN_ORDERS, RD_OPEN_ORDERS};
use erpx_manufacturing_server::public::{ReadScope, bind};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

fn actor(branch: Option<&str>) -> BomActor {
    BomActor {
        user_id: "operator".into(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: branch.map(|value| RecordId::new(value).unwrap()),
        department_id: None,
        permissions: vec!["records.read".into()],
        modules: vec!["manufacturing".into()],
        expires_at: NOW.get() + 60_000,
    }
}

fn row(status: &str) -> ManufacturingWorkRow {
    ManufacturingWorkRow {
        id: "order-1".into(),
        specification_name: "Bounded assembly".into(),
        planned_quantity_milli: 1_500,
        status: status.into(),
        updated_at: 100,
    }
}

struct Fake {
    result: Result<Vec<ManufacturingWorkRow>, BusinessError>,
    calls: Arc<AtomicUsize>,
}

impl ManufacturingWorkRead for Fake {
    fn work_rows<'a>(
        &'a mut self,
        _: &'a BomActor,
    ) -> ManufacturingWorkFuture<'a, Vec<ManufacturingWorkRow>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let result = std::mem::replace(&mut self.result, Ok(Vec::new()));
        Box::pin(async move { result })
    }
}

fn fake(result: Result<Vec<ManufacturingWorkRow>, BusinessError>) -> (Fake, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    (
        Fake {
            result,
            calls: calls.clone(),
        },
        calls,
    )
}

#[tokio::test]
async fn authorized_actor_reads_rows_once_with_branch_scope() {
    let (mut repository, calls) = fake(Ok(vec![row("planned")]));
    let rows = manufacturing_work(&mut repository, &actor(Some("branch-1")), NOW)
        .await
        .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(rows.len(), 1);
    let shown = rows[0].presentation();
    assert_eq!(shown.title, "Production · Bounded assembly");
    assert_eq!(shown.detail, "1.5 planned");
    assert_eq!(shown.next_action, "Reserve materials");
    assert_eq!(shown.href, "/manufacturing/order-1");
    assert_eq!(shown.due_at, None);
    assert_eq!(shown.blocker, None);
    assert_eq!(WORK_TYPE, "manufacturing_order");
    assert_eq!(WORK_QUEUE, "todo");
    assert_eq!(WORK_RELATIONSHIP, "team");
}

#[tokio::test]
async fn denied_actors_and_empty_source_return_empty_without_error() {
    let (mut repository, calls) = fake(Ok(vec![row("planned")]));
    let mut no_permission = actor(None);
    no_permission.permissions.clear();
    assert!(
        manufacturing_work(&mut repository, &no_permission, NOW)
            .await
            .unwrap()
            .is_empty()
    );
    let mut no_module = actor(None);
    no_module.modules = vec!["planning".into()];
    assert!(
        manufacturing_work(&mut repository, &no_module, NOW)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    let (mut repository, _) = fake(Ok(Vec::new()));
    assert!(
        manufacturing_work(&mut repository, &actor(None), NOW)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn stale_context_and_unavailable_source_propagate() {
    let (mut repository, _) = fake(Ok(vec![row("planned")]));
    let mut expired = actor(None);
    expired.expires_at = NOW.get();
    let error = manufacturing_work(&mut repository, &expired, NOW)
        .await
        .unwrap_err();
    assert_eq!(error.kind, FailureKind::Conflict);
    assert_eq!(error.code, "WORK_CONTEXT_CHANGED");

    let (mut repository, _) = fake(Err(BusinessError::new(
        FailureKind::Unavailable,
        "MANUFACTURING_WORK_SOURCE_INVALID",
        "The Manufacturing work source is not available.",
    )));
    assert_eq!(
        manufacturing_work(&mut repository, &actor(None), NOW)
            .await
            .unwrap_err()
            .code,
        "MANUFACTURING_WORK_SOURCE_INVALID"
    );
}

#[test]
fn purchase_helpers_match_the_retained_overlay_stages() {
    let planned = row("planned");
    let qc = row("awaiting_qc");
    let draining = ManufacturingOrderPurchase {
        new_work: false,
        settle_existing: true,
        history: true,
    };
    // Workspace stage: no history collapses the source.
    let no_history = ManufacturingOrderPurchase {
        history: false,
        ..draining
    };
    assert!(!purchase_visible(Some(&no_history)));
    assert_eq!(
        filter_purchase_visible(vec![planned.clone()], Some(&no_history)),
        Vec::new()
    );
    // Record stage: planned work needs new-work, later phases settle.
    assert!(!planned.purchase_can_act(Some(&draining)));
    assert!(qc.purchase_can_act(Some(&draining)));
    assert!(planned.purchase_can_act(None));
    assert!(qc.purchase_can_act(None));
}

#[test]
fn consolidated_items_apply_both_purchase_stages() {
    let mut planned = row("planned");
    planned.id = "order-planned".into();
    let mut running = row("in_progress");
    running.id = "order-running".into();
    let mut qc_failed = row("qc_failed");
    qc_failed.id = "order-qcfail".into();
    let rows = vec![planned, running, qc_failed];

    // Enforcement disabled: every row untouched, queue always todo.
    let items = manufacturing_work_items(&rows, None);
    assert_eq!(items.len(), 3);
    assert!(
        items
            .iter()
            .all(|item| item.can_act && item.queue == "todo")
    );
    assert_eq!(items[2].next_action, "Report output");
    assert_eq!(items[0].kind, WORK_TYPE);
    assert_eq!(items[0].relationships, ["team"]);
    assert_eq!(items[0].blocker, None);

    let draining = ManufacturingOrderPurchase {
        new_work: false,
        settle_existing: true,
        history: true,
    };
    // Workspace history gone: the whole source collapses.
    let workspace_gone = ManufacturingWorkPurchases {
        workspace: ManufacturingOrderPurchase {
            history: false,
            ..draining
        },
        records: Default::default(),
    };
    assert!(manufacturing_work_items(&rows, Some(&workspace_gone)).is_empty());

    // Only order-running carries a per-record purchase: the missing
    // records drop out, and the surviving row settles existing work.
    let snapshot = ManufacturingWorkPurchases {
        workspace: draining,
        records: [("order-running".to_owned(), draining)]
            .into_iter()
            .collect(),
    };
    let items = manufacturing_work_items(&rows, Some(&snapshot));
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, "order-running");
    assert!(items[0].can_act);
    assert_eq!(items[0].queue, "todo");

    // A history-less per-record purchase drops its row as well.
    let record_gone = ManufacturingWorkPurchases {
        records: [(
            "order-running".to_owned(),
            ManufacturingOrderPurchase {
                history: false,
                ..draining
            },
        )]
        .into_iter()
        .collect(),
        ..snapshot
    };
    assert!(manufacturing_work_items(&rows, Some(&record_gone)).is_empty());
}

#[test]
fn open_orders_plan_is_reused_verbatim_with_company_and_branch_binds() {
    assert_eq!(PLAN_OPEN_ORDERS.kind, RD_OPEN_ORDERS);
    let scoped = bind(
        RD_OPEN_ORDERS,
        &ReadScope {
            company_id: Some("company"),
            branch_id: Some("branch-1"),
            ..ReadScope::default()
        },
    )
    .unwrap();
    assert_eq!(scoped.sql, PLAN_OPEN_ORDERS.sql);
    assert_eq!(
        scoped.binds,
        vec![
            Some("company".to_owned()),
            Some("branch-1".to_owned()),
            Some("branch-1".to_owned())
        ]
    );
    let unscoped = bind(
        RD_OPEN_ORDERS,
        &ReadScope {
            company_id: Some("company"),
            ..ReadScope::default()
        },
    )
    .unwrap();
    assert_eq!(unscoped.binds[1..], [None, None]);
}
