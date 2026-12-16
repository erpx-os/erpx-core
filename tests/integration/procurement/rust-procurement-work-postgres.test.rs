//! Native Procurement work-queue reads on migrated PostgreSQL.
//! These tests prove the owner work-row plans, Company and
//! branch/department scope, the presentation derivations, the
//! transaction/serializable guards and read-only behavior; they do
//! not prove purchase admission, Work Projection merging or a
//! browser journey.
//!
//! Registration note for the lead: this file needs a `[[test]]`
//! entry in `modules/procurement/server/Cargo.toml` (outside this
//! slice's claimed `src/**` scope).
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, RecordId, TimestampMillis};
use erpx_procurement_server::public::procurement_work::{
    PgProcurementWork, ProcurementPurchasingAccess, ProcurementWorkActor, rfq_work, rfq_work_items,
    supplier_promise_work, supplier_promise_work_items,
};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

fn actor(company: &str, branch: &str) -> ProcurementWorkActor {
    ProcurementWorkActor {
        user_id: "manager".into(),
        company_id: CompanyId::new(company).unwrap(),
        branch_id: Some(RecordId::new(branch).unwrap()),
        department_id: None,
        permissions: vec![
            "commerce.read".into(),
            "commerce.purchase".into(),
            "commerce.approve".into(),
        ],
        modules: vec!["procurement".into()],
        same_person_ids: Vec::new(),
        expires_at: NOW.get() + 60_000,
    }
}

async fn setup(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
         ('company','company','company','Company',NULL,'company','company','active',1),\
         ('branch','branch','branch','Branch','company','company','branch','active',1),\
         ('foreign','company','foreign','Foreign company',NULL,'foreign','foreign','active',1),\
         ('branch-foreign','branch','branch-foreign','Foreign branch','foreign','foreign','branch-foreign','active',1);\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
         ('supplier','company','supplier','SUP-1','Bounded supplier','THB',10,10),\
         ('supplier-foreign','foreign','supplier','SUP-F','Foreign supplier','THB',10,10);\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES \
         ('warehouse','company','branch','WH-1','Main warehouse'),\
         ('warehouse-foreign','foreign','branch-foreign','WH-F','Foreign warehouse');\
         INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps) VALUES \
         ('product-a','company','SKU-A','Bounded part','each',100,700),\
         ('product-foreign','foreign','SKU-F','Foreign part','each',100,700);\
         INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,state,subtotal_minor,tax_minor,created_by,created_at,updated_at) VALUES \
         ('order-owned','company','branch',NULL,'purchase','PO-OWNED','supplier','warehouse','THB','2026-10-20','2026-11-10','confirmed',10000,700,'owner',10,10),\
         ('order-foreign','foreign','branch-foreign',NULL,'purchase','PO-FOREIGN','supplier-foreign','warehouse-foreign','THB','2026-10-20','2026-11-10','confirmed',10000,700,'owner',10,10);\
         INSERT INTO commerce_order_lines(id,order_id,product_id,description,quantity_milli,fulfilled_milli,price_minor,tax_bps,subtotal_minor,tax_minor,ordinal) VALUES \
         ('order-line-a','order-owned','product-a','Bounded part',10000,4000,100,700,10000,700,0),\
         ('order-line-f','order-foreign','product-foreign','Foreign part',8000,0,100,700,8000,560,0);\
         INSERT INTO procurement_delivery_promises(id,order_id,company_id,order_version,supplier_id,currency,required_date,kind,confirmation_date,supplier_reference,evidence,recorded_by,created_at) VALUES \
         ('promise-owned-1','order-owned','company',1,'supplier','THB','2026-11-10','confirmed','2026-11-01','SUP-REF-1','Current supplier confirmation','owner',10);\
         INSERT INTO procurement_delivery_promise_lines(id,promise_id,order_line_id,ordinal,quantity_milli,fulfilled_snapshot_milli,promised_date) VALUES \
         ('promise-line-a1','promise-owned-1','order-line-a',0,4000,4000,'2026-11-08');\
         INSERT INTO procurement_rfqs(id,company_id,branch_id,department_id,warehouse_id,currency,title,demand_evidence,needed_date,status,created_by,version,created_at,updated_at) VALUES \
         ('rfq-owned','company','branch',NULL,'warehouse','THB','Steel brackets','Production needs brackets','2026-11-12','collecting','head',1,10,10),\
         ('rfq-review','company','branch',NULL,'warehouse','THB','Packaging film','Packaging line needs film','2026-11-15','review','head',2,10,20),\
         ('rfq-foreign','foreign','branch-foreign',NULL,'warehouse-foreign','THB','Foreign demand','Foreign demand evidence','2026-11-12','collecting','head',1,10,10);\
         UPDATE procurement_rfqs SET submitted_by='owner' WHERE id='rfq-review';\
         INSERT INTO procurement_rfq_offers(id,rfq_id,supplier_id,rfq_version,reference,evidence,arrival_date,valid_until,currency,subtotal_minor,tax_minor,recorded_by,created_at) VALUES \
         ('offer-1','rfq-review','supplier',1,'Q-1','Quoted after market check','2026-11-20','2026-12-01','THB',10000,700,'buyer',15);\
         UPDATE procurement_rfqs SET selected_offer_id='offer-1' WHERE id='rfq-review';",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn owner_reads_return_scoped_rfq_and_promise_work_rows() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let owner = actor("company", "branch");
        PgUnitOfWork::new(pool.clone())
            .run::<(), BusinessError, _>(TransactionOptions::default(), move |connection| {
                let current = owner.clone();
                Box::pin(async move {
                    let mut reader = PgProcurementWork::new(connection);

                    let rfqs = rfq_work(&mut reader, &current, NOW).await?;
                    assert_eq!(
                        rfqs.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
                        ["rfq-owned", "rfq-review"]
                    );
                    let collecting = rfqs[0].presentation(&current);
                    assert_eq!(collecting.item_type, "procurement_rfq");
                    assert_eq!(collecting.title, "Supplier quotations · Steel brackets");
                    assert_eq!(collecting.detail, "Production needs brackets");
                    assert_eq!(collecting.href, "/procurement-rfqs/rfq-owned");
                    assert_eq!(collecting.status, "collecting");
                    assert_eq!(collecting.due_at, 1_794_441_600_000);
                    assert!(collecting.can_act);
                    assert_eq!(collecting.action_kind, "work");
                    assert_eq!(collecting.queue, "todo");
                    assert_eq!(collecting.relationship, "assigned");
                    assert_eq!(collecting.responsible_queue, "Purchasing team");
                    assert_eq!(
                        collecting.next_action,
                        "Collect quotations and propose an award"
                    );
                    // No assignments are seeded, so the plan's
                    // eligible-recipient witness is deterministically 0.
                    assert_eq!(
                        collecting.blocker.as_deref(),
                        Some(
                            "No eligible recipient; Company administrator must repair purchasing role coverage"
                        )
                    );

                    let review = rfqs[1].presentation(&current);
                    assert_eq!(review.status, "review");
                    assert!(review.can_act);
                    assert_eq!(review.action_kind, "approval");
                    assert_eq!(
                        review.responsible_queue,
                        "Independent purchasing manager"
                    );
                    assert_eq!(
                        review.next_action,
                        "Independently review supplier comparison and award"
                    );

                    let promises = supplier_promise_work(&mut reader, &current, NOW).await?;
                    assert_eq!(promises.len(), 1);
                    assert_eq!(promises[0].outstanding_milli, 6_000);
                    assert_eq!(promises[0].promised_milli, 4_000);
                    assert_eq!(promises[0].candidates, 0);
                    let shown = promises[0].presentation(&current);
                    assert_eq!(shown.item_type, "supplier_promise");
                    assert_eq!(shown.title, "Supplier follow-up · PO-OWNED");
                    assert_eq!(
                        shown.detail,
                        "6 outstanding · 2 not confirmed by supplier"
                    );
                    assert_eq!(shown.status, "awaiting_supplier_confirmation");
                    assert_eq!(shown.href, "/commerce/orders/order-owned#supplier-promises");
                    // Due 2026-11-10 does not precede the 2026-11-08
                    // follow-up date, so the follow-up date wins.
                    assert_eq!(shown.due_at, 1_794_096_000_000);
                    assert!(shown.can_act);
                    assert_eq!(
                        shown.next_action,
                        "Obtain supplier confirmation for remaining quantities"
                    );
                    assert_eq!(
                        shown.blocker.as_deref(),
                        Some(
                            "No eligible purchasing operator; Company administrator must repair role coverage"
                        )
                    );
                    Ok(())
                })
            })
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn company_and_branch_scope_and_denied_actors_never_leak() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let owner = actor("company", "branch");
        let foreign = actor("foreign", "branch-foreign");
        let wrong_branch = actor("company", "branch-foreign");
        let denied = ProcurementWorkActor {
            permissions: Vec::new(),
            ..owner.clone()
        };
        let no_module = ProcurementWorkActor {
            modules: vec!["finance".into()],
            ..owner.clone()
        };
        PgUnitOfWork::new(pool.clone())
            .run::<(), BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (owner, foreign, wrong_branch, denied, no_module) = (
                    owner.clone(),
                    foreign.clone(),
                    wrong_branch.clone(),
                    denied.clone(),
                    no_module.clone(),
                );
                Box::pin(async move {
                    let mut reader = PgProcurementWork::new(connection);

                    let foreign_rfqs = rfq_work(&mut reader, &foreign, NOW).await?;
                    assert_eq!(
                        foreign_rfqs
                            .iter()
                            .map(|row| row.id.as_str())
                            .collect::<Vec<_>>(),
                        ["rfq-foreign"]
                    );
                    let foreign_promises =
                        supplier_promise_work(&mut reader, &foreign, NOW).await?;
                    assert_eq!(foreign_promises.len(), 1);
                    assert_eq!(foreign_promises[0].id, "order-foreign");
                    assert_eq!(
                        foreign_promises[0].detail(),
                        "8 outstanding · 8 not confirmed by supplier"
                    );

                    // A foreign branch in the owned company sees nothing.
                    assert!(rfq_work(&mut reader, &wrong_branch, NOW).await?.is_empty());
                    assert!(
                        supplier_promise_work(&mut reader, &wrong_branch, NOW)
                            .await?
                            .is_empty()
                    );
                    // Missing commerce.read and a missing module both
                    // arrive as empty queues, never errors or leaks.
                    for denied_actor in [&denied, &no_module] {
                        assert!(rfq_work(&mut reader, denied_actor, NOW).await?.is_empty());
                        assert!(
                            supplier_promise_work(&mut reader, denied_actor, NOW)
                                .await?
                                .is_empty()
                        );
                    }
                    let _ = owner;
                    Ok(())
                })
            })
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn transaction_guards_require_serializable_and_reads_do_not_mutate() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let owner = actor("company", "branch");

        let mut outside = pool.raw().acquire().await.unwrap();
        let error = PgProcurementWork::new(&mut outside)
            .rfq_rows(&owner)
            .await
            .unwrap_err();
        assert!(matches!(
            error,
            PgTransactionError::Persistence(ref value)
                if value.code == "PROCUREMENT_WORK_TRANSACTION_REQUIRED"
        ));
        drop(outside);

        let mut default_isolation = pool.raw().begin().await.unwrap();
        let error = PgProcurementWork::new(&mut default_isolation)
            .promise_rows(&owner)
            .await
            .unwrap_err();
        assert!(matches!(
            error,
            PgTransactionError::Persistence(ref value)
                if value.code == "PROCUREMENT_WORK_SERIALIZABLE_REQUIRED"
        ));
        default_isolation.rollback().await.unwrap();

        let before_rfqs: i64 = sqlx::query_scalar("SELECT count(*) FROM procurement_rfqs")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        let before_promises: i64 =
            sqlx::query_scalar("SELECT count(*) FROM procurement_delivery_promises")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        PgUnitOfWork::new(pool.clone())
            .run::<(), BusinessError, _>(TransactionOptions::default(), move |connection| {
                let current = owner.clone();
                Box::pin(async move {
                    let mut reader = PgProcurementWork::new(connection);
                    assert_eq!(rfq_work(&mut reader, &current, NOW).await?.len(), 2);
                    assert_eq!(
                        supplier_promise_work(&mut reader, &current, NOW)
                            .await?
                            .len(),
                        1
                    );
                    Ok(())
                })
            })
            .await
            .unwrap();
        let after_rfqs: i64 = sqlx::query_scalar("SELECT count(*) FROM procurement_rfqs")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        let after_promises: i64 =
            sqlx::query_scalar("SELECT count(*) FROM procurement_delivery_promises")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(before_rfqs, after_rfqs);
        assert_eq!(before_promises, after_promises);
    })
    .await;
}

#[tokio::test]
async fn rfq_work_department_approved_independence_and_consolidated_items() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
             ('dept','department','dept','Dept','branch','company','branch','active',1);\
             INSERT INTO procurement_rfqs(id,company_id,branch_id,department_id,warehouse_id,currency,title,demand_evidence,needed_date,status,created_by,version,created_at,updated_at) VALUES \
             ('rfq-dept','company','branch','dept','warehouse','THB','Dept fasteners','Dept needs fasteners','2026-11-13','collecting','head',1,10,10),\
             ('rfq-approved','company','branch',NULL,'warehouse','THB','Approved film','Approved demand evidence','2026-11-14','approved','head',1,10,10),\
             ('rfq-ordered','company','branch',NULL,'warehouse','THB','Ordered film','Ordered demand evidence','2026-11-16','ordered','head',1,10,10),\
             ('rfq-cancelled','company','branch',NULL,'warehouse','THB','Cancelled film','Cancelled demand evidence','2026-11-17','cancelled','head',1,10,10);",
        )
        .execute(pool.raw())
        .await
        .unwrap();

        let owner = actor("company", "branch");
        let mut dept_actor = actor("company", "branch");
        dept_actor.department_id = Some(RecordId::new("dept").unwrap());
        let mut submitter = actor("company", "branch");
        submitter.user_id = "owner".into();
        PgUnitOfWork::new(pool.clone())
            .run::<(), BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (owner, dept_actor, submitter) = (owner.clone(), dept_actor.clone(), submitter.clone());
                Box::pin(async move {
                    let mut reader = PgProcurementWork::new(connection);

                    // Branch actor (no department): every open status in
                    // needed_date order; ordered/cancelled stay out.
                    let rfqs = rfq_work(&mut reader, &owner, NOW).await?;
                    assert_eq!(
                        rfqs.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
                        ["rfq-owned", "rfq-dept", "rfq-approved", "rfq-review"]
                    );
                    let approved = rfqs[2].presentation(&owner);
                    assert_eq!(approved.status, "approved");
                    assert_eq!(approved.action_kind, "work");
                    assert!(approved.can_act);
                    assert_eq!(approved.responsible_queue, "Purchasing team");
                    assert_eq!(
                        approved.next_action,
                        "Create purchase order from approved offer"
                    );

                    // Department scope narrows to the dept row only.
                    let dept_rows = rfq_work(&mut reader, &dept_actor, NOW).await?;
                    assert_eq!(
                        dept_rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
                        ["rfq-dept"]
                    );

                    // Review independence over DB rows: the submitter
                    // (submitted_by='owner' on rfq-review) cannot act.
                    let review = rfqs[3].presentation(&submitter);
                    assert!(!review.can_act);
                    assert_eq!(review.action_kind, "work");
                    assert_eq!(review.queue, "waiting");

                    // Consolidated mapper over the same DB rows: base
                    // facts, then the retained new-work drain (which
                    // never rewrites actionKind/relationship), then
                    // the history gate.
                    let items = rfq_work_items(&rfqs, &owner, None);
                    assert_eq!(items.len(), 4);
                    assert!(items.iter().all(|item| item.item_type == "procurement_rfq"));
                    let review_item = items.iter().find(|item| item.id == "rfq-review").unwrap();
                    assert!(review_item.can_act);
                    assert_eq!(review_item.action_kind, "approval");
                    let draining = ProcurementPurchasingAccess {
                        new_work: false,
                        settle_existing: true,
                        history: true,
                    };
                    let drained = rfq_work_items(&rfqs, &owner, Some(&draining));
                    assert!(drained.iter().all(|item| !item.can_act && item.queue == "waiting"));
                    let drained_review =
                        drained.iter().find(|item| item.id == "rfq-review").unwrap();
                    assert_eq!(drained_review.action_kind, "approval");
                    assert_eq!(drained_review.relationship, "assigned");
                    let historyless = ProcurementPurchasingAccess {
                        history: false,
                        ..draining
                    };
                    assert!(rfq_work_items(&rfqs, &owner, Some(&historyless)).is_empty());
                    Ok(())
                })
            })
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn supplier_promise_work_department_status_and_consolidated_items() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
             ('dept','department','dept','Dept','branch','company','branch','active',1);\
             INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,state,subtotal_minor,tax_minor,created_by,created_at,updated_at) VALUES \
             ('order-dept','company','branch','dept','purchase','PO-DEPT','supplier','warehouse','THB','2026-11-01','2026-11-12','confirmed',5000,350,'owner',10,10);\
             INSERT INTO commerce_order_lines(id,order_id,product_id,description,quantity_milli,fulfilled_milli,price_minor,tax_bps,subtotal_minor,tax_minor,ordinal) VALUES \
             ('dept-line','order-dept','product-a','Dept part',5000,1000,100,700,4000,280,0);\
             INSERT INTO procurement_delivery_promises(id,order_id,company_id,order_version,supplier_id,currency,required_date,kind,confirmation_date,supplier_reference,evidence,recorded_by,created_at) VALUES \
             ('promise-dept-1','order-dept','company',1,'supplier','THB','2026-11-12','confirmed','2026-11-01','SUP-REF-D','Dept confirmation','owner',10);\
             INSERT INTO procurement_delivery_promise_lines(id,promise_id,order_line_id,ordinal,quantity_milli,fulfilled_snapshot_milli,promised_date) VALUES \
             ('promise-line-d1','promise-dept-1','dept-line',0,4000,4000,'2026-11-09');",
        )
        .execute(pool.raw())
        .await
        .unwrap();

        let owner = actor("company", "branch");
        let mut dept_actor = actor("company", "branch");
        dept_actor.department_id = Some(RecordId::new("dept").unwrap());
        PgUnitOfWork::new(pool.clone())
            .run::<(), BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (owner, dept_actor) = (owner.clone(), dept_actor.clone());
                Box::pin(async move {
                    let mut reader = PgProcurementWork::new(connection);

                    // Branch actor (no department): seeded + dept rows
                    // in due-date order.
                    let rows = supplier_promise_work(&mut reader, &owner, NOW).await?;
                    assert_eq!(
                        rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
                        ["order-owned", "order-dept"]
                    );

                    // Department scope narrows to the dept order only,
                    // whose promise fully covers the outstanding qty.
                    let dept_rows = supplier_promise_work(&mut reader, &dept_actor, NOW).await?;
                    assert_eq!(dept_rows.len(), 1);
                    let dept = dept_rows[0].presentation(&dept_actor);
                    assert_eq!(dept.status, "awaiting_receipt");
                    assert_eq!(dept.detail, "4 outstanding · 0 not confirmed by supplier");
                    assert_eq!(
                        dept.next_action,
                        "Follow up promised delivery and actual receipts"
                    );
                    assert_eq!(
                        dept.blocker.as_deref(),
                        Some(
                            "No eligible purchasing operator; Company administrator must repair role coverage"
                        )
                    );

                    // Consolidated mapper over the branch rows: base
                    // facts, settle drain (relationship preserved),
                    // then the history gate.
                    let items = supplier_promise_work_items(&rows, &owner, None);
                    assert_eq!(items.len(), 2);
                    assert!(items.iter().all(|item| item.item_type == "supplier_promise"));
                    assert!(items.iter().all(|item| item.can_act && item.queue == "todo"));
                    let draining = ProcurementPurchasingAccess {
                        new_work: false,
                        settle_existing: false,
                        history: true,
                    };
                    let drained = supplier_promise_work_items(&rows, &owner, Some(&draining));
                    assert!(drained.iter().all(|item| !item.can_act && item.queue == "waiting"));
                    assert!(drained.iter().all(|item| item.relationship == "assigned"));
                    let historyless = ProcurementPurchasingAccess {
                        history: false,
                        ..draining
                    };
                    assert!(supplier_promise_work_items(&rows, &owner, Some(&historyless)).is_empty());
                    Ok(())
                })
            })
            .await
            .unwrap();
    })
    .await;
}
