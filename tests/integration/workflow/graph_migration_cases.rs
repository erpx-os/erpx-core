use super::{
    DatabasePool, FailureKind, RevisionInsertArgs, assert_graph_error, business, db_now, fixture,
    graph_run_row, graph_run_step_count, insert_graph_revision, migrate,
};
use erpx_platform_shared_server::public::{CompanyId, UserId};
use erpx_workflow_server::public::graph::GraphDocument;

use erpx_workflow_server::public::graph_loop::{AddLoopArgs, AdvanceLoopArgs};
use erpx_workflow_server::public::graph_loop::{GraphLoopScope, PgGraphLoopStore};
use erpx_workflow_server::public::graph_subflow::{
    GraphSubflowScope, GraphSubflowTransition, InputBinding, OutputBinding, PgGraphSubflowStore,
    Port, Privilege, SubflowContract, SubflowInvocation, SubflowStack, ValueKind,
};
use erpx_workflow_server::public::graph_timer::{
    GraphTimerSchedule, GraphTimerScope, PgGraphTimerStore, ScheduleArgs,
};
use std::collections::BTreeMap;
use erpx_workflow_server::public::graph_migration::{
    GraphMigration, GraphMigrationPersist, GraphMigrationScope, MigrationPlan,
    PgGraphMigrationStore, plan_migration,
};
use erpx_workflow_server::public::graph_revision::ActivateArgs;
use erpx_workflow_server::public::graph_revision::{
    GraphRevision, GraphRevisionInsert, PgGraphRevisionStore,
};
use erpx_workflow_server::public::graph_run::RunCompleteStepArgs;
use erpx_workflow_server::public::graph_run::{
    CheckpointScope, CheckpointState, CheckpointStatus, GraphRunScope, GraphRunStart,
    PgGraphRunStore, StepArgs,
};
use serde_json::Value;
use sqlx::Connection;

const DOC_V1: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"b\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_V2_TASK: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"x\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"x\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"x\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"b\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_V2_APPR: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"appr\",\"kind\":\"approval\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"b\",\"to\":\"appr\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"appr\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_V2_RELAXED: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"appr\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"b\",\"to\":\"appr\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"appr\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_V3: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"appr\",\"kind\":\"approval\"},{\"id\":\"x\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"b\",\"to\":\"appr\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"appr\",\"to\":\"x\",\"kind\":\"next\"},{\"id\":\"e5\",\"from\":\"x\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_V2_XTASK: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"x\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"b\",\"to\":\"x\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"x\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_V2_APPR_BEFORE_X: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"appr\",\"kind\":\"approval\"},{\"id\":\"x\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"b\",\"to\":\"appr\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"appr\",\"to\":\"x\",\"kind\":\"next\"},{\"id\":\"e5\",\"from\":\"x\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_V2_APPR_BEFORE_B: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"appr\",\"kind\":\"approval\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"appr\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"appr\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"b\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_V2_B_APPR: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"approval\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"b\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_BAD_KIND: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"approval\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"b\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_SPLIT_V1: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"sp\",\"kind\":\"split\",\"config\":{\"join\":\"j\"}},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"j\",\"kind\":\"join\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"sp\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"sp\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"sp\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"a\",\"to\":\"j\",\"kind\":\"next\"},{\"id\":\"e5\",\"from\":\"b\",\"to\":\"j\",\"kind\":\"next\"},{\"id\":\"e6\",\"from\":\"j\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_SPLIT_V2: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"sp\",\"kind\":\"split\",\"config\":{\"join\":\"j\"}},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"j\",\"kind\":\"join\"},{\"id\":\"x\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"sp\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"sp\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"sp\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"a\",\"to\":\"j\",\"kind\":\"next\"},{\"id\":\"e5\",\"from\":\"b\",\"to\":\"j\",\"kind\":\"next\"},{\"id\":\"e6\",\"from\":\"j\",\"to\":\"x\",\"kind\":\"next\"},{\"id\":\"e7\",\"from\":\"x\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_V2_EXECUTED_APPROVAL: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"approval\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"appr\",\"kind\":\"approval\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"b\",\"to\":\"appr\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"appr\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_V1_APPR_CUR: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"appr\",\"kind\":\"approval\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"appr\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"appr\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_V2_APPR_AFTER_CUR: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"appr\",\"kind\":\"approval\"},{\"id\":\"appr2\",\"kind\":\"approval\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"appr\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"appr\",\"to\":\"appr2\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"appr2\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_V2_APPR_BEFORE_CUR: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"appr2\",\"kind\":\"approval\"},{\"id\":\"appr\",\"kind\":\"approval\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"appr2\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"appr2\",\"to\":\"appr\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"appr\",\"to\":\"e\",\"kind\":\"next\"}]}";
const OWNER: &str = "owner-1-token-0001";
const DOC_TIMER_V1: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"c\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"b\",\"to\":\"c\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"c\",\"to\":\"e\",\"kind\":\"next\"}]}";

fn user() -> UserId {
    UserId::new("user-1").unwrap()
}

fn migration_scope(company_id: &str, run_key: &str) -> GraphMigrationScope {
    GraphMigrationScope {
        company: CompanyId::new(company_id).unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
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

fn document(doc: &str) -> GraphDocument {
    GraphDocument::parse(doc).unwrap()
}

fn with_amount(doc: &str, node: &str, amount: &str) -> String {
    let from = format!("\"id\":\"{node}\",\"kind\":\"task\"");
    let to = format!("\"id\":\"{node}\",\"kind\":\"task\",\"config\":{{\"amount\":{amount}}}");
    let out = doc.replacen(&from, &to, 1);
    assert_ne!(out, doc);
    out
}

async fn insert_raw_pending_run(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
    checkpoint: &CheckpointState,
    now: i64,
) {
    sqlx::query(
        "INSERT INTO workflow_graph_runs(company_id,product,workflow,run_key,start_node,version,status,cursor_node,cursor_seq,output,lease_token,lease_fence,lease_until,created_at,updated_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10::jsonb,$11,$12,$13,$14,$15)",
    )
    .bind(company_id)
    .bind("finance")
    .bind("approve")
    .bind(run_key)
    .bind("s")
    .bind(1_i64)
    .bind("pending")
    .bind(None::<&str>)
    .bind(0_i64)
    .bind(checkpoint.encode().unwrap())
    .bind(None::<&str>)
    .bind(0_i64)
    .bind(None::<i64>)
    .bind(now)
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn insert_branch_run(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
    split_output: &str,
    now: i64,
) -> CheckpointState {
    let scope = CheckpointScope::new(company_id, run_key).unwrap();
    let checkpoint = CheckpointState::for_document(
        scope.clone(),
        "approve",
        1,
        &document(DOC_SPLIT_V1),
        "s",
    )
    .unwrap()
    .acquire_lease(0, &scope)
    .unwrap()
    .complete_step(StepArgs {
        expected_revision: 1,
        scope: &scope,
        lease_generation: 1,
        node_id: "s",
        key: "k-s",
        output: "out-s",
        next_node: Some("sp"),
    })
    .unwrap()
    .complete_step(StepArgs {
        expected_revision: 2,
        scope: &scope,
        lease_generation: 1,
        node_id: "sp",
        key: "k-sp",
        output: split_output,
        next_node: Some("a"),
    })
    .unwrap()
    .release_lease(3, &scope, 1)
    .unwrap();
    insert_raw_pending_run(pool, company_id, run_key, &checkpoint, now).await;
    sqlx::query(
        "UPDATE workflow_graph_runs SET cursor_node='a',cursor_seq=$3,lease_fence=$4 \
         WHERE company_id=$1 AND product='finance' AND workflow='approve' AND run_key=$2",
    )
    .bind(company_id)
    .bind(run_key)
    .bind(i64::try_from(checkpoint.revision()).unwrap())
    .bind(i64::try_from(checkpoint.lease_generation()).unwrap())
    .execute(pool.raw())
    .await
    .unwrap();
    for (seq, step_key, node_id, next_node, output) in [
        (1_i64, "k-s", "s", "sp", "out-s"),
        (2_i64, "k-sp", "sp", "a", split_output),
    ] {
        sqlx::query(
            "INSERT INTO workflow_graph_run_steps(company_id,product,workflow,run_key,seq,step_key,node_id,next_node,status,output,lease_fence,created_at) \
             VALUES($1,'finance','approve',$2,$3,$4,$5,$6,'completed',$7::jsonb,1,$8)",
        )
        .bind(company_id)
        .bind(run_key)
        .bind(seq)
        .bind(step_key)
        .bind(node_id)
        .bind(next_node)
        .bind(Value::String(output.to_owned()).to_string())
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
    }
    checkpoint
}

async fn seed_graph(pool: &DatabasePool, company_id: &str, versions: &[(i64, &str)]) {
    let company = CompanyId::new(company_id).unwrap();
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let revisions = PgGraphRevisionStore::new();
    for &(version, doc) in versions {
        let revision = GraphRevision {
            company: company.clone(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            version,
            document: document(doc),
            created_by: user(),
            created_at: 100,
        };
        assert_eq!(
            revisions.insert_revision(&mut tx, &revision).await.unwrap(),
            GraphRevisionInsert::Inserted
        );
    }
    revisions
        .activate(
            &mut tx,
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

async fn start_run(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
    now: i64,
) -> CheckpointState {
    let scope = run_scope(company_id, run_key);
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphRunStore::new();
    let (run, start) = store.start(&mut tx, &scope, "s", now).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(start, GraphRunStart::Started);
    run.checkpoint
}

async fn complete_first_steps(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
    base: i64,
) -> CheckpointState {
    let scope = run_scope(company_id, run_key);
    let claimed = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        let run = store
            .acquire_lease(&mut tx, &scope, OWNER, base + 2_000, base + 602_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let stepped_s = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        let run = store
            .complete_step(
                &mut tx,
                RunCompleteStepArgs {
                    scope: &scope,
                    owner_token: OWNER,
                    expected_revision: claimed.checkpoint.revision(),
                    node_id: "s",
                    step_key: "k-s",
                    output: "out-s",
                    next_node: Some("a"),
                    now: base + 3_000,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let _stepped_a = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        let run = store
            .complete_step(
                &mut tx,
                RunCompleteStepArgs {
                    scope: &scope,
                    owner_token: OWNER,
                    expected_revision: stepped_s.checkpoint.revision(),
                    node_id: "a",
                    step_key: "k-a",
                    output: "out-a",
                    next_node: Some("b"),
                    now: base + 4_000,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let released = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        let run = store
            .release_lease(&mut tx, &scope, OWNER, base + 5_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    assert_eq!(released.status, "paused");
    assert_eq!(released.cursor_seq, 4);
    assert_eq!(released.checkpoint.revision(), 4);
    assert_eq!(released.checkpoint.current_node(), Some("b"));
    released.checkpoint
}

async fn migrate_committed(
    pool: &DatabasePool,
    scope: &GraphMigrationScope,
    plan: &MigrationPlan,
    now: i64,
) -> (GraphMigration, GraphMigrationPersist) {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphMigrationStore::new();
    let result = store
        .migrate(&mut tx, scope, plan, &user(), now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    result
}

async fn migrate_error(
    pool: &DatabasePool,
    scope: &GraphMigrationScope,
    plan: &MigrationPlan,
    now: i64,
) -> (String, FailureKind) {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphMigrationStore::new();
    let error = business(
        store
            .migrate(&mut tx, scope, plan, &user(), now)
            .await
            .unwrap_err(),
    );
    tx.rollback().await.unwrap();
    (error.code.to_owned(), error.kind)
}

async fn load_migration(
    pool: &DatabasePool,
    scope: &GraphMigrationScope,
    key: &str,
) -> Option<GraphMigration> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphMigrationStore::new();
    let loaded = store.load(&mut tx, scope, key).await.unwrap();
    tx.rollback().await.unwrap();
    loaded
}

async fn successor(
    pool: &DatabasePool,
    scope: &GraphMigrationScope,
    from_version: i64,
) -> Option<GraphMigration> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphMigrationStore::new();
    let loaded = store
        .successor_for(&mut tx, scope, from_version)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    loaded
}

async fn effective(pool: &DatabasePool, scope: &GraphMigrationScope) -> i64 {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphMigrationStore::new();
    let version = store.effective_version(&mut tx, scope).await.unwrap();
    tx.rollback().await.unwrap();
    version
}

async fn migration_count(pool: &DatabasePool, company_id: &str, run_key: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM workflow_graph_migrations WHERE company_id=$1 AND run_key=$2",
    )
    .bind(company_id)
    .bind(run_key)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

fn output_pin(output: &str) -> serde_json::Value {
    let value: Value = serde_json::from_str(output).unwrap();
    value["pin"]["graphRevision"].clone()
}

fn subflow_document(child_version: u32, digest: &str, future_approval: bool) -> String {
    let (nodes, edges) = if future_approval {
        (
            serde_json::json!([
                {"id": "s", "kind": "start"},
                {"id": "sub", "kind": "subflow", "config": {"workflowId": "w-child", "version": child_version, "digest": digest}},
                {"id": "appr", "kind": "approval"},
                {"id": "e", "kind": "end"},
            ]),
            serde_json::json!([
                {"id": "e1", "from": "s", "to": "sub", "kind": "next"},
                {"id": "e2", "from": "sub", "to": "appr", "kind": "next"},
                {"id": "e3", "from": "appr", "to": "e", "kind": "next"},
            ]),
        )
    } else {
        (
            serde_json::json!([
                {"id": "s", "kind": "start"},
                {"id": "sub", "kind": "subflow", "config": {"workflowId": "w-child", "version": child_version, "digest": digest}},
                {"id": "e", "kind": "end"},
            ]),
            serde_json::json!([
                {"id": "e1", "from": "s", "to": "sub", "kind": "next"},
                {"id": "e2", "from": "sub", "to": "e", "kind": "next"},
            ]),
        )
    };
    serde_json::json!({"schemaVersion": 1, "nodes": nodes, "edges": edges}).to_string()
}

fn sub_port(name: &str, kind: ValueKind, required: bool) -> Port {
    Port::new(name, kind, required).unwrap()
}

fn subflow_child_contract(company_id: &str, digest: &str) -> SubflowContract {
    SubflowContract::new(
        "w-child",
        1,
        digest,
        company_id,
        Privilege::Operator,
        vec![
            sub_port("title", ValueKind::Text, true),
            sub_port("count", ValueKind::Integer, true),
        ],
        vec![
            sub_port("result", ValueKind::Text, true),
            sub_port("done", ValueKind::Boolean, true),
        ],
    )
    .unwrap()
}

fn subflow_root_contract(company_id: &str, digest: &str) -> SubflowContract {
    SubflowContract::new(
        "approve",
        1,
        digest,
        company_id,
        Privilege::Administrator,
        vec![sub_port("title", ValueKind::Text, true)],
        vec![sub_port("result", ValueKind::Text, true)],
    )
    .unwrap()
}

fn subflow_child_invocation(company_id: &str, digest: &str) -> SubflowInvocation {
    SubflowInvocation {
        workflow_id: "w-child".to_owned(),
        version: 1,
        digest: digest.to_owned(),
        tenant_id: company_id.to_owned(),
        privilege: Privilege::Operator,
        caller_node: "sub".to_owned(),
        input_bindings: vec![
            InputBinding {
                from: "title".to_owned(),
                to: "title".to_owned(),
            },
            InputBinding {
                from: "count".to_owned(),
                to: "count".to_owned(),
            },
        ],
        output_bindings: vec![
            OutputBinding {
                from: "result".to_owned(),
                to: "outcome".to_owned(),
            },
            OutputBinding {
                from: "done".to_owned(),
                to: "finished".to_owned(),
            },
        ],
    }
}

async fn insert_child_revision(pool: &DatabasePool, company_id: &str) {
    let company = CompanyId::new(company_id).unwrap();
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let revision = GraphRevision {
        company,
        product: "finance".to_owned(),
        workflow: "w-child".to_owned(),
        version: 1,
        document: document(DOC_V1),
        created_by: user(),
        created_at: 100,
    };
    assert_eq!(
        PgGraphRevisionStore::new()
            .insert_revision(&mut tx, &revision)
            .await
            .unwrap(),
        GraphRevisionInsert::Inserted
    );
    tx.commit().await.unwrap();
}

async fn stored_digest(
    pool: &DatabasePool,
    company_id: &str,
    workflow: &str,
    version: i64,
) -> String {
    let stored: String = sqlx::query_scalar(
        "SELECT graph_doc::text FROM workflow_graph_revisions \
         WHERE company_id=$1 AND product='finance' AND workflow=$2 AND version=$3",
    )
    .bind(company_id)
    .bind(workflow)
    .bind(version)
    .fetch_one(pool.raw())
    .await
    .unwrap();
    PgGraphSubflowStore::pin_digest(&stored).unwrap()
}

async fn subflow_step_count(pool: &DatabasePool, company_id: &str, run_key: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM workflow_graph_subflow_steps \
         WHERE company_id=$1 AND product='finance' AND workflow='approve' AND run_key=$2",
    )
    .bind(company_id)
    .bind(run_key)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn invoke_active_subflow(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
    child_digest: &str,
    root_digest: &str,
) -> CheckpointState {
    let scope = run_scope(company_id, run_key);
    let sub_scope = GraphSubflowScope {
        company: CompanyId::new(company_id).unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    };
    let base = db_now(pool).await;
    let claimed = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .acquire_lease(&mut tx, &scope, OWNER, base, base + 600_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let stepped = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .complete_step(
                &mut tx,
                RunCompleteStepArgs {
                    scope: &scope,
                    owner_token: OWNER,
                    expected_revision: claimed.checkpoint.revision(),
                    node_id: "s",
                    step_key: "k-s",
                    output: "out-s",
                    next_node: Some("sub"),
                    now: base + 1_000,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    assert_eq!(stepped.checkpoint.current_node(), Some("sub"));
    let root_contract = subflow_root_contract(company_id, root_digest);
    let root_stack =
        SubflowStack::new(company_id, "approve", 1, root_digest, Privilege::Administrator)
            .unwrap();
    let encoded_root = root_stack.encode().unwrap();
    let child_contract = subflow_child_contract(company_id, child_digest);
    let invocation = subflow_child_invocation(company_id, child_digest);
    let values = BTreeMap::from([
        ("title".to_owned(), serde_json::json!("hello")),
        ("count".to_owned(), serde_json::json!(2)),
    ]);
    let (_, transition) = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let result = PgGraphSubflowStore::new()
            .invoke_persisted(
                &mut tx,
                &sub_scope,
                OWNER,
                &root_contract,
                &encoded_root,
                "k-invoke",
                &child_contract,
                &invocation,
                &values,
                db_now(pool).await,
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        result
    };
    assert_eq!(transition, GraphSubflowTransition::Applied);
    let released = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .release_lease(&mut tx, &scope, OWNER, base + 2_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    assert_eq!(released.status, "paused");
    assert_eq!(released.checkpoint.current_node(), Some("sub"));
    assert_eq!(released.checkpoint.steps().len(), 1);
    released.checkpoint
}

async fn schedule_timer(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
    node_id: &str,
    now: i64,
) {
    let scope = GraphTimerScope {
        company: CompanyId::new(company_id).unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    };
    let payload = serde_json::json!({"wake": true});
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let (_, outcome) = PgGraphTimerStore::new()
        .schedule(
            &mut tx,
            ScheduleArgs {
                scope: &scope,
                timer_key: "timer-1",
                node_id,
                due_at: now + 3_600_000,
                payload: &payload,
                now,
            },
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(outcome, GraphTimerSchedule::Scheduled);
}

async fn timer_row(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
) -> (String, String, i64) {
    sqlx::query_as(
        "SELECT node_id,status,due_at FROM workflow_graph_timers \
         WHERE company_id=$1 AND product='finance' AND workflow='approve' AND run_key=$2 AND timer_key='timer-1'",
    )
    .bind(company_id)
    .bind(run_key)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

#[tokio::test]
async fn graph_migration_pending_default_migrates_compatible_target() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(&pool, "company-1", &[(1, DOC_V1), (2, DOC_V2_TASK)]).await;
        let checkpoint = start_run(&pool, "company-1", "run-1", base + 1_000).await;
        assert_eq!(checkpoint.revision(), 0);
        assert_eq!(checkpoint.current_node(), Some("s"));
        assert!(checkpoint.steps().is_empty());
        let scope = migration_scope("company-1", "run-1");
        let plan = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(DOC_V2_TASK),
            2,
            "mig-pending",
        )
        .unwrap();
        assert_eq!(plan.base_revision(), 0);
        assert!(plan.added_approvals().is_empty());
        let now = base + 10_000;
        let (record, persisted) = migrate_committed(&pool, &scope, &plan, now).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(record.company, CompanyId::new("company-1").unwrap());
        assert_eq!(record.product, "finance");
        assert_eq!(record.workflow, "approve");
        assert_eq!(record.run_key, "run-1");
        assert_eq!(record.migration_key, "mig-pending");
        assert_eq!(record.from_version, 1);
        assert_eq!(record.to_version, 2);
        assert_eq!(record.from_schema_version, 1);
        assert_eq!(record.to_schema_version, 1);
        assert_eq!(record.base_revision, 0);
        assert_eq!(&record.plan, &plan);
        assert_eq!(record.created_by, user());
        assert_eq!(record.created_at, now);
        assert_eq!(record.migrated.pin().graph_revision(), 2);
        assert_eq!(record.migrated.revision(), 1);
        assert_eq!(record.migrated.current_node(), Some("s"));
        assert!(record.migrated.steps().is_empty());
        assert_eq!(
            load_migration(&pool, &scope, "mig-pending").await,
            Some(record.clone())
        );
        assert_eq!(successor(&pool, &scope, 1).await, Some(record));
        assert_eq!(successor(&pool, &scope, 2).await, None);
        assert_eq!(effective(&pool, &scope).await, 2);
        let row = graph_run_row(&pool, "company-1", "finance", "approve", "run-1")
            .await
            .unwrap();
        assert_eq!(row.0, 1);
        assert_eq!(row.1, "pending");
        assert_eq!(row.2.as_deref(), Some("s"));
        assert_eq!(row.3, 1);
        assert_eq!(row.5, None);
        assert_eq!(row.6, 0);
        assert_eq!(row.7, None);
        let after = db_now(&pool).await;
        assert!((base..=after).contains(&row.8), "{row:?}");
        assert!((base..=after).contains(&row.9), "{row:?}");
        assert!(row.8 <= row.9, "{row:?}");
        assert_eq!(output_pin(&row.4), serde_json::json!(2));
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 1);
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 0);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_future_approval_is_preserved() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(&pool, "company-1", &[(1, DOC_V1), (2, DOC_V2_APPR)]).await;
        start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let checkpoint = complete_first_steps(&pool, "company-1", "run-1", base).await;
        assert_eq!(checkpoint.revision(), 4);
        assert_eq!(checkpoint.current_node(), Some("b"));
        assert_eq!(checkpoint.steps().len(), 2);
        let scope = migration_scope("company-1", "run-1");
        let plan = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(DOC_V2_APPR),
            2,
            "mig-appr",
        )
        .unwrap();
        assert_eq!(plan.added_approvals(), ["appr"]);
        let now = base + 20_000;
        let (record, persisted) = migrate_committed(&pool, &scope, &plan, now).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(record.base_revision, 4);
        assert_eq!(record.plan.added_approvals(), ["appr"]);
        assert_eq!(record.migrated.pin().graph_revision(), 2);
        assert_eq!(record.migrated.revision(), 5);
        assert_eq!(record.migrated.current_node(), Some("b"));
        assert_eq!(record.migrated.step_output("s"), Some("out-s"));
        assert_eq!(record.migrated.step_output("a"), Some("out-a"));
        assert_eq!(record.migrated.steps(), checkpoint.steps());
        assert_eq!(
            load_migration(&pool, &scope, "mig-appr").await,
            Some(record)
        );
        assert_eq!(effective(&pool, &scope).await, 2);
        let row = graph_run_row(&pool, "company-1", "finance", "approve", "run-1")
            .await
            .unwrap();
        let after = db_now(&pool).await;
        assert_eq!(row.1, "paused");
        assert_eq!(row.2.as_deref(), Some("b"));
        assert_eq!(row.3, 5);
        assert_eq!(row.5, None);
        assert_eq!(row.7, None);
        assert!((base..=after).contains(&row.9), "{row:?}");
        assert_eq!(output_pin(&row.4), serde_json::json!(2));
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 1);
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 2);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_successor_chain_and_stale_fencing() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(&pool, "company-1", &[(1, DOC_V1), (2, DOC_V2_APPR), (3, DOC_V3)]).await;
        start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let checkpoint = complete_first_steps(&pool, "company-1", "run-1", base).await;
        let scope = migration_scope("company-1", "run-1");
        let run = run_scope("company-1", "run-1");
        let approved_plan = plan_migration(&checkpoint, &document(DOC_V1), &document(DOC_V2_APPR), 2, "mig-1")
            .unwrap();
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let claimed = store
                .acquire_lease(&mut tx, &run, OWNER, base + 6_000, base + 606_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            claimed
        };
        assert_eq!(claimed.checkpoint.revision(), 5);
        assert_eq!(
            migrate_error(&pool, &scope, &approved_plan, base + 7_000).await,
            ("GRAPH_MIGRATION_LEASE_HELD".to_owned(), FailureKind::Conflict)
        );
        assert_eq!(load_migration(&pool, &scope, "mig-1").await, None);
        let released = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let released = store
                .release_lease(&mut tx, &run, OWNER, base + 8_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            released
        };
        assert_eq!(released.checkpoint.revision(), 6);
        let plan1 = plan_migration(&released.checkpoint, &document(DOC_V1), &document(DOC_V2_APPR), 2, "mig-1")
            .unwrap();
        let (record1, persisted) = migrate_committed(&pool, &scope, &plan1, base + 20_000).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(record1.migrated.revision(), 7);
        assert_eq!(record1.migrated.pin().graph_revision(), 2);
        let plan2 = plan_migration(&record1.migrated, &document(DOC_V2_APPR), &document(DOC_V3), 3, "mig-2")
            .unwrap();
        assert_eq!(plan2.base_revision(), 7);
        assert!(plan2.added_approvals().is_empty());
        let (record2, persisted) = migrate_committed(&pool, &scope, &plan2, base + 21_000).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(record2.from_version, 2);
        assert_eq!(record2.to_version, 3);
        assert_eq!(record2.base_revision, 7);
        assert_eq!(record2.migrated.pin().graph_revision(), 3);
        assert_eq!(record2.migrated.revision(), 8);
        assert_eq!(successor(&pool, &scope, 1).await, Some(record1));
        assert_eq!(successor(&pool, &scope, 2).await, Some(record2));
        assert_eq!(successor(&pool, &scope, 3).await, None);
        assert_eq!(effective(&pool, &scope).await, 3);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 2);
        let stale_checkpoint = start_run(&pool, "company-1", "run-stale", base + 1_000).await;
        let stale_scope = migration_scope("company-1", "run-stale");
        let honest = plan_migration(&stale_checkpoint, &document(DOC_V1), &document(DOC_V2_APPR), 2, "mig-stale")
            .unwrap();
        let mut tampered: Value = serde_json::from_str(&honest.encode().unwrap()).unwrap();
        tampered["fromRevision"] = serde_json::json!(2);
        tampered["toRevision"] = serde_json::json!(3);
        let tampered = MigrationPlan::parse(&tampered.to_string()).unwrap();
        assert_eq!(
            migrate_error(&pool, &stale_scope, &tampered, base + 20_000).await,
            ("GRAPH_MIGRATION_STALE_VERSION".to_owned(), FailureKind::Conflict)
        );
        assert_eq!(load_migration(&pool, &stale_scope, "mig-stale").await, None);
        assert_eq!(effective(&pool, &stale_scope).await, 1);
        assert_eq!(migration_count(&pool, "company-1", "run-stale").await, 0);
        sqlx::query(
            "UPDATE workflow_graph_runs SET lease_token='claim-token-1',lease_until=$1,updated_at=$2 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .bind(base + 900_000)
        .bind(base + 22_000)
        .execute(pool.raw())
        .await
        .unwrap();
        let claimed_row = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await.unwrap();
        assert_eq!(claimed_row.5.as_deref(), Some("claim-token-1"));
        sqlx::query(
            "UPDATE workflow_graph_runs SET lease_token=NULL,lease_until=NULL,updated_at=$1 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .bind(base + 23_000)
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "UPDATE workflow_graph_runs SET output=$1::jsonb,cursor_seq=9,updated_at=$2 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .bind(released.checkpoint.encode().unwrap())
        .bind(base + 24_000)
        .execute(pool.raw())
        .await
        .unwrap();
        let stale_row = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await.unwrap();
        assert_eq!(stale_row.5, None);
        assert_eq!(output_pin(&stale_row.4), serde_json::json!(1));
        let stale_claim = sqlx::query(
            "UPDATE workflow_graph_runs SET lease_token='stale-token-1',lease_until=$1,updated_at=$2 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .bind(base + 900_000)
        .bind(base + 25_000)
        .execute(pool.raw())
        .await
        .unwrap_err();
        assert_graph_error(&stale_claim, "23514", "WORKFLOW_GRAPH_RUN_STALE_VERSION_CLAIM");
        let fenced_row = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await.unwrap();
        assert_eq!(fenced_row.5, None);
        assert_eq!(fenced_row.7, None);
        assert_eq!(fenced_row.9, base + 24_000);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_replay_returns_existing_record() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(&pool, "company-1", &[(1, DOC_V1), (2, DOC_V2_APPR)]).await;
        start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let checkpoint = complete_first_steps(&pool, "company-1", "run-1", base).await;
        let scope = migration_scope("company-1", "run-1");
        let plan = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(DOC_V2_APPR),
            2,
            "mig-1",
        )
        .unwrap();
        let now = base + 20_000;
        let (record, persisted) = migrate_committed(&pool, &scope, &plan, now).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        let row_before = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await;
        let (replayed, persisted) = migrate_committed(&pool, &scope, &plan, now).await;
        assert_eq!(persisted, GraphMigrationPersist::Replayed);
        assert_eq!(replayed, record);
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            row_before
        );
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 1);
        assert_eq!(
            migrate_error(&pool, &scope, &plan, base + 21_000).await,
            (
                "GRAPH_MIGRATION_CONCURRENT".to_owned(),
                FailureKind::Conflict
            )
        );
        let rival = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(DOC_V2_APPR),
            2,
            "mig-other",
        )
        .unwrap();
        assert_eq!(
            migrate_error(&pool, &scope, &rival, now).await,
            (
                "GRAPH_MIGRATION_CONCURRENT".to_owned(),
                FailureKind::Conflict
            )
        );
        assert_eq!(load_migration(&pool, &scope, "mig-other").await, None);
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            row_before
        );
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_isolation_between_companies() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(&pool, "company-1", &[(1, DOC_V1), (2, DOC_V2_APPR)]).await;
        seed_graph(&pool, "company-2", &[(1, DOC_V1), (2, DOC_V2_APPR)]).await;
        let checkpoint1 = start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let checkpoint2 = start_run(&pool, "company-2", "run-1", base + 1_000).await;
        let scope1 = migration_scope("company-1", "run-1");
        let scope2 = migration_scope("company-2", "run-1");
        let plan1 = plan_migration(
            &checkpoint1,
            &document(DOC_V1),
            &document(DOC_V2_APPR),
            2,
            "mig-1",
        )
        .unwrap();
        let plan2 = plan_migration(
            &checkpoint2,
            &document(DOC_V1),
            &document(DOC_V2_APPR),
            2,
            "mig-1",
        )
        .unwrap();
        let now = base + 20_000;
        let (record1, persisted) = migrate_committed(&pool, &scope1, &plan1, now).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(load_migration(&pool, &scope2, "mig-1").await, None);
        assert_eq!(effective(&pool, &scope2).await, 1);
        assert_eq!(migration_count(&pool, "company-2", "run-1").await, 0);
        let row2 = graph_run_row(&pool, "company-2", "finance", "approve", "run-1")
            .await
            .unwrap();
        assert_eq!(row2.1, "pending");
        assert_eq!(row2.3, 0);
        assert_eq!(output_pin(&row2.4), serde_json::json!(1));
        assert_eq!(
            migrate_error(&pool, &scope2, &plan1, now).await,
            (
                "GRAPH_MIGRATION_SCOPE_MISMATCH".to_owned(),
                FailureKind::InvalidInput
            )
        );
        let (record2, persisted) = migrate_committed(&pool, &scope2, &plan2, now).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(record2.company, CompanyId::new("company-2").unwrap());
        assert_ne!(record1, record2);
        assert_eq!(load_migration(&pool, &scope1, "mig-1").await, Some(record1));
        assert_eq!(load_migration(&pool, &scope2, "mig-1").await, Some(record2));
        assert_eq!(effective(&pool, &scope1).await, 2);
        assert_eq!(effective(&pool, &scope2).await, 2);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 1);
        assert_eq!(migration_count(&pool, "company-2", "run-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_incompatible_refused_without_writes() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(&pool, "company-1", &[(1, DOC_V1), (2, DOC_V2_APPR)]).await;
        start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let checkpoint = complete_first_steps(&pool, "company-1", "run-1", base).await;
        let scope = migration_scope("company-1", "run-1");
        let row_before = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await;
        let bad = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(DOC_BAD_KIND),
            2,
            "mig-bad",
        )
        .unwrap_err();
        assert_eq!(bad.code, "GRAPH_MIGRATION_INCOMPATIBLE");
        assert_eq!(bad.kind, FailureKind::InvalidInput);
        let bypass = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(DOC_V2_XTASK),
            2,
            "mig-bypass",
        )
        .unwrap();
        assert!(bypass.added_approvals().is_empty());
        assert_eq!(
            migrate_error(&pool, &scope, &bypass, base + 20_000).await,
            (
                "GRAPH_MIGRATION_APPROVAL_BYPASS".to_owned(),
                FailureKind::InvalidInput
            )
        );
        let unpublished = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(DOC_V2_APPR),
            9,
            "mig-9",
        )
        .unwrap();
        assert_eq!(
            migrate_error(&pool, &scope, &unpublished, base + 20_000).await,
            (
                "GRAPH_MIGRATION_TARGET_UNPUBLISHED".to_owned(),
                FailureKind::Conflict
            )
        );
        assert_eq!(load_migration(&pool, &scope, "mig-bad").await, None);
        assert_eq!(load_migration(&pool, &scope, "mig-bypass").await, None);
        assert_eq!(load_migration(&pool, &scope, "mig-9").await, None);
        assert_eq!(effective(&pool, &scope).await, 1);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 0);
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            row_before
        );
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 2);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_approval_relaxation_refused_without_writes() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(&pool, "company-1", &[(1, DOC_V2_APPR), (2, DOC_V2_RELAXED)]).await;
        start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let checkpoint = complete_first_steps(&pool, "company-1", "run-1", base).await;
        let scope = migration_scope("company-1", "run-1");
        let row_before = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await;
        let refused = plan_migration(
            &checkpoint,
            &document(DOC_V2_APPR),
            &document(DOC_V2_RELAXED),
            2,
            "mig-relax",
        )
        .unwrap_err();
        assert_eq!(refused.code, "GRAPH_MIGRATION_INCOMPATIBLE");
        assert_eq!(refused.kind, FailureKind::InvalidInput);
        let forged = plan_migration(
            &checkpoint,
            &document(DOC_V2_APPR),
            &document(DOC_V2_APPR),
            2,
            "mig-relax",
        )
        .unwrap();
        assert!(forged.added_approvals().is_empty());
        assert_eq!(
            migrate_error(&pool, &scope, &forged, base + 20_000).await,
            (
                "GRAPH_MIGRATION_INCOMPATIBLE".to_owned(),
                FailureKind::InvalidInput
            )
        );
        assert_eq!(load_migration(&pool, &scope, "mig-relax").await, None);
        assert_eq!(effective(&pool, &scope).await, 1);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 0);
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            row_before
        );
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 2);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_legacy_high_precision_documents_rejected_without_writes() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        let clean = "0.1234567890123456";
        let legacy = "0.1234567890123456789";
        seed_graph(&pool, "company-1", &[(1, DOC_V1)]).await;
        let checkpoint = start_run(&pool, "company-1", "run-1", base + 1_000).await;
        insert_graph_revision(&pool, RevisionInsertArgs { company_id: "company-1", product: "finance", workflow: "approve", version: 2, schema_version: 1, graph_doc: &with_amount(DOC_V2_TASK, "x", legacy), created_by: "tester", created_at: 100 })
        .await
        .unwrap();
        let raw_target: String = sqlx::query_scalar(
            "SELECT graph_doc::text FROM workflow_graph_revisions \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND version=2",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert!(raw_target.contains(legacy), "{raw_target}");
        let scope = migration_scope("company-1", "run-1");
        let row_before = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await;
        let plan = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(&with_amount(DOC_V2_TASK, "x", clean)),
            2,
            "mig-precision-target",
        )
        .unwrap();
        assert_eq!(
            migrate_error(&pool, &scope, &plan, base + 20_000).await,
            (
                "GRAPH_MIGRATION_SOURCE_INVALID".to_owned(),
                FailureKind::Unavailable
            )
        );
        assert_eq!(load_migration(&pool, &scope, "mig-precision-target").await, None);
        assert_eq!(effective(&pool, &scope).await, 1);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 0);
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            row_before
        );
        insert_graph_revision(&pool, RevisionInsertArgs { company_id: "company-2", product: "finance", workflow: "approve", version: 1, schema_version: 1, graph_doc: &with_amount(DOC_V1, "a", legacy), created_by: "tester", created_at: 100 })
        .await
        .unwrap();
        let raw_source: String = sqlx::query_scalar(
            "SELECT graph_doc::text FROM workflow_graph_revisions \
             WHERE company_id='company-2' AND product='finance' AND workflow='approve' AND version=1",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert!(raw_source.contains(legacy), "{raw_source}");
        let source_checkpoint = CheckpointState::for_document(
            CheckpointScope::new("company-2", "run-1").unwrap(),
            "approve",
            1,
            &document(&with_amount(DOC_V1, "a", clean)),
            "s",
        )
        .unwrap();
        insert_raw_pending_run(&pool, "company-2", "run-1", &source_checkpoint, base + 1_000)
            .await;
        let source_scope = migration_scope("company-2", "run-1");
        let source_row_before =
            graph_run_row(&pool, "company-2", "finance", "approve", "run-1").await;
        let source_plan = plan_migration(
            &source_checkpoint,
            &document(&with_amount(DOC_V1, "a", clean)),
            &document(DOC_V2_TASK),
            2,
            "mig-precision-source",
        )
        .unwrap();
        assert_eq!(
            migrate_error(&pool, &source_scope, &source_plan, base + 20_000).await,
            (
                "GRAPH_MIGRATION_SOURCE_INVALID".to_owned(),
                FailureKind::Unavailable
            )
        );
        assert_eq!(load_migration(&pool, &source_scope, "mig-precision-source").await, None);
        assert_eq!(effective(&pool, &source_scope).await, 1);
        assert_eq!(migration_count(&pool, "company-2", "run-1").await, 0);
        assert_eq!(
            graph_run_row(&pool, "company-2", "finance", "approve", "run-1").await,
            source_row_before
        );
    })
    .await;
}

#[tokio::test]
async fn graph_migration_inserted_approval_before_future_step_persists() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(
            &pool,
            "company-1",
            &[(1, DOC_V1), (2, DOC_V2_APPR_BEFORE_X)],
        )
        .await;
        start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let checkpoint = complete_first_steps(&pool, "company-1", "run-1", base).await;
        assert_eq!(checkpoint.revision(), 4);
        assert_eq!(checkpoint.current_node(), Some("b"));
        assert_eq!(checkpoint.steps().len(), 2);
        let scope = migration_scope("company-1", "run-1");
        let plan = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(DOC_V2_APPR_BEFORE_X),
            2,
            "mig-before-future",
        )
        .unwrap();
        assert_eq!(plan.base_revision(), 4);
        assert_eq!(plan.added_approvals(), ["appr"]);
        let now = base + 20_000;
        let (record, persisted) = migrate_committed(&pool, &scope, &plan, now).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(&record.plan, &plan);
        assert_eq!(record.migrated.pin().graph_revision(), 2);
        assert_eq!(record.migrated.revision(), 5);
        assert_eq!(record.migrated.current_node(), Some("b"));
        assert_eq!(record.migrated.steps(), checkpoint.steps());
        assert_eq!(record.migrated.step_output("s"), Some("out-s"));
        assert_eq!(record.migrated.step_output("a"), Some("out-a"));
        assert_eq!(
            load_migration(&pool, &scope, "mig-before-future").await,
            Some(record)
        );
        assert_eq!(effective(&pool, &scope).await, 2);
        let row = graph_run_row(&pool, "company-1", "finance", "approve", "run-1")
            .await
            .unwrap();
        let after = db_now(&pool).await;
        assert_eq!(row.1, "paused");
        assert_eq!(row.2.as_deref(), Some("b"));
        assert_eq!(row.3, 5);
        assert_eq!(row.5, None);
        assert_eq!(row.7, None);
        assert!((base..=after).contains(&row.9), "{row:?}");
        assert_eq!(output_pin(&row.4), serde_json::json!(2));
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 1);
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 2);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_inserted_approval_before_current_step_rejected() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(
            &pool,
            "company-1",
            &[(1, DOC_V1), (2, DOC_V2_APPR_BEFORE_B)],
        )
        .await;
        start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let checkpoint = complete_first_steps(&pool, "company-1", "run-1", base).await;
        assert_eq!(checkpoint.current_node(), Some("b"));
        assert_eq!(checkpoint.steps().len(), 2);
        let scope = migration_scope("company-1", "run-1");
        let row_before = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await;
        let before_current = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(DOC_V2_APPR_BEFORE_B),
            2,
            "mig-before-current",
        )
        .unwrap_err();
        assert_eq!(before_current.code, "GRAPH_MIGRATION_INCOMPATIBLE");
        assert_eq!(before_current.kind, FailureKind::InvalidInput);
        let current_flip = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(DOC_V2_B_APPR),
            2,
            "mig-current-flip",
        )
        .unwrap_err();
        assert_eq!(current_flip.code, "GRAPH_MIGRATION_INCOMPATIBLE");
        assert_eq!(current_flip.kind, FailureKind::InvalidInput);
        assert_eq!(
            load_migration(&pool, &scope, "mig-before-current").await,
            None
        );
        assert_eq!(
            load_migration(&pool, &scope, "mig-current-flip").await,
            None
        );
        assert_eq!(effective(&pool, &scope).await, 1);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 0);
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            row_before
        );
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 2);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_incompatible_pending_step_retains_old_revision() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(&pool, "company-1", &[(1, DOC_V1), (2, DOC_V2_B_APPR)]).await;
        start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let checkpoint = complete_first_steps(&pool, "company-1", "run-1", base).await;
        assert_eq!(checkpoint.current_node(), Some("b"));
        assert_eq!(checkpoint.steps().len(), 2);
        let scope = migration_scope("company-1", "run-1");
        let row_before = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await.unwrap();
        let forged = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(DOC_V1),
            2,
            "mig-pending-flip",
        )
        .unwrap();
        let refused = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphMigrationStore::new();
            let error = business(
                store
                    .migrate(&mut tx, &scope, &forged, &user(), base + 20_000)
                    .await
                    .unwrap_err(),
            );
            tx.commit().await.unwrap();
            error
        };
        assert_eq!(refused.code, "GRAPH_MIGRATION_INCOMPATIBLE");
        assert_eq!(refused.kind, FailureKind::InvalidInput);
        assert_eq!(
            load_migration(&pool, &scope, "mig-pending-flip").await,
            None
        );
        assert_eq!(successor(&pool, &scope, 1).await, None);
        assert_eq!(effective(&pool, &scope).await, 1);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 0);
        let row_after = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await.unwrap();
        assert_eq!(row_after, row_before);
        assert_eq!(row_after.0, 1);
        assert_eq!(row_after.3, 4);
        assert_eq!(output_pin(&row_after.4), serde_json::json!(1));
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 2);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_executed_step_change_rejected_future_approval_allowed() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        let source_100 = with_amount(DOC_V1, "a", "100");
        let target_100 = with_amount(DOC_V2_APPR, "a", "100");
        let target_200 = with_amount(DOC_V2_APPR, "a", "200");
        seed_graph(
            &pool,
            "company-1",
            &[(1, DOC_V1), (2, DOC_V2_EXECUTED_APPROVAL)],
        )
        .await;
        seed_graph(
            &pool,
            "company-2",
            &[(1, source_100.as_str()), (2, target_200.as_str())],
        )
        .await;
        seed_graph(
            &pool,
            "company-3",
            &[(1, source_100.as_str()), (2, target_100.as_str())],
        )
        .await;
        start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let kind_checkpoint = complete_first_steps(&pool, "company-1", "run-1", base).await;
        let kind_scope = migration_scope("company-1", "run-1");
        let kind_row_before =
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await;
        let kind_honest = plan_migration(
            &kind_checkpoint,
            &document(DOC_V1),
            &document(DOC_V2_EXECUTED_APPROVAL),
            2,
            "mig-kind",
        )
        .unwrap_err();
        assert_eq!(kind_honest.code, "GRAPH_MIGRATION_INCOMPATIBLE");
        assert_eq!(kind_honest.kind, FailureKind::InvalidInput);
        let kind_forged = plan_migration(
            &kind_checkpoint,
            &document(DOC_V1),
            &document(DOC_V2_APPR),
            2,
            "mig-kind",
        )
        .unwrap();
        assert_eq!(kind_forged.added_approvals(), ["appr"]);
        assert_eq!(
            migrate_error(&pool, &kind_scope, &kind_forged, base + 20_000).await,
            (
                "GRAPH_MIGRATION_INCOMPATIBLE".to_owned(),
                FailureKind::InvalidInput
            )
        );
        assert_eq!(load_migration(&pool, &kind_scope, "mig-kind").await, None);
        assert_eq!(successor(&pool, &kind_scope, 1).await, None);
        assert_eq!(effective(&pool, &kind_scope).await, 1);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 0);
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            kind_row_before
        );
        start_run(&pool, "company-2", "run-1", base + 1_000).await;
        let config_checkpoint = complete_first_steps(&pool, "company-2", "run-1", base).await;
        let config_scope = migration_scope("company-2", "run-1");
        let config_row_before =
            graph_run_row(&pool, "company-2", "finance", "approve", "run-1").await;
        let config_honest = plan_migration(
            &config_checkpoint,
            &document(&source_100),
            &document(&target_200),
            2,
            "mig-config",
        )
        .unwrap_err();
        assert_eq!(config_honest.code, "GRAPH_MIGRATION_INCOMPATIBLE");
        assert_eq!(config_honest.kind, FailureKind::InvalidInput);
        let config_forged = plan_migration(
            &config_checkpoint,
            &document(&source_100),
            &document(&target_100),
            2,
            "mig-config",
        )
        .unwrap();
        assert_eq!(config_forged.added_approvals(), ["appr"]);
        assert_eq!(
            migrate_error(&pool, &config_scope, &config_forged, base + 20_000).await,
            (
                "GRAPH_MIGRATION_INCOMPATIBLE".to_owned(),
                FailureKind::InvalidInput
            )
        );
        assert_eq!(
            load_migration(&pool, &config_scope, "mig-config").await,
            None
        );
        assert_eq!(successor(&pool, &config_scope, 1).await, None);
        assert_eq!(effective(&pool, &config_scope).await, 1);
        assert_eq!(migration_count(&pool, "company-2", "run-1").await, 0);
        assert_eq!(
            graph_run_row(&pool, "company-2", "finance", "approve", "run-1").await,
            config_row_before
        );
        start_run(&pool, "company-3", "run-1", base + 1_000).await;
        let clean_checkpoint = complete_first_steps(&pool, "company-3", "run-1", base).await;
        assert_eq!(clean_checkpoint.current_node(), Some("b"));
        assert_eq!(clean_checkpoint.steps().len(), 2);
        let clean_scope = migration_scope("company-3", "run-1");
        let clean_plan = plan_migration(
            &clean_checkpoint,
            &document(&source_100),
            &document(&target_100),
            2,
            "mig-clean",
        )
        .unwrap();
        assert_eq!(clean_plan.added_approvals(), ["appr"]);
        let now = base + 20_000;
        let (record, persisted) = migrate_committed(&pool, &clean_scope, &clean_plan, now).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(&record.plan, &clean_plan);
        assert_eq!(record.migrated.pin().graph_revision(), 2);
        assert_eq!(record.migrated.revision(), 5);
        assert_eq!(record.migrated.current_node(), Some("b"));
        assert_eq!(record.migrated.steps(), clean_checkpoint.steps());
        assert_eq!(record.migrated.step_output("s"), Some("out-s"));
        assert_eq!(record.migrated.step_output("a"), Some("out-a"));
        assert_eq!(
            load_migration(&pool, &clean_scope, "mig-clean").await,
            Some(record)
        );
        assert_eq!(effective(&pool, &clean_scope).await, 2);
        let row = graph_run_row(&pool, "company-3", "finance", "approve", "run-1")
            .await
            .unwrap();
        let after = db_now(&pool).await;
        assert_eq!(row.1, "paused");
        assert_eq!(row.2.as_deref(), Some("b"));
        assert_eq!(row.3, 5);
        assert_eq!(row.5, None);
        assert_eq!(row.7, None);
        assert!((base..=after).contains(&row.9), "{row:?}");
        assert_eq!(output_pin(&row.4), serde_json::json!(2));
        assert_eq!(migration_count(&pool, "company-3", "run-1").await, 1);
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 2);
        assert_eq!(graph_run_step_count(&pool, "company-2").await, 2);
        assert_eq!(graph_run_step_count(&pool, "company-3").await, 2);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_changed_pin_rejects_old_edge_replay() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(&pool, "company-1", &[(1, DOC_V1), (2, DOC_V2_TASK)]).await;
        let checkpoint = start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let scope = migration_scope("company-1", "run-1");
        let run = run_scope("company-1", "run-1");
        let plan = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(DOC_V2_TASK),
            2,
            "mig-edge",
        )
        .unwrap();
        let (record, persisted) = migrate_committed(&pool, &scope, &plan, base + 20_000).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(record.migrated.pin().graph_revision(), 2);
        assert_eq!(record.migrated.revision(), 1);
        assert_eq!(record.migrated.current_node(), Some("s"));
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let claimed = store
                .acquire_lease(&mut tx, &run, OWNER, base + 30_000, base + 630_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            claimed
        };
        let stepped_s = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let run = store
                .complete_step(
                    &mut tx,
                    RunCompleteStepArgs {
                        scope: &run,
                        owner_token: OWNER,
                        expected_revision: claimed.checkpoint.revision(),
                        node_id: "s",
                        step_key: "k-s",
                        output: "out-s",
                        next_node: Some("a"),
                        now: base + 31_000,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        assert_eq!(stepped_s.checkpoint.current_node(), Some("a"));
        let row_before = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let error = business(
                store
                    .complete_step(
                        &mut tx,
                        RunCompleteStepArgs {
                            scope: &run,
                            owner_token: OWNER,
                            expected_revision: stepped_s.checkpoint.revision(),
                            node_id: "a",
                            step_key: "k-a-old",
                            output: "out-a",
                            next_node: Some("b"),
                            now: base + 32_000,
                        },
                    )
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_RUN_INVALID");
            assert_eq!(error.kind, FailureKind::InvalidInput);
            tx.rollback().await.unwrap();
        }
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            row_before
        );
        let stepped_a = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let run = store
                .complete_step(
                    &mut tx,
                    RunCompleteStepArgs {
                        scope: &run,
                        owner_token: OWNER,
                        expected_revision: stepped_s.checkpoint.revision(),
                        node_id: "a",
                        step_key: "k-a",
                        output: "out-a",
                        next_node: Some("x"),
                        now: base + 33_000,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        assert_eq!(stepped_a.checkpoint.pin().graph_revision(), 2);
        assert_eq!(stepped_a.checkpoint.current_node(), Some("x"));
        assert_eq!(stepped_a.checkpoint.steps().len(), 2);
        assert_eq!(stepped_a.checkpoint.step_output("s"), Some("out-s"));
        assert_eq!(stepped_a.checkpoint.step_output("a"), Some("out-a"));
    })
    .await;
}

#[tokio::test]
async fn graph_migration_interrupted_activation_concurrent_checkpoint_rejected() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(&pool, "company-1", &[(1, DOC_V1), (2, DOC_V2_APPR)]).await;
        start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let checkpoint = complete_first_steps(&pool, "company-1", "run-1", base).await;
        assert_eq!(checkpoint.revision(), 4);
        assert_eq!(checkpoint.current_node(), Some("b"));
        let scope = migration_scope("company-1", "run-1");
        let run = run_scope("company-1", "run-1");
        let plan = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(DOC_V2_APPR),
            2,
            "mig-interrupted",
        )
        .unwrap();
        assert_eq!(plan.base_revision(), 4);
        assert_eq!(plan.added_approvals(), ["appr"]);
        let concurrent = "owner-2-token-0002";
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let claimed = store
                .acquire_lease(&mut tx, &run, concurrent, base + 6_000, base + 606_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            claimed
        };
        assert_eq!(claimed.checkpoint.revision(), 5);
        assert_eq!(
            migrate_error(&pool, &scope, &plan, base + 7_000).await,
            (
                "GRAPH_MIGRATION_LEASE_HELD".to_owned(),
                FailureKind::Conflict
            )
        );
        let stepped_b = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let stepped = store
                .complete_step(
                    &mut tx,
                    RunCompleteStepArgs {
                        scope: &run,
                        owner_token: concurrent,
                        expected_revision: claimed.checkpoint.revision(),
                        node_id: "b",
                        step_key: "k-b",
                        output: "out-b",
                        next_node: Some("e"),
                        now: base + 8_000,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            stepped
        };
        assert_eq!(stepped_b.checkpoint.revision(), 6);
        assert_eq!(stepped_b.checkpoint.current_node(), Some("e"));
        assert_eq!(stepped_b.checkpoint.step_output("b"), Some("out-b"));
        let released = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let released = store
                .release_lease(&mut tx, &run, concurrent, base + 9_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            released
        };
        assert_eq!(released.checkpoint.revision(), 7);
        assert_eq!(released.checkpoint.current_node(), Some("e"));
        assert_eq!(released.checkpoint.steps().len(), 3);
        let row_before = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await;
        assert_eq!(
            migrate_error(&pool, &scope, &plan, base + 20_000).await,
            (
                "GRAPH_MIGRATION_INCOMPATIBLE".to_owned(),
                FailureKind::InvalidInput
            )
        );
        assert_eq!(load_migration(&pool, &scope, "mig-interrupted").await, None);
        assert_eq!(successor(&pool, &scope, 1).await, None);
        assert_eq!(effective(&pool, &scope).await, 1);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 0);
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            row_before
        );
        let row = graph_run_row(&pool, "company-1", "finance", "approve", "run-1")
            .await
            .unwrap();
        assert_eq!(row.0, 1);
        assert_eq!(row.1, "paused");
        assert_eq!(row.2.as_deref(), Some("e"));
        assert_eq!(row.3, 7);
        assert_eq!(row.5, None);
        assert_eq!(row.7, None);
        assert_eq!(output_pin(&row.4), serde_json::json!(1));
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 3);
        let fresh = plan_migration(
            &released.checkpoint,
            &document(DOC_V1),
            &document(DOC_V2_APPR),
            2,
            "mig-interrupted",
        )
        .unwrap_err();
        assert_eq!(fresh.code, "GRAPH_MIGRATION_INCOMPATIBLE");
        assert_eq!(fresh.kind, FailureKind::InvalidInput);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_new_approval_after_in_flight_approval_no_replay() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(
            &pool,
            "company-1",
            &[(1, DOC_V1_APPR_CUR), (2, DOC_V2_APPR_AFTER_CUR)],
        )
        .await;
        start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let run = run_scope("company-1", "run-1");
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let claimed = store
                .acquire_lease(&mut tx, &run, OWNER, base + 2_000, base + 602_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            claimed
        };
        let stepped_s = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let stepped = store
                .complete_step(
                    &mut tx,
                    RunCompleteStepArgs {
                        scope: &run,
                        owner_token: OWNER,
                        expected_revision: claimed.checkpoint.revision(),
                        node_id: "s",
                        step_key: "k-s",
                        output: "out-s",
                        next_node: Some("a"),
                        now: base + 3_000,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            stepped
        };
        let _stepped_a = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let stepped = store
                .complete_step(
                    &mut tx,
                    RunCompleteStepArgs {
                        scope: &run,
                        owner_token: OWNER,
                        expected_revision: stepped_s.checkpoint.revision(),
                        node_id: "a",
                        step_key: "k-a",
                        output: "out-a",
                        next_node: Some("appr"),
                        now: base + 4_000,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            stepped
        };
        let released = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let released = store
                .release_lease(&mut tx, &run, OWNER, base + 5_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            released
        };
        assert_eq!(released.status, "paused");
        assert_eq!(released.cursor_seq, 4);
        assert_eq!(released.checkpoint.revision(), 4);
        assert_eq!(released.checkpoint.current_node(), Some("appr"));
        assert_eq!(released.checkpoint.steps().len(), 2);
        assert_eq!(released.checkpoint.step_output("appr"), None);
        let checkpoint = released.checkpoint;
        let scope = migration_scope("company-1", "run-1");
        let row_before = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await;
        let before = plan_migration(
            &checkpoint,
            &document(DOC_V1_APPR_CUR),
            &document(DOC_V2_APPR_BEFORE_CUR),
            2,
            "mig-before-inflight",
        )
        .unwrap_err();
        assert_eq!(before.code, "GRAPH_MIGRATION_INCOMPATIBLE");
        assert_eq!(before.kind, FailureKind::InvalidInput);
        assert_eq!(
            load_migration(&pool, &scope, "mig-before-inflight").await,
            None
        );
        assert_eq!(effective(&pool, &scope).await, 1);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 0);
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            row_before
        );
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 2);
        let plan = plan_migration(
            &checkpoint,
            &document(DOC_V1_APPR_CUR),
            &document(DOC_V2_APPR_AFTER_CUR),
            2,
            "mig-after-inflight",
        )
        .unwrap();
        assert_eq!(plan.base_revision(), 4);
        assert_eq!(plan.current_node(), Some("appr"));
        assert_eq!(plan.added_approvals(), ["appr2"]);
        assert_eq!(plan.steps(), checkpoint.steps());
        let now = base + 20_000;
        let (record, persisted) = migrate_committed(&pool, &scope, &plan, now).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(&record.plan, &plan);
        assert_eq!(record.plan.added_approvals(), ["appr2"]);
        assert_eq!(record.base_revision, 4);
        assert_eq!(record.migrated.pin().graph_revision(), 2);
        assert_eq!(record.migrated.revision(), 5);
        assert_eq!(record.migrated.current_node(), Some("appr"));
        assert_eq!(record.migrated.steps(), checkpoint.steps());
        assert_eq!(record.migrated.step_output("s"), Some("out-s"));
        assert_eq!(record.migrated.step_output("a"), Some("out-a"));
        assert_eq!(record.migrated.step_output("appr"), None);
        assert_eq!(record.migrated.step_output("appr2"), None);
        assert_eq!(
            load_migration(&pool, &scope, "mig-after-inflight").await,
            Some(record.clone())
        );
        assert_eq!(successor(&pool, &scope, 1).await, Some(record));
        assert_eq!(effective(&pool, &scope).await, 2);
        let row = graph_run_row(&pool, "company-1", "finance", "approve", "run-1")
            .await
            .unwrap();
        assert_eq!(row.1, "paused");
        assert_eq!(row.2.as_deref(), Some("appr"));
        let after = db_now(&pool).await;
        assert_eq!(row.3, 5);
        assert_eq!(row.5, None);
        assert_eq!(row.7, None);
        assert!((base..=after).contains(&row.9), "{row:?}");
        assert_eq!(output_pin(&row.4), serde_json::json!(2));
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 1);
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 2);
    })
    .await;
}

const DOC_V1_LEX: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"p\",\"kind\":\"task\"},{\"id\":\"q\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"p\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"p\",\"to\":\"q\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"q\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_V2_LEX: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"p\",\"kind\":\"task\"},{\"id\":\"q\",\"kind\":\"task\"},{\"id\":\"appr\",\"kind\":\"approval\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"p\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"p\",\"to\":\"q\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"q\",\"to\":\"appr\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"appr\",\"to\":\"e\",\"kind\":\"next\"}]}";

async fn complete_s_only(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
    base: i64,
) -> CheckpointState {
    let scope = run_scope(company_id, run_key);
    let claimed = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        let claimed = store
            .acquire_lease(&mut tx, &scope, OWNER, base + 2_000, base + 602_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        claimed
    };
    let _stepped = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        let stepped = store
            .complete_step(
                &mut tx,
                RunCompleteStepArgs {
                    scope: &scope,
                    owner_token: OWNER,
                    expected_revision: claimed.checkpoint.revision(),
                    node_id: "s",
                    step_key: "k-s",
                    output: "out-s",
                    next_node: Some("p"),
                    now: base + 3_000,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        stepped
    };
    let released = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        let released = store
            .release_lease(&mut tx, &scope, OWNER, base + 4_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        released
    };
    assert_eq!(released.checkpoint.current_node(), Some("p"));
    assert_eq!(released.checkpoint.steps().len(), 1);
    assert_eq!(released.checkpoint.step_output("s"), Some("out-s"));
    released.checkpoint
}

#[tokio::test]
async fn graph_migration_lexical_receipt_tampered_previous_rejected() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(&pool, "company-1", &[(1, DOC_V1_LEX), (2, DOC_V2_LEX)]).await;
        start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let checkpoint = complete_s_only(&pool, "company-1", "run-1", base).await;
        assert_eq!(checkpoint.steps()[0].node_id(), "s");
        assert_eq!(checkpoint.steps()[0].output(), "out-s");
        let scope = migration_scope("company-1", "run-1");
        let plan = plan_migration(
            &checkpoint,
            &document(DOC_V1_LEX),
            &document(DOC_V2_LEX),
            2,
            "mig-lexical",
        )
        .unwrap();
        assert_eq!(plan.base_revision(), checkpoint.revision());
        assert_eq!(plan.added_approvals(), ["appr"]);
        assert_eq!(plan.steps(), checkpoint.steps());
        let row_before = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await;
        let mut tampered: Value = serde_json::from_str(&plan.encode().unwrap()).unwrap();
        assert_eq!(tampered["steps"][0]["nodeId"], serde_json::json!("s"));
        tampered["steps"][0]["output"] = serde_json::json!("tampered-s");
        let tampered = MigrationPlan::parse(&tampered.to_string()).unwrap();
        assert_ne!(tampered.steps(), plan.steps());
        assert_eq!(
            migrate_error(&pool, &scope, &tampered, base + 20_000).await,
            (
                "GRAPH_MIGRATION_PLAN_INVALID".to_owned(),
                FailureKind::InvalidInput
            )
        );
        assert_eq!(load_migration(&pool, &scope, "mig-lexical").await, None);
        assert_eq!(successor(&pool, &scope, 1).await, None);
        assert_eq!(effective(&pool, &scope).await, 1);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 0);
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            row_before
        );
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 1);
        let now = base + 20_000;
        let (record, persisted) = migrate_committed(&pool, &scope, &plan, now).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(&record.plan, &plan);
        assert_eq!(
            record.base_revision,
            i64::try_from(checkpoint.revision()).unwrap()
        );
        assert_eq!(record.migrated.pin().graph_revision(), 2);
        assert_eq!(record.migrated.revision(), checkpoint.revision() + 1);
        assert_eq!(record.migrated.current_node(), Some("p"));
        assert_eq!(record.migrated.steps(), checkpoint.steps());
        assert_eq!(record.migrated.step_output("s"), Some("out-s"));
        let migrated_revision = i64::try_from(record.migrated.revision()).unwrap();
        assert_eq!(
            load_migration(&pool, &scope, "mig-lexical").await,
            Some(record.clone())
        );
        assert_eq!(successor(&pool, &scope, 1).await, Some(record));
        assert_eq!(effective(&pool, &scope).await, 2);
        let row = graph_run_row(&pool, "company-1", "finance", "approve", "run-1")
            .await
            .unwrap();
        assert_eq!(row.1, "paused");
        assert_eq!(row.2.as_deref(), Some("p"));
        let after = db_now(&pool).await;
        assert_eq!(row.3, migrated_revision);
        assert_eq!(row.5, None);
        assert!((base..=after).contains(&row.9), "{row:?}");
        assert_eq!(output_pin(&row.4), serde_json::json!(2));
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 1);
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 1);
        let run = run_scope("company-1", "run-1");
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let claimed = store
                .acquire_lease(&mut tx, &run, OWNER, base + 30_000, base + 630_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            claimed
        };
        assert_eq!(claimed.checkpoint.pin().graph_revision(), 2);
        assert_eq!(claimed.checkpoint.current_node(), Some("p"));
        let stepped_p = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let stepped = store
                .complete_step(
                    &mut tx,
                    RunCompleteStepArgs {
                        scope: &run,
                        owner_token: OWNER,
                        expected_revision: claimed.checkpoint.revision(),
                        node_id: "p",
                        step_key: "k-p",
                        output: "out-p",
                        next_node: Some("q"),
                        now: base + 31_000,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            stepped
        };
        assert_eq!(stepped_p.checkpoint.current_node(), Some("q"));
        assert_eq!(stepped_p.checkpoint.steps().len(), 2);
        assert_eq!(stepped_p.checkpoint.steps()[0].node_id(), "p");
        assert_eq!(stepped_p.checkpoint.steps()[1].node_id(), "s");
        assert_eq!(stepped_p.checkpoint.step_output("p"), Some("out-p"));
        assert_eq!(stepped_p.checkpoint.step_output("s"), Some("out-s"));
        let released = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let released = store
                .release_lease(&mut tx, &run, OWNER, base + 32_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            released
        };
        assert_eq!(released.checkpoint.steps()[0].node_id(), "p");
        assert_eq!(released.checkpoint.steps()[1].node_id(), "s");
        assert_eq!(released.checkpoint.step_output("s"), Some("out-s"));
        let claimed2 = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let claimed = store
                .acquire_lease(&mut tx, &run, OWNER, base + 40_000, base + 640_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            claimed
        };
        let tamper_row_before =
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let error = business(
                store
                    .complete_step(
                        &mut tx,
                        RunCompleteStepArgs {
                            scope: &run,
                            owner_token: OWNER,
                            expected_revision: claimed2.checkpoint.revision(),
                            node_id: "s",
                            step_key: "k-s",
                            output: "tampered-s",
                            next_node: Some("p"),
                            now: base + 41_000,
                        },
                    )
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_RUN_STEP_CONFLICT");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            tamper_row_before
        );
        assert_eq!(effective(&pool, &scope).await, 2);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 1);
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 2);
    })
    .await;
}

const DOC_LOOP_V1: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"c\",\"kind\":\"condition\",\"config\":{\"conditionId\":\"route-1\"}},{\"id\":\"t\",\"kind\":\"task\"},{\"id\":\"loop-1\",\"kind\":\"loop\",\"config\":{\"maxIterations\":3}},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"c\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"c\",\"to\":\"t\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"t\",\"to\":\"loop-1\",\"kind\":\"back\"},{\"id\":\"e4\",\"from\":\"c\",\"to\":\"loop-1\",\"kind\":\"next\"},{\"id\":\"e5\",\"from\":\"loop-1\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e6\",\"from\":\"b\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_LOOP_V2: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"c\",\"kind\":\"condition\",\"config\":{\"conditionId\":\"route-1\"}},{\"id\":\"t\",\"kind\":\"task\"},{\"id\":\"loop-1\",\"kind\":\"loop\",\"config\":{\"maxIterations\":3}},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"appr\",\"kind\":\"approval\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"c\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"c\",\"to\":\"t\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"t\",\"to\":\"loop-1\",\"kind\":\"back\"},{\"id\":\"e4\",\"from\":\"c\",\"to\":\"loop-1\",\"kind\":\"next\"},{\"id\":\"e5\",\"from\":\"loop-1\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e6\",\"from\":\"b\",\"to\":\"appr\",\"kind\":\"next\"},{\"id\":\"e7\",\"from\":\"appr\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_LOOP_V3: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"c\",\"kind\":\"condition\",\"config\":{\"conditionId\":\"route-1\"}},{\"id\":\"t\",\"kind\":\"task\"},{\"id\":\"loop-1\",\"kind\":\"loop\",\"config\":{\"maxIterations\":3}},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"appr\",\"kind\":\"approval\"},{\"id\":\"x\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"c\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"c\",\"to\":\"t\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"t\",\"to\":\"loop-1\",\"kind\":\"back\"},{\"id\":\"e4\",\"from\":\"c\",\"to\":\"loop-1\",\"kind\":\"next\"},{\"id\":\"e5\",\"from\":\"loop-1\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e6\",\"from\":\"b\",\"to\":\"appr\",\"kind\":\"next\"},{\"id\":\"e7\",\"from\":\"appr\",\"to\":\"x\",\"kind\":\"next\"},{\"id\":\"e8\",\"from\":\"x\",\"to\":\"e\",\"kind\":\"next\"}]}";

fn loop_scope(company_id: &str, run_key: &str) -> GraphLoopScope {
    GraphLoopScope {
        company: CompanyId::new(company_id).unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    }
}

async fn loop_checkpoint(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
    base: i64,
) -> CheckpointState {
    start_run(pool, company_id, run_key, base + 1_000).await;
    let run = run_scope(company_id, run_key);
    let claimed = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        let claimed = store
            .acquire_lease(&mut tx, &run, OWNER, base + 2_000, base + 602_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        claimed
    };
    let stepped_s = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        let stepped = store
            .complete_step(
                &mut tx,
                RunCompleteStepArgs {
                    scope: &run,
                    owner_token: OWNER,
                    expected_revision: claimed.checkpoint.revision(),
                    node_id: "s",
                    step_key: "k-s",
                    output: "out-s",
                    next_node: Some("c"),
                    now: base + 3_000,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        stepped
    };
    let stepped_c = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        let stepped = store
            .complete_step(
                &mut tx,
                RunCompleteStepArgs {
                    scope: &run,
                    owner_token: OWNER,
                    expected_revision: stepped_s.checkpoint.revision(),
                    node_id: "c",
                    step_key: "k-c",
                    output: "out-c",
                    next_node: Some("t"),
                    now: base + 4_000,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        stepped
    };
    assert_eq!(stepped_c.checkpoint.current_node(), Some("t"));
    let added = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphLoopStore::new();
        let added = store
            .add_loop(
                &mut tx,
                AddLoopArgs {
                    scope: &loop_scope(company_id, run_key),
                    owner_token: OWNER,
                    expected_revision: stepped_c.checkpoint.revision(),
                    loop_id: "loop-1",
                    limit: 3,
                    now: db_now(&pool).await,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        added
    };
    assert_eq!(added.iteration, 0);
    assert_eq!(added.limit, 3);
    let (advanced, _) = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphLoopStore::new();
        let advanced = store
            .advance_loop(
                &mut tx,
                AdvanceLoopArgs {
                    scope: &loop_scope(company_id, run_key),
                    owner_token: OWNER,
                    expected_revision: added.run_revision,
                    loop_id: "loop-1",
                    key: "adv-1",
                    now: db_now(&pool).await,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        advanced
    };
    assert_eq!(advanced.iteration, 1);
    assert_eq!(advanced.revision, 1);
    assert_eq!(advanced.limit, 3);
    let stepped_loop = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        let stepped = store
            .complete_step(
                &mut tx,
                RunCompleteStepArgs {
                    scope: &run,
                    owner_token: OWNER,
                    expected_revision: advanced.run_revision,
                    node_id: "t",
                    step_key: "k-loop",
                    output: "out-loop",
                    next_node: Some("loop-1"),
                    now: base + 12_000,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        stepped
    };
    assert_eq!(stepped_loop.checkpoint.current_node(), Some("loop-1"));
    assert_eq!(stepped_loop.checkpoint.steps().len(), 3);
    assert_eq!(stepped_loop.checkpoint.loops()[0].iteration(), 1);
    let released = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        let released = store
            .release_lease(&mut tx, &run, OWNER, base + 13_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        released
    };
    assert_eq!(released.checkpoint.current_node(), Some("loop-1"));
    assert_eq!(released.checkpoint.steps().len(), 3);
    assert_eq!(released.checkpoint.loops().len(), 1);
    assert_eq!(released.checkpoint.loops()[0].loop_id(), "loop-1");
    assert_eq!(released.checkpoint.loops()[0].iteration(), 1);
    assert_eq!(released.checkpoint.loops()[0].limit(), 3);
    assert_eq!(released.checkpoint.loops()[0].revision(), 1);
    released.checkpoint
}

#[tokio::test]
async fn graph_migration_persisted_scope_and_loop_rewind_rejected_on_successor() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        let versions = [(1, DOC_LOOP_V1), (2, DOC_LOOP_V2), (3, DOC_LOOP_V3)];
        seed_graph(&pool, "company-1", &versions).await;
        seed_graph(&pool, "company-3", &versions).await;
        let checkpoint = loop_checkpoint(&pool, "company-1", "run-1", base).await;
        let scope = migration_scope("company-1", "run-1");
        let plan1 = plan_migration(
            &checkpoint,
            &document(DOC_LOOP_V1),
            &document(DOC_LOOP_V2),
            2,
            "mig-loop-1",
        )
        .unwrap();
        assert_eq!(plan1.added_approvals(), ["appr"]);
        assert_eq!(plan1.loops().len(), 1);
        assert_eq!(plan1.loops()[0].iteration(), 1);
        let (record1, persisted) =
            migrate_committed(&pool, &scope, &plan1, base + 20_000).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(record1.migrated.pin().graph_revision(), 2);
        assert_eq!(record1.migrated.loops()[0].iteration(), 1);
        assert_eq!(record1.migrated.loops()[0].revision(), 1);
        let successor_plan = plan_migration(
            &record1.migrated,
            &document(DOC_LOOP_V2),
            &document(DOC_LOOP_V3),
            3,
            "mig-loop-2",
        )
        .unwrap();
        assert_eq!(successor_plan.loops()[0].iteration(), 1);
        for wrong in [
            migration_scope("company-2", "run-1"),
            migration_scope("company-1", "run-foreign"),
        ] {
            assert_eq!(
                migrate_error(&pool, &wrong, &successor_plan, base + 21_000).await,
                (
                    "GRAPH_MIGRATION_SCOPE_MISMATCH".to_owned(),
                    FailureKind::InvalidInput
                )
            );
        }
        assert_eq!(load_migration(&pool, &scope, "mig-loop-2").await, None);
        assert_eq!(effective(&pool, &scope).await, 2);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 1);
        let companion = loop_checkpoint(&pool, "company-3", "run-1", base).await;
        let companion_scope = migration_scope("company-3", "run-1");
        let companion_plan1 = plan_migration(
            &companion,
            &document(DOC_LOOP_V1),
            &document(DOC_LOOP_V2),
            2,
            "mig-loop-1",
        )
        .unwrap();
        let (_, persisted) =
            migrate_committed(&pool, &companion_scope, &companion_plan1, base + 20_000).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        let companion_record1 =
            load_migration(&pool, &companion_scope, "mig-loop-1").await.unwrap();
        let companion_plan2 = plan_migration(
            &companion_record1.migrated,
            &document(DOC_LOOP_V2),
            &document(DOC_LOOP_V3),
            3,
            "mig-loop-2",
        )
        .unwrap();
        let (companion_record2, persisted) =
            migrate_committed(&pool, &companion_scope, &companion_plan2, base + 21_000).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(companion_record2.from_version, 2);
        assert_eq!(companion_record2.to_version, 3);
        assert_eq!(companion_record2.migrated.loops()[0].iteration(), 1);
        assert_eq!(
            load_migration(&pool, &companion_scope, "mig-loop-2").await,
            Some(companion_record2)
        );
        assert_eq!(effective(&pool, &companion_scope).await, 3);
        assert_eq!(migration_count(&pool, "company-3", "run-1").await, 2);
        let mut rewound: Value =
            serde_json::from_str(&record1.migrated.encode().unwrap()).unwrap();
        rewound["loops"][0]["iteration"] = serde_json::json!(0);
        rewound["loops"][0]["revision"] = serde_json::json!(0);
        rewound["loops"][0]["lastKey"] = Value::Null;
        rewound["loops"][0]["lastOperation"] = Value::Null;
        rewound["revision"] = serde_json::json!(record1.migrated.revision() + 1);
        let rewound_state = CheckpointState::parse(&rewound.to_string()).unwrap();
        assert_eq!(rewound_state.loops()[0].iteration(), 0);
        assert_eq!(rewound_state.loops()[0].revision(), 0);
        assert_eq!(rewound_state.revision(), record1.migrated.revision() + 1);
        let updated = sqlx::query(
            "UPDATE workflow_graph_runs SET output=$1::jsonb,cursor_seq=$2 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .bind(rewound_state.encode().unwrap())
        .bind(i64::try_from(record1.migrated.revision()).unwrap() + 1)
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(updated.rows_affected(), 1);
        let rewound_row =
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await;
        assert_eq!(
            migrate_error(&pool, &scope, &successor_plan, base + 30_000).await,
            (
                "GRAPH_MIGRATION_STALE_VERSION".to_owned(),
                FailureKind::Conflict
            )
        );
        assert_eq!(load_migration(&pool, &scope, "mig-loop-2").await, None);
        let effective_error = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphMigrationStore::new();
            let error = business(
                store
                    .effective_version(&mut tx, &scope)
                    .await
                    .unwrap_err(),
            );
            tx.rollback().await.unwrap();
            error
        };
        assert_eq!(effective_error.code, "GRAPH_MIGRATION_SOURCE_INVALID");
        assert_eq!(effective_error.kind, FailureKind::Unavailable);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 1);
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            rewound_row
        );
        let mut restored_value: Value =
            serde_json::from_str(&record1.migrated.encode().unwrap()).unwrap();
        restored_value["revision"] = serde_json::json!(record1.migrated.revision() + 2);
        let restored_state = CheckpointState::parse(&restored_value.to_string()).unwrap();
        assert_eq!(restored_state.revision(), record1.migrated.revision() + 2);
        let restored = sqlx::query(
            "UPDATE workflow_graph_runs SET output=$1::jsonb,cursor_seq=$2 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .bind(restored_state.encode().unwrap())
        .bind(i64::try_from(record1.migrated.revision()).unwrap() + 2)
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(restored.rows_affected(), 1);
        let mut tampered: Value =
            serde_json::from_str(&record1.migrated.encode().unwrap()).unwrap();
        tampered["scope"]["runId"] = serde_json::json!("run-foreign");
        let tampered_state = CheckpointState::parse(&tampered.to_string()).unwrap();
        assert_eq!(tampered_state.scope().run_id(), "run-foreign");
        sqlx::query(
            "ALTER TABLE workflow_graph_migrations DISABLE TRIGGER workflow_graph_migration_immutable",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let updated = sqlx::query(
            "UPDATE workflow_graph_migrations SET migrated_output=$1::jsonb \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
             AND run_key='run-1' AND migration_key='mig-loop-1'",
        )
        .bind(tampered_state.encode().unwrap())
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(updated.rows_affected(), 1);
        let tampered_row =
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await;
        assert_eq!(
            migrate_error(&pool, &scope, &successor_plan, base + 31_000).await,
            (
                "GRAPH_MIGRATION_SOURCE_INVALID".to_owned(),
                FailureKind::Unavailable
            )
        );
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 1);
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            tampered_row
        );
        sqlx::query(
            "ALTER TABLE workflow_graph_migrations ENABLE TRIGGER workflow_graph_migration_immutable",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(effective(&pool, &companion_scope).await, 3);
        assert_eq!(migration_count(&pool, "company-3", "run-1").await, 2);
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 3);
        assert_eq!(graph_run_step_count(&pool, "company-3").await, 3);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_advancement_stales_receipt_replay_and_successor() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(&pool, "company-1", &[(1, DOC_V1), (2, DOC_V2_APPR), (3, DOC_V3)]).await;
        start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let checkpoint = complete_first_steps(&pool, "company-1", "run-1", base).await;
        let scope = migration_scope("company-1", "run-1");
        let run = run_scope("company-1", "run-1");
        let plan1 = plan_migration(&checkpoint, &document(DOC_V1), &document(DOC_V2_APPR), 2, "mig-1")
            .unwrap();
        let mig1_now = base + 20_000;
        let (record1, persisted) = migrate_committed(&pool, &scope, &plan1, mig1_now).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(record1.migrated.pin().graph_revision(), 2);
        assert_eq!(record1.migrated.current_node(), Some("b"));
        let receipt_plan2 = plan_migration(
            &record1.migrated,
            &document(DOC_V2_APPR),
            &document(DOC_V3),
            3,
            "mig-2",
        )
        .unwrap();
        assert_eq!(receipt_plan2.base_revision(), record1.migrated.revision());
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let claimed = store
                .acquire_lease(&mut tx, &run, OWNER, base + 30_000, base + 630_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            claimed
        };
        assert_eq!(
            claimed.checkpoint.revision(),
            record1.migrated.revision() + 1
        );
        assert_eq!(
            claimed.checkpoint.lease_generation(),
            record1.migrated.lease_generation() + 1
        );
        assert_eq!(claimed.checkpoint.status(), CheckpointStatus::Running);
        assert_eq!(claimed.checkpoint.pin(), record1.migrated.pin());
        assert_eq!(
            claimed.checkpoint.current_node(),
            record1.migrated.current_node()
        );
        assert_eq!(claimed.checkpoint.steps(), record1.migrated.steps());
        assert_eq!(claimed.checkpoint.loops(), record1.migrated.loops());
        let stepped = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let stepped = store
                .complete_step(
                    &mut tx,
                    RunCompleteStepArgs {
                        scope: &run,
                        owner_token: OWNER,
                        expected_revision: claimed.checkpoint.revision(),
                        node_id: "b",
                        step_key: "k-b",
                        output: "out-b",
                        next_node: Some("appr"),
                        now: base + 31_000,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            stepped
        };
        assert_eq!(stepped.checkpoint.pin().graph_revision(), 2);
        assert_eq!(stepped.checkpoint.current_node(), Some("appr"));
        assert_eq!(stepped.checkpoint.step_output("b"), Some("out-b"));
        let released = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let released = store
                .release_lease(&mut tx, &run, OWNER, base + 32_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            released
        };
        assert_eq!(
            released.checkpoint.revision(),
            stepped.checkpoint.revision() + 1
        );
        assert_eq!(released.checkpoint.status(), CheckpointStatus::Waiting);
        assert_eq!(released.checkpoint.pin(), stepped.checkpoint.pin());
        assert_eq!(
            released.checkpoint.current_node(),
            stepped.checkpoint.current_node()
        );
        assert_eq!(released.checkpoint.steps(), stepped.checkpoint.steps());
        assert_eq!(released.checkpoint.loops(), stepped.checkpoint.loops());
        let row_before = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await;
        let (replayed, persisted) = migrate_committed(&pool, &scope, &plan1, mig1_now).await;
        assert_eq!(persisted, GraphMigrationPersist::Replayed);
        assert_eq!(replayed, record1.clone());
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            row_before
        );
        assert_eq!(
            migrate_error(&pool, &scope, &receipt_plan2, base + 33_000).await,
            ("GRAPH_MIGRATION_STALE_VERSION".to_owned(), FailureKind::Conflict)
        );
        assert_eq!(load_migration(&pool, &scope, "mig-2").await, None);
        assert_eq!(load_migration(&pool, &scope, "mig-1").await, Some(record1));
        assert_eq!(effective(&pool, &scope).await, 2);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 1);
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            row_before
        );
        let fresh_plan2 = plan_migration(
            &released.checkpoint,
            &document(DOC_V2_APPR),
            &document(DOC_V3),
            3,
            "mig-2",
        )
        .unwrap();
        assert_eq!(fresh_plan2.base_revision(), released.checkpoint.revision());
        assert_ne!(fresh_plan2.steps(), receipt_plan2.steps());
        let (record2, persisted) = migrate_committed(&pool, &scope, &fresh_plan2, base + 34_000).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(record2.from_version, 2);
        assert_eq!(record2.to_version, 3);
        assert_eq!(record2.migrated.pin().graph_revision(), 3);
        assert_eq!(record2.migrated.step_output("b"), Some("out-b"));
        assert_eq!(record2.migrated.current_node(), Some("appr"));
        assert_eq!(successor(&pool, &scope, 2).await, Some(record2));
        assert_eq!(effective(&pool, &scope).await, 3);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 2);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_legacy_branch_receipt_denied_preserving_checkpoint() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(&pool, "company-1", &[(1, DOC_SPLIT_V1), (2, DOC_SPLIT_V2)]).await;
        let checkpoint =
            insert_branch_run(&pool, "company-1", "run-1", "legacy-branch-out", db_now(&pool).await)
                .await;
        assert_eq!(checkpoint.revision(), 4);
        assert_eq!(checkpoint.current_node(), Some("a"));
        assert_eq!(checkpoint.step_output("sp"), Some("legacy-branch-out"));
        assert_eq!(checkpoint.steps().len(), 2);
        let scope = migration_scope("company-1", "run-1");
        let row_before = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await.unwrap();
        assert_eq!(row_before.0, 1);
        assert_eq!(row_before.3, 4);
        assert_eq!(output_pin(&row_before.4), serde_json::json!(1));
        let plan = plan_migration(
            &checkpoint,
            &document(DOC_SPLIT_V1),
            &document(DOC_SPLIT_V2),
            2,
            "mig-legacy-branch",
        )
        .unwrap();
        assert_eq!(plan.steps(), checkpoint.steps());
        assert!(plan.added_approvals().is_empty());
        let refused = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphMigrationStore::new();
            let error = business(
                store
                    .migrate(&mut tx, &scope, &plan, &user(), base + 20_000)
                    .await
                    .unwrap_err(),
            );
            tx.commit().await.unwrap();
            error
        };
        assert_eq!(refused.code, "GRAPH_MIGRATION_SOURCE_INVALID");
        assert_eq!(refused.kind, FailureKind::Unavailable);
        assert_eq!(load_migration(&pool, &scope, "mig-legacy-branch").await, None);
        assert_eq!(successor(&pool, &scope, 1).await, None);
        assert_eq!(effective(&pool, &scope).await, 1);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 0);
        let row_after = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await.unwrap();
        assert_eq!(row_after, row_before);
        assert_eq!(row_after.0, 1);
        assert_eq!(row_after.3, 4);
        assert_eq!(output_pin(&row_after.4), serde_json::json!(1));
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 2);
        let stored_output: String = sqlx::query_scalar(
            "SELECT output::text FROM workflow_graph_run_steps \
             WHERE company_id='company-1' AND run_key='run-1' AND node_id='sp'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(stored_output, "\"legacy-branch-out\"");
        seed_graph(&pool, "company-2", &[(1, DOC_SPLIT_V1), (2, DOC_SPLIT_V2)]).await;
        let clean =
            insert_branch_run(&pool, "company-2", "run-1", "split:j:0", db_now(&pool).await).await;
        assert_eq!(clean.step_output("sp"), Some("split:j:0"));
        let clean_scope = migration_scope("company-2", "run-1");
        let clean_plan = plan_migration(
            &clean,
            &document(DOC_SPLIT_V1),
            &document(DOC_SPLIT_V2),
            2,
            "mig-clean-branch",
        )
        .unwrap();
        let (record, persisted) =
            migrate_committed(&pool, &clean_scope, &clean_plan, base + 20_000).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(record.migrated.pin().graph_revision(), 2);
        assert_eq!(record.migrated.revision(), 5);
        assert_eq!(record.migrated.current_node(), Some("a"));
        assert_eq!(record.migrated.step_output("sp"), Some("split:j:0"));
        assert_eq!(effective(&pool, &clean_scope).await, 2);
        assert_eq!(migration_count(&pool, "company-2", "run-1").await, 1);
        assert_eq!(graph_run_step_count(&pool, "company-2").await, 2);
        seed_graph(&pool, "company-3", &[(1, DOC_SPLIT_V1), (2, DOC_SPLIT_V2)]).await;
        let legacy_checkpoint =
            insert_branch_run(&pool, "company-3", "run-1", "split:j:0", db_now(&pool).await).await;
        assert_eq!(legacy_checkpoint.revision(), 4);
        assert_eq!(legacy_checkpoint.current_node(), Some("a"));
        assert_eq!(legacy_checkpoint.step_output("sp"), Some("split:j:0"));
        let legacy_scope = migration_scope("company-3", "run-1");
        let legacy_row_before =
            graph_run_row(&pool, "company-3", "finance", "approve", "run-1").await.unwrap();
        assert_eq!(legacy_row_before.0, 1);
        assert_eq!(legacy_row_before.3, 4);
        assert_eq!(output_pin(&legacy_row_before.4), serde_json::json!(1));
        let legacy_state = serde_json::json!({
            "version": 1,
            "scope": {"tenantId": "company-3", "runId": "run-1", "nodeId": "j", "iteration": 0},
            "expected": ["a", "b"],
            "receipts": [{"branch": "a", "key": "k1"}],
            "revision": 1,
            "status": "pending"
        });
        sqlx::query(
            "INSERT INTO workflow_graph_joins(company_id,product,workflow,run_key,node_id,iteration,state,status,revision,version,created_at,updated_at,joined_at) \
             VALUES('company-3','finance','approve','run-1','j',0,$1::jsonb,'pending',0,1,$2,$2,NULL)",
        )
        .bind(legacy_state.to_string())
        .bind(base + 1_000)
        .execute(pool.raw())
        .await
        .unwrap();
        let legacy_updated = sqlx::query(
            "UPDATE workflow_graph_joins SET state=$1::jsonb,status='pending',revision=1,version=2,updated_at=$2,joined_at=NULL \
             WHERE company_id='company-3' AND product='finance' AND workflow='approve' AND run_key='run-1' \
             AND node_id='j' AND iteration=0",
        )
        .bind(legacy_state.to_string())
        .bind(base + 2_000)
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(legacy_updated.rows_affected(), 1);
        let legacy_plan = plan_migration(
            &legacy_checkpoint,
            &document(DOC_SPLIT_V1),
            &document(DOC_SPLIT_V2),
            2,
            "mig-legacy-receipt",
        )
        .unwrap();
        let refused_legacy = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphMigrationStore::new();
            let error = business(
                store
                    .migrate(&mut tx, &legacy_scope, &legacy_plan, &user(), base + 20_000)
                    .await
                    .unwrap_err(),
            );
            tx.commit().await.unwrap();
            error
        };
        assert_eq!(refused_legacy.code, "GRAPH_MIGRATION_JOIN_BLOCKED");
        assert_eq!(refused_legacy.kind, FailureKind::Conflict);
        assert_eq!(
            load_migration(&pool, &legacy_scope, "mig-legacy-receipt").await,
            None
        );
        assert_eq!(successor(&pool, &legacy_scope, 1).await, None);
        assert_eq!(effective(&pool, &legacy_scope).await, 1);
        assert_eq!(migration_count(&pool, "company-3", "run-1").await, 0);
        let legacy_row_after =
            graph_run_row(&pool, "company-3", "finance", "approve", "run-1").await.unwrap();
        assert_eq!(legacy_row_after, legacy_row_before);
        assert_eq!(graph_run_step_count(&pool, "company-3").await, 2);
        let stored_key: String = sqlx::query_scalar(
            "SELECT state->'receipts'->0->>'key' FROM workflow_graph_joins \
             WHERE company_id='company-3' AND node_id='j' AND iteration=0",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(stored_key, "k1");
    })
    .await;
}

#[tokio::test]
async fn graph_migration_active_subflow_pin_compatible_and_forged_refused() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        insert_child_revision(&pool, "company-1").await;
        let child_digest = stored_digest(&pool, "company-1", "w-child", 1).await;
        let v1 = subflow_document(1, &child_digest, false);
        let v2 = subflow_document(1, &child_digest, true);
        seed_graph(&pool, "company-1", &[(1, v1.as_str()), (2, v2.as_str())]).await;
        let root_digest = stored_digest(&pool, "company-1", "approve", 1).await;
        start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let checkpoint = invoke_active_subflow(&pool, "company-1", "run-1", &child_digest, &root_digest).await;
        assert_eq!(checkpoint.current_node(), Some("sub"));
        assert_eq!(checkpoint.steps().len(), 1);
        assert_eq!(subflow_step_count(&pool, "company-1", "run-1").await, 1);
        let scope = migration_scope("company-1", "run-1");
        let plan = plan_migration(&checkpoint, &document(&v1), &document(&v2), 2, "mig-subflow-ok").unwrap();
        assert_eq!(plan.added_approvals(), ["appr"]);
        let (record, persisted) = migrate_committed(&pool, &scope, &plan, base + 20_000).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(record.migrated.pin().graph_revision(), 2);
        assert_eq!(record.migrated.revision(), checkpoint.revision() + 1);
        assert_eq!(record.migrated.current_node(), Some("sub"));
        assert_eq!(record.migrated.steps(), checkpoint.steps());
        assert_eq!(effective(&pool, &scope).await, 2);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 1);
        let row = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await.unwrap();
        assert_eq!(row.0, 1);
        assert_eq!(row.3, i64::try_from(record.migrated.revision()).unwrap());
        assert_eq!(output_pin(&row.4), serde_json::json!(2));
        assert_eq!(subflow_step_count(&pool, "company-1", "run-1").await, 1);
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 1);
        insert_child_revision(&pool, "company-2").await;
        let forged_child_digest = stored_digest(&pool, "company-2", "w-child", 1).await;
        let forged_pin = PgGraphSubflowStore::pin_digest(DOC_V2_TASK).unwrap();
        assert_ne!(forged_pin, forged_child_digest);
        let fv1 = subflow_document(1, &forged_pin, false);
        let fv2 = subflow_document(1, &forged_pin, true);
        seed_graph(&pool, "company-2", &[(1, fv1.as_str()), (2, fv2.as_str())]).await;
        let forged_root_digest = stored_digest(&pool, "company-2", "approve", 1).await;
        start_run(&pool, "company-2", "run-1", base + 1_000).await;
        let forged_checkpoint = invoke_active_subflow(&pool, "company-2", "run-1", &forged_child_digest, &forged_root_digest).await;
        assert_eq!(forged_checkpoint.current_node(), Some("sub"));
        assert_eq!(subflow_step_count(&pool, "company-2", "run-1").await, 1);
        let forged_scope = migration_scope("company-2", "run-1");
        let row_before = graph_run_row(&pool, "company-2", "finance", "approve", "run-1").await.unwrap();
        assert_eq!(row_before.0, 1);
        assert_eq!(output_pin(&row_before.4), serde_json::json!(1));
        let forged_plan = plan_migration(&forged_checkpoint, &document(&fv1), &document(&fv2), 2, "mig-subflow-forged").unwrap();
        assert_eq!(
            migrate_error(&pool, &forged_scope, &forged_plan, base + 20_000).await,
            (
                "GRAPH_MIGRATION_SUBFLOW_ACTIVE".to_owned(),
                FailureKind::InvalidInput
            )
        );
        assert_eq!(load_migration(&pool, &forged_scope, "mig-subflow-forged").await, None);
        assert_eq!(successor(&pool, &forged_scope, 1).await, None);
        assert_eq!(effective(&pool, &forged_scope).await, 1);
        assert_eq!(migration_count(&pool, "company-2", "run-1").await, 0);
        assert_eq!(
            graph_run_row(&pool, "company-2", "finance", "approve", "run-1").await.unwrap(),
            row_before
        );
        assert_eq!(subflow_step_count(&pool, "company-2", "run-1").await, 1);
        assert_eq!(graph_run_step_count(&pool, "company-2").await, 1);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_active_timer_pin_compatible_and_refused() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(&pool, "company-1", &[(1, DOC_V1), (2, DOC_V2_APPR)]).await;
        start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let checkpoint = complete_first_steps(&pool, "company-1", "run-1", base).await;
        assert_eq!(checkpoint.current_node(), Some("b"));
        schedule_timer(&pool, "company-1", "run-1", "b", base + 6_000).await;
        let timer_before = timer_row(&pool, "company-1", "run-1").await;
        assert_eq!(timer_before.0, "b");
        assert_eq!(timer_before.1, "pending");
        let scope = migration_scope("company-1", "run-1");
        let plan = plan_migration(&checkpoint, &document(DOC_V1), &document(DOC_V2_APPR), 2, "mig-timer-ok").unwrap();
        let (record, persisted) = migrate_committed(&pool, &scope, &plan, base + 20_000).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(record.migrated.pin().graph_revision(), 2);
        assert_eq!(record.migrated.current_node(), Some("b"));
        assert_eq!(effective(&pool, &scope).await, 2);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 1);
        assert_eq!(timer_row(&pool, "company-1", "run-1").await, timer_before);
        seed_graph(&pool, "company-2", &[(1, DOC_V1), (2, DOC_V2_APPR)]).await;
        start_run(&pool, "company-2", "run-1", base + 1_000).await;
        let refused_checkpoint = complete_first_steps(&pool, "company-2", "run-1", base).await;
        schedule_timer(&pool, "company-2", "run-1", "appr", base + 6_000).await;
        let refused_timer = timer_row(&pool, "company-2", "run-1").await;
        assert_eq!(refused_timer.0, "appr");
        assert_eq!(refused_timer.1, "pending");
        let refused_scope = migration_scope("company-2", "run-1");
        let refused_row =
            graph_run_row(&pool, "company-2", "finance", "approve", "run-1").await.unwrap();
        let refused_plan = plan_migration(&refused_checkpoint, &document(DOC_V1), &document(DOC_V2_APPR), 2, "mig-timer-new-node").unwrap();
        assert_eq!(
            migrate_error(&pool, &refused_scope, &refused_plan, base + 20_000).await,
            (
                "GRAPH_MIGRATION_TIMER_ACTIVE".to_owned(),
                FailureKind::Conflict
            )
        );
        assert_eq!(load_migration(&pool, &refused_scope, "mig-timer-new-node").await, None);
        assert_eq!(successor(&pool, &refused_scope, 1).await, None);
        assert_eq!(effective(&pool, &refused_scope).await, 1);
        assert_eq!(migration_count(&pool, "company-2", "run-1").await, 0);
        assert_eq!(
            graph_run_row(&pool, "company-2", "finance", "approve", "run-1").await.unwrap(),
            refused_row
        );
        assert_eq!(timer_row(&pool, "company-2", "run-1").await, refused_timer);
        let changed_v2 = with_amount(DOC_TIMER_V1, "c", "200");
        seed_graph(&pool, "company-3", &[(1, DOC_TIMER_V1), (2, changed_v2.as_str())]).await;
        start_run(&pool, "company-3", "run-1", base + 1_000).await;
        let changed_checkpoint = complete_first_steps(&pool, "company-3", "run-1", base).await;
        assert_eq!(changed_checkpoint.current_node(), Some("b"));
        schedule_timer(&pool, "company-3", "run-1", "c", base + 6_000).await;
        let changed_timer = timer_row(&pool, "company-3", "run-1").await;
        assert_eq!(changed_timer.0, "c");
        assert_eq!(changed_timer.1, "pending");
        let changed_scope = migration_scope("company-3", "run-1");
        let changed_row =
            graph_run_row(&pool, "company-3", "finance", "approve", "run-1").await.unwrap();
        let changed_plan = plan_migration(&changed_checkpoint, &document(DOC_TIMER_V1), &document(&changed_v2), 2, "mig-timer-changed").unwrap();
        assert_eq!(
            migrate_error(&pool, &changed_scope, &changed_plan, base + 20_000).await,
            (
                "GRAPH_MIGRATION_TIMER_ACTIVE".to_owned(),
                FailureKind::Conflict
            )
        );
        assert_eq!(load_migration(&pool, &changed_scope, "mig-timer-changed").await, None);
        assert_eq!(successor(&pool, &changed_scope, 1).await, None);
        assert_eq!(effective(&pool, &changed_scope).await, 1);
        assert_eq!(migration_count(&pool, "company-3", "run-1").await, 0);
        assert_eq!(
            graph_run_row(&pool, "company-3", "finance", "approve", "run-1").await.unwrap(),
            changed_row
        );
        assert_eq!(timer_row(&pool, "company-3", "run-1").await, changed_timer);
    })
    .await;
}
