//! Native generic projection for the labels that join the supervisor without
//! a work item: customer-notification reconcile writes the retained receipt
//! and checkpoint, while a still-TS AI family is never claimed.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_platform_composition::workflow_projection_worker::{
    ProjectionAdmission, ProjectionHolding, run_workflow_projection_once,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, attest_outbox_holding, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{Clock, TimestampMillis};
use erpx_workflow_server::public::default_workflow::{Catalogue, WorkflowDefault};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const NOW: i64 = 1_800_000_000_000;

struct FixedClock(i64);
impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(self.0)
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres")
}

async fn holding(
    write: &DatabasePool,
    read: &DatabasePool,
    admission: Option<Arc<ProjectionAdmission>>,
) -> ProjectionHolding {
    let files = load_migrations(root(), MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(write, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    let read_files = load_migrations(root(), MigrationTrack::HoldingRead)
        .await
        .unwrap();
    migrate_database(read, MigrationTrack::HoldingRead, &read_files)
        .await
        .unwrap();
    let attestation =
        attest_outbox_holding(write, "h001", None, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
    ProjectionHolding {
        holding_id: "h001".to_owned(),
        holding_slug: "acme".to_owned(),
        write: write.clone(),
        read: read.clone(),
        attestation,
        admission,
    }
}

async fn seed(pool: &DatabasePool, id: &str, event_type: &str, created_at: i64) {
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,\
         aggregate_version,payload_json,created_at,attempts,next_attempt_at) \
         VALUES($1,$2,$3,'synthetic','aggregate',1,'{}',$4,0,0)",
    )
    .bind(id)
    .bind(format!("command-{id}"))
    .bind(event_type)
    .bind(created_at)
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn reconcile_is_projected_natively_and_a_ts_ai_family_is_never_claimed() {
    fixture::with_database(2, |write| async move {
        fixture::with_database(2, |read| async move {
            let holding = holding(&write, &read, None).await;
            seed(
                &write,
                "reconcile",
                "commerce.customer-notification.reconcile",
                10,
            )
            .await;
            seed(&write, "finance-ai", "finance.ai.prepare", 20).await;

            let report = run_workflow_projection_once(vec![holding], Arc::new(FixedClock(NOW)))
                .await
                .unwrap();
            assert_eq!(report.completed, 1);
            assert_eq!(report.retried, 0);
            assert_eq!(report.rejected, 0);

            let processed: Option<i64> =
                sqlx::query_scalar("SELECT processed_at FROM outbox_events WHERE id='reconcile'")
                    .fetch_one(write.raw())
                    .await
                    .unwrap();
            assert!(
                processed.is_some_and(|value| value >= NOW),
                "the claimed event is completed"
            );

            let receipt: Option<i64> = sqlx::query_scalar(
                "SELECT applied_at FROM projection_receipts WHERE event_id='reconcile'",
            )
            .fetch_optional(read.raw())
            .await
            .unwrap();
            assert!(
                receipt.is_some_and(|value| value >= NOW),
                "the generic receipt uses the supervisor clock plus elapsed work"
            );

            let checkpoint: String = sqlx::query_scalar(
                "SELECT last_event_id FROM projection_checkpoints WHERE projector='work-items'",
            )
            .fetch_one(read.raw())
            .await
            .unwrap();
            assert_eq!(checkpoint, "reconcile");

            let unclaimed: (Option<i64>, i64) = sqlx::query_as(
                "SELECT processed_at, attempts FROM outbox_events WHERE id='finance-ai'",
            )
            .fetch_one(write.raw())
            .await
            .unwrap();
            assert_eq!(unclaimed, (None, 0), "a TS-owned AI family is not claimed");
        })
        .await;
    })
    .await;
}

async fn seed_with_aggregate(
    pool: &DatabasePool,
    id: &str,
    event_type: &str,
    aggregate_id: &str,
    created_at: i64,
) {
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,\
         aggregate_version,payload_json,created_at,attempts,next_attempt_at) \
         VALUES($1,$2,$3,'synthetic',$4,1,'{}',$5,0,0)",
    )
    .bind(id)
    .bind(format!("command-{id}"))
    .bind(event_type)
    .bind(aggregate_id)
    .bind(created_at)
    .execute(pool.raw())
    .await
    .unwrap();
}

/// The mounted `ProjectionSideEffects` retry arm runs before the generic
/// receipt: a synthetic notice completes (unclaimable notices are owner
/// no-ops) instead of failing like an unmounted stub. One pass claims one
/// event per Holding, so queue and retry each get their own case.
#[tokio::test]
async fn customer_notification_retry_arm_completes_through_trait_mount() {
    fixture::with_database(2, |write| async move {
        fixture::with_database(2, |read| async move {
            let holding = holding(&write, &read, None).await;
            seed_with_aggregate(
                &write,
                "retry",
                "commerce.customer-notification.retry",
                "notice-1",
                10,
            )
            .await;

            let report = run_workflow_projection_once(vec![holding], Arc::new(FixedClock(NOW)))
                .await
                .unwrap();
            assert_eq!(report.completed, 1);
            assert_eq!(report.retried, 0);
            assert_eq!(report.rejected, 0);

            let receipt: Option<i64> = sqlx::query_scalar(
                "SELECT applied_at FROM projection_receipts WHERE event_id='retry'",
            )
            .fetch_optional(read.raw())
            .await
            .unwrap();
            assert!(receipt.is_some(), "retry receipt written after effect");
        })
        .await;
    })
    .await;
}

/// Queue arm: fulfillment→notice lookup through the trait, then receipt.
#[tokio::test]
async fn customer_notification_queue_arm_completes_through_trait_mount() {
    fixture::with_database(2, |write| async move {
        fixture::with_database(2, |read| async move {
            let holding = holding(&write, &read, None).await;
            seed_with_aggregate(
                &write,
                "queue",
                "commerce.customer-notification.queue",
                "fulfillment-1",
                10,
            )
            .await;

            let report = run_workflow_projection_once(vec![holding], Arc::new(FixedClock(NOW)))
                .await
                .unwrap();
            assert_eq!(report.completed, 1);
            assert_eq!(report.retried, 0);
            assert_eq!(report.rejected, 0);

            let receipt: Option<i64> = sqlx::query_scalar(
                "SELECT applied_at FROM projection_receipts WHERE event_id='queue'",
            )
            .fetch_optional(read.raw())
            .await
            .unwrap();
            assert!(receipt.is_some(), "queue receipt written after effect");
        })
        .await;
    })
    .await;
}

/// Effect-before-receipt ordering through the real mount: with no provider
/// config the request-ai drain fails closed, so the event is retried and
/// never receipted (the pre-refactor silent-ack trap cannot return).
#[tokio::test]
async fn request_ai_effect_failure_never_receipts_or_completes() {
    // The fail-closed drain requires absent provider config; the boot
    // runner strips AI_* ambient keys, so a configured environment skips
    // instead of mutating process env (unsafe-code is denied here).
    let provider_configured = ["AI_BASE_URL", "AI_API_KEY", "AI_MODEL"]
        .iter()
        .any(|key| std::env::var(key).is_ok_and(|value| !value.is_empty()));
    if provider_configured {
        eprintln!("skipping request-ai failure case: provider env configured");
        return;
    }
    fixture::with_database(2, |write| async move {
        fixture::with_database(2, |read| async move {
            let holding = holding(&write, &read, None).await;
            seed_with_aggregate(
                &write,
                "request-ai",
                "request.ai.prepare",
                "request-1",
                10,
            )
            .await;

            let report = run_workflow_projection_once(vec![holding], Arc::new(FixedClock(NOW)))
                .await
                .unwrap();
            assert_eq!(report.completed, 0);
            assert!(report.retried >= 1, "failed effect is retried, not acked");

            let processed: Option<i64> =
                sqlx::query_scalar("SELECT processed_at FROM outbox_events WHERE id='request-ai'")
                    .fetch_one(write.raw())
                    .await
                    .unwrap();
            assert!(processed.is_none(), "failed effect never completes the event");

            let receipt: Option<i64> = sqlx::query_scalar(
                "SELECT applied_at FROM projection_receipts WHERE event_id='request-ai'",
            )
            .fetch_optional(read.raw())
            .await
            .unwrap();
            assert!(receipt.is_none(), "failed effect never writes a receipt");
        })
        .await;
    })
    .await;
}

fn pinned_admission() -> Arc<ProjectionAdmission> {
    Arc::new(ProjectionAdmission {
        catalogue: Catalogue::new([WorkflowDefault::new("operations", "approve", 3).unwrap()])
            .unwrap(),
        products: BTreeMap::from([("task.start".to_owned(), "operations".to_owned())]),
    })
}

async fn seed_task_start(pool: &DatabasePool) {
    sqlx::query(
        "INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,creator_user_id,\
         assignee_user_id,due_at,state,version,created_at,updated_at) VALUES\
         ('task-1','fresh-company','fresh-branch',NULL,'Inspect deliveries','creator','assignee',\
          1790000000000,'completed',8,0,0)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,\
         aggregate_version,payload_json,created_at,attempts,next_attempt_at) \
         VALUES('task-start','command-task-start','task.start','synthetic','task-1',2,$1,10,0,0)",
    )
    .bind(r#"{"id":"task-1","state":"ready","version":2,"companyId":"fresh-company"}"#)
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn task_start_without_selection_never_receipts_then_pinned_selection_projects() {
    fixture::with_database(2, |write| async move {
        fixture::with_database(2, |read| async move {
            let holding = holding(&write, &read, Some(pinned_admission())).await;
            seed_task_start(&write).await;

            let report =
                run_workflow_projection_once(vec![holding.clone()], Arc::new(FixedClock(NOW)))
                    .await
                    .unwrap();
            assert_eq!(report.completed, 0);
            assert_eq!(report.retried, 1);
            assert_eq!(report.rejected, 0);

            let unclaimed: (Option<i64>, i64, Option<String>) = sqlx::query_as(
                "SELECT processed_at,attempts,last_error FROM outbox_events WHERE id='task-start'",
            )
            .fetch_one(write.raw())
            .await
            .unwrap();
            assert_eq!(
                unclaimed,
                (None, 1, Some("DEFAULT_WORKFLOW_SELECTION_MISSING".to_owned())),
                "absent selection retries without processing the event"
            );

            let receipt: Option<i64> = sqlx::query_scalar(
                "SELECT applied_at FROM projection_receipts WHERE event_id='task-start'",
            )
            .fetch_optional(read.raw())
            .await
            .unwrap();
            assert!(receipt.is_none(), "absent selection never writes a receipt");

            let work: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM work_items WHERE source_type='staff_task' AND source_id='task-1'",
            )
            .fetch_one(read.raw())
            .await
            .unwrap();
            assert_eq!(work, 0, "absent selection never projects a work item");

            sqlx::query(
                "INSERT INTO default_workflow_selections(company_id,product,workflow,version,origin,created_at,updated_at) \
                 VALUES('fresh-company','operations','approve',3,'default',1,1)",
            )
            .execute(write.raw())
            .await
            .unwrap();

            let report = run_workflow_projection_once(
                vec![holding],
                Arc::new(FixedClock(NOW + 60_000)),
            )
            .await
            .unwrap();
            assert_eq!(report.completed, 1);
            assert_eq!(report.retried, 0);
            assert_eq!(report.rejected, 0);

            let processed: Option<i64> =
                sqlx::query_scalar("SELECT processed_at FROM outbox_events WHERE id='task-start'")
                    .fetch_one(write.raw())
                    .await
                    .unwrap();
            assert!(
                processed.is_some_and(|value| value >= NOW + 60_000),
                "pinned selection completes the event"
            );

            let receipt: (String, i64) = sqlx::query_as(
                "SELECT aggregate_id,aggregate_version FROM projection_receipts \
                 WHERE event_id='task-start'",
            )
            .fetch_one(read.raw())
            .await
            .unwrap();
            assert_eq!(receipt, ("task-1".to_owned(), 2));

            let work: (i64, String, String, String, String, Option<String>) = sqlx::query_as(
                "SELECT source_version,title,subtitle,queue,company_id,branch_id FROM work_items \
                 WHERE source_type='staff_task' AND source_id='task-1'",
            )
            .fetch_one(read.raw())
            .await
            .unwrap();
            assert_eq!(
                work,
                (
                    8,
                    "Staff task".to_owned(),
                    "completed".to_owned(),
                    "completed".to_owned(),
                    "fresh-company".to_owned(),
                    Some("fresh-branch".to_owned()),
                ),
                "the work item carries the refreshed owner facts"
            );

            let checkpoint: String = sqlx::query_scalar(
                "SELECT last_event_id FROM projection_checkpoints WHERE projector='work-items:fresh-company'",
            )
            .fetch_one(read.raw())
            .await
            .unwrap();
            assert_eq!(checkpoint, "task-start");
        })
        .await;
    })
    .await;
}

/// Post-claim rollback on the work branch: the supervisor claims the receipt
/// before `project_message` refreshes owner facts, so a state-less
/// `leave.submit` with no `leave_requests` row fails only after the claim.
/// The error branch must roll the unit back instead of acking: a committed
/// claim would leave a receipt behind and a silent ack would complete the
/// event. The `last_error` code proves the failure is post-claim — every
/// pre-claim exit (payload parse, admission, subject validation) reports a
/// different code, and an event the predicate never claimed would keep
/// `attempts=0` with no `last_error`. Once the owner row exists, the retry
/// after backoff reclaims the event and projects it exactly once — the
/// rollback left no receipt behind to replay-block or duplicate it.
#[tokio::test]
async fn leave_without_owner_source_rolls_back_claim_then_retry_projects() {
    fixture::with_database(2, |write| async move {
        fixture::with_database(2, |read| async move {
            let holding = holding(&write, &read, None).await;
            sqlx::query(
                "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,\
                 aggregate_version,payload_json,created_at,attempts,next_attempt_at) \
                 VALUES('leave-rollback','command-leave-rollback','leave.submit','synthetic','leave-1',1,$1,10,0,0)",
            )
            .bind(r#"{"id":"leave-1","version":1,"companyId":"fresh-company"}"#)
            .execute(write.raw())
            .await
            .unwrap();

            let report = run_workflow_projection_once(vec![holding.clone()], Arc::new(FixedClock(NOW)))
                .await
                .unwrap();
            assert_eq!(report.completed, 0);
            assert_eq!(report.retried, 1);
            assert_eq!(report.rejected, 0);

            let unclaimed: (Option<i64>, i64, Option<String>) = sqlx::query_as(
                "SELECT processed_at,attempts,last_error FROM outbox_events WHERE id='leave-rollback'",
            )
            .fetch_one(write.raw())
            .await
            .unwrap();
            assert_eq!(
                unclaimed,
                (None, 1, Some("PROJECTION_SOURCE_UNAVAILABLE".to_owned())),
                "post-claim owner failure retries without completing the event"
            );

            let receipts: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM projection_receipts WHERE event_id='leave-rollback'",
            )
            .fetch_one(read.raw())
            .await
            .unwrap();
            assert_eq!(receipts, 0, "the claimed receipt is rolled back, not acked");

            let work: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM work_items WHERE source_type='leave_request' AND source_id='leave-1'",
            )
            .fetch_one(read.raw())
            .await
            .unwrap();
            assert_eq!(work, 0, "a missing owner source never projects a work item");

            let checkpoints: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM projection_checkpoints WHERE last_event_id='leave-rollback'",
            )
            .fetch_one(read.raw())
            .await
            .unwrap();
            assert_eq!(checkpoints, 0, "a rolled-back claim never advances a checkpoint");

            sqlx::query(
                "INSERT INTO employees(id,user_id,company_id,branch_id,display_name,status,created_at,department_id) VALUES\
                 ('leave-employee','leave-user','fresh-company','fresh-branch','Leave Employee','active',0,'fresh-department')",
            )
            .execute(write.raw())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO leave_requests(id,number,employee_id,company_id,branch_id,start_date,days,state,version,created_by,created_at,updated_at,department_id) VALUES\
                 ('leave-1','LV-1','leave-employee','fresh-company','fresh-branch','2026-02-02',1,'pending_approval',3,'creator',0,0,'fresh-department')",
            )
            .execute(write.raw())
            .await
            .unwrap();

            let report =
                run_workflow_projection_once(vec![holding], Arc::new(FixedClock(NOW + 60_000)))
                    .await
                    .unwrap();
            assert_eq!(report.completed, 1);
            assert_eq!(report.retried, 0);
            assert_eq!(report.rejected, 0);

            let processed: Option<i64> =
                sqlx::query_scalar("SELECT processed_at FROM outbox_events WHERE id='leave-rollback'")
                    .fetch_one(write.raw())
                    .await
                    .unwrap();
            assert!(
                processed.is_some_and(|value| value >= NOW + 60_000),
                "retry recovery completes the event"
            );

            let receipts: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM projection_receipts WHERE event_id='leave-rollback'",
            )
            .fetch_one(read.raw())
            .await
            .unwrap();
            assert_eq!(receipts, 1, "retry recovery writes the receipt exactly once");

            let receipt: (String, i64) = sqlx::query_as(
                "SELECT aggregate_id,aggregate_version FROM projection_receipts \
                 WHERE event_id='leave-rollback'",
            )
            .fetch_one(read.raw())
            .await
            .unwrap();
            assert_eq!(receipt, ("leave-1".to_owned(), 1));

            let work: (i64, String, String, String, String, Option<String>) = sqlx::query_as(
                "SELECT source_version,title,subtitle,queue,company_id,branch_id FROM work_items \
                 WHERE source_type='leave_request' AND source_id='leave-1'",
            )
            .fetch_one(read.raw())
            .await
            .unwrap();
            assert_eq!(
                work,
                (
                    3,
                    "Leave request".to_owned(),
                    "pending_approval".to_owned(),
                    "todo".to_owned(),
                    "fresh-company".to_owned(),
                    Some("fresh-branch".to_owned()),
                ),
                "retry recovery projects the refreshed owner facts"
            );

            let checkpoint: String = sqlx::query_scalar(
                "SELECT last_event_id FROM projection_checkpoints WHERE projector='work-items:fresh-company'",
            )
            .fetch_one(read.raw())
            .await
            .unwrap();
            assert_eq!(checkpoint, "leave-rollback");
        })
        .await;
    })
    .await;
}
