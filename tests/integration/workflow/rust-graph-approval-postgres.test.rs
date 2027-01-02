#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, UserId};
use erpx_workflow_server::public::graph::GraphDocument;
use erpx_workflow_server::public::graph_approval::{
    ApprovalDecideArgs, ApprovalDecision, ApprovalScope, ApprovalState, EnterArgs,
    PgGraphApprovalStore, named_authority,
};
use erpx_workflow_server::public::graph_revision::{
    ActivateArgs, GraphRevision, GraphRevisionInsert, PgGraphRevisionStore,
};
use erpx_workflow_server::public::graph_run::{
    CheckpointState, GraphRunScope, PgGraphRunStore, RunCompleteStepArgs,
};
use sqlx::Connection;
use std::path::Path;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;
type Row = (i64, i64, String);

const OWNER: &str = "owner-1-token-0001";
const NODE: &str = "a";
const SUSPENDED: i64 = 100;
const EXPIRES: i64 = 10_000;
const DECIDED_AT: i64 = 150;
const DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"approval\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"e\",\"kind\":\"next\"}]}";

fn business(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(error) => panic!("expected business error, got {error:?}"),
    }
}

fn code_of<T: std::fmt::Debug>(result: Result<T, Error>) -> (FailureKind, &'static str) {
    match result {
        Ok(value) => panic!("unexpected success: {value:?}"),
        Err(error) => {
            let error = business(error);
            (error.kind, error.code)
        }
    }
}

fn run_scope(company_id: &str, run_key: &str) -> GraphRunScope {
    GraphRunScope {
        company: CompanyId::new(company_id).unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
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

async fn seed_revision(pool: &DatabasePool, company_id: &str) {
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_graph_revisions \
         WHERE company_id=$1 AND product='finance' AND workflow='approve' AND version=1",
    )
    .bind(company_id)
    .fetch_one(pool.raw())
    .await
    .unwrap();
    if count != 0 {
        return;
    }
    let company = CompanyId::new(company_id).unwrap();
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
    assert_eq!(
        revisions
            .insert_revision(&mut *tx, &revision)
            .await
            .unwrap(),
        GraphRevisionInsert::Inserted
    );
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
    tx.commit().await.unwrap();
}

async fn seed_at_approval(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
) -> (GraphRunScope, CheckpointState) {
    seed_revision(pool, company_id).await;
    let scope = run_scope(company_id, run_key);
    let now = db_now(pool).await;
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        PgGraphRunStore::new()
            .start(&mut *tx, &scope, "s", now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let now = db_now(pool).await;
    let leased = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .acquire_lease(&mut *tx, &scope, OWNER, now, now + 600_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let now = db_now(pool).await;
    let stepped = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .complete_step(
                &mut *tx,
                RunCompleteStepArgs {
                    scope: &scope,
                    owner_token: OWNER,
                    expected_revision: leased.checkpoint.revision(),
                    node_id: "s",
                    step_key: "k-s",
                    output: "out-s",
                    next_node: Some(NODE),
                    now,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    assert_eq!(stepped.checkpoint.current_node(), Some(NODE));
    (scope, stepped.checkpoint)
}

fn pending(
    checkpoint: &CheckpointState,
    company_id: &str,
    run_key: &str,
    iteration: u32,
) -> ApprovalState {
    ApprovalState::enter(EnterArgs {
        scope: ApprovalScope::new(company_id, run_key, NODE, iteration).unwrap(),
        checkpoint,
        approver_user_id: "approver-1",
        approver_pool: &["pool-1"],
        requester_user_id: "requester-1",
        assignee_user_id: Some("assignee-1"),
        phase: "start",
        suspended_at: SUSPENDED,
        expires_at: EXPIRES,
    })
    .unwrap()
}

fn decided(prior: &ApprovalState, key: &str) -> ApprovalState {
    let authority = named_authority(
        "approver-1",
        prior.approver_user_id(),
        prior.approver_pool(),
        prior.requester_user_id(),
        prior.assignee_user_id(),
        prior.phase(),
    );
    prior
        .decide(ApprovalDecideArgs {
            expected_revision: prior.revision(),
            scope: prior.scope(),
            decider_user_id: "approver-1",
            authority: &authority,
            action: ApprovalDecision::Approve,
            note: "",
            key,
            now: DECIDED_AT,
        })
        .unwrap()
}

fn try_decide_as(
    prior: &ApprovalState,
    decider: &str,
    action: ApprovalDecision,
    note: &str,
    key: &str,
) -> Result<ApprovalState, BusinessError> {
    let authority = named_authority(
        decider,
        prior.approver_user_id(),
        prior.approver_pool(),
        prior.requester_user_id(),
        prior.assignee_user_id(),
        prior.phase(),
    );
    prior.decide(ApprovalDecideArgs {
        expected_revision: prior.revision(),
        scope: prior.scope(),
        decider_user_id: decider,
        authority: &authority,
        action,
        note,
        key,
        now: DECIDED_AT,
    })
}

async fn load(
    pool: &DatabasePool,
    scope: &GraphRunScope,
    node_id: &str,
    iteration: u32,
) -> Option<ApprovalState> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let state = PgGraphApprovalStore::new()
        .load_locked(&mut *tx, scope, node_id, iteration)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    state
}

async fn insert_attempt(
    pool: &DatabasePool,
    scope: &GraphRunScope,
    state: &ApprovalState,
) -> Result<(), Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let result = PgGraphApprovalStore::new()
        .insert_pending(&mut *tx, scope, state)
        .await;
    match result {
        Ok(()) => {
            tx.commit().await.unwrap();
            Ok(())
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn insert(pool: &DatabasePool, scope: &GraphRunScope, state: &ApprovalState) {
    insert_attempt(pool, scope, state).await.unwrap();
}

async fn record_attempt(
    pool: &DatabasePool,
    scope: &GraphRunScope,
    prior: &ApprovalState,
    done: &ApprovalState,
) -> Result<(), Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let result = PgGraphApprovalStore::new()
        .record_decision(&mut *tx, scope, prior, done)
        .await;
    match result {
        Ok(()) => {
            tx.commit().await.unwrap();
            Ok(())
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn approval_row(pool: &DatabasePool, company_id: &str, run_key: &str) -> Option<Row> {
    sqlx::query_as(
        "SELECT graph_version,revision,state->>'status' FROM workflow_graph_approvals \
         WHERE company_id=$1 AND product='finance' AND workflow='approve' AND run_key=$2 \
         AND node_id='a' AND iteration=0",
    )
    .bind(company_id)
    .bind(run_key)
    .fetch_optional(pool.raw())
    .await
    .unwrap()
}

#[tokio::test]
async fn approval_store_requires_caller_transaction() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, checkpoint) = seed_at_approval(&pool, "company-1", "run-1").await;
        let state = pending(&checkpoint, "company-1", "run-1", 0);
        let mut connection = pool.raw().acquire().await.unwrap();
        let store = PgGraphApprovalStore::new();
        assert_eq!(
            code_of(store.load_locked(&mut *connection, &scope, NODE, 0).await),
            (
                FailureKind::Unavailable,
                "GRAPH_APPROVAL_TRANSACTION_REQUIRED"
            )
        );
        assert_eq!(
            code_of(store.insert_pending(&mut *connection, &scope, &state).await),
            (
                FailureKind::Unavailable,
                "GRAPH_APPROVAL_TRANSACTION_REQUIRED"
            )
        );
        assert_eq!(
            code_of(
                store
                    .record_decision(&mut *connection, &scope, &state, &state)
                    .await
            ),
            (
                FailureKind::Unavailable,
                "GRAPH_APPROVAL_TRANSACTION_REQUIRED"
            )
        );
        assert_eq!(approval_row(&pool, "company-1", "run-1").await, None);
        assert_eq!(load(&pool, &scope, NODE, 0).await, None);
    })
    .await;
}

#[tokio::test]
async fn insert_pending_opens_and_reload_returns_pending() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, checkpoint) = seed_at_approval(&pool, "company-1", "run-1").await;
        let state = pending(&checkpoint, "company-1", "run-1", 0);
        assert_eq!(load(&pool, &scope, NODE, 0).await, None);
        insert(&pool, &scope, &state).await;
        let reloaded = load(&pool, &scope, NODE, 0).await.unwrap();
        assert_eq!(reloaded, state);
        assert!(reloaded.is_pending());
        assert_eq!(reloaded.revision(), 0);
        assert_eq!(reloaded.scope().node_id(), NODE);
        assert_eq!(reloaded.scope().iteration(), 0);
        assert_eq!(
            approval_row(&pool, "company-1", "run-1").await,
            Some((1, 0, "pending".to_owned()))
        );
        insert(&pool, &scope, &state).await;
        assert_eq!(load(&pool, &scope, NODE, 0).await, Some(state));
    })
    .await;
}

#[tokio::test]
async fn correct_decision_persists_and_reloads() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, checkpoint) = seed_at_approval(&pool, "company-1", "run-1").await;
        let state = pending(&checkpoint, "company-1", "run-1", 0);
        insert(&pool, &scope, &state).await;
        let forged_authority = named_authority(
            "intruder-1",
            state.approver_user_id(),
            state.approver_pool(),
            state.requester_user_id(),
            state.assignee_user_id(),
            state.phase(),
        );
        assert!(!forged_authority.can_decide);
        let forged = state.decide(ApprovalDecideArgs {
            expected_revision: state.revision(),
            scope: state.scope(),
            decider_user_id: "intruder-1",
            authority: &forged_authority,
            action: ApprovalDecision::Approve,
            note: "",
            key: "forged-1",
            now: DECIDED_AT,
        });
        assert_eq!(
            forged.unwrap_err().code,
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(load(&pool, &scope, NODE, 0).await, Some(state.clone()));
        let prior = load(&pool, &scope, NODE, 0).await.unwrap();
        let done = decided(&prior, "decision-1");
        assert!(done.is_decided());
        assert_eq!(done.revision(), 1);
        assert_eq!(done.decided_by(), Some("approver-1"));
        assert_eq!(done.decision_key(), Some("decision-1"));
        assert_eq!(done.decided_at(), Some(DECIDED_AT));
        record_attempt(&pool, &scope, &prior, &done).await.unwrap();
        assert_eq!(load(&pool, &scope, NODE, 0).await, Some(done.clone()));
        assert_eq!(
            approval_row(&pool, "company-1", "run-1").await,
            Some((1, 1, "approved".to_owned()))
        );
        record_attempt(&pool, &scope, &prior, &done).await.unwrap();
        assert_eq!(load(&pool, &scope, NODE, 0).await, Some(done));
    })
    .await;
}

#[tokio::test]
async fn expired_decision_is_refused_and_row_stays_pending() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, checkpoint) = seed_at_approval(&pool, "company-1", "run-1").await;
        let state = pending(&checkpoint, "company-1", "run-1", 0);
        insert(&pool, &scope, &state).await;
        let prior = load(&pool, &scope, NODE, 0).await.unwrap();
        let authority = named_authority(
            "approver-1",
            prior.approver_user_id(),
            prior.approver_pool(),
            prior.requester_user_id(),
            prior.assignee_user_id(),
            prior.phase(),
        );
        assert!(authority.can_decide);
        for now in [EXPIRES, EXPIRES + 1] {
            let refused = prior.decide(ApprovalDecideArgs {
                expected_revision: prior.revision(),
                scope: prior.scope(),
                decider_user_id: "approver-1",
                authority: &authority,
                action: ApprovalDecision::Approve,
                note: "",
                key: "late-1",
                now,
            });
            assert_eq!(refused.unwrap_err().code, "GRAPH_APPROVAL_EXPIRED");
        }
        assert_eq!(load(&pool, &scope, NODE, 0).await, Some(state.clone()));
        assert_eq!(
            approval_row(&pool, "company-1", "run-1").await,
            Some((1, 0, "pending".to_owned()))
        );
        let done = decided(&prior, "decision-1");
        record_attempt(&pool, &scope, &prior, &done).await.unwrap();
        assert_eq!(load(&pool, &scope, NODE, 0).await, Some(done));
    })
    .await;
}

#[tokio::test]
async fn cross_scope_loads_and_writes_stay_in_tenant() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope1, checkpoint1) = seed_at_approval(&pool, "company-1", "run-1").await;
        let (scope2, checkpoint2) = seed_at_approval(&pool, "company-2", "run-1").await;
        let state1 = pending(&checkpoint1, "company-1", "run-1", 0);
        let state2 = pending(&checkpoint2, "company-2", "run-1", 0);
        insert(&pool, &scope1, &state1).await;
        insert(&pool, &scope2, &state2).await;
        assert_eq!(load(&pool, &scope1, NODE, 0).await, Some(state1.clone()));
        assert_eq!(load(&pool, &scope2, NODE, 0).await, Some(state2.clone()));
        let mut foreign_run = scope1.clone();
        foreign_run.run_key = "run-9".to_owned();
        assert_eq!(load(&pool, &foreign_run, NODE, 0).await, None);
        let mut foreign_tenant = scope1.clone();
        foreign_tenant.company = CompanyId::new("company-9").unwrap();
        assert_eq!(load(&pool, &foreign_tenant, NODE, 0).await, None);
        assert_eq!(load(&pool, &scope1, "e", 0).await, None);
        assert_eq!(load(&pool, &scope1, NODE, 1).await, None);
        assert_eq!(
            code_of(insert_attempt(&pool, &scope2, &state1).await).1,
            "GRAPH_APPROVAL_INVALID"
        );
        let done1 = decided(&state1, "decision-1");
        assert_eq!(
            code_of(record_attempt(&pool, &scope2, &state1, &done1).await),
            (FailureKind::InvalidInput, "GRAPH_APPROVAL_SCOPE_MISMATCH")
        );
        assert_eq!(load(&pool, &scope1, NODE, 0).await, Some(state1));
        assert_eq!(load(&pool, &scope2, NODE, 0).await, Some(state2));
        assert_eq!(
            approval_row(&pool, "company-1", "run-1").await,
            Some((1, 0, "pending".to_owned()))
        );
        assert_eq!(
            approval_row(&pool, "company-2", "run-1").await,
            Some((1, 0, "pending".to_owned()))
        );
    })
    .await;
}

#[tokio::test]
async fn stale_concurrent_decision_has_single_winner() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        let (scope, checkpoint) = seed_at_approval(&pool, "company-1", "run-1").await;
        let prior = pending(&checkpoint, "company-1", "run-1", 0);
        insert(&pool, &scope, &prior).await;
        let done_a = decided(&prior, "decision-a");
        let done_b = decided(&prior, "decision-b");
        let barrier = Arc::new(tokio::sync::Barrier::new(2));
        let mut handles = Vec::new();
        for done in [done_a.clone(), done_b.clone()] {
            let pool = pool.clone();
            let scope = scope.clone();
            let prior = prior.clone();
            let barrier = barrier.clone();
            handles.push(tokio::spawn(async move {
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                barrier.wait().await;
                let result = PgGraphApprovalStore::new()
                    .record_decision(&mut *tx, &scope, &prior, &done)
                    .await;
                match result {
                    Ok(()) => {
                        tx.commit().await.unwrap();
                        "ok".to_owned()
                    }
                    Err(error) => {
                        tx.rollback().await.unwrap();
                        business(error).code.to_owned()
                    }
                }
            }));
        }
        let mut outcomes = Vec::new();
        for handle in handles {
            outcomes.push(handle.await.unwrap());
        }
        outcomes.sort();
        assert_eq!(
            outcomes,
            vec![
                "GRAPH_APPROVAL_REVISION_CONFLICT".to_owned(),
                "ok".to_owned()
            ]
        );
        let reloaded = load(&pool, &scope, NODE, 0).await.unwrap();
        assert!(reloaded == done_a || reloaded == done_b, "{reloaded:?}");
        assert_eq!(reloaded.revision(), 1);
        assert_eq!(
            approval_row(&pool, "company-1", "run-1").await,
            Some((1, 1, "approved".to_owned()))
        );
    })
    .await;
}

#[tokio::test]
async fn rollback_discards_open_and_decision() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, checkpoint) = seed_at_approval(&pool, "company-1", "run-1").await;
        let state = pending(&checkpoint, "company-1", "run-1", 0);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            PgGraphApprovalStore::new()
                .insert_pending(&mut *tx, &scope, &state)
                .await
                .unwrap();
            tx.rollback().await.unwrap();
        }
        assert_eq!(load(&pool, &scope, NODE, 0).await, None);
        assert_eq!(approval_row(&pool, "company-1", "run-1").await, None);
        insert(&pool, &scope, &state).await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let prior = PgGraphApprovalStore::new()
                .load_locked(&mut *tx, &scope, NODE, 0)
                .await
                .unwrap()
                .unwrap();
            let done = decided(&prior, "decision-1");
            PgGraphApprovalStore::new()
                .record_decision(&mut *tx, &scope, &prior, &done)
                .await
                .unwrap();
            tx.rollback().await.unwrap();
        }
        assert_eq!(load(&pool, &scope, NODE, 0).await, Some(state));
        assert_eq!(
            approval_row(&pool, "company-1", "run-1").await,
            Some((1, 0, "pending".to_owned()))
        );
    })
    .await;
}

#[tokio::test]
async fn approved_replay_after_run_advance_is_idempotent() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, checkpoint) = seed_at_approval(&pool, "company-1", "run-1").await;
        let prior = pending(&checkpoint, "company-1", "run-1", 0);
        insert(&pool, &scope, &prior).await;
        let done = decided(&prior, "decision-1");
        record_attempt(&pool, &scope, &prior, &done).await.unwrap();
        let advanced = done
            .complete_checkpoint(
                &checkpoint,
                checkpoint.revision(),
                checkpoint.scope(),
                checkpoint.lease_generation(),
                "k-a",
                Some("e"),
            )
            .unwrap();
        assert_eq!(advanced.current_node(), Some("e"));
        assert!(advanced.is_completed(NODE));
        let now = db_now(&pool).await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let run = PgGraphRunStore::new()
                .complete_step(
                    &mut *tx,
                    RunCompleteStepArgs {
                        scope: &scope,
                        owner_token: OWNER,
                        expected_revision: checkpoint.revision(),
                        node_id: NODE,
                        step_key: "k-a",
                        output: "approved",
                        next_node: Some("e"),
                        now,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            assert_eq!(run.checkpoint.current_node(), Some("e"));
            assert_eq!(run.status, "running");
        }
        assert_eq!(
            approval_row(&pool, "company-1", "run-1").await,
            Some((1, 1, "approved".to_owned()))
        );
        let replayed = try_decide_as(
            &done,
            "approver-1",
            ApprovalDecision::Approve,
            "",
            "decision-1",
        )
        .unwrap();
        assert_eq!(replayed, done);
        record_attempt(&pool, &scope, &done, &replayed)
            .await
            .unwrap();
        record_attempt(&pool, &scope, &prior, &done).await.unwrap();
        assert_eq!(load(&pool, &scope, NODE, 0).await, Some(done.clone()));
        assert_eq!(
            approval_row(&pool, "company-1", "run-1").await,
            Some((1, 1, "approved".to_owned()))
        );
        let changed = try_decide_as(
            &prior,
            "approver-1",
            ApprovalDecision::Reject,
            "no",
            "decision-1",
        )
        .unwrap();
        assert_eq!(
            code_of(record_attempt(&pool, &scope, &prior, &changed).await),
            (FailureKind::Conflict, "GRAPH_APPROVAL_REVISION_CONFLICT")
        );
        assert_eq!(
            try_decide_as(
                &done,
                "approver-1",
                ApprovalDecision::Reject,
                "no",
                "decision-1",
            )
            .unwrap_err()
            .code,
            "GRAPH_APPROVAL_REVISION_CONFLICT"
        );
        let wrong = ApprovalScope::new("company-1", "run-1", NODE, 1).unwrap();
        let authority = named_authority(
            "approver-1",
            done.approver_user_id(),
            done.approver_pool(),
            done.requester_user_id(),
            done.assignee_user_id(),
            done.phase(),
        );
        assert_eq!(
            done.decide(ApprovalDecideArgs {
                expected_revision: done.revision(),
                scope: &wrong,
                decider_user_id: "approver-1",
                authority: &authority,
                action: ApprovalDecision::Approve,
                note: "",
                key: "decision-1",
                now: DECIDED_AT,
            })
            .unwrap_err()
            .code,
            "GRAPH_APPROVAL_SCOPE_MISMATCH"
        );
        let mut foreign = scope.clone();
        foreign.run_key = "run-9".to_owned();
        assert_eq!(
            code_of(record_attempt(&pool, &foreign, &done, &done).await),
            (FailureKind::InvalidInput, "GRAPH_APPROVAL_SCOPE_MISMATCH")
        );
        let other_actor = try_decide_as(
            &prior,
            "pool-1",
            ApprovalDecision::Approve,
            "",
            "decision-1",
        )
        .unwrap();
        assert_eq!(
            code_of(record_attempt(&pool, &scope, &prior, &other_actor).await),
            (FailureKind::Conflict, "GRAPH_APPROVAL_REVISION_CONFLICT")
        );
        assert_eq!(
            try_decide_as(&done, "pool-1", ApprovalDecision::Approve, "", "decision-1",)
                .unwrap_err()
                .code,
            "GRAPH_APPROVAL_REVISION_CONFLICT"
        );
        assert_eq!(load(&pool, &scope, NODE, 0).await, Some(done));
        assert_eq!(
            approval_row(&pool, "company-1", "run-1").await,
            Some((1, 1, "approved".to_owned()))
        );
    })
    .await;
}
