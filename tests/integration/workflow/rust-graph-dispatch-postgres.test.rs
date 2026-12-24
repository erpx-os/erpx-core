#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_platform_composition::graph_outbox::{
    Dispatch, GraphOutboxIntent, PendingDispatch, PendingDispatchStatus, Reconciled, Recorded,
    StoredIntent, dispatch, dispatch_pending, load_intent, plan, reconcile, record,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, UserId};
use erpx_workflow_server::public::graph::GraphDocument;

use erpx_workflow_server::public::graph_revision::ActivateArgs;
use erpx_workflow_server::public::graph_revision::{
    GraphRevision, GraphRevisionInsert, PgGraphRevisionStore,
};
use erpx_workflow_server::public::graph_run::RunCompleteStepArgs;
use erpx_workflow_server::public::graph_run::{
    CheckpointStatus, GraphRun, GraphRunScope, PgGraphRunStore,
};
use sqlx::Connection;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

type Error = PgTransactionError<BusinessError>;

const OWNER: &str = "owner-1-token-0001";
const NEW_OWNER: &str = "owner-2-token-0002";
const PAYLOAD: &str = "{\"b\":1,\"a\":2,\"target_company_id\":\"company-1\"}";
const DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"b\",\"to\":\"e\",\"kind\":\"next\"}]}";

fn business(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(error) => panic!("expected business error, got {error:?}"),
    }
}

fn scope(company_id: &str, run_key: &str) -> GraphRunScope {
    GraphRunScope {
        company: CompanyId::new(company_id).unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    }
}

fn intent(scope: &GraphRunScope, payload: &str) -> GraphOutboxIntent {
    GraphOutboxIntent {
        scope: scope.clone(),
        node_id: "a".to_owned(),
        step_key: "k-a".to_owned(),
        event_type: "finance.graph.stepped".to_owned(),
        command_id: "cmd-a".to_owned(),
        payload: payload.to_owned(),
    }
}

async fn migrate(pool: &DatabasePool) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
}

async fn db_now(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar("SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint")
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn prepare(pool: &DatabasePool, run_key: &str) -> (GraphRunScope, u64) {
    prepare_in_company(pool, "company-1", run_key).await
}

async fn prepare_in_company(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
) -> (GraphRunScope, u64) {
    let run_scope = scope(company_id, run_key);
    let company = CompanyId::new(company_id).unwrap();
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let revisions = PgGraphRevisionStore::new();
        let revision = GraphRevision {
            company: company.clone(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            version: 1,
            document: GraphDocument::parse(DOC).unwrap(),
            created_by: UserId::new("user-1").unwrap(),
            created_at: 100,
        };
        match revisions
            .insert_revision(&mut *tx, &revision)
            .await
            .unwrap()
        {
            GraphRevisionInsert::Inserted => {
                revisions
                    .activate(
                        &mut *tx,
                        ActivateArgs {
                            company: &company,
                            product: "finance",
                            workflow: "approve",
                            target_version: 1,
                            expected_pointer: 0,
                            now: 100,
                        },
                    )
                    .await
                    .unwrap();
            }
            GraphRevisionInsert::Replayed => {
                assert!(
                    revisions
                        .active(&mut *tx, &company, "finance", "approve")
                        .await
                        .unwrap()
                        .is_some()
                );
            }
        }
        tx.commit().await.unwrap();
    }
    let now = db_now(pool).await;
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        store.start(&mut *tx, &run_scope, "s", now).await.unwrap();
        tx.commit().await.unwrap();
    }
    let now = db_now(pool).await;
    let leased = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        let run = store
            .acquire_lease(&mut *tx, &run_scope, OWNER, now, now + 600_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let now = db_now(pool).await;
    let stepped = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        let run = store
            .complete_step(
                &mut *tx,
                RunCompleteStepArgs {
                    scope: &run_scope,
                    owner_token: OWNER,
                    expected_revision: leased.checkpoint.revision(),
                    node_id: "s",
                    step_key: "k-s",
                    output: "out-s",
                    next_node: Some("a"),
                    now,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    (run_scope, stepped.checkpoint.revision())
}

async fn complete_on(
    pool: &DatabasePool,
    run_scope: &GraphRunScope,
    revision: u64,
    node_id: &str,
    step_key: &str,
    output: &str,
    next_node: Option<&str>,
) -> GraphRun {
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphRunStore::new();
    let run = store
        .complete_step(
            &mut *tx,
            RunCompleteStepArgs {
                scope: run_scope,
                owner_token: OWNER,
                expected_revision: revision,
                node_id,
                step_key,
                output,
                next_node,
                now,
            },
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    run
}

async fn seed_edition(pool: &DatabasePool, company_id: &str, edition: &str) {
    let now = db_now(pool).await;
    sqlx::query(
        "INSERT INTO deployment_editions(company_id,edition,version,created_at,updated_at) \
         VALUES($1,$2,1,$3,$3) ON CONFLICT(company_id) DO UPDATE \
         SET edition=EXCLUDED.edition,version=deployment_editions.version+1,updated_at=EXCLUDED.updated_at",
    )
    .bind(company_id)
    .bind(edition)
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn record_attempt(
    pool: &DatabasePool,
    value: &GraphOutboxIntent,
    expected_revision: u64,
    now: i64,
) -> Result<Recorded, Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphRunStore::new();
    let result = record(
        &store,
        &mut *tx,
        value,
        OWNER,
        expected_revision,
        "out-a",
        Some("b"),
        now,
    )
    .await;
    match result {
        Ok(recorded) => {
            tx.commit().await.unwrap();
            Ok(recorded)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

fn stored_of(recorded: &Recorded) -> StoredIntent {
    match recorded {
        Recorded::Started { intent, .. } | Recorded::Replayed { intent, .. } => intent.clone(),
    }
}

async fn stored(pool: &DatabasePool, scope: &GraphRunScope, id: &str) -> Option<StoredIntent> {
    let mut connection = pool.raw().acquire().await.unwrap();
    load_intent(&mut *connection, scope, id).await.unwrap()
}

async fn published_at(pool: &DatabasePool, id: &str) -> Option<i64> {
    let row: Option<Option<i64>> =
        sqlx::query_scalar("SELECT published_at FROM outbox_events WHERE id=$1")
            .bind(id)
            .fetch_optional(pool.raw())
            .await
            .unwrap();
    row.flatten()
}

async fn processed_at(pool: &DatabasePool, id: &str) -> Option<i64> {
    let row: Option<Option<i64>> =
        sqlx::query_scalar("SELECT processed_at FROM outbox_events WHERE id=$1")
            .bind(id)
            .fetch_optional(pool.raw())
            .await
            .unwrap();
    row.flatten()
}

async fn claim_fence(pool: &DatabasePool, id: &str) -> i64 {
    sqlx::query_scalar("SELECT graph_claim_fence FROM outbox_events WHERE id=$1")
        .bind(id)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn outbox_count(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM outbox_events")
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn step_count(pool: &DatabasePool, run_key: &str, node_id: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM workflow_graph_run_steps WHERE run_key=$1 AND node_id=$2",
    )
    .bind(run_key)
    .bind(node_id)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn seed_intent(pool: &DatabasePool, run_key: &str) -> (GraphRunScope, StoredIntent) {
    migrate(pool).await;
    let (run_scope, revision) = prepare(pool, run_key).await;
    let value = intent(&run_scope, PAYLOAD);
    let now = db_now(pool).await;
    let recorded = record_attempt(pool, &value, revision, now).await.unwrap();
    assert!(matches!(recorded, Recorded::Started { .. }));
    (run_scope, stored_of(&recorded))
}

#[tokio::test]
async fn concurrent_dispatch_sends_exactly_once() {
    fixture::with_database(4, |pool| async move {
        let (run_scope, value) = seed_intent(&pool, "run-1").await;
        let raw = pool.raw().clone();
        let store = PgGraphRunStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let barrier = Arc::new(tokio::sync::Barrier::new(2));
        let now = db_now(&pool).await;
        let mut handles = Vec::new();
        for token in [
            "claim-token-one-0123456789abcdef",
            "claim-token-two-0123456789abcdef",
        ] {
            let raw = raw.clone();
            let run_scope = run_scope.clone();
            let id = value.id.clone();
            let calls = Arc::clone(&calls);
            let barrier = Arc::clone(&barrier);
            handles.push(tokio::spawn(async move {
                barrier.wait().await;
                dispatch(
                    &raw,
                    &store,
                    &run_scope,
                    &id,
                    token,
                    now,
                    move |_sent: StoredIntent| {
                        let calls = Arc::clone(&calls);
                        async move {
                            calls.fetch_add(1, Ordering::SeqCst);
                            tokio::time::sleep(Duration::from_millis(250)).await;
                            Ok(())
                        }
                    },
                )
                .await
            }));
        }
        let mut sent = 0;
        let mut refused = 0;
        for handle in handles {
            match handle.await.unwrap().unwrap() {
                Dispatch::Sent(view) => {
                    assert_eq!(view.claim_token, None);
                    assert_eq!(view.claim_until, None);
                    assert_eq!(view.claim_fence, 1);
                    sent += 1;
                }
                Dispatch::Claimed(_) | Dispatch::Duplicate(_) => refused += 1,
                Dispatch::Uncertain(_) => panic!("concurrent dispatch became uncertain"),
            }
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(sent, 1);
        assert_eq!(refused, 1);
        assert!(published_at(&pool, &value.id).await.is_some());
        assert_eq!(
            processed_at(&pool, &value.id).await,
            published_at(&pool, &value.id).await
        );
        let current = stored(&pool, &run_scope, &value.id).await.unwrap();
        assert_eq!(current.claim_token, None);
        assert_eq!(current.claim_until, None);
        assert_eq!(current.claim_fence, 1);
    })
    .await;
}

#[tokio::test]
async fn lost_response_is_uncertain_until_reconciled() {
    fixture::with_database(3, |pool| async move {
        let (run_scope, value) = seed_intent(&pool, "run-1").await;
        let store = PgGraphRunStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let sender_calls = Arc::clone(&calls);
        let captured = Arc::new(std::sync::Mutex::new(None::<StoredIntent>));
        let now = db_now(&pool).await;
        let result = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-one-0123456789abcdef",
            now,
            {
                let captured = Arc::clone(&captured);
                move |sent: StoredIntent| {
                    let sender_calls = Arc::clone(&sender_calls);
                    async move {
                        *captured.lock().unwrap() = Some(sent);
                        sender_calls.fetch_add(1, Ordering::SeqCst);
                        Err(BusinessError::new(
                            FailureKind::Unavailable,
                            "SENDER_LOST",
                            "The sender response was lost.",
                        ))
                    }
                }
            },
        )
        .await;
        let error = match result {
            Ok(outcome) => panic!("lost response unexpectedly dispatched: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "SENDER_LOST");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(published_at(&pool, &value.id).await, None);
        let mut holder = captured.lock().unwrap().clone().unwrap();
        assert_eq!(holder.claim_token, None);
        assert_eq!(holder.claim_until, None);
        assert_eq!(holder.claim_fence, 1);
        holder.claim_token = Some("claim-token-one-0123456789abcdef".to_owned());
        let uncertain = stored(&pool, &run_scope, &value.id).await.unwrap();
        assert!(uncertain.uncertain_at.is_some());
        assert_eq!(uncertain.claim_token, None);
        assert_eq!(uncertain.claim_until, None);
        assert_eq!(uncertain.claim_fence, 1);
        let fence: i64 =
            sqlx::query_scalar("SELECT graph_claim_fence FROM outbox_events WHERE id=$1")
                .bind(&value.id)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(fence, 1);
        let retry_calls = Arc::clone(&calls);
        let retried = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-two-0123456789abcdef",
            now + 1_000,
            move |_sent: StoredIntent| {
                let retry_calls = Arc::clone(&retry_calls);
                async move {
                    retry_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(retried, Dispatch::Uncertain(_)));
        if let Dispatch::Uncertain(view) = &retried {
            assert_eq!(view.claim_token, None);
            assert_eq!(view.claim_until, None);
            assert_eq!(view.claim_fence, 1);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let mut stale = holder.clone();
        stale.claim_token = Some("claim-token-other-0123456789abc".to_owned());
        let error = match reconcile(pool.raw(), &store, &run_scope, &stale, true, now + 2_000).await
        {
            Ok(outcome) => panic!("stale token unexpectedly reconciled: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_CLAIM_LOST");
        let mut forged = holder.clone();
        forged.payload = serde_json::json!({"a": 9, "b": 1, "target_company_id": "company-1"});
        let error =
            match reconcile(pool.raw(), &store, &run_scope, &forged, true, now + 2_000).await {
                Ok(outcome) => panic!("forged payload unexpectedly reconciled: {outcome:?}"),
                Err(error) => business(error),
            };
        assert_eq!(error.code, "GRAPH_OUTBOX_PAYLOAD_CONFLICT");
        let mut forged_fence = holder.clone();
        forged_fence.claim_fence += 1;
        let error = match reconcile(
            pool.raw(),
            &store,
            &run_scope,
            &forged_fence,
            true,
            now + 2_000,
        )
        .await
        {
            Ok(outcome) => panic!("forged fence unexpectedly reconciled: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_CLAIM_LOST");
        let error = match reconcile(
            pool.raw(),
            &store,
            &run_scope,
            &uncertain,
            true,
            now + 2_000,
        )
        .await
        {
            Ok(outcome) => panic!("redacted view unexpectedly reconciled: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_CLAIM_LOST");
        let mut expected = holder.clone();
        expected.claim_token = None;
        expected.claim_until = None;
        expected.uncertain_at = None;
        assert_eq!(
            reconcile(pool.raw(), &store, &run_scope, &holder, true, now + 3_000)
                .await
                .unwrap(),
            Reconciled::Delivered(expected)
        );
        assert!(published_at(&pool, &value.id).await.is_some());
        let again_calls = Arc::clone(&calls);
        let again = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-three-0123456789abcd",
            now + 4_000,
            move |_sent: StoredIntent| {
                let again_calls = Arc::clone(&again_calls);
                async move {
                    again_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(again, Dispatch::Duplicate(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    })
    .await;
}

#[tokio::test]
async fn confirmed_remote_action_persist_failure_reconciles_without_duplicate() {
    fixture::with_database(4, |pool| async move {
        let (run_scope, value) = seed_intent(&pool, "run-1").await;
        let store = PgGraphRunStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let captured = Arc::new(std::sync::Mutex::new(None::<StoredIntent>));
        let now = db_now(&pool).await;
        let sender_raw = pool.raw().clone();
        let sender_calls = Arc::clone(&calls);
        let result = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-one-0123456789abcdef",
            now,
            {
                let captured = Arc::clone(&captured);
                move |sent: StoredIntent| {
                    let sender_calls = Arc::clone(&sender_calls);
                    async move {
                        *captured.lock().unwrap() = Some(sent.clone());
                        sender_calls.fetch_add(1, Ordering::SeqCst);
                        sqlx::query(
                            "UPDATE outbox_events \
                             SET graph_claim_until=(extract(epoch FROM clock_timestamp()) * 1000)::bigint-1000 \
                             WHERE id=$1",
                        )
                        .bind(&sent.id)
                        .execute(&sender_raw)
                        .await
                        .unwrap();
                        Ok(())
                    }
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(result, Dispatch::Uncertain(_)));
        if let Dispatch::Uncertain(view) = &result {
            assert_eq!(view.id, value.id);
            assert_eq!(view.claim_token, None);
            assert_eq!(view.claim_until, None);
            assert_eq!(view.claim_fence, 1);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(published_at(&pool, &value.id).await, None);
        assert_eq!(processed_at(&pool, &value.id).await, None);
        assert_eq!(claim_fence(&pool, &value.id).await, 1);
        let mut holder = captured.lock().unwrap().clone().unwrap();
        assert_eq!(holder.id, value.id);
        assert_eq!(holder.payload, value.payload);
        assert_eq!(holder.claim_token, None);
        assert_eq!(holder.claim_until, None);
        assert_eq!(holder.claim_fence, 1);
        holder.claim_token = Some("claim-token-one-0123456789abcdef".to_owned());
        let uncertain = stored(&pool, &run_scope, &value.id).await.unwrap();
        assert!(uncertain.uncertain_at.is_some());
        assert_eq!(uncertain.claim_token, None);
        assert_eq!(uncertain.claim_until, None);
        assert_eq!(uncertain.claim_fence, 1);
        let retry_calls = Arc::clone(&calls);
        let retried = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-two-0123456789abcdef",
            now + 1_000,
            move |_sent: StoredIntent| {
                let retry_calls = Arc::clone(&retry_calls);
                async move {
                    retry_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(retried, Dispatch::Uncertain(_)));
        if let Dispatch::Uncertain(view) = &retried {
            assert_eq!(view.claim_token, None);
            assert_eq!(view.claim_until, None);
            assert_eq!(view.claim_fence, 1);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        for foreign in [scope("company-2", "run-1"), scope("company-1", "run-other")] {
            let error =
                match reconcile(pool.raw(), &store, &foreign, &holder, true, now + 2_000).await {
                    Ok(outcome) => panic!("foreign scope unexpectedly reconciled: {outcome:?}"),
                    Err(error) => business(error),
                };
            assert_eq!(error.code, "GRAPH_OUTBOX_SOURCE_INVALID");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
        assert_eq!(published_at(&pool, &value.id).await, None);
        assert_eq!(claim_fence(&pool, &value.id).await, 1);
        assert!(stored(&pool, &run_scope, &value.id)
            .await
            .unwrap()
            .uncertain_at
            .is_some());
        let mut wrong_token = holder.clone();
        wrong_token.claim_token = Some("claim-token-nine-0123456789abcdef".to_owned());
        let error = match reconcile(pool.raw(), &store, &run_scope, &wrong_token, true, now + 3_000)
            .await
        {
            Ok(outcome) => panic!("wrong token unexpectedly reconciled: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_CLAIM_LOST");
        assert_eq!(error.kind, FailureKind::Conflict);
        let mut wrong_fence = holder.clone();
        wrong_fence.claim_fence += 1;
        let error = match reconcile(pool.raw(), &store, &run_scope, &wrong_fence, true, now + 3_000)
            .await
        {
            Ok(outcome) => panic!("wrong fence unexpectedly reconciled: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_CLAIM_LOST");
        assert_eq!(error.kind, FailureKind::Conflict);
        let mut forged = holder.clone();
        forged.payload = serde_json::json!({"a": 9, "b": 1, "target_company_id": "company-1"});
        let error = match reconcile(pool.raw(), &store, &run_scope, &forged, true, now + 3_000).await
        {
            Ok(outcome) => panic!("forged payload unexpectedly reconciled: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_PAYLOAD_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(published_at(&pool, &value.id).await, None);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let mut expected = holder.clone();
        expected.claim_token = None;
        expected.claim_until = None;
        expected.uncertain_at = None;
        assert_eq!(
            reconcile(pool.raw(), &store, &run_scope, &holder, true, now + 4_000)
                .await
                .unwrap(),
            Reconciled::Delivered(expected)
        );
        let published = published_at(&pool, &value.id).await.unwrap();
        assert_eq!(processed_at(&pool, &value.id).await, Some(published));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let duplicate = reconcile(pool.raw(), &store, &run_scope, &holder, true, now + 5_000)
            .await
            .unwrap();
        assert!(matches!(duplicate, Reconciled::Duplicate(_)));
        let error = match reconcile(
            pool.raw(),
            &store,
            &scope("company-2", "run-1"),
            &holder,
            true,
            now + 6_000,
        )
        .await
        {
            Ok(outcome) => panic!("foreign terminal reconcile unexpectedly allowed: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_SOURCE_INVALID");
        assert_eq!(error.kind, FailureKind::Unavailable);
        let again_calls = Arc::clone(&calls);
        let again = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-three-0123456789abcd",
            now + 7_000,
            move |_sent: StoredIntent| {
                let again_calls = Arc::clone(&again_calls);
                async move {
                    again_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(again, Dispatch::Duplicate(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(published_at(&pool, &value.id).await, Some(published));
        assert_eq!(claim_fence(&pool, &value.id).await, 1);
    })
    .await;
}

#[tokio::test]
async fn retry_cannot_bypass_scope() {
    fixture::with_database(3, |pool| async move {
        let (run_scope, value) = seed_intent(&pool, "run-1").await;
        let store = PgGraphRunStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let now = db_now(&pool).await;
        for foreign in [scope("company-2", "run-1"), scope("company-1", "run-other")] {
            let sender_calls = Arc::clone(&calls);
            let result = dispatch(
                pool.raw(),
                &store,
                &foreign,
                &value.id,
                "claim-token-one-0123456789abcdef",
                now,
                move |_sent: StoredIntent| {
                    let sender_calls = Arc::clone(&sender_calls);
                    async move {
                        sender_calls.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    }
                },
            )
            .await;
            let error = match result {
                Ok(outcome) => panic!("foreign scope unexpectedly dispatched: {outcome:?}"),
                Err(error) => business(error),
            };
            assert_eq!(error.code, "GRAPH_OUTBOX_SOURCE_INVALID");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let current = stored(&pool, &run_scope, &value.id).await.unwrap();
        assert_eq!(current.claim_token, None);
        assert_eq!(current.claim_until, None);
        assert_eq!(current.uncertain_at, None);
        assert_eq!(published_at(&pool, &value.id).await, None);
        let sender_calls = Arc::clone(&calls);
        let sent = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-one-0123456789abcdef",
            now + 1_000,
            move |_sent: StoredIntent| {
                let sender_calls = Arc::clone(&sender_calls);
                async move {
                    sender_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(sent, Dispatch::Sent(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    })
    .await;
}

#[tokio::test]
async fn duplicate_mismatch_denied_at_record() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (run_scope, revision) = prepare(&pool, "run-1").await;
        let value = intent(&run_scope, PAYLOAD);
        let now = db_now(&pool).await;
        let started = record_attempt(&pool, &value, revision, now).await.unwrap();
        let stored_value = stored_of(&started);
        assert_eq!(stored_value.id, plan(&value).unwrap().id);
        let replayed = record_attempt(&pool, &value, revision, now + 1_000)
            .await
            .unwrap();
        assert!(matches!(replayed, Recorded::Replayed { .. }));
        assert_eq!(stored_of(&replayed), stored_value);
        let mut conflicting = value.clone();
        conflicting.payload = "{\"a\":3,\"target_company_id\":\"company-1\"}".to_owned();
        assert_eq!(plan(&conflicting).unwrap().id, stored_value.id);
        assert_ne!(plan(&conflicting).unwrap().payload, stored_value.payload);
        let result = record_attempt(&pool, &conflicting, revision, now + 2_000).await;
        let error = match result {
            Ok(recorded) => panic!("conflicting duplicate unexpectedly recorded: {recorded:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_PAYLOAD_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(outbox_count(&pool).await, 1);
        assert_eq!(step_count(&pool, "run-1", "a").await, 1);
        assert_eq!(
            stored(&pool, &run_scope, &stored_value.id).await.unwrap(),
            stored_value
        );
    })
    .await;
}

#[tokio::test]
async fn rollback_never_sends() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        let (run_scope, revision) = prepare(&pool, "run-1").await;
        let value = intent(&run_scope, PAYLOAD);
        let planned_id = plan(&value).unwrap().id;
        let now = db_now(&pool).await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let recorded = record(
                &store,
                &mut *tx,
                &value,
                OWNER,
                revision,
                "out-a",
                Some("b"),
                now,
            )
            .await
            .unwrap();
            assert!(matches!(recorded, Recorded::Started { .. }));
            tx.rollback().await.unwrap();
        }
        assert_eq!(stored(&pool, &run_scope, &planned_id).await, None);
        assert_eq!(outbox_count(&pool).await, 0);
        assert_eq!(step_count(&pool, "run-1", "a").await, 0);
        let calls = Arc::new(AtomicUsize::new(0));
        let sender_calls = Arc::clone(&calls);
        let store = PgGraphRunStore::new();
        let result = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &planned_id,
            "claim-token-one-0123456789abcdef",
            now + 1_000,
            move |_sent: StoredIntent| {
                let sender_calls = Arc::clone(&sender_calls);
                async move {
                    sender_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await;
        let error = match result {
            Ok(outcome) => panic!("rolled back intent unexpectedly dispatched: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    })
    .await;
}

#[tokio::test]
async fn foreign_scope_with_same_run_key_cannot_dispatch() {
    fixture::with_database(4, |pool| async move {
        let (run_scope, value) = seed_intent(&pool, "run-1").await;
        let (foreign_scope, foreign_revision) =
            prepare_in_company(&pool, "company-2", "run-1").await;
        let foreign_run = complete_on(
            &pool,
            &foreign_scope,
            foreign_revision,
            "a",
            "k-a",
            "out-a",
            Some("b"),
        )
        .await;
        assert_eq!(foreign_run.cursor_seq, value.aggregate_version);
        let store = PgGraphRunStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let sender_calls = Arc::clone(&calls);
        let now = db_now(&pool).await;
        let result = dispatch(
            pool.raw(),
            &store,
            &foreign_scope,
            &value.id,
            "claim-token-one-0123456789abcdef",
            now,
            move |_sent: StoredIntent| {
                let sender_calls = Arc::clone(&sender_calls);
                async move {
                    sender_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await;
        let error = match result {
            Ok(outcome) => {
                panic!("same run_key foreign scope unexpectedly dispatched: {outcome:?}")
            }
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_SOURCE_INVALID");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let current = stored(&pool, &run_scope, &value.id).await.unwrap();
        assert_eq!(current.claim_fence, 0);
        assert_eq!(current.claim_token, None);
        assert_eq!(published_at(&pool, &value.id).await, None);
        assert_eq!(processed_at(&pool, &value.id).await, None);
        let sender_calls = Arc::clone(&calls);
        let sent = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-one-0123456789abcdef",
            now + 1_000,
            move |_sent: StoredIntent| {
                let sender_calls = Arc::clone(&sender_calls);
                async move {
                    sender_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(sent, Dispatch::Sent(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    })
    .await;
}

#[tokio::test]
async fn cross_company_requires_enterprise_at_record_and_dispatch() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        let (run_scope, revision) = prepare(&pool, "run-1").await;
        let cross = intent(
            &run_scope,
            "{\"a\":2,\"b\":1,\"target_company_id\":\"company-2\"}",
        );
        let now = db_now(&pool).await;
        let error = match record_attempt(&pool, &cross, revision, now).await {
            Ok(recorded) => panic!("cross-company record unexpectedly allowed: {recorded:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_ENTITLEMENT_ENTERPRISE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(step_count(&pool, "run-1", "a").await, 0);
        assert_eq!(outbox_count(&pool).await, 0);
        seed_edition(&pool, "company-1", "enterprise").await;
        let started = record_attempt(&pool, &cross, revision, now + 1_000)
            .await
            .unwrap();
        assert!(matches!(started, Recorded::Started { .. }));
        let value = stored_of(&started);
        seed_edition(&pool, "company-1", "community").await;
        let store = PgGraphRunStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let sender_calls = Arc::clone(&calls);
        let error = match dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-one-0123456789abcdef",
            now + 2_000,
            move |_sent: StoredIntent| {
                let sender_calls = Arc::clone(&sender_calls);
                async move {
                    sender_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await
        {
            Ok(outcome) => panic!("revoked cross-company dispatch unexpectedly sent: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_ENTITLEMENT_ENTERPRISE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(published_at(&pool, &value.id).await, None);
        seed_edition(&pool, "company-1", "enterprise").await;
        let sender_calls = Arc::clone(&calls);
        let sent = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-one-0123456789abcdef",
            now + 3_000,
            move |_sent: StoredIntent| {
                let sender_calls = Arc::clone(&sender_calls);
                async move {
                    sender_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(sent, Dispatch::Sent(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(published_at(&pool, &value.id).await.is_some());
        assert_eq!(
            processed_at(&pool, &value.id).await,
            published_at(&pool, &value.id).await
        );
    })
    .await;
}

#[tokio::test]
async fn bare_connection_record_and_missing_binding_denied() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        let (run_scope, revision) = prepare(&pool, "run-1").await;
        let value = intent(&run_scope, PAYLOAD);
        let now = db_now(&pool).await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let store = PgGraphRunStore::new();
            let result = record(
                &store,
                &mut *connection,
                &value,
                OWNER,
                revision,
                "out-a",
                Some("b"),
                now,
            )
            .await;
            let error = match result {
                Ok(recorded) => panic!("bare-connection record unexpectedly allowed: {recorded:?}"),
                Err(error) => business(error),
            };
            assert_eq!(error.code, "GRAPH_OUTBOX_INVALID");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        assert_eq!(outbox_count(&pool).await, 0);
        assert_eq!(step_count(&pool, "run-1", "a").await, 0);
        let unbound = intent(&run_scope, "{\"a\":2,\"b\":1}");
        let error = match record_attempt(&pool, &unbound, revision, now + 1_000).await {
            Ok(recorded) => panic!("unbound record unexpectedly allowed: {recorded:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_ENTITLEMENT_BINDING_MISSING");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(outbox_count(&pool).await, 0);
        assert_eq!(step_count(&pool, "run-1", "a").await, 0);
    })
    .await;
}

#[tokio::test]
async fn reconcile_release_allows_redispatch() {
    fixture::with_database(4, |pool| async move {
        let (run_scope, value) = seed_intent(&pool, "run-1").await;
        let store = PgGraphRunStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let captured = Arc::new(std::sync::Mutex::new(None::<StoredIntent>));
        let now = db_now(&pool).await;
        let sender_calls = Arc::clone(&calls);
        let result = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-one-0123456789abcdef",
            now,
            {
                let captured = Arc::clone(&captured);
                move |sent: StoredIntent| {
                    let sender_calls = Arc::clone(&sender_calls);
                    async move {
                        *captured.lock().unwrap() = Some(sent);
                        sender_calls.fetch_add(1, Ordering::SeqCst);
                        Err(BusinessError::new(
                            FailureKind::Unavailable,
                            "SENDER_LOST",
                            "The sender response was lost.",
                        ))
                    }
                }
            },
        )
        .await;
        assert!(result.is_err());
        let mut holder = captured.lock().unwrap().clone().unwrap();
        assert_eq!(holder.claim_token, None);
        holder.claim_token = Some("claim-token-one-0123456789abcdef".to_owned());
        let released = reconcile(pool.raw(), &store, &run_scope, &holder, false, now + 1_000)
            .await
            .unwrap();
        let released_intent = match &released {
            Reconciled::Released(intent) => intent.clone(),
            other => panic!("expected release, got {other:?}"),
        };
        assert_eq!(released_intent.claim_token, None);
        assert_eq!(released_intent.uncertain_at, None);
        assert_eq!(published_at(&pool, &value.id).await, None);
        let sender_calls = Arc::clone(&calls);
        let sent = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-two-0123456789abcdef",
            now + 2_000,
            move |_sent: StoredIntent| {
                let sender_calls = Arc::clone(&sender_calls);
                async move {
                    sender_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(sent, Dispatch::Sent(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(published_at(&pool, &value.id).await.is_some());
    })
    .await;
}

#[tokio::test]
async fn slow_sender_expiry_and_dead_letter_never_resend() {
    fixture::with_database(4, |pool| async move {
        let (run_scope, value) = seed_intent(&pool, "run-1").await;
        let store = PgGraphRunStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let now = db_now(&pool).await;
        let raw = pool.raw().clone();
        let first_scope = run_scope.clone();
        let first_id = value.id.clone();
        let first_calls = Arc::clone(&calls);
        let handle = tokio::spawn(async move {
            let store = PgGraphRunStore::new();
            dispatch(
                &raw,
                &store,
                &first_scope,
                &first_id,
                "claim-token-one-0123456789abcdef",
                now,
                move |_sent: StoredIntent| {
                    let first_calls = Arc::clone(&first_calls);
                    async move {
                        first_calls.fetch_add(1, Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_millis(600)).await;
                        Ok(())
                    }
                },
            )
            .await
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        let probe_calls = Arc::new(AtomicUsize::new(0));
        let sender_calls = Arc::clone(&probe_calls);
        let probe = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-two-0123456789abcdef",
            now + 200_000,
            move |_sent: StoredIntent| {
                let sender_calls = Arc::clone(&sender_calls);
                async move {
                    sender_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        match &probe {
            Dispatch::Claimed(view) => assert_eq!(view.claim_token, None),
            other => panic!("live claim probe unexpectedly sent: {other:?}"),
        }
        assert_eq!(probe_calls.load(Ordering::SeqCst), 0);
        let first = handle.await.unwrap().unwrap();
        assert!(matches!(first, Dispatch::Sent(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let (second_scope, second) = seed_intent(&pool, "run-2").await;
        sqlx::query("UPDATE outbox_events SET dead_letter_at=123 WHERE id=$1")
            .bind(&second.id)
            .execute(pool.raw())
            .await
            .unwrap();
        let dead_calls = Arc::new(AtomicUsize::new(0));
        let sender_calls = Arc::clone(&dead_calls);
        let dup = dispatch(
            pool.raw(),
            &store,
            &second_scope,
            &second.id,
            "claim-token-one-0123456789abcdef",
            db_now(&pool).await,
            move |_sent: StoredIntent| {
                let sender_calls = Arc::clone(&sender_calls);
                async move {
                    sender_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(dup, Dispatch::Duplicate(_)));
        assert_eq!(dead_calls.load(Ordering::SeqCst), 0);
        assert_eq!(published_at(&pool, &second.id).await, None);
    })
    .await;
}

#[tokio::test]
async fn stale_version_and_foreign_command_never_send() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        let (run_scope, revision) = prepare(&pool, "run-1").await;
        let value = intent(&run_scope, PAYLOAD);
        let now = db_now(&pool).await;
        let started = record_attempt(&pool, &value, revision, now).await.unwrap();
        let revision_after = match &started {
            Recorded::Started { run, .. } => run.checkpoint.revision(),
            other => panic!("expected start, got {other:?}"),
        };
        let mut foreign_command = value.clone();
        foreign_command.command_id = "cmd-b".to_owned();
        let error = match record_attempt(&pool, &foreign_command, revision_after, now + 1_000).await
        {
            Ok(recorded) => panic!("foreign command replay unexpectedly allowed: {recorded:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_PAYLOAD_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        complete_on(
            &pool,
            &run_scope,
            revision_after,
            "b",
            "k-b",
            "out-b",
            Some("e"),
        )
        .await;
        let stored_value = stored_of(&started);
        let store = PgGraphRunStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let sender_calls = Arc::clone(&calls);
        let error = match dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &stored_value.id,
            "claim-token-one-0123456789abcdef",
            now + 2_000,
            move |_sent: StoredIntent| {
                let sender_calls = Arc::clone(&sender_calls);
                async move {
                    sender_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await
        {
            Ok(outcome) => panic!("stale intent unexpectedly dispatched: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_STALE_VERSION");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(published_at(&pool, &stored_value.id).await, None);
    })
    .await;
}

#[tokio::test]
async fn load_intent_is_scoped_and_redacted() {
    fixture::with_database(3, |pool| async move {
        let (run_scope, value) = seed_intent(&pool, "run-1").await;
        let own = stored(&pool, &run_scope, &value.id).await.unwrap();
        assert_eq!(own.claim_token, None);
        assert_eq!(own.claim_until, None);
        assert_eq!(own.claim_fence, 0);
        assert_eq!(own.payload, value.payload);
        assert_eq!(
            stored(&pool, &scope("company-2", "run-1"), &value.id).await,
            None
        );
        assert_eq!(
            stored(&pool, &scope("company-1", "run-other"), &value.id).await,
            None
        );
    })
    .await;
}

#[tokio::test]
async fn record_replay_after_downgrade_skips_entitlement() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        let (run_scope, revision) = prepare(&pool, "run-1").await;
        seed_edition(&pool, "company-1", "enterprise").await;
        let cross = intent(
            &run_scope,
            "{\"a\":2,\"b\":1,\"target_company_id\":\"company-2\"}",
        );
        let now = db_now(&pool).await;
        let started = record_attempt(&pool, &cross, revision, now).await.unwrap();
        assert!(matches!(started, Recorded::Started { .. }));
        let value = stored_of(&started);
        seed_edition(&pool, "company-1", "community").await;
        let replayed = record_attempt(&pool, &cross, revision, now + 1_000)
            .await
            .unwrap();
        assert!(matches!(replayed, Recorded::Replayed { .. }));
        assert_eq!(stored_of(&replayed), value);
        assert_eq!(step_count(&pool, "run-1", "a").await, 1);
        let store = PgGraphRunStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let sender_calls = Arc::clone(&calls);
        let error = match dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-one-0123456789abcdef",
            now + 2_000,
            move |_sent: StoredIntent| {
                let sender_calls = Arc::clone(&sender_calls);
                async move {
                    sender_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await
        {
            Ok(outcome) => panic!("downgraded dispatch unexpectedly sent: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_ENTITLEMENT_ENTERPRISE_REQUIRED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    })
    .await;
}

#[tokio::test]
async fn record_replay_binding_mismatch_denied() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        let (run_scope, revision) = prepare(&pool, "run-1").await;
        let value = intent(&run_scope, PAYLOAD);
        let planned = plan(&value).unwrap();
        let now = db_now(&pool).await;
        sqlx::query(
            "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at,next_attempt_at) \
             VALUES($1,$2,$3,$4,$5,1,$6,$7,9007199254740991)",
        )
        .bind(&planned.id)
        .bind(&planned.command_id)
        .bind(&planned.event_type)
        .bind("graph_run")
        .bind("gxs:foreignforeignforeignforeign")
        .bind(planned.payload.to_string())
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
        let error = match record_attempt(&pool, &value, revision, now + 1_000).await {
            Ok(recorded) => panic!("foreign-bound replay unexpectedly allowed: {recorded:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_SOURCE_INVALID");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(step_count(&pool, "run-1", "a").await, 0);
        assert_eq!(outbox_count(&pool).await, 1);
    })
    .await;
}

#[tokio::test]
async fn concurrent_record_same_intent_starts_once() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        let (run_scope, revision) = prepare(&pool, "run-1").await;
        let value = intent(&run_scope, PAYLOAD);
        let now = db_now(&pool).await;
        let raw = pool.raw().clone();
        let barrier = Arc::new(tokio::sync::Barrier::new(2));
        let mut handles = Vec::new();
        for _ in 0..2 {
            let raw = raw.clone();
            let item = value.clone();
            let barrier = Arc::clone(&barrier);
            handles.push(tokio::spawn(async move {
                barrier.wait().await;
                let mut connection = raw.acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                let store = PgGraphRunStore::new();
                let result = record(
                    &store,
                    &mut *tx,
                    &item,
                    OWNER,
                    revision,
                    "out-a",
                    Some("b"),
                    now,
                )
                .await;
                match result {
                    Ok(Recorded::Started { .. }) => {
                        tx.commit().await.unwrap();
                        "started"
                    }
                    Ok(Recorded::Replayed { .. }) => {
                        tx.commit().await.unwrap();
                        "replayed"
                    }
                    Err(error) => {
                        tx.rollback().await.unwrap();
                        match error {
                            Error::Business(error) => error.code,
                            Error::Persistence(_) => "persistence",
                        }
                    }
                }
            }));
        }
        let mut outcomes = Vec::new();
        for handle in handles {
            outcomes.push(handle.await.unwrap());
        }
        assert_eq!(
            outcomes.iter().filter(|item| **item == "started").count(),
            1
        );
        assert_eq!(outbox_count(&pool).await, 1);
        assert_eq!(step_count(&pool, "run-1", "a").await, 1);
    })
    .await;
}

#[tokio::test]
async fn reconcile_foreign_scope_terminal_denied() {
    fixture::with_database(4, |pool| async move {
        let (run_scope, value) = seed_intent(&pool, "run-1").await;
        let store = PgGraphRunStore::new();
        let captured = Arc::new(std::sync::Mutex::new(None::<StoredIntent>));
        let now = db_now(&pool).await;
        let sent = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-one-0123456789abcdef",
            now,
            {
                let captured = Arc::clone(&captured);
                move |view: StoredIntent| async move {
                    *captured.lock().unwrap() = Some(view);
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(sent, Dispatch::Sent(_)));
        let mut holder = captured.lock().unwrap().clone().unwrap();
        holder.claim_token = Some("claim-token-one-0123456789abcdef".to_owned());
        let duplicate = reconcile(pool.raw(), &store, &run_scope, &holder, true, now + 1_000)
            .await
            .unwrap();
        assert!(matches!(duplicate, Reconciled::Duplicate(_)));
        let foreign = scope("company-2", "run-1");
        let error = match reconcile(pool.raw(), &store, &foreign, &holder, true, now + 2_000).await
        {
            Ok(outcome) => panic!("foreign terminal reconcile unexpectedly allowed: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_SOURCE_INVALID");
        assert_eq!(error.kind, FailureKind::Unavailable);
    })
    .await;
}

#[tokio::test]
async fn reconcile_stale_version_denied_and_short_token_never_sends() {
    fixture::with_database(4, |pool| async move {
        let (run_scope, value) = seed_intent(&pool, "run-1").await;
        let store = PgGraphRunStore::new();
        let now = db_now(&pool).await;
        let calls = Arc::new(AtomicUsize::new(0));
        let sender_calls = Arc::clone(&calls);
        let error = match dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "short-token-1",
            now,
            move |_sent: StoredIntent| {
                let sender_calls = Arc::clone(&sender_calls);
                async move {
                    sender_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await
        {
            Ok(outcome) => panic!("short token unexpectedly dispatched: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let captured = Arc::new(std::sync::Mutex::new(None::<StoredIntent>));
        let sender_calls = Arc::clone(&calls);
        let result = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-one-0123456789abcdef",
            now + 1_000,
            {
                let captured = Arc::clone(&captured);
                move |view: StoredIntent| {
                    let sender_calls = Arc::clone(&sender_calls);
                    async move {
                        *captured.lock().unwrap() = Some(view);
                        sender_calls.fetch_add(1, Ordering::SeqCst);
                        Err(BusinessError::new(
                            FailureKind::Unavailable,
                            "SENDER_LOST",
                            "The sender response was lost.",
                        ))
                    }
                }
            },
        )
        .await;
        assert!(result.is_err());
        let mut holder = captured.lock().unwrap().clone().unwrap();
        holder.claim_token = Some("claim-token-one-0123456789abcdef".to_owned());
        let revision = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let run = store.load(&mut *tx, &run_scope).await.unwrap().unwrap();
            let revision = run.checkpoint.revision();
            tx.rollback().await.unwrap();
            revision
        };
        complete_on(&pool, &run_scope, revision, "b", "k-b", "out-b", Some("e")).await;
        let error =
            match reconcile(pool.raw(), &store, &run_scope, &holder, true, now + 2_000).await {
                Ok(outcome) => panic!("stale reconcile unexpectedly allowed: {outcome:?}"),
                Err(error) => business(error),
            };
        assert_eq!(error.code, "GRAPH_OUTBOX_STALE_VERSION");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(published_at(&pool, &value.id).await, None);
    })
    .await;
}

#[tokio::test]
async fn expired_unmarked_claim_reclaimed_and_late_settle_never_publishes() {
    fixture::with_database(4, |pool| async move {
        let (run_scope, value) = seed_intent(&pool, "run-1").await;
        let store = PgGraphRunStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let captured = Arc::new(std::sync::Mutex::new(None::<StoredIntent>));
        let now = db_now(&pool).await;
        let raw = pool.raw().clone();
        let first_scope = run_scope.clone();
        let first_id = value.id.clone();
        let first_calls = Arc::clone(&calls);
        let first_captured = Arc::clone(&captured);
        let handle = tokio::spawn(async move {
            let captured = Arc::clone(&first_captured);
            let store = PgGraphRunStore::new();
            dispatch(
                &raw,
                &store,
                &first_scope,
                &first_id,
                "claim-token-one-0123456789abcdef",
                now,
                {
                    let captured = Arc::clone(&captured);
                    move |view: StoredIntent| {
                        let first_calls = Arc::clone(&first_calls);
                        async move {
                            *captured.lock().unwrap() = Some(view);
                            first_calls.fetch_add(1, Ordering::SeqCst);
                            tokio::time::sleep(Duration::from_millis(800)).await;
                            Ok(())
                        }
                    }
                },
            )
            .await
        });
        for _ in 0..200 {
            if captured.lock().unwrap().is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(captured.lock().unwrap().is_some());
        sqlx::query(
            "UPDATE outbox_events \
             SET graph_claim_until=(extract(epoch FROM clock_timestamp()) * 1000)::bigint-1000 \
             WHERE id=$1",
        )
        .bind(&value.id)
        .execute(pool.raw())
        .await
        .unwrap();
        let second_calls = Arc::clone(&calls);
        let sent = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-two-0123456789abcdef",
            db_now(&pool).await,
            move |_sent: StoredIntent| {
                let second_calls = Arc::clone(&second_calls);
                async move {
                    second_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(sent, Dispatch::Sent(_)));
        let first = handle.await.unwrap().unwrap();
        assert!(matches!(first, Dispatch::Duplicate(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(published_at(&pool, &value.id).await.is_some());
    })
    .await;
}

#[tokio::test]
async fn downgrade_during_send_waits_for_row_hold() {
    fixture::with_database(5, |pool| async move {
        migrate(&pool).await;
        seed_edition(&pool, "company-1", "enterprise").await;
        let (run_scope, revision) = prepare(&pool, "run-1").await;
        let cross = intent(
            &run_scope,
            "{\"a\":2,\"b\":1,\"target_company_id\":\"company-2\"}",
        );
        let now = db_now(&pool).await;
        let started = record_attempt(&pool, &cross, revision, now).await.unwrap();
        let value = stored_of(&started);
        let store = PgGraphRunStore::new();
        let raw = pool.raw().clone();
        let downgrade_raw = raw.clone();
        let calls = Arc::new(AtomicUsize::new(0));
        let sender_calls = Arc::clone(&calls);
        let sent = dispatch(
            &raw,
            &store,
            &run_scope,
            &value.id,
            "claim-token-one-0123456789abcdef",
            now + 1_000,
            move |_sent: StoredIntent| {
                let sender_calls = Arc::clone(&sender_calls);
                async move {
                    sender_calls.fetch_add(1, Ordering::SeqCst);
                    let downgrade = tokio::spawn(async move {
                        let at = sqlx::query_scalar::<_, i64>(
                            "SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint",
                        )
                        .fetch_one(&downgrade_raw)
                        .await
                        .unwrap();
                        sqlx::query(
                            "INSERT INTO deployment_editions(company_id,edition,version,created_at,updated_at) \
                             VALUES('company-1','community',2,$1,$1) \
                             ON CONFLICT(company_id) DO UPDATE \
                             SET edition=EXCLUDED.edition,version=deployment_editions.version+1,updated_at=EXCLUDED.updated_at",
                        )
                        .bind(at)
                        .execute(&downgrade_raw)
                        .await
                        .unwrap();
                    });
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    drop(downgrade);
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(sent, Dispatch::Sent(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(published_at(&pool, &value.id).await.is_some());
        let mut edition = String::new();
        for _ in 0..200 {
            edition = sqlx::query_scalar(
                "SELECT edition FROM deployment_editions WHERE company_id='company-1'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            if edition == "community" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(edition, "community");
    })
    .await;
}

#[tokio::test]
async fn reconcile_after_downgrade_requires_enterprise_then_delivers() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        seed_edition(&pool, "company-1", "enterprise").await;
        let (run_scope, revision) = prepare(&pool, "run-1").await;
        let cross = intent(
            &run_scope,
            "{\"a\":2,\"b\":1,\"target_company_id\":\"company-2\"}",
        );
        let now = db_now(&pool).await;
        let started = record_attempt(&pool, &cross, revision, now).await.unwrap();
        let value = stored_of(&started);
        let store = PgGraphRunStore::new();
        let captured = Arc::new(std::sync::Mutex::new(None::<StoredIntent>));
        let result = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-one-0123456789abcdef",
            now + 1_000,
            {
                let captured = Arc::clone(&captured);
                move |view: StoredIntent| async move {
                    *captured.lock().unwrap() = Some(view);
                    Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "SENDER_LOST",
                        "The sender response was lost.",
                    ))
                }
            },
        )
        .await;
        assert!(result.is_err());
        let mut holder = captured.lock().unwrap().clone().unwrap();
        assert_eq!(holder.claim_token, None);
        holder.claim_token = Some("claim-token-one-0123456789abcdef".to_owned());
        seed_edition(&pool, "company-1", "community").await;
        let error =
            match reconcile(pool.raw(), &store, &run_scope, &holder, true, now + 2_000).await {
                Ok(outcome) => panic!("downgraded reconcile unexpectedly delivered: {outcome:?}"),
                Err(error) => business(error),
            };
        assert_eq!(error.code, "GRAPH_ENTITLEMENT_ENTERPRISE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(published_at(&pool, &value.id).await, None);
        seed_edition(&pool, "company-1", "enterprise").await;
        let delivered = reconcile(pool.raw(), &store, &run_scope, &holder, true, now + 3_000)
            .await
            .unwrap();
        assert!(matches!(delivered, Reconciled::Delivered(_)));
        assert!(published_at(&pool, &value.id).await.is_some());
    })
    .await;
}

#[tokio::test]
async fn fenced_reclaim_after_release_is_idempotent() {
    fixture::with_database(4, |pool| async move {
        let (run_scope, value) = seed_intent(&pool, "run-1").await;
        let store = PgGraphRunStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let now = db_now(&pool).await;
        let first_captured = Arc::new(std::sync::Mutex::new(None::<StoredIntent>));
        let sender_calls = Arc::clone(&calls);
        let result = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-one-0123456789abcdef",
            now,
            {
                let captured = Arc::clone(&first_captured);
                move |view: StoredIntent| {
                    let sender_calls = Arc::clone(&sender_calls);
                    async move {
                        *captured.lock().unwrap() = Some(view);
                        sender_calls.fetch_add(1, Ordering::SeqCst);
                        Err(BusinessError::new(
                            FailureKind::Unavailable,
                            "SENDER_LOST",
                            "The sender response was lost.",
                        ))
                    }
                }
            },
        )
        .await;
        assert!(result.is_err());
        let mut first = first_captured.lock().unwrap().clone().unwrap();
        assert_eq!(first.claim_token, None);
        assert_eq!(first.claim_until, None);
        assert_eq!(first.claim_fence, 1);
        first.claim_token = Some("claim-token-one-0123456789abcdef".to_owned());
        assert_eq!(claim_fence(&pool, &value.id).await, 1);
        assert_eq!(published_at(&pool, &value.id).await, None);
        let released = reconcile(pool.raw(), &store, &run_scope, &first, false, now + 1_000)
            .await
            .unwrap();
        let released_intent = match &released {
            Reconciled::Released(intent) => intent.clone(),
            other => panic!("expected release, got {other:?}"),
        };
        assert_eq!(released_intent.claim_token, None);
        assert_eq!(released_intent.claim_until, None);
        assert_eq!(released_intent.uncertain_at, None);
        assert_eq!(released_intent.claim_fence, 1);
        let error = match reconcile(pool.raw(), &store, &run_scope, &first, true, now + 2_000).await
        {
            Ok(outcome) => panic!("released holder unexpectedly reconciled: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_CLAIM_LOST");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(claim_fence(&pool, &value.id).await, 1);
        let second_captured = Arc::new(std::sync::Mutex::new(None::<StoredIntent>));
        let sender_calls = Arc::clone(&calls);
        let result = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-two-0123456789abcdef",
            now + 3_000,
            {
                let captured = Arc::clone(&second_captured);
                move |view: StoredIntent| {
                    let sender_calls = Arc::clone(&sender_calls);
                    async move {
                        *captured.lock().unwrap() = Some(view);
                        sender_calls.fetch_add(1, Ordering::SeqCst);
                        Err(BusinessError::new(
                            FailureKind::Unavailable,
                            "SENDER_LOST",
                            "The sender response was lost.",
                        ))
                    }
                }
            },
        )
        .await;
        assert!(result.is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        let mut second = second_captured.lock().unwrap().clone().unwrap();
        assert_eq!(second.claim_token, None);
        assert_eq!(second.claim_until, None);
        assert_eq!(second.claim_fence, 2);
        second.claim_token = Some("claim-token-two-0123456789abcdef".to_owned());
        assert_eq!(claim_fence(&pool, &value.id).await, 2);
        assert_eq!(published_at(&pool, &value.id).await, None);
        let probe_calls = Arc::clone(&calls);
        let probe = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-three-0123456789abcd",
            now + 4_000,
            move |_sent: StoredIntent| {
                let probe_calls = Arc::clone(&probe_calls);
                async move {
                    probe_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(probe, Dispatch::Uncertain(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        let error = match reconcile(pool.raw(), &store, &run_scope, &first, true, now + 5_000).await
        {
            Ok(outcome) => panic!("superseded holder unexpectedly reconciled: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_CLAIM_LOST");
        assert_eq!(claim_fence(&pool, &value.id).await, 2);
        assert_eq!(published_at(&pool, &value.id).await, None);
        let delivered = reconcile(pool.raw(), &store, &run_scope, &second, true, now + 6_000)
            .await
            .unwrap();
        let delivered_intent = match &delivered {
            Reconciled::Delivered(intent) => intent.clone(),
            other => panic!("expected delivery, got {other:?}"),
        };
        assert_eq!(delivered_intent.claim_token, None);
        assert_eq!(delivered_intent.claim_until, None);
        assert_eq!(delivered_intent.uncertain_at, None);
        assert_eq!(delivered_intent.claim_fence, 2);
        assert!(published_at(&pool, &value.id).await.is_some());
        assert_eq!(
            processed_at(&pool, &value.id).await,
            published_at(&pool, &value.id).await
        );
        let duplicate = reconcile(pool.raw(), &store, &run_scope, &second, true, now + 7_000)
            .await
            .unwrap();
        assert!(matches!(duplicate, Reconciled::Duplicate(_)));
        let sender_calls = Arc::clone(&calls);
        let again = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-four-0123456789abcde",
            now + 8_000,
            move |_sent: StoredIntent| {
                let sender_calls = Arc::clone(&sender_calls);
                async move {
                    sender_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(again, Dispatch::Duplicate(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(claim_fence(&pool, &value.id).await, 2);
    })
    .await;
}

#[tokio::test]
async fn fence_exhaustion_never_sends() {
    fixture::with_database(3, |pool| async move {
        let (run_scope, value) = seed_intent(&pool, "run-1").await;
        sqlx::query("UPDATE outbox_events SET graph_claim_fence=9007199254740991 WHERE id=$1")
            .bind(&value.id)
            .execute(pool.raw())
            .await
            .unwrap();
        let store = PgGraphRunStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let sender_calls = Arc::clone(&calls);
        let error = match dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-one-0123456789abcdef",
            db_now(&pool).await,
            move |_sent: StoredIntent| {
                let sender_calls = Arc::clone(&sender_calls);
                async move {
                    sender_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await
        {
            Ok(outcome) => panic!("exhausted fence unexpectedly dispatched: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_FENCE_EXHAUSTED");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(published_at(&pool, &value.id).await, None);
        assert_eq!(claim_fence(&pool, &value.id).await, 9007199254740991);
        let current = stored(&pool, &run_scope, &value.id).await.unwrap();
        assert_eq!(current.claim_token, None);
        assert_eq!(current.uncertain_at, None);
    })
    .await;
}

async fn record_attempt_with(
    pool: &DatabasePool,
    value: &GraphOutboxIntent,
    expected_revision: u64,
    output: &str,
    now: i64,
) -> Result<Recorded, Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphRunStore::new();
    let result = record(
        &store,
        &mut *tx,
        value,
        OWNER,
        expected_revision,
        output,
        Some("b"),
        now,
    )
    .await;
    match result {
        Ok(recorded) => {
            tx.commit().await.unwrap();
            Ok(recorded)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

#[tokio::test]
async fn durable_replay_contradictory_inputs_denied() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        let (run_scope, revision) = prepare(&pool, "run-1").await;
        let value = intent(&run_scope, PAYLOAD);
        let now = db_now(&pool).await;
        let started = record_attempt(&pool, &value, revision, now).await.unwrap();
        assert!(matches!(started, Recorded::Started { .. }));
        let stored_value = stored_of(&started);
        let store = PgGraphRunStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let sender_calls = Arc::clone(&calls);
        let sent = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &stored_value.id,
            "claim-token-one-0123456789abcdef",
            now + 1_000,
            move |_sent: StoredIntent| {
                let sender_calls = Arc::clone(&sender_calls);
                async move {
                    sender_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(sent, Dispatch::Sent(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let published = published_at(&pool, &stored_value.id).await.unwrap();
        assert_eq!(processed_at(&pool, &stored_value.id).await, Some(published));
        let durable = stored(&pool, &run_scope, &stored_value.id).await.unwrap();
        let replayed = record_attempt(&pool, &value, revision, now + 2_000)
            .await
            .unwrap();
        assert!(matches!(replayed, Recorded::Replayed { .. }));
        assert_eq!(stored_of(&replayed), durable);
        let mut contradictory = value.clone();
        contradictory.command_id = "cmd-b".to_owned();
        contradictory.payload = "{\"a\":9,\"b\":1,\"target_company_id\":\"company-1\"}".to_owned();
        assert_eq!(plan(&contradictory).unwrap().id, stored_value.id);
        let error =
            match record_attempt_with(&pool, &contradictory, revision, "out-other", now + 3_000)
                .await
            {
                Ok(recorded) => {
                    panic!("contradictory durable replay unexpectedly allowed: {recorded:?}")
                }
                Err(error) => business(error),
            };
        assert_eq!(error.code, "GRAPH_OUTBOX_PAYLOAD_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        let error =
            match record_attempt_with(&pool, &value, revision, "out-other", now + 4_000).await {
                Ok(recorded) => {
                    panic!("output-contradictory durable replay unexpectedly allowed: {recorded:?}")
                }
                Err(error) => business(error),
            };
        assert_eq!(error.code, "GRAPH_OUTBOX_SOURCE_INVALID");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(outbox_count(&pool).await, 1);
        assert_eq!(step_count(&pool, "run-1", "a").await, 1);
        assert_eq!(
            stored(&pool, &run_scope, &stored_value.id).await.unwrap(),
            durable
        );
        assert_eq!(published_at(&pool, &stored_value.id).await, Some(published));
        assert_eq!(processed_at(&pool, &stored_value.id).await, Some(published));
        let sender_calls = Arc::clone(&calls);
        let again = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &stored_value.id,
            "claim-token-two-0123456789abcdef",
            now + 5_000,
            move |_sent: StoredIntent| {
                let sender_calls = Arc::clone(&sender_calls);
                async move {
                    sender_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(again, Dispatch::Duplicate(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    })
    .await;
}

#[tokio::test]
async fn generic_dispatch_denies_native_field_runtime_events() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        let mut ids = Vec::new();
        for (run_key, event_type) in [
            ("run-1", "field.order.created"),
            ("run-2", "field.agreement.signed"),
        ] {
            let (run_scope, revision) = prepare(&pool, run_key).await;
            let mut value = intent(&run_scope, PAYLOAD);
            value.event_type = event_type.to_owned();
            let now = db_now(&pool).await;
            let started = record_attempt(&pool, &value, revision, now).await.unwrap();
            assert!(matches!(started, Recorded::Started { .. }));
            let stored_value = stored_of(&started);
            assert_eq!(stored_value.event_type, event_type);
            let owned: bool = sqlx::query_scalar(
                "SELECT erpx_native_outbox_owned(o) FROM outbox_events o WHERE id=$1",
            )
            .bind(&stored_value.id)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert!(owned);
            let store = PgGraphRunStore::new();
            let calls = Arc::new(AtomicUsize::new(0));
            let sender_calls = Arc::clone(&calls);
            let error = match dispatch(
                pool.raw(),
                &store,
                &run_scope,
                &stored_value.id,
                "claim-token-one-0123456789abcdef",
                now + 1_000,
                move |_sent: StoredIntent| {
                    let sender_calls = Arc::clone(&sender_calls);
                    async move {
                        sender_calls.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    }
                },
            )
            .await
            {
                Ok(outcome) => {
                    panic!("native runtime event unexpectedly dispatched: {outcome:?}")
                }
                Err(error) => error,
            };
            match error {
                Error::Persistence(persistence) => {
                    assert_eq!(persistence.code, "NATIVE_OUTBOX_RUNTIME_REQUIRED");
                    assert_eq!(persistence.sql_state(), Some("23514"));
                }
                Error::Business(error) => {
                    panic!("native runtime event reached business gate: {error:?}")
                }
            }
            assert_eq!(calls.load(Ordering::SeqCst), 0);
            assert_eq!(published_at(&pool, &stored_value.id).await, None);
            assert_eq!(processed_at(&pool, &stored_value.id).await, None);
            let current = stored(&pool, &run_scope, &stored_value.id).await.unwrap();
            assert_eq!(current.claim_token, None);
            assert_eq!(current.claim_until, None);
            assert_eq!(current.claim_fence, 0);
            assert_eq!(current.uncertain_at, None);
            assert_eq!(step_count(&pool, run_key, "a").await, 1);
            ids.push(stored_value.id);
        }
        assert_eq!(outbox_count(&pool).await, 2);
        let mut connection = pool.raw().acquire().await.unwrap();
        let denied = sqlx::query("UPDATE outbox_events SET attempts=attempts+1 WHERE id=$1")
            .bind(&ids[0])
            .execute(&mut *connection)
            .await
            .unwrap_err();
        assert_eq!(
            denied
                .as_database_error()
                .and_then(|error| error.code())
                .as_deref(),
            Some("23514")
        );
        assert_eq!(
            denied
                .as_database_error()
                .and_then(|error| error.constraint()),
            Some("native_outbox_runtime_required")
        );
        {
            let mut tx = connection.begin().await.unwrap();
            sqlx::query("SELECT set_config('erpx.outbox_runtime','native-rust',true)")
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::query("UPDATE outbox_events SET attempts=attempts+1 WHERE id=$1")
                .bind(&ids[0])
                .execute(&mut *tx)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let leaked: Option<String> =
            sqlx::query_scalar("SELECT nullif(current_setting('erpx.outbox_runtime',true),'')")
                .fetch_one(&mut *connection)
                .await
                .unwrap();
        assert_eq!(leaked, None);
        let denied = sqlx::query("UPDATE outbox_events SET attempts=attempts+1 WHERE id=$1")
            .bind(&ids[1])
            .execute(&mut *connection)
            .await
            .unwrap_err();
        assert_eq!(
            denied
                .as_database_error()
                .and_then(|error| error.constraint()),
            Some("native_outbox_runtime_required")
        );
        let leaked: Option<String> =
            sqlx::query_scalar("SELECT nullif(current_setting('erpx.outbox_runtime',true),'')")
                .fetch_one(&mut *connection)
                .await
                .unwrap();
        assert_eq!(leaked, None);
    })
    .await;
}

#[tokio::test]
async fn stale_ack_after_lease_reassignment_denied_current_owner_delivers_once() {
    fixture::with_database(4, |pool| async move {
        let (run_scope, value) = seed_intent(&pool, "run-1").await;
        let store = PgGraphRunStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let captured = Arc::new(std::sync::Mutex::new(None::<StoredIntent>));
        let release = Arc::new(AtomicUsize::new(0));
        let now = db_now(&pool).await;
        let raw = pool.raw().clone();
        let first_scope = run_scope.clone();
        let first_id = value.id.clone();
        let first_calls = Arc::clone(&calls);
        let first_captured = Arc::clone(&captured);
        let first_release = Arc::clone(&release);
        let handle = tokio::spawn(async move {
            let captured = Arc::clone(&first_captured);
            let store = PgGraphRunStore::new();
            dispatch(
                &raw,
                &store,
                &first_scope,
                &first_id,
                "claim-token-one-0123456789abcdef",
                now,
                move |view: StoredIntent| {
                    let captured = Arc::clone(&captured);
                    let calls = Arc::clone(&first_calls);
                    let release = Arc::clone(&first_release);
                    async move {
                        *captured.lock().unwrap() = Some(view);
                        calls.fetch_add(1, Ordering::SeqCst);
                        while release.load(Ordering::SeqCst) == 0 {
                            tokio::time::sleep(Duration::from_millis(5)).await;
                        }
                        Ok(())
                    }
                },
            )
            .await
        });
        for _ in 0..200 {
            if captured.lock().unwrap().is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(captured.lock().unwrap().is_some());
        assert_eq!(claim_fence(&pool, &value.id).await, 1);
        assert_eq!(published_at(&pool, &value.id).await, None);
        sqlx::query(
            "UPDATE outbox_events \
             SET graph_claim_until=(extract(epoch FROM clock_timestamp()) * 1000)::bigint-1000 \
             WHERE id=$1",
        )
        .bind(&value.id)
        .execute(pool.raw())
        .await
        .unwrap();
        let second_captured = Arc::new(std::sync::Mutex::new(None::<StoredIntent>));
        let sender_calls = Arc::clone(&calls);
        let result = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-two-0123456789abcdef",
            db_now(&pool).await,
            {
                let captured = Arc::clone(&second_captured);
                move |view: StoredIntent| {
                    let sender_calls = Arc::clone(&sender_calls);
                    async move {
                        *captured.lock().unwrap() = Some(view);
                        sender_calls.fetch_add(1, Ordering::SeqCst);
                        Err(BusinessError::new(
                            FailureKind::Unavailable,
                            "SENDER_LOST",
                            "The sender response was lost.",
                        ))
                    }
                }
            },
        )
        .await;
        let error = match result {
            Ok(outcome) => panic!("reassigned dispatch unexpectedly settled: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "SENDER_LOST");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(claim_fence(&pool, &value.id).await, 2);
        assert_eq!(published_at(&pool, &value.id).await, None);
        assert!(
            stored(&pool, &run_scope, &value.id)
                .await
                .unwrap()
                .uncertain_at
                .is_some()
        );
        let mut stale = captured.lock().unwrap().clone().unwrap();
        assert_eq!(stale.claim_fence, 1);
        assert_eq!(stale.claim_token, None);
        assert_eq!(stale.claim_until, None);
        stale.claim_token = Some("claim-token-one-0123456789abcdef".to_owned());
        let mut current = second_captured.lock().unwrap().clone().unwrap();
        assert_eq!(current.claim_fence, 2);
        assert_eq!(current.claim_token, None);
        assert_eq!(current.claim_until, None);
        current.claim_token = Some("claim-token-two-0123456789abcdef".to_owned());
        for delivered in [true, false] {
            let error = match reconcile(
                pool.raw(),
                &store,
                &run_scope,
                &stale,
                delivered,
                db_now(&pool).await,
            )
            .await
            {
                Ok(outcome) => panic!("stale ack unexpectedly reconciled: {outcome:?}"),
                Err(error) => business(error),
            };
            assert_eq!(error.code, "GRAPH_OUTBOX_CLAIM_LOST");
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(published_at(&pool, &value.id).await, None);
            assert_eq!(processed_at(&pool, &value.id).await, None);
            assert_eq!(claim_fence(&pool, &value.id).await, 2);
            assert!(
                stored(&pool, &run_scope, &value.id)
                    .await
                    .unwrap()
                    .uncertain_at
                    .is_some()
            );
            assert_eq!(calls.load(Ordering::SeqCst), 2);
        }
        let mut expected = current.clone();
        expected.claim_token = None;
        expected.claim_until = None;
        expected.uncertain_at = None;
        assert_eq!(
            reconcile(
                pool.raw(),
                &store,
                &run_scope,
                &current,
                true,
                db_now(&pool).await
            )
            .await
            .unwrap(),
            Reconciled::Delivered(expected)
        );
        let published = published_at(&pool, &value.id).await.unwrap();
        assert_eq!(processed_at(&pool, &value.id).await, Some(published));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        let duplicate = reconcile(
            pool.raw(),
            &store,
            &run_scope,
            &current,
            true,
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert!(matches!(duplicate, Reconciled::Duplicate(_)));
        let stale_duplicate = reconcile(
            pool.raw(),
            &store,
            &run_scope,
            &stale,
            true,
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert!(matches!(stale_duplicate, Reconciled::Duplicate(_)));
        assert_eq!(published_at(&pool, &value.id).await, Some(published));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        release.store(1, Ordering::SeqCst);
        let first = handle.await.unwrap().unwrap();
        assert!(matches!(first, Dispatch::Duplicate(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(published_at(&pool, &value.id).await, Some(published));
        assert_eq!(claim_fence(&pool, &value.id).await, 2);
        let sender_calls = Arc::clone(&calls);
        let again = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-three-0123456789abcd",
            db_now(&pool).await,
            move |_sent: StoredIntent| {
                let sender_calls = Arc::clone(&sender_calls);
                async move {
                    sender_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(again, Dispatch::Duplicate(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    })
    .await;
}

#[tokio::test]
async fn backdated_client_complete_step_denied_after_real_lease_expiry() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        let (run_scope, revision) = prepare(&pool, "run-1").await;
        let store = PgGraphRunStore::new();
        let before = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let run = store.load(&mut *tx, &run_scope).await.unwrap().unwrap();
            tx.rollback().await.unwrap();
            run
        };
        assert_eq!(before.checkpoint.revision(), revision);
        assert_eq!(before.checkpoint.current_node(), Some("a"));
        assert_eq!(step_count(&pool, "run-1", "a").await, 0);
        let expired_until = db_now(&pool).await - 60_000;
        let backdated = expired_until - 60_000;
        let forced = sqlx::query(
            "UPDATE workflow_graph_runs SET lease_until=$1 \
             WHERE company_id=$2 AND product=$3 AND workflow=$4 AND run_key=$5",
        )
        .bind(expired_until)
        .bind(run_scope.company.as_str())
        .bind(&run_scope.product)
        .bind(&run_scope.workflow)
        .bind(&run_scope.run_key)
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(forced.rows_affected(), 1);
        assert!(backdated < expired_until);
        assert!(db_now(&pool).await > expired_until);
        let denied = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let result = store
                .complete_step(
                    &mut *tx,
                    RunCompleteStepArgs {
                        scope: &run_scope,
                        owner_token: OWNER,
                        expected_revision: revision,
                        node_id: "a",
                        step_key: "k-a",
                        output: "out-a",
                        next_node: Some("b"),
                        now: backdated,
                    },
                )
                .await;
            match result {
                Ok(run) => panic!("backdated expired owner unexpectedly completed: {run:?}"),
                Err(error) => {
                    tx.rollback().await.unwrap();
                    business(error)
                }
            }
        };
        assert_eq!(denied.code, "GRAPH_RUN_LEASE_STALE");
        assert_eq!(denied.kind, FailureKind::Conflict);
        let after = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let run = store.load(&mut *tx, &run_scope).await.unwrap().unwrap();
            tx.rollback().await.unwrap();
            run
        };
        assert_eq!(after.checkpoint.revision(), revision);
        assert_eq!(after.checkpoint.current_node(), Some("a"));
        assert_eq!(step_count(&pool, "run-1", "a").await, 0);
        assert_eq!(step_count(&pool, "run-1", "s").await, 1);
        let acquire_now = db_now(&pool).await;
        let reacquired = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let run = store
                .acquire_lease(
                    &mut *tx,
                    &run_scope,
                    NEW_OWNER,
                    acquire_now,
                    acquire_now + 600_000,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        assert_eq!(reacquired.lease_token.as_deref(), Some(NEW_OWNER));
        assert_eq!(reacquired.lease_until, Some(acquire_now + 600_000));
        assert_eq!(reacquired.checkpoint.current_node(), Some("a"));
        let fresh = db_now(&pool).await;
        let stale = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let result = store
                .complete_step(
                    &mut *tx,
                    RunCompleteStepArgs {
                        scope: &run_scope,
                        owner_token: OWNER,
                        expected_revision: reacquired.checkpoint.revision(),
                        node_id: "a",
                        step_key: "k-a",
                        output: "out-a",
                        next_node: Some("b"),
                        now: fresh,
                    },
                )
                .await;
            match result {
                Ok(run) => panic!("superseded owner unexpectedly completed: {run:?}"),
                Err(error) => {
                    tx.rollback().await.unwrap();
                    business(error)
                }
            }
        };
        assert_eq!(stale.code, "GRAPH_RUN_LEASE_STALE");
        assert_eq!(stale.kind, FailureKind::Conflict);
        assert_eq!(step_count(&pool, "run-1", "a").await, 0);
        let fresh = db_now(&pool).await;
        let completed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let run = store
                .complete_step(
                    &mut *tx,
                    RunCompleteStepArgs {
                        scope: &run_scope,
                        owner_token: NEW_OWNER,
                        expected_revision: reacquired.checkpoint.revision(),
                        node_id: "a",
                        step_key: "k-a",
                        output: "out-a",
                        next_node: Some("b"),
                        now: fresh,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        assert_eq!(completed.checkpoint.current_node(), Some("b"));
        assert!(completed.checkpoint.revision() > reacquired.checkpoint.revision());
        assert_eq!(step_count(&pool, "run-1", "a").await, 1);
    })
    .await;
}

#[tokio::test]
async fn record_skipping_required_node_denied_without_advancing_run() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        let (run_scope, revision) = prepare(&pool, "run-1").await;
        let value = intent(&run_scope, PAYLOAD);
        let now = db_now(&pool).await;
        let store = PgGraphRunStore::new();
        let error = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let result = record(
                &store,
                &mut *tx,
                &value,
                OWNER,
                revision,
                "out-a",
                Some("e"),
                now,
            )
            .await;
            match result {
                Ok(recorded) => panic!("skip to end unexpectedly recorded: {recorded:?}"),
                Err(error) => {
                    tx.rollback().await.unwrap();
                    business(error)
                }
            }
        };
        assert_eq!(error.code, "GRAPH_RUN_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(step_count(&pool, "run-1", "a").await, 0);
        assert_eq!(outbox_count(&pool).await, 0);
        let after = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let run = store.load(&mut *tx, &run_scope).await.unwrap().unwrap();
            tx.rollback().await.unwrap();
            run
        };
        assert_eq!(after.checkpoint.revision(), revision);
        assert_eq!(after.checkpoint.current_node(), Some("a"));
        let started = record_attempt(&pool, &value, revision, now + 1_000)
            .await
            .unwrap();
        assert!(matches!(started, Recorded::Started { .. }));
        assert_eq!(step_count(&pool, "run-1", "a").await, 1);
        assert_eq!(outbox_count(&pool).await, 1);
    })
    .await;
}

#[tokio::test]
async fn persisted_delivery_lost_response_reconciles_without_second_effect() {
    fixture::with_database(3, |pool| async move {
        let (run_scope, value) = seed_intent(&pool, "run-1").await;
        let store = PgGraphRunStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let captured = Arc::new(std::sync::Mutex::new(None::<StoredIntent>));
        let receiver = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let now = db_now(&pool).await;
        let sender_calls = Arc::clone(&calls);
        let result = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-one-0123456789abcdef",
            now,
            {
                let captured = Arc::clone(&captured);
                let receiver = Arc::clone(&receiver);
                move |sent: StoredIntent| {
                    let sender_calls = Arc::clone(&sender_calls);
                    let captured = Arc::clone(&captured);
                    let receiver = Arc::clone(&receiver);
                    async move {
                        *captured.lock().unwrap() = Some(sent.clone());
                        sender_calls.fetch_add(1, Ordering::SeqCst);
                        let mut ledger = receiver.lock().unwrap();
                        if !ledger.contains(&sent.id) {
                            ledger.push(sent.id.clone());
                        }
                        drop(ledger);
                        Err(BusinessError::new(
                            FailureKind::Unavailable,
                            "SENDER_LOST",
                            "The sender response was lost.",
                        ))
                    }
                }
            },
        )
        .await;
        let error = match result {
            Ok(outcome) => panic!("persisted delivery unexpectedly settled: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "SENDER_LOST");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(receiver.lock().unwrap().clone(), vec![value.id.clone()]);
        assert_eq!(published_at(&pool, &value.id).await, None);
        assert_eq!(processed_at(&pool, &value.id).await, None);
        assert_eq!(claim_fence(&pool, &value.id).await, 1);
        let uncertain = stored(&pool, &run_scope, &value.id).await.unwrap();
        assert!(uncertain.uncertain_at.is_some());
        assert_eq!(uncertain.claim_token, None);
        assert_eq!(uncertain.claim_until, None);
        assert_eq!(uncertain.claim_fence, 1);
        let mut holder = captured.lock().unwrap().clone().unwrap();
        assert_eq!(holder.id, value.id);
        assert_eq!(holder.id, uncertain.id);
        assert_eq!(holder.payload, uncertain.payload);
        assert_eq!(holder.claim_token, None);
        assert_eq!(holder.claim_until, None);
        assert_eq!(holder.claim_fence, 1);
        assert_eq!(receiver.lock().unwrap().clone(), vec![holder.id.clone()]);
        holder.claim_token = Some("claim-token-one-0123456789abcdef".to_owned());
        let restarted = PgGraphRunStore::new();
        let reloaded = stored(&pool, &run_scope, &value.id).await.unwrap();
        assert_eq!(reloaded.id, holder.id);
        assert_eq!(reloaded.payload, holder.payload);
        assert_eq!(reloaded.claim_token, None);
        assert_eq!(reloaded.claim_until, None);
        assert_eq!(reloaded.claim_fence, 1);
        let retry_calls = Arc::clone(&calls);
        let retry_receiver = Arc::clone(&receiver);
        let retried = dispatch(
            pool.raw(),
            &restarted,
            &run_scope,
            &value.id,
            "claim-token-two-0123456789abcdef",
            now + 1_000,
            move |sent: StoredIntent| {
                let retry_calls = Arc::clone(&retry_calls);
                let retry_receiver = Arc::clone(&retry_receiver);
                async move {
                    retry_calls.fetch_add(1, Ordering::SeqCst);
                    let mut ledger = retry_receiver.lock().unwrap();
                    if !ledger.contains(&sent.id) {
                        ledger.push(sent.id.clone());
                    }
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(retried, Dispatch::Uncertain(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(receiver.lock().unwrap().len(), 1);
        assert_eq!(published_at(&pool, &value.id).await, None);
        let mut expected = holder.clone();
        expected.claim_token = None;
        expected.claim_until = None;
        expected.uncertain_at = None;
        assert_eq!(
            reconcile(
                pool.raw(),
                &restarted,
                &run_scope,
                &holder,
                true,
                now + 2_000
            )
            .await
            .unwrap(),
            Reconciled::Delivered(expected)
        );
        let published = published_at(&pool, &value.id).await.unwrap();
        assert_eq!(processed_at(&pool, &value.id).await, Some(published));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(receiver.lock().unwrap().clone(), vec![value.id.clone()]);
        let duplicate = reconcile(
            pool.raw(),
            &restarted,
            &run_scope,
            &holder,
            true,
            now + 3_000,
        )
        .await
        .unwrap();
        assert!(matches!(duplicate, Reconciled::Duplicate(_)));
        let again_calls = Arc::clone(&calls);
        let again_receiver = Arc::clone(&receiver);
        let again = dispatch(
            pool.raw(),
            &restarted,
            &run_scope,
            &value.id,
            "claim-token-three-0123456789abcd",
            now + 4_000,
            move |sent: StoredIntent| {
                let again_calls = Arc::clone(&again_calls);
                let again_receiver = Arc::clone(&again_receiver);
                async move {
                    again_calls.fetch_add(1, Ordering::SeqCst);
                    let mut ledger = again_receiver.lock().unwrap();
                    if !ledger.contains(&sent.id) {
                        ledger.push(sent.id.clone());
                    }
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(again, Dispatch::Duplicate(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(receiver.lock().unwrap().len(), 1);
        assert_eq!(published_at(&pool, &value.id).await, Some(published));
        assert_eq!(processed_at(&pool, &value.id).await, Some(published));
        assert_eq!(claim_fence(&pool, &value.id).await, 1);
    })
    .await;
}

#[tokio::test]
async fn record_replay_during_unknown_outcome_settles_without_duplicate() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        let (run_scope, revision) = prepare(&pool, "run-1").await;
        let value = intent(&run_scope, PAYLOAD);
        let now = db_now(&pool).await;
        let started = record_attempt(&pool, &value, revision, now).await.unwrap();
        assert!(matches!(started, Recorded::Started { .. }));
        let stored_value = stored_of(&started);
        let store = PgGraphRunStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let captured = Arc::new(std::sync::Mutex::new(None::<StoredIntent>));
        let receiver = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let sender_calls = Arc::clone(&calls);
        let result = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &stored_value.id,
            "claim-token-one-0123456789abcdef",
            now + 1_000,
            {
                let captured = Arc::clone(&captured);
                let receiver = Arc::clone(&receiver);
                move |sent: StoredIntent| {
                    let sender_calls = Arc::clone(&sender_calls);
                    let captured = Arc::clone(&captured);
                    let receiver = Arc::clone(&receiver);
                    async move {
                        *captured.lock().unwrap() = Some(sent.clone());
                        sender_calls.fetch_add(1, Ordering::SeqCst);
                        let mut ledger = receiver.lock().unwrap();
                        if !ledger.contains(&sent.id) {
                            ledger.push(sent.id.clone());
                        }
                        drop(ledger);
                        Err(BusinessError::new(
                            FailureKind::Unavailable,
                            "SENDER_LOST",
                            "The sender response was lost.",
                        ))
                    }
                }
            },
        )
        .await;
        let error = match result {
            Ok(outcome) => panic!("lost response unexpectedly dispatched: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "SENDER_LOST");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(receiver.lock().unwrap().clone(), vec![stored_value.id.clone()]);
        let uncertain = stored(&pool, &run_scope, &stored_value.id).await.unwrap();
        assert!(uncertain.uncertain_at.is_some());
        assert_eq!(claim_fence(&pool, &stored_value.id).await, 1);
        let replayed = record_attempt(&pool, &value, revision, now + 2_000)
            .await
            .unwrap();
        assert!(matches!(replayed, Recorded::Replayed { .. }));
        assert_eq!(stored_of(&replayed), uncertain);
        assert_eq!(outbox_count(&pool).await, 1);
        assert_eq!(step_count(&pool, "run-1", "a").await, 1);
        assert_eq!(published_at(&pool, &stored_value.id).await, None);
        assert_eq!(processed_at(&pool, &stored_value.id).await, None);
        assert_eq!(claim_fence(&pool, &stored_value.id).await, 1);
        assert_eq!(
            stored(&pool, &run_scope, &stored_value.id).await.unwrap(),
            uncertain
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(receiver.lock().unwrap().clone(), vec![stored_value.id.clone()]);
        let mut holder = captured.lock().unwrap().clone().unwrap();
        holder.claim_token = Some("claim-token-one-0123456789abcdef".to_owned());
        let mut expected = holder.clone();
        expected.claim_token = None;
        expected.claim_until = None;
        expected.uncertain_at = None;
        assert_eq!(
            reconcile(
                pool.raw(),
                &store,
                &run_scope,
                &holder,
                true,
                now + 3_000
            )
            .await
            .unwrap(),
            Reconciled::Delivered(expected)
        );
        let published = published_at(&pool, &stored_value.id).await.unwrap();
        assert_eq!(processed_at(&pool, &stored_value.id).await, Some(published));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(receiver.lock().unwrap().clone(), vec![stored_value.id.clone()]);
        assert_eq!(outbox_count(&pool).await, 1);
        assert_eq!(step_count(&pool, "run-1", "a").await, 1);
    })
    .await;
}

#[tokio::test]
async fn delayed_record_replay_after_run_advances_is_fenced_postgres() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        let (run_scope, revision) = prepare(&pool, "run-1").await;
        let value = intent(&run_scope, PAYLOAD);
        let now = db_now(&pool).await;
        let started = record_attempt(&pool, &value, revision, now).await.unwrap();
        let revision_after = match &started {
            Recorded::Started { run, .. } => run.checkpoint.revision(),
            other => panic!("expected start, got {other:?}"),
        };
        let stored_value = stored_of(&started);
        assert_eq!(step_count(&pool, "run-1", "a").await, 1);
        assert_eq!(outbox_count(&pool).await, 1);
        let replayed = record_attempt(&pool, &value, revision, now + 1_000)
            .await
            .unwrap();
        assert!(matches!(replayed, Recorded::Replayed { .. }));
        assert_eq!(stored_of(&replayed), stored_value);
        let advanced = complete_on(
            &pool,
            &run_scope,
            revision_after,
            "b",
            "k-b",
            "out-b",
            Some("e"),
        )
        .await;
        assert!(advanced.cursor_seq > stored_value.aggregate_version);
        assert_eq!(step_count(&pool, "run-1", "b").await, 1);
        let error = match record_attempt(&pool, &value, revision, now + 2_000).await {
            Ok(recorded) => {
                panic!("delayed replay after advance unexpectedly recorded: {recorded:?}")
            }
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_STALE_VERSION");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(outbox_count(&pool).await, 1);
        assert_eq!(step_count(&pool, "run-1", "a").await, 1);
        assert_eq!(step_count(&pool, "run-1", "b").await, 1);
        assert_eq!(
            stored(&pool, &run_scope, &stored_value.id).await.unwrap(),
            stored_value
        );
        assert_eq!(published_at(&pool, &stored_value.id).await, None);
        let store = PgGraphRunStore::new();
        let after = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let run = store.load(&mut *tx, &run_scope).await.unwrap().unwrap();
            tx.rollback().await.unwrap();
            run
        };
        assert_eq!(after.checkpoint.revision(), advanced.checkpoint.revision());
        assert_eq!(after.cursor_seq, advanced.cursor_seq);
        assert_eq!(
            after.checkpoint.current_node(),
            advanced.checkpoint.current_node()
        );
    })
    .await;
}

#[tokio::test]
async fn reclaimed_dispatch_preserves_stable_command_without_duplicate_effect() {
    fixture::with_database(4, |pool| async move {
        let (run_scope, value) = seed_intent(&pool, "run-1").await;
        let store = PgGraphRunStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let views = Arc::new(std::sync::Mutex::new(Vec::<StoredIntent>::new()));
        let receiver = Arc::new(std::sync::Mutex::new(Vec::<(String, String)>::new()));
        let now = db_now(&pool).await;
        let sender_calls = Arc::clone(&calls);
        let result = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-one-0123456789abcdef",
            now,
            {
                let views = Arc::clone(&views);
                let receiver = Arc::clone(&receiver);
                move |sent: StoredIntent| {
                    let sender_calls = Arc::clone(&sender_calls);
                    let views = Arc::clone(&views);
                    let receiver = Arc::clone(&receiver);
                    async move {
                        sender_calls.fetch_add(1, Ordering::SeqCst);
                        let key = (sent.id.clone(), sent.command_id.clone());
                        views.lock().unwrap().push(sent);
                        let mut ledger = receiver.lock().unwrap();
                        if !ledger.contains(&key) {
                            ledger.push(key);
                        }
                        drop(ledger);
                        Err(BusinessError::new(
                            FailureKind::Unavailable,
                            "SENDER_LOST",
                            "The sender response was lost.",
                        ))
                    }
                }
            },
        )
        .await;
        let error = match result {
            Ok(outcome) => panic!("lost send unexpectedly settled: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "SENDER_LOST");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            receiver.lock().unwrap().clone(),
            vec![(value.id.clone(), value.command_id.clone())]
        );
        assert_eq!(published_at(&pool, &value.id).await, None);
        assert_eq!(claim_fence(&pool, &value.id).await, 1);
        let first = views.lock().unwrap()[0].clone();
        assert_eq!(first.id, value.id);
        assert_eq!(first.command_id, value.command_id);
        assert_eq!(first.event_type, value.event_type);
        assert_eq!(first.payload, value.payload);
        assert_eq!(first.claim_token, None);
        assert_eq!(first.claim_until, None);
        assert_eq!(first.claim_fence, 1);
        let revision = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let run = store.load(&mut *tx, &run_scope).await.unwrap().unwrap();
            let revision = run.checkpoint.revision();
            tx.rollback().await.unwrap();
            revision
        };
        let conflicting = intent(
            &run_scope,
            "{\"a\":3,\"b\":1,\"target_company_id\":\"company-1\"}",
        );
        assert_eq!(plan(&conflicting).unwrap().id, value.id);
        assert_eq!(conflicting.command_id, value.command_id);
        assert_ne!(plan(&conflicting).unwrap().payload, value.payload);
        let error = match record_attempt(&pool, &conflicting, revision, now + 1_000).await {
            Ok(recorded) => {
                panic!("conflicting stable-command replay unexpectedly recorded: {recorded:?}")
            }
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_PAYLOAD_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(outbox_count(&pool).await, 1);
        assert_eq!(step_count(&pool, "run-1", "a").await, 1);
        let uncertain = stored(&pool, &run_scope, &value.id).await.unwrap();
        assert_eq!(uncertain.id, value.id);
        assert_eq!(uncertain.command_id, value.command_id);
        assert_eq!(uncertain.payload, value.payload);
        assert!(uncertain.uncertain_at.is_some());
        assert_eq!(
            receiver.lock().unwrap().clone(),
            vec![(value.id.clone(), value.command_id.clone())]
        );
        let mut holder = first.clone();
        holder.claim_token = Some("claim-token-one-0123456789abcdef".to_owned());
        let released = reconcile(pool.raw(), &store, &run_scope, &holder, false, now + 2_000)
            .await
            .unwrap();
        let released_intent = match &released {
            Reconciled::Released(intent) => intent.clone(),
            other => panic!("expected release, got {other:?}"),
        };
        assert_eq!(released_intent.command_id, value.command_id);
        assert_eq!(released_intent.claim_fence, 1);
        assert_eq!(released_intent.uncertain_at, None);
        let sender_calls = Arc::clone(&calls);
        let sent = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-two-0123456789abcdef",
            now + 3_000,
            {
                let views = Arc::clone(&views);
                let receiver = Arc::clone(&receiver);
                move |view: StoredIntent| {
                    let sender_calls = Arc::clone(&sender_calls);
                    let views = Arc::clone(&views);
                    let receiver = Arc::clone(&receiver);
                    async move {
                        sender_calls.fetch_add(1, Ordering::SeqCst);
                        let key = (view.id.clone(), view.command_id.clone());
                        views.lock().unwrap().push(view);
                        let mut ledger = receiver.lock().unwrap();
                        if !ledger.contains(&key) {
                            ledger.push(key);
                        }
                        Ok(())
                    }
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(sent, Dispatch::Sent(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        let second = views.lock().unwrap()[1].clone();
        assert_eq!(second.id, first.id);
        assert_eq!(second.command_id, first.command_id);
        assert_eq!(second.event_type, first.event_type);
        assert_eq!(second.payload, first.payload);
        assert_eq!(second.claim_token, None);
        assert_eq!(second.claim_until, None);
        assert_eq!(second.claim_fence, 2);
        assert_eq!(
            receiver.lock().unwrap().clone(),
            vec![(value.id.clone(), value.command_id.clone())]
        );
        let published = published_at(&pool, &value.id).await.unwrap();
        assert_eq!(processed_at(&pool, &value.id).await, Some(published));
        let sender_calls = Arc::clone(&calls);
        let again = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-three-0123456789abcd",
            now + 4_000,
            {
                let views = Arc::clone(&views);
                let receiver = Arc::clone(&receiver);
                move |view: StoredIntent| {
                    let sender_calls = Arc::clone(&sender_calls);
                    let views = Arc::clone(&views);
                    let receiver = Arc::clone(&receiver);
                    async move {
                        sender_calls.fetch_add(1, Ordering::SeqCst);
                        let key = (view.id.clone(), view.command_id.clone());
                        views.lock().unwrap().push(view);
                        let mut ledger = receiver.lock().unwrap();
                        if !ledger.contains(&key) {
                            ledger.push(key);
                        }
                        Ok(())
                    }
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(again, Dispatch::Duplicate(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(views.lock().unwrap().len(), 2);
        assert_eq!(receiver.lock().unwrap().len(), 1);
        assert_eq!(published_at(&pool, &value.id).await, Some(published));
        assert_eq!(outbox_count(&pool).await, 1);
        assert_eq!(step_count(&pool, "run-1", "a").await, 1);
        let current = stored(&pool, &run_scope, &value.id).await.unwrap();
        assert_eq!(current.command_id, value.command_id);
        assert_eq!(current.payload, value.payload);
    })
    .await;
}

#[tokio::test]
async fn mismatched_replay_during_unknown_outcome_preserves_single_owner_effect() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        let (run_scope, revision) = prepare(&pool, "run-1").await;
        let value = intent(&run_scope, PAYLOAD);
        let now = db_now(&pool).await;
        let started = record_attempt(&pool, &value, revision, now).await.unwrap();
        assert!(matches!(started, Recorded::Started { .. }));
        let stored_value = stored_of(&started);
        let store = PgGraphRunStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let captured = Arc::new(std::sync::Mutex::new(None::<StoredIntent>));
        let receiver = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let sender_calls = Arc::clone(&calls);
        let result = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &stored_value.id,
            "claim-token-one-0123456789abcdef",
            now + 1_000,
            {
                let captured = Arc::clone(&captured);
                let receiver = Arc::clone(&receiver);
                move |sent: StoredIntent| {
                    let sender_calls = Arc::clone(&sender_calls);
                    let captured = Arc::clone(&captured);
                    let receiver = Arc::clone(&receiver);
                    async move {
                        *captured.lock().unwrap() = Some(sent.clone());
                        sender_calls.fetch_add(1, Ordering::SeqCst);
                        receiver.lock().unwrap().push(sent.id.clone());
                        Err(BusinessError::new(
                            FailureKind::Unavailable,
                            "SENDER_LOST",
                            "The sender response was lost.",
                        ))
                    }
                }
            },
        )
        .await;
        let error = match result {
            Ok(outcome) => panic!("lost response unexpectedly dispatched: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "SENDER_LOST");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(receiver.lock().unwrap().clone(), vec![stored_value.id.clone()]);
        let uncertain = stored(&pool, &run_scope, &stored_value.id).await.unwrap();
        assert!(uncertain.uncertain_at.is_some());
        assert_eq!(claim_fence(&pool, &stored_value.id).await, 1);
        let mismatched =
            intent(&run_scope, "{\"a\":9,\"b\":1,\"target_company_id\":\"company-1\"}");
        assert_eq!(plan(&mismatched).unwrap().id, stored_value.id);
        assert_eq!(mismatched.command_id, stored_value.command_id);
        assert_ne!(plan(&mismatched).unwrap().payload, stored_value.payload);
        let error = match record_attempt(&pool, &mismatched, revision, now + 2_000).await {
            Ok(recorded) => {
                panic!("mismatched replay during unknown outcome unexpectedly recorded: {recorded:?}")
            }
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_PAYLOAD_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(outbox_count(&pool).await, 1);
        assert_eq!(step_count(&pool, "run-1", "a").await, 1);
        assert_eq!(published_at(&pool, &stored_value.id).await, None);
        assert_eq!(processed_at(&pool, &stored_value.id).await, None);
        assert_eq!(claim_fence(&pool, &stored_value.id).await, 1);
        assert_eq!(
            stored(&pool, &run_scope, &stored_value.id).await.unwrap(),
            uncertain
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(receiver.lock().unwrap().clone(), vec![stored_value.id.clone()]);
        let mut holder = captured.lock().unwrap().clone().unwrap();
        holder.claim_token = Some("claim-token-one-0123456789abcdef".to_owned());
        let mut expected = holder.clone();
        expected.claim_token = None;
        expected.claim_until = None;
        expected.uncertain_at = None;
        assert_eq!(
            reconcile(
                pool.raw(),
                &store,
                &run_scope,
                &holder,
                true,
                now + 3_000
            )
            .await
            .unwrap(),
            Reconciled::Delivered(expected)
        );
        let published = published_at(&pool, &stored_value.id).await.unwrap();
        assert_eq!(processed_at(&pool, &stored_value.id).await, Some(published));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(receiver.lock().unwrap().clone(), vec![stored_value.id.clone()]);
        assert_eq!(outbox_count(&pool).await, 1);
        assert_eq!(step_count(&pool, "run-1", "a").await, 1);
    })
    .await;
}

#[tokio::test]
async fn generic_pending_owner_rows_do_not_starve_ready_claimed_unknown_never_send() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        let (owner_scope, owner_revision) = prepare(&pool, "run-owner").await;
        let mut owner_intent = intent(&owner_scope, PAYLOAD);
        owner_intent.event_type = "field.order.created".to_owned();
        let now = db_now(&pool).await;
        let started = record_attempt(&pool, &owner_intent, owner_revision, now)
            .await
            .unwrap();
        assert!(matches!(started, Recorded::Started { .. }));
        let owner = stored_of(&started);
        let owned: bool = sqlx::query_scalar(
            "SELECT erpx_native_outbox_owned(o) FROM outbox_events o WHERE id=$1",
        )
        .bind(&owner.id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert!(owned);
        let (claimed_scope, claimed) = seed_intent(&pool, "run-claimed").await;
        let claimed_until = db_now(&pool).await + 600_000;
        sqlx::query(
            "UPDATE outbox_events \
             SET graph_claim_token=$2,graph_claim_until=$3,graph_claim_fence=1 \
             WHERE id=$1",
        )
        .bind(&claimed.id)
        .bind("claim-token-nine-0123456789abcdef")
        .bind(claimed_until)
        .execute(pool.raw())
        .await
        .unwrap();
        let claimed_until_db: i64 =
            sqlx::query_scalar("SELECT graph_claim_until FROM outbox_events WHERE id=$1")
                .bind(&claimed.id)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert!(claimed_until_db > db_now(&pool).await);
        let (unknown_scope, unknown) = seed_intent(&pool, "run-unknown").await;
        sqlx::query(
            "UPDATE outbox_events \
             SET graph_uncertain_at=$2,graph_claim_token=$3,graph_claim_until=$4,\
             graph_claim_fence=1 \
             WHERE id=$1",
        )
        .bind(&unknown.id)
        .bind(db_now(&pool).await)
        .bind("claim-token-nine-0123456789abcdef")
        .bind(db_now(&pool).await + 600_000)
        .execute(pool.raw())
        .await
        .unwrap();
        assert!(stored(&pool, &unknown_scope, &unknown.id)
            .await
            .unwrap()
            .uncertain_at
            .is_some());
        let (ready_scope, ready) = seed_intent(&pool, "run-ready").await;
        assert_eq!(outbox_count(&pool).await, 4);
        let store = PgGraphRunStore::new();
        let sent_ids = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let sender_ids = Arc::clone(&sent_ids);
        let report = dispatch_pending(
            pool.raw(),
            &store,
            &[owner_scope, claimed_scope, unknown_scope.clone(), ready_scope],
            3,
            "claim-token-one-0123456789abcdef",
            db_now(&pool).await,
            move |sent: StoredIntent| {
                let sender_ids = Arc::clone(&sender_ids);
                async move {
                    sender_ids.lock().unwrap().push(sent.id);
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert_eq!(
            report,
            vec![
                PendingDispatch {
                    id: claimed.id.clone(),
                    status: PendingDispatchStatus::Claimed,
                    code: None,
                },
                PendingDispatch {
                    id: unknown.id.clone(),
                    status: PendingDispatchStatus::Uncertain,
                    code: None,
                },
                PendingDispatch {
                    id: ready.id.clone(),
                    status: PendingDispatchStatus::Sent,
                    code: None,
                },
            ]
        );
        assert_eq!(sent_ids.lock().unwrap().clone(), vec![ready.id.clone()]);
        assert_eq!(published_at(&pool, &owner.id).await, None);
        assert_eq!(published_at(&pool, &claimed.id).await, None);
        assert_eq!(published_at(&pool, &unknown.id).await, None);
        assert!(published_at(&pool, &ready.id).await.is_some());
        assert_eq!(
            processed_at(&pool, &ready.id).await,
            published_at(&pool, &ready.id).await
        );
        assert_eq!(claim_fence(&pool, &owner.id).await, 0);
        assert_eq!(claim_fence(&pool, &claimed.id).await, 1);
        assert!(stored(&pool, &unknown_scope, &unknown.id)
            .await
            .unwrap()
            .uncertain_at
            .is_some());
    })
    .await;
}

#[tokio::test]
async fn replayed_command_mismatch_during_unknown_cannot_materialize_second_owner_command() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        let (run_scope, revision) = prepare(&pool, "run-1").await;
        let value = intent(&run_scope, PAYLOAD);
        let now = db_now(&pool).await;
        let started = record_attempt(&pool, &value, revision, now).await.unwrap();
        assert!(matches!(started, Recorded::Started { .. }));
        let stored_value = stored_of(&started);
        let store = PgGraphRunStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let captured = Arc::new(std::sync::Mutex::new(None::<StoredIntent>));
        let receiver = Arc::new(std::sync::Mutex::new(Vec::<(String, String)>::new()));
        let sender_calls = Arc::clone(&calls);
        let result = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &stored_value.id,
            "claim-token-one-0123456789abcdef",
            now + 1_000,
            {
                let captured = Arc::clone(&captured);
                let receiver = Arc::clone(&receiver);
                move |sent: StoredIntent| {
                    let sender_calls = Arc::clone(&sender_calls);
                    let captured = Arc::clone(&captured);
                    let receiver = Arc::clone(&receiver);
                    async move {
                        sender_calls.fetch_add(1, Ordering::SeqCst);
                        let key = (sent.id.clone(), sent.command_id.clone());
                        *captured.lock().unwrap() = Some(sent);
                        let mut ledger = receiver.lock().unwrap();
                        if !ledger.contains(&key) {
                            ledger.push(key);
                        }
                        drop(ledger);
                        Err(BusinessError::new(
                            FailureKind::Unavailable,
                            "SENDER_LOST",
                            "The sender response was lost.",
                        ))
                    }
                }
            },
        )
        .await;
        let error = match result {
            Ok(outcome) => panic!("lost response unexpectedly dispatched: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "SENDER_LOST");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            receiver.lock().unwrap().clone(),
            vec![(stored_value.id.clone(), stored_value.command_id.clone())]
        );
        let uncertain = stored(&pool, &run_scope, &stored_value.id).await.unwrap();
        assert!(uncertain.uncertain_at.is_some());
        assert_eq!(uncertain.command_id, stored_value.command_id);
        assert_eq!(claim_fence(&pool, &stored_value.id).await, 1);
        let mut mismatched = value.clone();
        mismatched.command_id = "cmd-b".to_owned();
        assert_eq!(plan(&mismatched).unwrap().id, stored_value.id);
        assert_eq!(plan(&mismatched).unwrap().payload, stored_value.payload);
        assert_ne!(mismatched.command_id, stored_value.command_id);
        let error = match record_attempt(&pool, &mismatched, revision, now + 2_000).await {
            Ok(recorded) => panic!(
                "command-mismatched replay during unknown outcome unexpectedly recorded: {recorded:?}"
            ),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "GRAPH_OUTBOX_PAYLOAD_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        let foreign: i64 =
            sqlx::query_scalar("SELECT count(*) FROM outbox_events WHERE command_id=$1")
                .bind(&mismatched.command_id)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(foreign, 0);
        assert_eq!(outbox_count(&pool).await, 1);
        assert_eq!(step_count(&pool, "run-1", "a").await, 1);
        assert_eq!(published_at(&pool, &stored_value.id).await, None);
        assert_eq!(processed_at(&pool, &stored_value.id).await, None);
        assert_eq!(claim_fence(&pool, &stored_value.id).await, 1);
        assert_eq!(
            stored(&pool, &run_scope, &stored_value.id).await.unwrap(),
            uncertain
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            receiver.lock().unwrap().clone(),
            vec![(stored_value.id.clone(), stored_value.command_id.clone())]
        );
        let mut holder = captured.lock().unwrap().clone().unwrap();
        assert_eq!(holder.command_id, stored_value.command_id);
        holder.claim_token = Some("claim-token-one-0123456789abcdef".to_owned());
        let mut forged = holder.clone();
        forged.command_id = mismatched.command_id.clone();
        assert_eq!(forged.payload, holder.payload);
        for delivered in [true, false] {
            let error =
                match reconcile(pool.raw(), &store, &run_scope, &forged, delivered, now + 3_000)
                    .await
                {
                    Ok(outcome) => {
                        panic!("command-mismatched holder unexpectedly reconciled: {outcome:?}")
                    }
                    Err(error) => business(error),
                };
            assert_eq!(error.code, "GRAPH_OUTBOX_PAYLOAD_CONFLICT");
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(published_at(&pool, &stored_value.id).await, None);
            assert_eq!(processed_at(&pool, &stored_value.id).await, None);
            assert_eq!(claim_fence(&pool, &stored_value.id).await, 1);
            assert_eq!(
                stored(&pool, &run_scope, &stored_value.id).await.unwrap(),
                uncertain
            );
            assert_eq!(calls.load(Ordering::SeqCst), 1);
            assert_eq!(
                receiver.lock().unwrap().clone(),
                vec![(stored_value.id.clone(), stored_value.command_id.clone())]
            );
        }
        let retry_calls = Arc::clone(&calls);
        let retry_receiver = Arc::clone(&receiver);
        let retried = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &stored_value.id,
            "claim-token-two-0123456789abcdef",
            now + 4_000,
            move |sent: StoredIntent| {
                let retry_calls = Arc::clone(&retry_calls);
                let retry_receiver = Arc::clone(&retry_receiver);
                async move {
                    retry_calls.fetch_add(1, Ordering::SeqCst);
                    let mut ledger = retry_receiver.lock().unwrap();
                    if !ledger.contains(&(sent.id.clone(), sent.command_id.clone())) {
                        ledger.push((sent.id, sent.command_id));
                    }
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(retried, Dispatch::Uncertain(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(receiver.lock().unwrap().len(), 1);
        let mut expected = holder.clone();
        expected.claim_token = None;
        expected.claim_until = None;
        expected.uncertain_at = None;
        assert_eq!(
            reconcile(pool.raw(), &store, &run_scope, &holder, true, now + 5_000)
                .await
                .unwrap(),
            Reconciled::Delivered(expected)
        );
        let published = published_at(&pool, &stored_value.id).await.unwrap();
        assert_eq!(processed_at(&pool, &stored_value.id).await, Some(published));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            receiver.lock().unwrap().clone(),
            vec![(stored_value.id.clone(), stored_value.command_id.clone())]
        );
        let again_calls = Arc::clone(&calls);
        let again_receiver = Arc::clone(&receiver);
        let again = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &stored_value.id,
            "claim-token-three-0123456789abcd",
            now + 6_000,
            move |sent: StoredIntent| {
                let again_calls = Arc::clone(&again_calls);
                let again_receiver = Arc::clone(&again_receiver);
                async move {
                    again_calls.fetch_add(1, Ordering::SeqCst);
                    let mut ledger = again_receiver.lock().unwrap();
                    if !ledger.contains(&(sent.id.clone(), sent.command_id.clone())) {
                        ledger.push((sent.id, sent.command_id));
                    }
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(again, Dispatch::Duplicate(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(receiver.lock().unwrap().len(), 1);
        assert_eq!(published_at(&pool, &stored_value.id).await, Some(published));
        assert_eq!(outbox_count(&pool).await, 1);
        assert_eq!(step_count(&pool, "run-1", "a").await, 1);
    })
    .await;
}

#[tokio::test]
async fn late_ack_after_owner_release_denied_without_second_effect() {
    fixture::with_database(4, |pool| async move {
        let (run_scope, value) = seed_intent(&pool, "run-1").await;
        let store = PgGraphRunStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let captured = Arc::new(std::sync::Mutex::new(None::<StoredIntent>));
        let receiver = Arc::new(std::sync::Mutex::new(Vec::<(String, String)>::new()));
        let sender_calls = Arc::clone(&calls);
        let result = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-one-0123456789abcdef",
            db_now(&pool).await,
            {
                let captured = Arc::clone(&captured);
                let receiver = Arc::clone(&receiver);
                move |sent: StoredIntent| {
                    let sender_calls = Arc::clone(&sender_calls);
                    let captured = Arc::clone(&captured);
                    let receiver = Arc::clone(&receiver);
                    async move {
                        *captured.lock().unwrap() = Some(sent.clone());
                        sender_calls.fetch_add(1, Ordering::SeqCst);
                        let key = (sent.id.clone(), sent.command_id.clone());
                        let mut ledger = receiver.lock().unwrap();
                        if !ledger.contains(&key) {
                            ledger.push(key);
                        }
                        drop(ledger);
                        Err(BusinessError::new(
                            FailureKind::Unavailable,
                            "SENDER_LOST",
                            "The sender response was lost.",
                        ))
                    }
                }
            },
        )
        .await;
        let error = match result {
            Ok(outcome) => panic!("lost send unexpectedly settled: {outcome:?}"),
            Err(error) => business(error),
        };
        assert_eq!(error.code, "SENDER_LOST");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            receiver.lock().unwrap().clone(),
            vec![(value.id.clone(), value.command_id.clone())]
        );
        assert_eq!(published_at(&pool, &value.id).await, None);
        assert_eq!(claim_fence(&pool, &value.id).await, 1);
        let mut holder = captured.lock().unwrap().clone().unwrap();
        holder.claim_token = Some("claim-token-one-0123456789abcdef".to_owned());
        let released = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let run = store
                .release_lease(&mut *tx, &run_scope, OWNER, db_now(&pool).await)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        assert_eq!(released.checkpoint.status(), CheckpointStatus::Waiting);
        assert_eq!(released.checkpoint.current_node(), Some("b"));
        assert_eq!(released.lease_token, None);
        assert_eq!(released.lease_until, None);
        assert!(released.cursor_seq > value.aggregate_version);
        let persisted = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let run = store.load(&mut *tx, &run_scope).await.unwrap().unwrap();
            tx.rollback().await.unwrap();
            run
        };
        assert_eq!(persisted.checkpoint.status(), CheckpointStatus::Waiting);
        assert_eq!(persisted.checkpoint.revision(), released.checkpoint.revision());
        assert_eq!(persisted.cursor_seq, released.cursor_seq);
        assert_eq!(persisted.lease_token, None);
        for delivered in [true, false] {
            let error =
                match reconcile(pool.raw(), &store, &run_scope, &holder, delivered, db_now(&pool).await).await
                {
                    Ok(outcome) => panic!("late ack after release unexpectedly reconciled: {outcome:?}"),
                    Err(error) => business(error),
                };
            assert_eq!(error.code, "GRAPH_OUTBOX_STALE_VERSION");
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(published_at(&pool, &value.id).await, None);
            assert_eq!(processed_at(&pool, &value.id).await, None);
            assert_eq!(claim_fence(&pool, &value.id).await, 1);
            assert!(stored(&pool, &run_scope, &value.id).await.unwrap().uncertain_at.is_some());
            assert_eq!(calls.load(Ordering::SeqCst), 1);
            assert_eq!(receiver.lock().unwrap().len(), 1);
        }
        let retry_calls = Arc::clone(&calls);
        let retry_receiver = Arc::clone(&receiver);
        let retried = dispatch(
            pool.raw(),
            &store,
            &run_scope,
            &value.id,
            "claim-token-two-0123456789abcdef",
            db_now(&pool).await,
            move |sent: StoredIntent| {
                let retry_calls = Arc::clone(&retry_calls);
                let retry_receiver = Arc::clone(&retry_receiver);
                async move {
                    retry_calls.fetch_add(1, Ordering::SeqCst);
                    let key = (sent.id.clone(), sent.command_id.clone());
                    let mut ledger = retry_receiver.lock().unwrap();
                    if !ledger.contains(&key) {
                        ledger.push(key);
                    }
                    Ok(())
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(retried, Dispatch::Uncertain(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            receiver.lock().unwrap().clone(),
            vec![(value.id.clone(), value.command_id.clone())]
        );
        assert_eq!(published_at(&pool, &value.id).await, None);
        assert_eq!(processed_at(&pool, &value.id).await, None);
        assert_eq!(claim_fence(&pool, &value.id).await, 1);
        assert_eq!(outbox_count(&pool).await, 1);
        assert_eq!(step_count(&pool, "run-1", "a").await, 1);
    })
    .await;
}
