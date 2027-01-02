//! Leased-PostgreSQL actor-scope legs (L1-L7) for flow-record reads:
//! cross-company / cross-branch / cross-assignment no-leak, stale
//! authority revalidation, transfer/stock_count independence and
//! assign-path scope, with REAL owner guard bindings. There is no
//! Rust read cache to poison: every call below re-reads PostgreSQL
//! and revalidates under its own actor (Lead decision: direct-read
//! proof in lieu of cache parity).
//!
//! Phase-2 leased run (see receipt): `ERPX_TEST_ADMIN_URL` plus
//! `ERPX_COMMERCE_PACKAGE_ENFORCEMENT=shadow ERPX_ENVIRONMENT=local`.
//! Shadow is the mode in which the owner guards revalidate the
//! current assignment and read the scoped source row while the
//! catalogue facts admit every purpose (documented shadow
//! semantics of both owner purchase ports); the facts ports below
//! implement exactly that shadow branch and fail closed outside
//! it. Every denial is produced by owner SQL or the workflow
//! company-scoped read — no scripted guard verdicts.
//!
//! Guard wiring mirrors `platform/composition/src/work_probe.rs`:
//! inventory delegates to `require_count_flow_read` /
//! `require_transfer_flow_read` with `PgMarkedCountAuthorityPort`,
//! order delegates to `require_order_flow_read` with
//! `PgCommerceOrderFlowFacts::order_facts`, projected 1:1 onto the
//! workflow guard/facts ports.

#[path = "../../../../tests/support/rust-postgres.rs"]
mod fixture;

use erpx_commerce_server::public::order_flow::{
    CommerceEnforcementMode, CommerceFlowActor, CommerceHistoryDenial, CommercePurchaseAccessPort,
    CommercePurchasedAccess, PgCommerceOrderFlowFacts, require_order_flow_read,
};
use erpx_inventory_server::public::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryFlowActor, InventoryPurchaseAccessPort,
    InventoryPurchasedAccess, require_count_flow_read, require_transfer_flow_read,
};
use erpx_inventory_server::public::marked_count_authority::{
    MarkedCountAuthorityPort as InventoryMarkedAuthorityPort,
    MarkedCountKind as InventoryMarkedKind, PgMarkedCountAuthorityPort,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PgWorkFuture,
    TransactionOptions, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use erpx_workflow_server::public::flow_assign::{
    FlowAssignPorts, FlowAssignScope, FlowAssignViewPort, assign_flow_primary,
};
use erpx_workflow_server::public::flow_http::AssignFlowInput;
use erpx_workflow_server::public::flow_resolution::{
    CommerceFlowPurchaseGuard, CommerceOrderFlowFactsPort, FlowCandidateFact, FlowItemResolver,
    FlowResolutionActor, InventoryFlowPurchaseGuard, MarkedCountAuthorityPort, MarkedCountKind,
    OrderFlowFacts, OrderFlowStepFact, PgInventoryFlowResolver, PgOrderFlowResolver,
    PgUnguardedFlowResolver, PurchasedAccess,
};
use erpx_workflow_server::public::flow_work::{EnrichedFlowFact, FlowViewFacts};
use erpx_workflow_server::public::native_command::NativeStatement;
use erpx_workflow_server::public::routing_attention::FlowKind;
use sqlx::{Connection, PgConnection};
use std::collections::BTreeMap;
use std::path::Path;

const NOW: i64 = 1_700_000_000_000;
const COMPANY: &str = "company";
const COUNT: &str = "count-scope-1";
const TRANSFER: &str = "transfer-scope-1";
const ORDER: &str = "order-scope-1";
const TASK: &str = "task-scope-1";
const ASSIGN_RECORD: &str = "count-assign-1";

fn now() -> TimestampMillis {
    TimestampMillis::new(NOW)
}

fn flow_actor(
    user_id: &str,
    assignment_id: &str,
    role: &str,
    company_id: &str,
    branch_id: Option<&str>,
    has_inventory_read: bool,
    has_commerce_read: bool,
) -> FlowResolutionActor {
    FlowResolutionActor {
        user_id: user_id.into(),
        company_id: company_id.into(),
        assignment_id: assignment_id.into(),
        role: role.into(),
        branch_id: branch_id.map(str::to_owned),
        department_id: None,
        has_inventory_read,
        has_commerce_read,
        has_leave_evidence_read: false,
        has_authority_context: false,
        session_id: None,
        authority_revision: None,
        assignment_version: None,
        role_revision: None,
        identity_version: None,
        emergency_until: None,
        hr_appointment_version: None,
        permissions: None,
        display_name: None,
    }
}

fn counter(assignment_id: &str, branch_id: Option<&str>) -> FlowResolutionActor {
    flow_actor(
        "counter-user",
        assignment_id,
        "flow-counter",
        COMPANY,
        branch_id,
        true,
        false,
    )
}

fn counter_branch1() -> FlowResolutionActor {
    counter("a-counter-branch1", Some("branch-1"))
}

fn counter_branch2() -> FlowResolutionActor {
    counter("a-counter-branch2", Some("branch-2"))
}

fn counter_branch3() -> FlowResolutionActor {
    counter("a-counter-branch3", Some("branch-3"))
}

fn seller(
    assignment_id: &str,
    branch_id: Option<&str>,
    has_commerce_read: bool,
) -> FlowResolutionActor {
    flow_actor(
        "seller-user",
        assignment_id,
        "flow-seller",
        COMPANY,
        branch_id,
        false,
        has_commerce_read,
    )
}

fn foreign_counter() -> FlowResolutionActor {
    flow_actor(
        "counter-user",
        "a-foreign-counter",
        "flow-counter",
        "other-co",
        None,
        true,
        true,
    )
}

/// Shadow-mode catalogue facts for the inventory guard: shadow
/// admits every purpose without evaluating grants (owner port
/// contract); outside shadow the port fails closed. The guard
/// verdicts under test (assignment revalidation, scoped source
/// row) are the owner guard's own SQL, never this port.
struct ShadowInventoryFacts;

impl InventoryPurchaseAccessPort for ShadowInventoryFacts {
    fn purchased_accesses<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company: &'a str,
        capabilities: &'a [&'a str],
        mode: InventoryEnforcementMode,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, BTreeMap<String, InventoryPurchasedAccess>, BusinessError> {
        let granted = mode == InventoryEnforcementMode::Shadow;
        Box::pin(async move {
            Ok(capabilities
                .iter()
                .map(|capability| {
                    (
                        (*capability).to_owned(),
                        InventoryPurchasedAccess {
                            new_work: granted,
                            settle_existing: granted,
                            history: granted,
                        },
                    )
                })
                .collect())
        })
    }
}

/// Shadow-mode catalogue facts for the commerce guard, same
/// contract as `ShadowInventoryFacts`.
struct ShadowCommerceFacts;

impl CommercePurchaseAccessPort for ShadowCommerceFacts {
    fn purchased_accesses<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company: &'a str,
        capabilities: &'a [&'a str],
        mode: CommerceEnforcementMode,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, BTreeMap<String, CommercePurchasedAccess>, BusinessError> {
        let granted = mode == CommerceEnforcementMode::Shadow;
        Box::pin(async move {
            Ok(capabilities
                .iter()
                .map(|capability| {
                    (
                        (*capability).to_owned(),
                        CommercePurchasedAccess {
                            new_work: granted,
                            settle_existing: granted,
                            history: granted,
                            history_denial: if granted {
                                None
                            } else {
                                Some(CommerceHistoryDenial::PackageRequired)
                            },
                        },
                    )
                })
                .collect())
        })
    }
}

fn inventory_actor(actor: &FlowResolutionActor) -> InventoryFlowActor {
    InventoryFlowActor {
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        has_inventory_read: actor.has_inventory_read,
    }
}

fn purchased(access: Option<InventoryPurchasedAccess>) -> Option<PurchasedAccess> {
    access.map(|access| PurchasedAccess {
        new_work: access.new_work,
        settle_existing: access.settle_existing,
        history: access.history,
    })
}

/// Workflow inventory guard over the real owner reads, mirroring
/// composition's `OtherFlowInventoryGuard` (the workflow marked
/// authority argument is not forwarded; the owner count read
/// consumes `PgMarkedCountAuthorityPort` directly).
struct RealInventoryGuard;

impl InventoryFlowPurchaseGuard for RealInventoryGuard {
    fn count_access<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        id: &'a str,
        _authority: &'a dyn MarkedCountAuthorityPort,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<PurchasedAccess>, BusinessError> {
        Box::pin(async move {
            let actor = inventory_actor(actor);
            let authority = PgMarkedCountAuthorityPort::new();
            let access = require_count_flow_read(
                connection,
                &actor,
                id,
                now,
                &ShadowInventoryFacts,
                &authority,
            )
            .await?;
            Ok(purchased(access))
        })
    }

    fn transfer_access<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<PurchasedAccess>, BusinessError> {
        Box::pin(async move {
            let actor = inventory_actor(actor);
            let access =
                require_transfer_flow_read(connection, &actor, id, now, &ShadowInventoryFacts)
                    .await?;
            Ok(purchased(access))
        })
    }
}

/// Workflow marked-count authority over the real inventory port,
/// mirroring composition's `OtherFlowMarkedAuthority`.
struct RealMarkedAuthority;

impl MarkedCountAuthorityPort for RealMarkedAuthority {
    fn require_marked_authority<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: MarkedCountKind,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let kind = match kind {
                MarkedCountKind::Service => InventoryMarkedKind::Service,
                MarkedCountKind::Pos => InventoryMarkedKind::Pos,
                MarkedCountKind::Manufacturing => InventoryMarkedKind::Manufacturing,
                MarkedCountKind::Initial => InventoryMarkedKind::Initial,
            };
            let actor = inventory_actor(actor);
            let port = PgMarkedCountAuthorityPort::new();
            <PgMarkedCountAuthorityPort as InventoryMarkedAuthorityPort>::require_marked_authority(
                &port, connection, &actor, kind, now,
            )
            .await
        })
    }
}

/// Workflow commerce guard over the real owner read, mirroring
/// composition's `OrderFlowGuard`.
struct RealOrderGuard;

impl CommerceFlowPurchaseGuard for RealOrderGuard {
    fn order_access<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<PurchasedAccess>, BusinessError> {
        Box::pin(async move {
            let commerce_actor = CommerceFlowActor {
                user_id: actor.user_id.clone(),
                assignment_id: actor.assignment_id.clone(),
                role: actor.role.clone(),
                company_id: actor.company_id.clone(),
                branch_id: actor.branch_id.clone(),
                department_id: actor.department_id.clone(),
                has_commerce_read: actor.has_commerce_read,
            };
            let access =
                require_order_flow_read(connection, &commerce_actor, id, now, &ShadowCommerceFacts)
                    .await?;
            Ok(access.map(|access| PurchasedAccess {
                new_work: access.new_work,
                settle_existing: access.settle_existing,
                history: access.history,
            }))
        })
    }
}

/// Workflow order facts port over the real commerce facts read,
/// mirroring composition's `OrderFlowFactsAdapter` (field-for-field
/// projection; the record arm itself is the guard's job).
struct RealOrderFacts;

impl CommerceOrderFlowFactsPort for RealOrderFacts {
    fn order_facts<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<OrderFlowFacts>, BusinessError> {
        Box::pin(async move {
            let facts = PgCommerceOrderFlowFacts
                .order_facts(connection, actor, id, now)
                .await?;
            Ok(facts.map(|facts| OrderFlowFacts {
                has_service_lines: facts.has_service_lines,
                fulfillment_pending: facts.fulfillment_pending,
                fulfillment_ready: facts.fulfillment_ready,
                fulfillment_stock_gl: facts.fulfillment_stock_gl,
            }))
        })
    }
}

fn inventory_resolver() -> PgInventoryFlowResolver<RealInventoryGuard, RealMarkedAuthority> {
    PgInventoryFlowResolver::with_authority(RealInventoryGuard, RealMarkedAuthority)
}

fn order_resolver() -> PgOrderFlowResolver<RealOrderGuard, RealOrderFacts> {
    PgOrderFlowResolver::new(RealOrderGuard, RealOrderFacts)
}

fn refusal<T>(result: Result<T, PgTransactionError<BusinessError>>) -> (FailureKind, String) {
    match result {
        Ok(_) => panic!("expected a business refusal, got success"),
        Err(PgTransactionError::Business(error)) => (error.kind, error.code.to_owned()),
        Err(PgTransactionError::Persistence(_)) => panic!("business refusal must stay business"),
    }
}

async fn seed(pool: &DatabasePool) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
         ('*','flow-owner','Flow Owner',true,1,'active'), \
         ('*','flow-counter','Flow Counter',true,1,'active'), \
         ('*','flow-seller','Flow Seller',true,1,'active'); \
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
         ('*','flow-owner',1,'[\"organization.manage\",\"inventory.read\",\"commerce.read\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0), \
         ('*','flow-counter',1,'[\"inventory.read\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0), \
         ('*','flow-seller',1,'[\"commerce.read\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0); \
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
         ('a-owner-holding','owner-user','flow-owner','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL), \
         ('a-owner-branch1','owner-user','flow-owner','[]','company','branch-1',0,9000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL), \
         ('a-revoked-owner','owner-user','flow-owner','[]','company',NULL,0,9000000000000,1,1,'holding',NULL,NULL,'manual',NULL), \
         ('a-counter-holding','counter-user','flow-counter','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL), \
         ('a-counter-branch1','counter-user','flow-counter','[]','company','branch-1',0,9000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL), \
         ('a-counter-branch2','counter-user','flow-counter','[]','company','branch-2',0,9000000000000,NULL,1,'branch','branch-2',NULL,'manual',NULL), \
         ('a-counter-branch3','counter-user','flow-counter','[]','company','branch-3',0,9000000000000,NULL,1,'branch','branch-3',NULL,'manual',NULL), \
         ('a-expired-counter','counter-user','flow-counter','[]','company',NULL,0,1,NULL,1,'holding',NULL,NULL,'manual',NULL), \
         ('a-seller-branch1','seller-user','flow-seller','[]','company','branch-1',0,9000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL), \
         ('a-seller-branch2','seller-user','flow-seller','[]','company','branch-2',0,9000000000000,NULL,1,'branch','branch-2',NULL,'manual',NULL), \
         ('a-expired-seller','seller-user','flow-seller','[]','company','branch-1',0,1,NULL,1,'branch','branch-1',NULL,'manual',NULL), \
         ('a-foreign-counter','counter-user','flow-counter','[]','other-co',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL); \
         INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
         ('company','company','main-company','Company','company',NULL), \
         ('branch-1','branch','main','Main branch','company','branch-1'), \
         ('branch-2','branch','target','Target branch','company','branch-2'), \
         ('branch-3','branch','third','Third branch','company','branch-3');",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES \
         ('wh-1','company','branch-1','WH1','Source warehouse'), \
         ('wh-2','company','branch-2','WH2','Target warehouse'); \
         INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,status,created_by,prepared_by,created_at,updated_at) VALUES \
         ('count-scope-1','company','branch-1','wh-1','C-SCOPE-1','2026-01-01','Audit','draft','creator-user','creator-user',1,1), \
         ('count-assign-1','company','branch-1','wh-1','COUNT-ASSIGN-1','2026-01-10','Actual count','draft','maker','maker',1,1); \
         INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,total_value_minor,created_by,prepared_by,created_at,updated_at) VALUES \
         ('transfer-scope-1','company','wh-1','wh-2','branch-1','branch-2',1,1,'T-SCOPE-1','2026-01-02','Restock','draft',0,'creator-user','creator-user',1,1); \
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
         ('party-1','company','supplier','SUP1','Supplier One','THB',1,1); \
         INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,note,state,subtotal_minor,tax_minor,source_id,version,created_by,approved_by,created_at,updated_at) VALUES \
         ('order-scope-1','company','branch-1',NULL,'purchase','PO-SCOPE-1','party-1','wh-1','THB','2026-01-01','2026-01-10','','draft',0,0,NULL,1,'creator-user',NULL,1,1); \
         INSERT INTO staff_tasks(id,company_id,title,creator_user_id,assignee_user_id,due_at,state,blocked_reason,start_approvers_json,created_at,updated_at) VALUES \
         ('task-scope-1','company','Scope task','creator-user','assignee-user',1,'ready',NULL,'[]',1,1); \
         INSERT INTO flow_routes(company_id,kind,record_id,version,defaults_revision,steps_json,created_at) VALUES \
         ('company','stock_count','count-assign-1',2,5,'{\"draft\":{\"primaryUserId\":\"u1\",\"teamName\":\"Sales\",\"defaultRevision\":9},\"submitted\":{\"primaryUserId\":\"u1\",\"teamName\":\"Sales\",\"defaultRevision\":9},\"confirmed\":{\"primaryUserId\":null,\"teamName\":\"Sales\",\"defaultRevision\":9}}',1);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn flow_record_actor_scope_legs_l1_l6() {
    assert_eq!(
        std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
            .ok()
            .as_deref(),
        Some("shadow"),
        "run with ERPX_COMMERCE_PACKAGE_ENFORCEMENT=shadow ERPX_ENVIRONMENT=local (see receipt)"
    );
    assert_eq!(
        std::env::var("ERPX_ENVIRONMENT").ok().as_deref(),
        Some("local"),
        "run with ERPX_COMMERCE_PACKAGE_ENFORCEMENT=shadow ERPX_ENVIRONMENT=local (see receipt)"
    );
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let inventory = inventory_resolver();
        let order = order_resolver();
        let unguarded = PgUnguardedFlowResolver;

        // Admitted count resolves and repeats identically (L6:
        // equality, not read counting; no cache exists to key).
        let first = inventory
            .resolve_flow_item(
                &mut tx,
                &counter_branch1(),
                FlowKind::StockCount,
                COUNT,
                now(),
            )
            .await
            .unwrap();
        assert!(first.has_current);
        assert!(!first.manage_blocked);
        let second = inventory
            .resolve_flow_item(
                &mut tx,
                &counter_branch1(),
                FlowKind::StockCount,
                COUNT,
                now(),
            )
            .await
            .unwrap();
        assert_eq!(first, second);

        // L1 cross-company no-leak: unguarded kind is refused by
        // the company-scoped document read; guarded kinds by the
        // owners' scoped source rows.
        assert_eq!(
            refusal(
                unguarded
                    .resolve_flow_item(
                        &mut tx,
                        &foreign_counter(),
                        FlowKind::StaffTask,
                        TASK,
                        now()
                    )
                    .await
            ),
            (FailureKind::NotFound, "FLOW_NOT_FOUND".to_owned())
        );
        assert_eq!(
            refusal(
                order
                    .resolve_flow_item(&mut tx, &foreign_counter(), FlowKind::Order, ORDER, now())
                    .await
            ),
            (FailureKind::NotFound, "ORDER_NOT_FOUND".to_owned())
        );
        assert_eq!(
            refusal(
                inventory
                    .resolve_flow_item(
                        &mut tx,
                        &foreign_counter(),
                        FlowKind::StockCount,
                        COUNT,
                        now()
                    )
                    .await
            ),
            (FailureKind::NotFound, "COUNT_NOT_FOUND".to_owned())
        );

        // L2 cross-branch denied, then own-branch admitted on the
        // same connection: no first-actor poisoning either way.
        assert_eq!(
            refusal(
                inventory
                    .resolve_flow_item(
                        &mut tx,
                        &counter_branch2(),
                        FlowKind::StockCount,
                        COUNT,
                        now()
                    )
                    .await
            ),
            (FailureKind::NotFound, "COUNT_NOT_FOUND".to_owned())
        );
        assert_eq!(
            refusal(
                order
                    .resolve_flow_item(
                        &mut tx,
                        &seller("a-seller-branch2", Some("branch-2"), true),
                        FlowKind::Order,
                        ORDER,
                        now()
                    )
                    .await
            ),
            (FailureKind::NotFound, "ORDER_NOT_FOUND".to_owned())
        );
        let order_first = order
            .resolve_flow_item(
                &mut tx,
                &seller("a-seller-branch1", Some("branch-1"), true),
                FlowKind::Order,
                ORDER,
                now(),
            )
            .await
            .unwrap();
        assert!(!order_first.manage_blocked);
        let order_second = order
            .resolve_flow_item(
                &mut tx,
                &seller("a-seller-branch1", Some("branch-1"), true),
                FlowKind::Order,
                ORDER,
                now(),
            )
            .await
            .unwrap();
        assert_eq!(order_first, order_second);
        let again = inventory
            .resolve_flow_item(
                &mut tx,
                &counter_branch1(),
                FlowKind::StockCount,
                COUNT,
                now(),
            )
            .await
            .unwrap();
        assert_eq!(again, first);

        // L3 permission variants: the same assignment without the
        // projected read permission is refused by the real guard
        // before any purchase/source read.
        let no_perm_count = flow_actor(
            "counter-user",
            "a-counter-branch1",
            "flow-counter",
            COMPANY,
            Some("branch-1"),
            false,
            false,
        );
        assert_eq!(
            refusal(
                inventory
                    .resolve_flow_item(&mut tx, &no_perm_count, FlowKind::StockCount, COUNT, now())
                    .await
            ),
            (FailureKind::Forbidden, "COUNT_ACCESS_CHANGED".to_owned())
        );
        assert_eq!(
            refusal(
                order
                    .resolve_flow_item(
                        &mut tx,
                        &seller("a-seller-branch1", Some("branch-1"), false),
                        FlowKind::Order,
                        ORDER,
                        now()
                    )
                    .await
            ),
            (FailureKind::Forbidden, "COMMERCE_ACCESS_CHANGED".to_owned())
        );

        // L4 stale authority: expired assignments fail the guards'
        // current-assignment revalidation on every call.
        assert_eq!(
            refusal(
                inventory
                    .resolve_flow_item(
                        &mut tx,
                        &counter("a-expired-counter", None),
                        FlowKind::StockCount,
                        COUNT,
                        now()
                    )
                    .await
            ),
            (FailureKind::Forbidden, "COUNT_ACCESS_CHANGED".to_owned())
        );
        assert_eq!(
            refusal(
                order
                    .resolve_flow_item(
                        &mut tx,
                        &seller("a-expired-seller", Some("branch-1"), true),
                        FlowKind::Order,
                        ORDER,
                        now()
                    )
                    .await
            ),
            (FailureKind::Forbidden, "COMMERCE_ACCESS_CHANGED".to_owned())
        );

        // L5 transfer/stock_count independence in sequence:
        // denied then admitted, admitted again after a denial.
        let no_perm_transfer = flow_actor(
            "counter-user",
            "a-counter-branch1",
            "flow-counter",
            COMPANY,
            Some("branch-1"),
            false,
            false,
        );
        assert_eq!(
            refusal(
                inventory
                    .resolve_flow_item(
                        &mut tx,
                        &no_perm_transfer,
                        FlowKind::Transfer,
                        TRANSFER,
                        now()
                    )
                    .await
            ),
            (FailureKind::Forbidden, "TRANSFER_ACCESS_CHANGED".to_owned())
        );
        assert_eq!(
            refusal(
                inventory
                    .resolve_flow_item(
                        &mut tx,
                        &counter_branch3(),
                        FlowKind::Transfer,
                        TRANSFER,
                        now()
                    )
                    .await
            ),
            (FailureKind::NotFound, "TRANSFER_NOT_FOUND".to_owned())
        );
        let transfer = inventory
            .resolve_flow_item(
                &mut tx,
                &counter_branch1(),
                FlowKind::Transfer,
                TRANSFER,
                now(),
            )
            .await
            .unwrap();
        assert!(!transfer.manage_blocked);
        let transfer_again = inventory
            .resolve_flow_item(
                &mut tx,
                &counter_branch1(),
                FlowKind::Transfer,
                TRANSFER,
                now(),
            )
            .await
            .unwrap();
        assert_eq!(transfer, transfer_again);
        assert_eq!(
            refusal(
                inventory
                    .resolve_flow_item(
                        &mut tx,
                        &counter_branch2(),
                        FlowKind::StockCount,
                        COUNT,
                        now()
                    )
                    .await
            ),
            (FailureKind::NotFound, "COUNT_NOT_FOUND".to_owned())
        );
        let after = inventory
            .resolve_flow_item(
                &mut tx,
                &counter_branch1(),
                FlowKind::StockCount,
                COUNT,
                now(),
            )
            .await
            .unwrap();
        assert_eq!(after, first);

        tx.rollback().await.unwrap();
    })
    .await;
}

fn candidate(user_id: &str, name: &str) -> FlowCandidateFact {
    FlowCandidateFact {
        user_id: user_id.into(),
        name: name.into(),
        team_id: None,
        team_name: "Sales".into(),
    }
}

fn assign_step(
    key: &str,
    status: &str,
    primary: Option<&str>,
    candidates: Vec<FlowCandidateFact>,
) -> OrderFlowStepFact {
    OrderFlowStepFact {
        key: key.into(),
        primary_user_id: primary.map(str::to_owned),
        primary_name: primary.map(|_| "Primary Name".to_owned()),
        blocker: None,
        action: format!("Act {key}"),
        role: "sales_manager".into(),
        allowed_roles: vec!["sales_manager".into()],
        team_name: "Sales".into(),
        candidates,
        status: status.into(),
    }
}

fn assign_steps() -> Vec<OrderFlowStepFact> {
    vec![
        assign_step(
            "draft",
            "recorded",
            Some("u1"),
            vec![candidate("u1", "Person One")],
        ),
        assign_step(
            "submitted",
            "current",
            Some("u1"),
            vec![candidate("u1", "Person One"), candidate("u2", "Person Two")],
        ),
        assign_step(
            "confirmed",
            "upcoming",
            None,
            vec![candidate("u3", "Person Three")],
        ),
    ]
}

/// View stub copied from `flow_assign_postgres.test.rs`: the
/// executor discards the enriched fact, so only the retained
/// steps and scalar view facts drive the plan. The scope verdicts
/// under test are the executor's own real reads
/// (`PgCompanyAuthority`, `read_assign_record`) and planner.
struct FixtureView;

impl FlowAssignViewPort for FixtureView {
    fn assign_view<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a FlowResolutionActor,
        _kind: FlowKind,
        _id: &'a str,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, (EnrichedFlowFact, Vec<OrderFlowStepFact>, FlowViewFacts), BusinessError>
    {
        Box::pin(async move {
            Ok((
                EnrichedFlowFact {
                    can_act: false,
                    has_current: true,
                    current_action: Some("Act submitted".into()),
                    current_team_name: None,
                    current_primary: None,
                    blocker: None,
                    step_primary_user_ids: vec!["u1".into()],
                    history_actor_names: Vec::new(),
                    history_actor_user_ids: Vec::new(),
                    can_manage: true,
                    current_key: Some("submitted".into()),
                    state: Some("draft".into()),
                    route_blocked_reason: None,
                },
                assign_steps(),
                FlowViewFacts {
                    record_version: 1,
                    route_version: 2,
                    defaults_revision: 5,
                    history: Vec::new(),
                },
            ))
        })
    }
}

/// Port stub copied from `flow_assign_postgres.test.rs`: no staged
/// guard/notification statements; production gates stay unbound
/// because every run uses `production = false`.
struct FixturePorts;

impl FlowAssignPorts for FixturePorts {
    fn context_guards<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a FlowResolutionActor,
        _key: &'a str,
    ) -> PgWorkFuture<'a, Vec<NativeStatement>, BusinessError> {
        Box::pin(async move { Ok(Vec::new()) })
    }

    fn authority_guard<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a FlowResolutionActor,
        _key: &'a str,
        _now: i64,
    ) -> PgWorkFuture<'a, Vec<NativeStatement>, BusinessError> {
        Box::pin(async move { Ok(Vec::new()) })
    }

    fn expense_authority_guard<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
        _key: &'a str,
    ) -> PgWorkFuture<'a, Vec<NativeStatement>, BusinessError> {
        Box::pin(async move { Ok(Vec::new()) })
    }

    #[allow(clippy::too_many_arguments)]
    fn notification_statement<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _scope: &'a FlowAssignScope,
        _user_id: &'a str,
        _kind: FlowKind,
        _id: &'a str,
        _record_version: i64,
        _message: &'a str,
        _notification_id: &'a str,
        _now: i64,
    ) -> PgWorkFuture<'a, Vec<NativeStatement>, BusinessError> {
        Box::pin(async move { Ok(Vec::new()) })
    }

    fn administrator_name<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
        _user_id: &'a str,
    ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
        Box::pin(async move { Ok(Some("Admin One".to_owned())) })
    }
}

type ActorSpec = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
    bool,
    bool,
);

async fn run_assign(
    pool: &DatabasePool,
    spec: ActorSpec,
    key: &'static str,
    event: &'static str,
    notification: &'static str,
) -> Result<serde_json::Value, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), |c| {
            Box::pin(async move {
                let (user_id, assignment_id, role, company_id, branch_id, inv, comm) = spec;
                let actor = flow_actor(
                    user_id,
                    assignment_id,
                    role,
                    company_id,
                    branch_id,
                    inv,
                    comm,
                );
                let input = AssignFlowInput {
                    step_key: "submitted".into(),
                    user_id: "u2".into(),
                    expected_version: 2,
                    record_version: 1,
                    reason: "Approver left".into(),
                    save_default: false,
                };
                assign_flow_primary(
                    c,
                    &FixtureView,
                    &FixturePorts,
                    &actor,
                    "stock_count",
                    ASSIGN_RECORD,
                    &input,
                    key,
                    TimestampMillis::new(NOW),
                    false,
                    event,
                    notification,
                )
                .await
            })
        })
        .await
}

async fn assign_counts(pool: &DatabasePool, key: &str) -> (i64, i64, i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM command_receipts WHERE command_id=$1),\
                (SELECT count(*) FROM flow_events WHERE command_id=$1),\
                (SELECT count(*) FROM audit_events WHERE command_id=$1),\
                (SELECT count(*) FROM outbox_events WHERE command_id=$1),\
                (SELECT count(*) FROM command_assertions WHERE command_id=$1)",
    )
    .bind(key)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn assign_route_version(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar(
        "SELECT version FROM flow_routes WHERE company_id=$1 AND kind='stock_count' AND record_id=$2",
    )
    .bind(COMPANY)
    .bind(ASSIGN_RECORD)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

#[tokio::test]
async fn assign_scope_legs_l7() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;

        // Foreign-company actor: the executor's real record read
        // is company-bound, so the count is not found and nothing
        // is written.
        let foreign = run_assign(
            &pool,
            (
                "counter-user",
                "a-foreign-counter",
                "flow-counter",
                "other-co",
                None,
                true,
                true,
            ),
            "assign-key-foreign",
            "assign-event-foreign",
            "assign-notif-foreign",
        )
        .await;
        assert_eq!(
            refusal(foreign),
            (FailureKind::NotFound, "FLOW_NOT_FOUND".to_owned())
        );
        assert_eq!(
            assign_counts(&pool, "assign-key-foreign").await,
            (0, 0, 0, 0, 0)
        );
        assert_eq!(assign_route_version(&pool).await, 2);

        // Revoked holding-scope owner: the record is in-company,
        // but the live `PgCompanyAuthority` re-read is false and
        // the planner refuses with zero writes.
        let revoked = run_assign(
            &pool,
            (
                "owner-user",
                "a-revoked-owner",
                "flow-owner",
                COMPANY,
                None,
                true,
                true,
            ),
            "assign-key-revoked",
            "assign-event-revoked",
            "assign-notif-revoked",
        )
        .await;
        assert_eq!(
            refusal(revoked),
            (FailureKind::Forbidden, "FLOW_ADMIN_REQUIRED".to_owned())
        );
        assert_eq!(
            assign_counts(&pool, "assign-key-revoked").await,
            (0, 0, 0, 0, 0)
        );
        assert_eq!(assign_route_version(&pool).await, 2);

        // Branch-scoped owner: company authority requires a
        // holding-scope assignment, so the planner refuses.
        let branch = run_assign(
            &pool,
            (
                "owner-user",
                "a-owner-branch1",
                "flow-owner",
                COMPANY,
                Some("branch-1"),
                true,
                true,
            ),
            "assign-key-branch",
            "assign-event-branch",
            "assign-notif-branch",
        )
        .await;
        assert_eq!(
            refusal(branch),
            (FailureKind::Forbidden, "FLOW_ADMIN_REQUIRED".to_owned())
        );
        assert_eq!(
            assign_counts(&pool, "assign-key-branch").await,
            (0, 0, 0, 0, 0)
        );
        assert_eq!(assign_route_version(&pool).await, 2);

        // Holding owner succeeds in its own transaction after the
        // denied actors: the per-invocation record cache cannot
        // carry a scope across transactions.
        let ok = run_assign(
            &pool,
            (
                "owner-user",
                "a-owner-holding",
                "flow-owner",
                COMPANY,
                None,
                true,
                true,
            ),
            "assign-key-ok",
            "assign-event-ok",
            "assign-notif-ok",
        )
        .await
        .unwrap();
        assert_eq!(ok, serde_json::json!({"id": ASSIGN_RECORD, "version": 3}));
        assert_eq!(assign_counts(&pool, "assign-key-ok").await, (1, 1, 1, 1, 0));
        assert_eq!(assign_route_version(&pool).await, 3);

        // Foreign actor again after the commit: still refused,
        // route untouched.
        let foreign_after = run_assign(
            &pool,
            (
                "counter-user",
                "a-foreign-counter",
                "flow-counter",
                "other-co",
                None,
                true,
                true,
            ),
            "assign-key-foreign-2",
            "assign-event-foreign-2",
            "assign-notif-foreign-2",
        )
        .await;
        assert_eq!(
            refusal(foreign_after),
            (FailureKind::NotFound, "FLOW_NOT_FOUND".to_owned())
        );
        assert_eq!(
            assign_counts(&pool, "assign-key-foreign-2").await,
            (0, 0, 0, 0, 0)
        );
        assert_eq!(assign_route_version(&pool).await, 3);
    })
    .await;
}
