//! Native generic projection for the labels that join the supervisor without
//! a work item: customer-notification reconcile writes the retained receipt
//! and checkpoint, while a still-TS AI family is never claimed.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_platform_composition::workflow_projection_worker::{
    ProjectionAdmission, ProjectionHolding, run_workflow_projection_once,
};
use erpx_collaboration_server::public::field_outbox::QUARANTINE as COLLABORATION_QUARANTINE;
use erpx_field_service_server::public::field_outbox::QUARANTINE as FIELD_SERVICE_QUARANTINE;
use erpx_files_server::public::field_outbox::QUARANTINE as FILES_QUARANTINE;
use erpx_finance_server::public::field_outbox::QUARANTINE as FINANCE_QUARANTINE;
use erpx_inventory_server::public::service_count_outbox::SERVICE_COUNT_OUTBOX_QUARANTINE as INVENTORY_QUARANTINE;
use erpx_operations_server::public::field_outbox::QUARANTINE as OPERATIONS_QUARANTINE;
use erpx_platform_runtime_server::public::postgres::{
    DEFAULT_LEASE_MILLIS, DatabasePool, FamilyClass, MigrationTrack, NativeFamily, OutboxJob,
    attest_outbox_holding, claim, classify, complete, load_migrations, migrate_database,
    projection_owned_predicate,
};
use erpx_workflow_server::public::job_projector::PMS_SOCIAL_EVENTS;
use erpx_workflow_server::public::workflow_wave3::{
    WF_NATIVE_RUNTIME_JOB_EFFECTS_20, WorkflowWave3Command, execute_workflow_wave3_statement,
    plan_workflow_wave3,
};
use serde_json::json;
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

async fn claim20(
    pool: &DatabasePool,
    token: &str,
    ready_at: i64,
    expired_at: i64,
    until: i64,
) -> Option<(String, String, i64, String)> {
    let planned = plan_workflow_wave3(&WorkflowWave3Command {
        kind: WF_NATIVE_RUNTIME_JOB_EFFECTS_20.to_owned(),
        values: vec![json!(ready_at), json!(expired_at), json!(token), json!(until)],
        now: ready_at,
    })
    .unwrap();
    assert_eq!(planned.sql.matches('?').count(), 4);
    assert_eq!(planned.values.len(), 4);
    let mut connection = pool.raw().acquire().await.unwrap();
    let result = execute_workflow_wave3_statement(&mut connection, &planned)
        .await
        .unwrap();
    let rows = result["rows"].as_array().unwrap();
    rows.first().map(|row| {
        (
            row["id"].as_str().unwrap().to_owned(),
            row["event_type"].as_str().unwrap().to_owned(),
            row["attempts"].as_i64().unwrap(),
            row["lease_token"].as_str().unwrap().to_owned(),
        )
    })
}

#[tokio::test]
async fn mixed_stmt20_claims_only_legacy_and_native_claims_one_projection() {
    let pms: Vec<&str> = PMS_SOCIAL_EVENTS
        .iter()
        .map(|(label, _)| *label)
        .collect();
    assert_eq!(pms.len(), 18);
    for (label, class) in [
        ("task.start", FamilyClass::Native(NativeFamily::Task)),
        ("routine.run", FamilyClass::Native(NativeFamily::Routine)),
        ("leave.submit", FamilyClass::Native(NativeFamily::Leave)),
        ("leave.policy", FamilyClass::Native(NativeFamily::Leave)),
        ("leave.policyX", FamilyClass::Native(NativeFamily::Leave)),
        (
            "overtime.request",
            FamilyClass::Native(NativeFamily::Overtime),
        ),
        (
            "overtime.eligibility.foo",
            FamilyClass::Native(NativeFamily::Overtime),
        ),
        (
            "people.payroll.calculate",
            FamilyClass::Native(NativeFamily::Payroll),
        ),
        (
            "commerce.customer-notification.queue",
            FamilyClass::Native(NativeFamily::CustomerNotification),
        ),
        (
            "commerce.customer-notification.retry",
            FamilyClass::Native(NativeFamily::CustomerNotification),
        ),
        (
            "commerce.customer-notification.reconcile",
            FamilyClass::Native(NativeFamily::CustomerNotification),
        ),
        (
            "request.ai.prepare",
            FamilyClass::Native(NativeFamily::RequestAi),
        ),
        ("leave.policy.update", FamilyClass::RetainedTs),
        ("overtime.eligibility", FamilyClass::RetainedTs),
        ("test.updated", FamilyClass::RetainedTs),
    ] {
        assert_eq!(classify(label, &pms), class, "{label}");
    }
    for label in &pms {
        assert_eq!(
            classify(label, &pms),
            FamilyClass::Native(NativeFamily::PmsSocial),
            "{label}"
        );
    }
    let planned = plan_workflow_wave3(&WorkflowWave3Command {
        kind: WF_NATIVE_RUNTIME_JOB_EFFECTS_20.to_owned(),
        values: vec![json!(NOW), json!(NOW), json!("mixed-ts-1"), json!(NOW + 90_000)],
        now: NOW,
    })
    .unwrap();
    let owned = projection_owned_predicate(&pms).unwrap();
    assert_eq!(planned.sql.matches(owned.as_str()).count(), 2);
    assert_eq!(
        planned.sql.matches("NOT erpx_native_outbox_owned(e)").count(),
        2
    );
    assert_eq!(
        planned.values,
        vec![json!(NOW), json!(NOW), json!("mixed-ts-1"), json!(NOW + 90_000)]
    );
    fixture::with_database(2, |write| async move {
        fixture::with_database(2, |read| async move {
            let holding = holding(&write, &read, None).await;
            for (id, event_type, created_at) in [
                ("mixed-notify", "commerce.customer-notification.reconcile", 10),
                ("mixed-task", "task.start", 20),
                ("mixed-pms", "pms.night.step", 30),
                ("mixed-payroll", "people.payroll.calculate", 40),
                ("mixed-routine", "routine.run", 50),
                ("mixed-leave", "leave.submit", 60),
                ("mixed-overtime", "overtime.request", 70),
                ("mixed-ai", "request.ai.prepare", 80),
                ("mixed-leave-policy", "leave.policy.update", 90),
                ("mixed-eligibility", "overtime.eligibility", 100),
                ("mixed-test", "test.updated", 110),
            ] {
                seed(&write, id, event_type, created_at).await;
            }
            assert_eq!(
                claim20(&write, "mixed-ts-1", NOW, NOW, NOW + 90_000).await,
                Some((
                    "mixed-leave-policy".to_owned(),
                    "leave.policy.update".to_owned(),
                    1,
                    "mixed-ts-1".to_owned(),
                ))
            );
            assert_eq!(
                claim20(&write, "mixed-ts-2", NOW, NOW, NOW + 90_000)
                    .await
                    .map(|row| row.0),
                Some("mixed-eligibility".to_owned())
            );
            assert_eq!(
                claim20(&write, "mixed-ts-3", NOW, NOW, NOW + 90_000)
                    .await
                    .map(|row| row.0),
                Some("mixed-test".to_owned())
            );
            assert_eq!(
                claim20(&write, "mixed-ts-4", NOW, NOW, NOW + 90_000).await,
                None,
                "stmt 20 returns no native projection row"
            );
            let untouched: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM outbox_events WHERE attempts=0 AND lease_token IS NULL AND processed_at IS NULL",
            )
            .fetch_one(write.raw())
            .await
            .unwrap();
            assert_eq!(untouched, 8, "every native row is untouched by stmt 20");
            let report = run_workflow_projection_once(vec![holding], Arc::new(FixedClock(NOW)))
                .await
                .unwrap();
            assert_eq!((report.completed, report.retried, report.rejected), (1, 0, 0));
            let notify: (Option<i64>, i64) = sqlx::query_as(
                "SELECT processed_at,attempts FROM outbox_events WHERE id='mixed-notify'",
            )
            .fetch_one(write.raw())
            .await
            .unwrap();
            assert!(
                notify.0.is_some_and(|value| value >= NOW),
                "the native pass completes the oldest projection row"
            );
            assert_eq!(notify.1, 1);
            let remaining: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM outbox_events WHERE processed_at IS NULL AND attempts=0 AND lease_token IS NULL",
            )
            .fetch_one(write.raw())
            .await
            .unwrap();
            assert_eq!(remaining, 7, "the native pass claims exactly one row");
            let receipt: Option<i64> = sqlx::query_scalar(
                "SELECT applied_at FROM projection_receipts WHERE event_id='mixed-notify'",
            )
            .fetch_optional(read.raw())
            .await
            .unwrap();
            assert!(receipt.is_some(), "the claimed projection row receipts once");
            let lease: Option<String> = sqlx::query_scalar(
                "SELECT lease_token FROM outbox_events WHERE id='mixed-leave-policy'",
            )
            .fetch_one(write.raw())
            .await
            .unwrap();
            assert_eq!(lease.as_deref(), Some("mixed-ts-1"));
            assert_eq!(
                claim20(&write, "mixed-ts-5", NOW + 90_001, NOW + 90_001, NOW + 180_001)
                    .await,
                Some((
                    "mixed-leave-policy".to_owned(),
                    "leave.policy.update".to_owned(),
                    2,
                    "mixed-ts-5".to_owned(),
                )),
                "an expired legacy lease is reclaimable under the original bindings"
            );
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn legacy_only_stmt20_drains_every_row_and_native_claims_none() {
    fixture::with_database(2, |write| async move {
        fixture::with_database(2, |read| async move {
            let holding = holding(&write, &read, None).await;
            seed(&write, "legacy-policy", "leave.policy.update", 10).await;
            seed(&write, "legacy-eligibility", "overtime.eligibility", 20).await;
            seed(&write, "legacy-test", "test.updated", 30).await;
            for (token, id) in [
                ("legacy-ts-1", "legacy-policy"),
                ("legacy-ts-2", "legacy-eligibility"),
                ("legacy-ts-3", "legacy-test"),
            ] {
                assert_eq!(
                    claim20(&write, token, NOW, NOW, NOW + 90_000)
                        .await
                        .map(|row| (row.0, row.2)),
                    Some((id.to_owned(), 1))
                );
            }
            assert_eq!(
                claim20(&write, "legacy-ts-4", NOW, NOW, NOW + 90_000).await,
                None
            );
            let report = run_workflow_projection_once(vec![holding], Arc::new(FixedClock(NOW)))
                .await
                .unwrap();
            assert_eq!((report.completed, report.retried, report.rejected), (0, 0, 0));
            let pending: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM outbox_events WHERE processed_at IS NULL",
            )
            .fetch_one(write.raw())
            .await
            .unwrap();
            assert_eq!(pending, 3, "the native pass never claims a legacy row");
            let attempts: i64 =
                sqlx::query_scalar("SELECT sum(attempts)::bigint FROM outbox_events")
                    .fetch_one(write.raw())
                    .await
                    .unwrap();
            assert_eq!(attempts, 3, "only stmt 20 increments legacy attempts");
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn concurrent_stmt20_and_native_claims_on_task_yield_one_claimant() {
    fixture::with_database(4, |write| async move {
        fixture::with_database(2, |read| async move {
            let holding = holding(&write, &read, None).await;
            seed_task_start(&write).await;
            let (claimed, report) = tokio::join!(
                claim20(&write, "race-ts", NOW, NOW, NOW + 90_000),
                run_workflow_projection_once(vec![holding], Arc::new(FixedClock(NOW)))
            );
            let report = report.unwrap();
            assert_eq!(
                claimed, None,
                "stmt 20 never returns the native task row, even racing"
            );
            assert_eq!((report.completed, report.retried, report.rejected), (1, 0, 0));
            let row: (Option<i64>, i64, Option<String>) = sqlx::query_as(
                "SELECT processed_at,attempts,lease_token FROM outbox_events WHERE id='task-start'",
            )
            .fetch_one(write.raw())
            .await
            .unwrap();
            assert!(
                row.0.is_some_and(|value| value >= NOW),
                "the native claimant completes the task row"
            );
            assert_eq!(row.1, 1, "exactly one claimant increments attempts");
            assert_eq!(row.2, None);
            assert_eq!(
                claim20(&write, "race-ts-2", NOW, NOW, NOW + 90_000).await,
                None
            );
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

const BENCH_SAMPLES: usize = 2;
const BENCH_BUDGET_SECS: u64 = 60;

fn bench_family() -> String {
    let labels: Vec<&str> = PMS_SOCIAL_EVENTS
        .iter()
        .map(|(event_type, _)| *event_type)
        .collect();
    projection_owned_predicate(&labels).unwrap()
}

fn bench_full_owned(family: &str) -> String {
    let quarantine = format!(
        "({}) OR ({}) OR ({}) OR ({}) OR ({}) OR ({})",
        FIELD_SERVICE_QUARANTINE,
        OPERATIONS_QUARANTINE,
        COLLABORATION_QUARANTINE,
        FILES_QUARANTINE,
        FINANCE_QUARANTINE,
        INVENTORY_QUARANTINE,
    );
    format!("(({family}) AND NOT (({quarantine})))")
}

fn bench_exists_sql(family: &str) -> String {
    format!(
        "SELECT EXISTS(SELECT 1 FROM outbox_events e WHERE e.processed_at IS NULL \
         AND e.dead_letter_at IS NULL AND e.next_attempt_at<=$1 \
         AND (e.claim_until IS NULL OR e.claim_until<$1) AND ({family}))"
    )
}

async fn bench_guard(connection: &mut sqlx::PgConnection, family: &str, now: i64) -> bool {
    use sqlx::Row;
    let row = sqlx::query(sqlx::AssertSqlSafe(bench_exists_sql(family)))
    .bind(now)
    .fetch_one(&mut *connection)
    .await
    .unwrap();
    row.try_get::<bool, _>(0).unwrap()
}

async fn bench_two_phase(
    connection: &mut sqlx::PgConnection,
    family: &str,
    full_owned: &str,
    token: &str,
    now: i64,
) -> Option<OutboxJob> {
    if !bench_guard(connection, family, now).await {
        return None;
    }
    claim(connection, full_owned, token, now).await.unwrap()
}

async fn bench_snapshot(connection: &mut sqlx::PgConnection) -> String {
    sqlx::query_scalar(
        "SELECT md5(string_agg(id||'|'||attempts::text||'|'||coalesce(lease_token,'')\
         ||'|'||coalesce(claim_until::text,'')||'|'||coalesce(processed_at::text,'')\
         ||'|'||coalesce(published_at::text,'')||'|'||coalesce(dead_letter_at::text,'')\
         ||'|'||next_attempt_at::text,',' ORDER BY id)) FROM outbox_events",
    )
    .fetch_one(&mut *connection)
    .await
    .unwrap()
}

async fn bench_set_jit(connection: &mut sqlx::PgConnection, on: bool) {
    sqlx::query(if on { "SET jit = on" } else { "SET jit = off" })
        .execute(&mut *connection)
        .await
        .unwrap();
}

fn bench_ms(plan: &[String]) -> f64 {
    plan.iter()
        .find_map(|line| {
            line.trim()
                .strip_prefix("Execution Time:")
                .map(|rest| rest.trim().split_whitespace().next().unwrap_or("0"))
        })
        .and_then(|value| value.parse().ok())
        .unwrap_or(0.0)
}

fn bench_count(plan: &[String], key: &str) -> u64 {
    plan.iter()
        .find_map(|line| line.split(key).nth(1))
        .map(|rest| {
            rest.chars()
                .take_while(|ch| ch.is_ascii_digit())
                .collect::<String>()
        })
        .and_then(|value| value.parse().ok())
        .unwrap_or(0)
}

async fn bench_explain(
    connection: &mut sqlx::PgConnection,
    sql: String,
    claim_binds: bool,
) -> Vec<String> {
    use sqlx::Row;
    if claim_binds {
        return sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind("bench1536-explain")
            .bind(NOW.saturating_add(DEFAULT_LEASE_MILLIS))
            .bind(NOW)
            .fetch_all(&mut *connection)
            .await
            .unwrap()
            .iter()
            .map(|row| row.try_get::<String, _>(0).unwrap())
            .collect();
    }
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(NOW)
        .fetch_all(&mut *connection)
        .await
        .unwrap()
        .iter()
        .map(|row| row.try_get::<String, _>(0).unwrap())
        .collect()
}

fn bench_guard_sql(family: &str) -> String {
    format!(
        "EXPLAIN (ANALYZE, BUFFERS, FORMAT TEXT) {}",
        bench_exists_sql(family)
    )
}

fn bench_claim_sql(full_owned: &str) -> String {
    format!(
        "EXPLAIN (ANALYZE, BUFFERS, FORMAT TEXT) \
         WITH runtime_owner AS MATERIALIZED (SELECT set_config('erpx.outbox_runtime','native-rust',true)), \
         picked AS MATERIALIZED (SELECT e.id,(e.lease_token IS NOT NULL) AS prior_lease_present,\
           e.claim_until AS prior_claim_until,e.attempts AS prior_attempts \
           FROM outbox_events e \
           WHERE e.processed_at IS NULL AND e.dead_letter_at IS NULL \
             AND e.next_attempt_at<=$3 AND (e.claim_until IS NULL OR e.claim_until<$3) \
             AND ({full_owned}) \
           ORDER BY e.created_at,e.id FOR UPDATE OF e SKIP LOCKED LIMIT 1) \
         UPDATE outbox_events o SET lease_token=$1,claim_until=$2,attempts=o.attempts+1 \
         FROM runtime_owner,picked p \
         WHERE o.id=p.id \
         RETURNING o.id,o.event_type,o.aggregate_type,o.aggregate_id,o.aggregate_version,\
         o.payload_json,o.attempts,o.lease_token,\
         p.prior_lease_present,p.prior_claim_until,p.prior_attempts"
    )
}

#[tokio::test]
#[ignore = "opt-in benchmark: ERPX_OUTBOX_CLAIM_BENCH=1 with leased disposable PostgreSQL only"]
async fn outbox_claim_benchmark_idle_explain_vs_guard() {
    if !std::env::var("ERPX_OUTBOX_CLAIM_BENCH").is_ok_and(|value| value == "1") {
        return;
    }
    fixture::with_database_scoped(1, "bench1536", |pool| async move {
        let files = load_migrations(root(), MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(&pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,\
             aggregate_version,payload_json,created_at,attempts,next_attempt_at) \
             SELECT 'bench1536-i-'||g,'bench1536-icmd-'||g,\
             CASE WHEN g%16=0 THEN 'finance.ai.prepare' ELSE 'billing.invoice.issue' END,\
             'synthetic','aggregate',1,'{}',1000+g,0,0 FROM generate_series(0,15999) g",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query("ANALYZE outbox_events")
            .execute(pool.raw())
            .await
            .unwrap();
        let family = bench_family();
        let full_owned = bench_full_owned(&family);
        assert!(full_owned.contains(&family));
        let claim_sql = bench_claim_sql(&full_owned);
        assert!(claim_sql.contains("true)), picked AS MATERIALIZED"), "{claim_sql}");
        assert!(claim_sql.contains("picked AS MATERIALIZED"), "{claim_sql}");
        assert!(claim_sql.contains("prior_lease_present"), "{claim_sql}");
        let mut connection = pool.raw().acquire().await.unwrap();
        let before = bench_snapshot(&mut connection).await;
        assert!(!bench_guard(&mut connection, &family, NOW).await);
        assert!(
            bench_two_phase(&mut connection, &family, &full_owned, "bench1536-idle", NOW)
                .await
                .is_none()
        );
        assert!(
            claim(&mut connection, &full_owned, "bench1536-idle", NOW)
                .await
                .unwrap()
                .is_none()
        );
        let total = std::time::Instant::now();
        'budget: for jit_on in [true, false] {
            bench_set_jit(&mut connection, jit_on).await;
            for arm in ["guard", "claim"] {
                for sample in 0..=BENCH_SAMPLES {
                    if total.elapsed().as_secs() > BENCH_BUDGET_SECS {
                        eprintln!("bench1536 budget_exhausted_secs={BENCH_BUDGET_SECS} acceptance=false");
                        break 'budget;
                    }
                    let plan = if arm == "guard" {
                        bench_explain(&mut connection, bench_guard_sql(&family), false).await
                    } else {
                        bench_explain(&mut connection, claim_sql.clone(), true).await
                    };
                    if sample > 0 {
                        eprintln!(
                            "bench1536 arm={arm} jit={} jit_section={} sample={sample} execution_ms={:.3} shared_hit={} shared_read={} acceptance=false",
                            if jit_on { "on" } else { "off" },
                            plan.iter().any(|line| line.contains("JIT:")),
                            bench_ms(&plan),
                            bench_count(&plan, "shared hit="),
                            bench_count(&plan, "read="),
                        );
                    }
                }
            }
        }
        bench_set_jit(&mut connection, true).await;
        assert_eq!(bench_snapshot(&mut connection).await, before);
        sqlx::query(
            "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at) \
             VALUES('bench1536-trap-cmd','bench1536','bench1536','bench1536','bench1536-trap','{\"_servicePartsPrerequisite\":true}',1)",
        )
        .execute(&mut *connection)
        .await
        .unwrap();
        for (id, command_id, created_at, attempts, claim_until, lease_token) in [
            (
                "bench1536-trap",
                "bench1536-trap-cmd",
                999_i64,
                0_i64,
                None,
                None,
            ),
            (
                "bench1536-live",
                "bench1536-live-cmd",
                1000_i64,
                1_i64,
                Some(NOW + 90_000),
                Some("bench1536-live-token"),
            ),
            (
                "bench1536-eligible",
                "bench1536-eligible-cmd",
                1001_i64,
                0_i64,
                None,
                None,
            ),
        ] {
            sqlx::query(
                "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at,attempts,next_attempt_at,claim_until,lease_token) VALUES($1,$2,'task.created','synthetic','aggregate',1,'{}',$3,$4,0,$5,$6)",
            )
            .bind(id)
            .bind(command_id)
            .bind(created_at)
            .bind(attempts)
            .bind(claim_until)
            .bind(lease_token)
            .execute(&mut *connection)
            .await
            .unwrap();
        }
        let denied = sqlx::query("UPDATE outbox_events SET lease_token='plain' WHERE id='bench1536-trap'")
            .execute(&mut *connection)
            .await
            .unwrap_err();
        assert_eq!(
            denied.as_database_error().and_then(|error| error.constraint()),
            Some("native_outbox_runtime_required")
        );
        assert!(bench_guard(&mut connection, &family, NOW).await);
        let job = bench_two_phase(&mut connection, &family, &full_owned, "bench1536-token", NOW)
            .await
            .unwrap();
        assert_eq!(job.id, "bench1536-eligible");
        assert_eq!(job.attempts, 1);
        assert_eq!(job.lease_token, "bench1536-token");
        assert!(
            !complete(&mut connection, &job.id, "bench1536-forged", NOW + 1_000)
                .await
                .unwrap()
        );
        assert!(
            complete(&mut connection, &job.id, &job.lease_token, NOW + 1_000)
                .await
                .unwrap()
        );
        assert!(bench_guard(&mut connection, &family, NOW).await);
        assert!(
            bench_two_phase(&mut connection, &family, &full_owned, "bench1536-after", NOW)
                .await
                .is_none()
        );
        let trap: (i64, Option<String>, Option<i64>, Option<i64>) = sqlx::query_as(
            "SELECT attempts,lease_token,claim_until,processed_at FROM outbox_events WHERE id='bench1536-trap'",
        )
        .fetch_one(&mut *connection)
        .await
        .unwrap();
        assert_eq!(trap, (0, None, None, None));
        let live: (i64, Option<String>, Option<i64>, Option<i64>) = sqlx::query_as(
            "SELECT attempts,lease_token,claim_until,processed_at FROM outbox_events WHERE id='bench1536-live'",
        )
        .fetch_one(&mut *connection)
        .await
        .unwrap();
        assert_eq!(
            live,
            (1, Some("bench1536-live-token".to_owned()), Some(NOW + 90_000), None)
        );
        let foreign_attempted: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM outbox_events WHERE id LIKE 'bench1536-i-%' AND attempts>0",
        )
        .fetch_one(&mut *connection)
        .await
        .unwrap();
        assert_eq!(foreign_attempted, 0);
    })
    .await;
}
