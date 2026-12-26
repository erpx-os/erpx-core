#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_platform_composition::graph_resume::{
    EXECUTE_PERMISSION, ExecutionAuthority, NodeExecutor, NodeStep, PgSubflowExecutor,
    ResumeConfig, ResumeKind, StepEffect, StepFuture, SubflowStep, branch_step_key,
    resume_run, resume_run_pg_subflow, step_key, subflow_complete_key, subflow_step_key,
};
use erpx_platform_composition::graph_subflow::PgGraphSubflowCommands;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, load_migrations,
    migrate_database,
};
use erpx_platform_shared_server::public::{CompanyId, UserId};
use erpx_workflow_server::public::graph::GraphDocument;
use erpx_workflow_server::public::default_workflow::{
    Catalogue, PgDefaultWorkflowSelectionStore, WorkflowDefault, initialize,
};
use erpx_workflow_server::public::graph_join::{GraphJoinScope, PgGraphJoinStore};
use erpx_workflow_server::public::graph_revision::{
    ActivateArgs, GraphActivePointer, GraphRevision, GraphRevisionInsert, PgGraphRevisionStore,
};
use erpx_workflow_server::public::graph_run::{
    CheckpointStatus, GraphRunScope, PgGraphRunStore, RunCompleteStepArgs,
};
use erpx_workflow_server::public::graph_subflow::{
    GraphSubflowTransition, PgGraphSubflowStore, Port, Privilege, SubflowContract, ValueKind,
};
use serde_json::json;
use sqlx::{Connection, PgPool};
use std::{collections::BTreeMap, path::Path, time::Duration};

type RunRow = (String, Option<String>, i64, i64, Option<i64>, bool);
type StepRow = (
    i64,
    String,
    String,
    Option<String>,
    String,
    serde_json::Value,
    i64,
);
type JoinRow = (String, i64, i64, Option<i64>, i64);
type BranchRow = (
    String,
    i64,
    String,
    String,
    Option<String>,
    serde_json::Value,
);
type SubRow = (
    i64,
    String,
    String,
    Option<String>,
    String,
    serde_json::Value,
    i64,
);

const OWNER: &str = "owner-1-token-0001";
const FOREIGN: &str = "owner-2-token-0002";
const LEASE_SPAN: i64 = 600_000;
const DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"sp\",\"kind\":\"split\",\"config\":{\"join\":\"j\"}},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"j\",\"kind\":\"join\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"sp\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"sp\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"sp\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"a\",\"to\":\"j\",\"kind\":\"next\"},{\"id\":\"e5\",\"from\":\"b\",\"to\":\"j\",\"kind\":\"next\"},{\"id\":\"e6\",\"from\":\"j\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC2: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"sp\",\"kind\":\"split\",\"config\":{\"join\":\"j\"}},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"a2\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"j\",\"kind\":\"join\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"sp\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"sp\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"sp\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"a\",\"to\":\"a2\",\"kind\":\"next\"},{\"id\":\"e5\",\"from\":\"a2\",\"to\":\"j\",\"kind\":\"next\"},{\"id\":\"e6\",\"from\":\"b\",\"to\":\"j\",\"kind\":\"next\"},{\"id\":\"e7\",\"from\":\"j\",\"to\":\"e\",\"kind\":\"next\"}]}";

struct Executor {
    waiting_once: Vec<String>,
    seen: Vec<(String, String)>,
}

impl Executor {
    fn new(waiting_once: Vec<String>) -> Self {
        Self {
            waiting_once,
            seen: Vec::new(),
        }
    }

    fn nodes(&self) -> Vec<&str> {
        self.seen.iter().map(|(node, _)| node.as_str()).collect()
    }
}

impl NodeExecutor for Executor {
    fn execute<'a>(&'a mut self, step: &'a NodeStep) -> StepFuture<'a> {
        Box::pin(async move {
            self.seen
                .push((step.node_id.clone(), step.step_key.clone()));
            if let Some(position) = self
                .waiting_once
                .iter()
                .position(|node| node == &step.node_id)
            {
                self.waiting_once.remove(position);
                return Ok(StepEffect::Waiting);
            }
            Ok(StepEffect::Done {
                output: format!("out-{}", step.node_id),
                next_node: Some("j".to_owned()),
            })
        })
    }
}

struct Chain {
    waiting_once: Vec<String>,
    seen: Vec<NodeStep>,
}

impl Chain {
    fn new(waiting_once: Vec<String>) -> Self {
        Self {
            waiting_once,
            seen: Vec::new(),
        }
    }

    fn nodes(&self) -> Vec<&str> {
        self.seen.iter().map(|step| step.node_id.as_str()).collect()
    }
}

impl NodeExecutor for Chain {
    fn execute<'a>(&'a mut self, step: &'a NodeStep) -> StepFuture<'a> {
        Box::pin(async move {
            self.seen.push(step.clone());
            if let Some(position) = self
                .waiting_once
                .iter()
                .position(|node| node == &step.node_id)
            {
                self.waiting_once.remove(position);
                return Ok(StepEffect::Waiting);
            }
            let next = match step.node_id.as_str() {
                "a" => "a2",
                _ => "j",
            };
            Ok(StepEffect::Done {
                output: format!("out-{}", step.node_id),
                next_node: Some(next.to_owned()),
            })
        })
    }
}

fn scope(run_key: &str) -> GraphRunScope {
    GraphRunScope {
        company: CompanyId::new("company-1").unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    }
}

fn config() -> ResumeConfig {
    ResumeConfig {
        owner_token: OWNER.to_owned(),
        lease_span_ms: LEASE_SPAN,
        max_steps_per_run: 16,
        limit: 10,
    }
}

fn authority(expires_at: i64) -> ExecutionAuthority {
    ExecutionAuthority {
        actor: "user-1".to_owned(),
        company: CompanyId::new("company-1").unwrap(),
        product: "finance".to_owned(),
        workflows: vec!["approve".to_owned()],
        permissions: vec![EXECUTE_PERMISSION.to_owned()],
        expires_at,
    }
}

fn catalogue() -> Catalogue {
    Catalogue::new([WorkflowDefault::new("finance", "approve", 1).unwrap()]).unwrap()
}

async fn seed_selection(connection: &mut sqlx::PgConnection, company: &CompanyId) {
    let mut store = PgDefaultWorkflowSelectionStore::new();
    initialize(connection, &mut store, company, "finance", &catalogue())
        .await
        .unwrap();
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

async fn seed_at_split(pool: &DatabasePool, run_key: &str) -> GraphRunScope {
    let scope = scope(run_key);
    let company = CompanyId::new("company-1").unwrap();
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
    seed_selection(&mut *tx, &company).await;
    tx.commit().await.unwrap();
    drop(connection);
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .start(&mut *tx, &scope, "s", now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    drop(connection);
    let now = db_now(pool).await;
    let leased = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .acquire_lease(&mut *tx, &scope, OWNER, now, now + LEASE_SPAN)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .complete_step(
            &mut *tx,
            RunCompleteStepArgs {
                scope: &scope,
                owner_token: OWNER,
                expected_revision: leased.checkpoint.revision(),
                node_id: "s",
                step_key: "k-s",
                output: "out-s",
                next_node: Some("sp"),
                now,
            },
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    drop(connection);
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .release_lease(&mut *tx, &scope, OWNER, now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    drop(connection);
    let row = run_row(pool, run_key).await.unwrap();
    assert_eq!(row.0, "paused");
    assert_eq!(row.1.as_deref(), Some("sp"));
    assert_eq!(row.4, None);
    assert!(!row.5);
    scope
}

async fn seed_at_split2(pool: &DatabasePool, run_key: &str) -> GraphRunScope {
    let scope = scope(run_key);
    let company = CompanyId::new("company-1").unwrap();
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let revisions = PgGraphRevisionStore::new();
    let revision = GraphRevision {
        company: company.clone(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        version: 1,
        document: GraphDocument::parse(DOC2).unwrap(),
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
    seed_selection(&mut *tx, &company).await;
    tx.commit().await.unwrap();
    drop(connection);
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .start(&mut *tx, &scope, "s", now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    drop(connection);
    let now = db_now(pool).await;
    let leased = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .acquire_lease(&mut *tx, &scope, OWNER, now, now + LEASE_SPAN)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .complete_step(
            &mut *tx,
            RunCompleteStepArgs {
                scope: &scope,
                owner_token: OWNER,
                expected_revision: leased.checkpoint.revision(),
                node_id: "s",
                step_key: "k-s",
                output: "out-s",
                next_node: Some("sp"),
                now,
            },
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    drop(connection);
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .release_lease(&mut *tx, &scope, OWNER, now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    drop(connection);
    let row = run_row(pool, run_key).await.unwrap();
    assert_eq!(row.0, "paused");
    assert_eq!(row.1.as_deref(), Some("sp"));
    assert_eq!(row.4, None);
    assert!(!row.5);
    scope
}

async fn lease_as(pool: &DatabasePool, scope: &GraphRunScope, token: &str, span_ms: i64) -> i64 {
    let now = db_now(pool).await;
    let until = now + span_ms;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .acquire_lease(&mut *tx, scope, token, now, until)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    until
}

async fn release_as(pool: &DatabasePool, scope: &GraphRunScope, token: &str) {
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .release_lease(&mut *tx, scope, token, now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn release_code(pool: &DatabasePool, scope: &GraphRunScope, token: &str) -> Result<(), String> {
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    match PgGraphRunStore::new()
        .release_lease(&mut *tx, scope, token, now)
        .await
    {
        Ok(_) => {
            tx.commit().await.unwrap();
            Ok(())
        }
        Err(PgTransactionError::Business(error)) => {
            let code = error.code.to_owned();
            tx.rollback().await.unwrap();
            Err(code)
        }
        Err(PgTransactionError::Persistence(error)) => {
            panic!("expected business release outcome, got persistence {error:?}")
        }
    }
}

async fn checkpoint_status(pool: &DatabasePool, scope: &GraphRunScope) -> CheckpointStatus {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let loaded = PgGraphRunStore::new()
        .load(&mut *tx, scope)
        .await
        .unwrap()
        .unwrap();
    let status = loaded.checkpoint.status();
    tx.rollback().await.unwrap();
    status
}

async fn seed_at_split_scoped(pool: &DatabasePool, scope: &GraphRunScope) -> GraphRunScope {
    let company = scope.company.clone();
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let revisions = PgGraphRevisionStore::new();
    let revision = GraphRevision {
        company: company.clone(),
        product: scope.product.clone(),
        workflow: scope.workflow.clone(),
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
                product: &scope.product,
                workflow: &scope.workflow,
                target_version: 1,
                expected_pointer: 0,
                now: 100,
            },
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    drop(connection);
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .start(&mut *tx, scope, "s", now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    drop(connection);
    let now = db_now(pool).await;
    let leased = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .acquire_lease(&mut *tx, scope, OWNER, now, now + LEASE_SPAN)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .complete_step(
            &mut *tx,
            RunCompleteStepArgs {
                scope,
                owner_token: OWNER,
                expected_revision: leased.checkpoint.revision(),
                node_id: "s",
                step_key: "k-s",
                output: "out-s",
                next_node: Some("sp"),
                now,
            },
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    drop(connection);
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .release_lease(&mut *tx, scope, OWNER, now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    drop(connection);
    let row = run_row_in(pool, scope).await.unwrap();
    assert_eq!(row.0, "paused");
    assert_eq!(row.1.as_deref(), Some("sp"));
    assert_eq!(row.4, None);
    assert!(!row.5);
    scope.clone()
}

async fn run_row_in(pool: &DatabasePool, scope: &GraphRunScope) -> Option<RunRow> {
    sqlx::query_as(
        "SELECT status,cursor_node,cursor_seq,lease_fence,lease_until,lease_token IS NOT NULL \
         FROM workflow_graph_runs \
         WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4",
    )
    .bind(scope.company.as_str())
    .bind(&scope.product)
    .bind(&scope.workflow)
    .bind(&scope.run_key)
    .fetch_optional(pool.raw())
    .await
    .unwrap()
}

async fn step_rows_in(pool: &DatabasePool, scope: &GraphRunScope) -> Vec<StepRow> {
    sqlx::query_as(
        "SELECT seq,step_key,node_id,next_node,status,output,lease_fence \
         FROM workflow_graph_run_steps \
         WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 ORDER BY seq",
    )
    .bind(scope.company.as_str())
    .bind(&scope.product)
    .bind(&scope.workflow)
    .bind(&scope.run_key)
    .fetch_all(pool.raw())
    .await
    .unwrap()
}

async fn run_row(pool: &DatabasePool, run_key: &str) -> Option<RunRow> {
    sqlx::query_as(
        "SELECT status,cursor_node,cursor_seq,lease_fence,lease_until,lease_token IS NOT NULL \
         FROM workflow_graph_runs \
         WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key=$1",
    )
    .bind(run_key)
    .fetch_optional(pool.raw())
    .await
    .unwrap()
}

async fn step_rows(pool: &DatabasePool, run_key: &str) -> Vec<StepRow> {
    sqlx::query_as(
        "SELECT seq,step_key,node_id,next_node,status,output,lease_fence \
         FROM workflow_graph_run_steps \
         WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key=$1 ORDER BY seq",
    )
    .bind(run_key)
    .fetch_all(pool.raw())
    .await
    .unwrap()
}

async fn branch_rows(pool: &DatabasePool, run_key: &str) -> Vec<BranchRow> {
    sqlx::query_as(
        "SELECT branch_id,seq,step_key,node_id,next_node,output \
         FROM workflow_graph_branch_steps \
         WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key=$1 ORDER BY branch_id,seq",
    )
    .bind(run_key)
    .fetch_all(pool.raw())
    .await
    .unwrap()
}

async fn join_row(pool: &DatabasePool, run_key: &str) -> Option<JoinRow> {
    sqlx::query_as(
        "SELECT status,revision,version,joined_at,jsonb_array_length(state -> 'receipts')::bigint \
         FROM workflow_graph_joins \
         WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
         AND run_key=$1 AND node_id='j' AND iteration=0",
    )
    .bind(run_key)
    .fetch_optional(pool.raw())
    .await
    .unwrap()
}

async fn resume(
    pool: &DatabasePool,
    scope: &GraphRunScope,
    authority: &ExecutionAuthority,
    executor: &mut Executor,
) -> erpx_platform_composition::graph_resume::ResumeReport {
    let catalogue = catalogue();
    resume_run(
        pool.raw(),
        &PgGraphRunStore::new(),
        &PgGraphRevisionStore::new(),
        &catalogue,
        authority,
        scope,
        &config(),
        executor,
    )
    .await
    .unwrap()
}

async fn resume_chain(
    pool: &DatabasePool,
    scope: &GraphRunScope,
    authority: &ExecutionAuthority,
    executor: &mut Chain,
) -> erpx_platform_composition::graph_resume::ResumeReport {
    let catalogue = catalogue();
    resume_run(
        pool.raw(),
        &PgGraphRunStore::new(),
        &PgGraphRevisionStore::new(),
        &catalogue,
        authority,
        scope,
        &config(),
        executor,
    )
    .await
    .unwrap()
}

fn sub_port(name: &str) -> Port {
    Port::new(name, ValueKind::Text, true).unwrap()
}

fn root_contract(digest: &str) -> SubflowContract {
    SubflowContract::new(
        "approve",
        1,
        digest,
        "company-1",
        Privilege::Administrator,
        vec![sub_port("title")],
        vec![sub_port("result")],
    )
    .unwrap()
}

fn child_contract(digest: &str) -> SubflowContract {
    SubflowContract::new(
        "child",
        1,
        digest,
        "company-1",
        Privilege::Operator,
        vec![sub_port("title")],
        vec![sub_port("result")],
    )
    .unwrap()
}

fn pg_subflow(
    pool: &DatabasePool,
    authority: &ExecutionAuthority,
    root_digest: &str,
    child_digest: &str,
) -> PgSubflowExecutor {
    PgSubflowExecutor::new(
        PgGraphSubflowCommands::new(PgUnitOfWork::new(pool.clone())),
        pool.raw().clone(),
        authority.clone(),
        root_contract(root_digest),
        vec![child_contract(child_digest)],
        OWNER.to_owned(),
        BTreeMap::from([("title".to_owned(), json!("hello"))]),
    )
    .unwrap()
}

async fn seed_at_subflow(pool: &DatabasePool, run_key: &str) -> (GraphRunScope, String, String) {
    let scope = scope(run_key);
    let company = CompanyId::new("company-1").unwrap();
    let child_doc = GraphDocument::parse(DOC).unwrap();
    let child_digest = PgGraphSubflowStore::pin_digest(&child_doc.encode().unwrap()).unwrap();
    let parent_doc = GraphDocument::parse(
        &json!({
            "schemaVersion": 1,
            "nodes": [
                {"id": "s", "kind": "start"},
                {"id": "sf", "kind": "subflow", "config": {"workflowId": "child", "version": 1, "digest": child_digest.clone()}},
                {"id": "e", "kind": "end"}
            ],
            "edges": [
                {"id": "e1", "from": "s", "to": "sf", "kind": "next"},
                {"id": "e2", "from": "sf", "to": "e", "kind": "next"}
            ]
        })
        .to_string(),
    )
    .unwrap();
    let root_digest = PgGraphSubflowStore::pin_digest(&parent_doc.encode().unwrap()).unwrap();
    assert_eq!(
        subflow_pin_digest(&parent_doc, "sf").as_deref(),
        Some(child_digest.as_str())
    );
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let revisions = PgGraphRevisionStore::new();
    let revision = GraphRevision {
        company: company.clone(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        version: 1,
        document: parent_doc,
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
    let child = GraphRevision {
        company: company.clone(),
        product: "finance".to_owned(),
        workflow: "child".to_owned(),
        version: 1,
        document: child_doc,
        created_by: UserId::new("user-1").unwrap(),
        created_at: 100,
    };
    assert_eq!(
        revisions.insert_revision(&mut *tx, &child).await.unwrap(),
        GraphRevisionInsert::Inserted
    );
    seed_selection(&mut *tx, &company).await;
    tx.commit().await.unwrap();
    drop(connection);
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .start(&mut *tx, &scope, "s", now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    drop(connection);
    let now = db_now(pool).await;
    let leased = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .acquire_lease(&mut *tx, &scope, OWNER, now, now + LEASE_SPAN)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .complete_step(
            &mut *tx,
            RunCompleteStepArgs {
                scope: &scope,
                owner_token: OWNER,
                expected_revision: leased.checkpoint.revision(),
                node_id: "s",
                step_key: "k-s",
                output: "out-s",
                next_node: Some("sf"),
                now,
            },
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    drop(connection);
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .release_lease(&mut *tx, &scope, OWNER, now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    drop(connection);
    let row = run_row(pool, run_key).await.unwrap();
    assert_eq!(row.0, "paused");
    assert_eq!(row.1.as_deref(), Some("sf"));
    assert_eq!(row.4, None);
    assert!(!row.5);
    (scope, root_digest, child_digest)
}

fn subflow_pin_digest(document: &GraphDocument, node_id: &str) -> Option<String> {
    document.subflow_pin(node_id).map(|pin| pin.digest)
}

async fn subflow_rows(pool: &DatabasePool, run_key: &str) -> Vec<SubRow> {
    sqlx::query_as(
        "SELECT seq,step_key,node_id,next_node,status,output,lease_fence \
         FROM workflow_graph_subflow_steps \
         WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key=$1 ORDER BY seq",
    )
    .bind(run_key)
    .fetch_all(pool.raw())
    .await
    .unwrap()
}

#[tokio::test]
async fn split_join_completes_and_finishes_exactly_once() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let scope = seed_at_split(&pool, "run-1").await;
        let seeded = run_row(&pool, "run-1").await.unwrap();
        let valid = authority(db_now(&pool).await + LEASE_SPAN);
        let mut executor = Executor::new(Vec::new());
        let report = resume(&pool, &scope, &valid, &mut executor).await;
        assert_eq!(report.company, "company-1");
        assert_eq!(report.product, "finance");
        assert_eq!(report.workflow, "approve");
        assert_eq!(report.run_key, "run-1");
        assert_eq!(report.kind, ResumeKind::Completed);
        assert_eq!(report.node_id, None);
        assert_eq!(report.steps_executed, 4);
        assert_eq!(executor.nodes(), ["a", "b"]);
        let run = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(run.0, "completed");
        assert_eq!(run.1, None);
        assert!(run.2 > seeded.2);
        assert_eq!(run.4, None);
        assert!(!run.5);
        let steps = step_rows(&pool, "run-1").await;
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[0].0, 1);
        assert_eq!(steps[0].2, "s");
        assert_eq!(steps[0].3.as_deref(), Some("sp"));
        assert_eq!(steps[0].4, "completed");
        assert_eq!(steps[0].5, json!("out-s"));
        assert_eq!(steps[1].0, 2);
        assert_eq!(steps[1].2, "sp");
        assert_eq!(steps[1].3.as_deref(), Some("j"));
        assert_eq!(steps[1].4, "completed");
        assert_eq!(steps[1].5, json!("split:j:0"));
        assert_eq!(steps[2].0, 3);
        assert_eq!(steps[2].2, "j");
        assert_eq!(steps[2].3.as_deref(), Some("e"));
        assert_eq!(steps[2].4, "completed");
        assert_eq!(steps[2].5, json!("joined:j:0:2"));
        let joined = join_row(&pool, "run-1").await.unwrap();
        assert_eq!(joined.0, "joined");
        assert_eq!(joined.1, 2);
        assert_eq!(joined.2, 3);
        assert!(joined.3.is_some());
        assert_eq!(joined.4, 2);
        let mut again = Executor::new(Vec::new());
        let replay = resume(&pool, &scope, &valid, &mut again).await;
        assert_eq!(replay.kind, ResumeKind::Terminal);
        assert_eq!(replay.steps_executed, 0);
        assert!(again.seen.is_empty());
        assert_eq!(run_row(&pool, "run-1").await.unwrap(), run);
        assert_eq!(step_rows(&pool, "run-1").await, steps);
        assert_eq!(join_row(&pool, "run-1").await.unwrap(), joined);
    })
    .await;
}

#[tokio::test]
async fn waiting_branch_restarts_without_reexecuting_first_receipt() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let scope = seed_at_split(&pool, "run-1").await;
        let seeded = run_row(&pool, "run-1").await.unwrap();
        let valid = authority(db_now(&pool).await + LEASE_SPAN);
        let mut first = Executor::new(vec!["b".to_owned()]);
        let waiting = resume(&pool, &scope, &valid, &mut first).await;
        assert_eq!(waiting.kind, ResumeKind::Waiting);
        assert_eq!(waiting.node_id.as_deref(), Some("b"));
        assert_eq!(waiting.steps_executed, 1);
        assert_eq!(first.nodes(), ["a", "b"]);
        let paused = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(paused.0, "paused");
        assert_eq!(paused.1.as_deref(), Some("sp"));
        assert_eq!(paused.2, seeded.2 + 2);
        assert_eq!(paused.4, None);
        assert!(!paused.5);
        assert_eq!(step_rows(&pool, "run-1").await.len(), 1);
        let pending = join_row(&pool, "run-1").await.unwrap();
        assert_eq!(pending.0, "pending");
        assert_eq!(pending.1, 1);
        assert_eq!(pending.2, 2);
        assert_eq!(pending.3, None);
        assert_eq!(pending.4, 1);
        let mut restarted = Executor::new(Vec::new());
        let done = resume(&pool, &scope, &valid, &mut restarted).await;
        assert_eq!(done.kind, ResumeKind::Completed);
        assert_eq!(done.steps_executed, 3);
        assert_eq!(restarted.nodes(), ["b"]);
        let run = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(run.0, "completed");
        assert_eq!(run.1, None);
        assert!(run.2 > paused.2);
        let steps = step_rows(&pool, "run-1").await;
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[1].2, "sp");
        assert_eq!(steps[1].5, json!("split:j:0"));
        assert_eq!(steps[2].2, "j");
        assert_eq!(steps[2].5, json!("joined:j:0:2"));
        let joined = join_row(&pool, "run-1").await.unwrap();
        assert_eq!(joined.0, "joined");
        assert_eq!(joined.1, 2);
        assert_eq!(joined.2, 3);
        assert!(joined.3.is_some());
        assert_eq!(joined.4, 2);
    })
    .await;
}

#[tokio::test]
async fn unresolved_attempt_cannot_transfer_as_waiting_after_persisted_waiting() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let scope = seed_at_split(&pool, "run-1").await;
        let valid = authority(db_now(&pool).await + LEASE_SPAN);
        let mut first = Executor::new(vec!["b".to_owned()]);
        let waiting = resume(&pool, &scope, &valid, &mut first).await;
        assert_eq!(waiting.kind, ResumeKind::Waiting);
        assert_eq!(waiting.node_id.as_deref(), Some("b"));
        assert_eq!(waiting.steps_executed, 1);
        assert_eq!(first.nodes(), ["a", "b"]);
        let paused = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(paused.0, "paused");
        assert_eq!(paused.1.as_deref(), Some("sp"));
        assert_eq!(paused.4, None);
        assert!(!paused.5);
        assert_eq!(
            checkpoint_status(&pool, &scope).await,
            CheckpointStatus::Waiting
        );
        let paused_steps = step_rows(&pool, "run-1").await;
        let paused_branches = branch_rows(&pool, "run-1").await;
        let pending = join_row(&pool, "run-1").await.unwrap();
        assert_eq!(paused_steps.len(), 1);
        assert_eq!(paused_branches.len(), 1);
        assert_eq!(pending.0, "pending");
        assert_eq!(pending.4, 1);
        for token in [OWNER, FOREIGN] {
            assert_eq!(
                release_code(&pool, &scope, token).await,
                Err("GRAPH_RUN_LEASE_STALE".to_owned())
            );
            assert_eq!(run_row(&pool, "run-1").await.unwrap(), paused);
            assert_eq!(step_rows(&pool, "run-1").await, paused_steps);
            assert_eq!(branch_rows(&pool, "run-1").await, paused_branches);
            assert_eq!(join_row(&pool, "run-1").await.unwrap(), pending);
            assert_eq!(
                checkpoint_status(&pool, &scope).await,
                CheckpointStatus::Waiting
            );
        }
        lease_as(&pool, &scope, FOREIGN, LEASE_SPAN).await;
        let held = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(held.0, "running");
        assert_eq!(held.1.as_deref(), Some("sp"));
        assert!(held.3 > paused.3);
        assert!(held.4.is_some());
        assert!(held.5);
        assert_eq!(
            checkpoint_status(&pool, &scope).await,
            CheckpointStatus::Running
        );
        assert_eq!(
            release_code(&pool, &scope, OWNER).await,
            Err("GRAPH_RUN_LEASE_STALE".to_owned())
        );
        assert_eq!(run_row(&pool, "run-1").await.unwrap(), held);
        assert_eq!(step_rows(&pool, "run-1").await, paused_steps);
        assert_eq!(branch_rows(&pool, "run-1").await, paused_branches);
        assert_eq!(join_row(&pool, "run-1").await.unwrap(), pending);
        assert_eq!(
            checkpoint_status(&pool, &scope).await,
            CheckpointStatus::Running
        );
        assert_eq!(release_code(&pool, &scope, FOREIGN).await, Ok(()));
        let released_row = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(released_row.0, "paused");
        assert_eq!(released_row.1.as_deref(), Some("sp"));
        assert_eq!(released_row.2, held.2 + 1);
        assert_eq!(released_row.3, held.3);
        assert_eq!(released_row.4, None);
        assert!(!released_row.5);
        assert_eq!(
            checkpoint_status(&pool, &scope).await,
            CheckpointStatus::Waiting
        );
        assert_eq!(step_rows(&pool, "run-1").await, paused_steps);
        assert_eq!(branch_rows(&pool, "run-1").await, paused_branches);
        assert_eq!(join_row(&pool, "run-1").await.unwrap(), pending);
        assert_eq!(
            release_code(&pool, &scope, FOREIGN).await,
            Err("GRAPH_RUN_LEASE_STALE".to_owned())
        );
        assert_eq!(run_row(&pool, "run-1").await.unwrap(), released_row);
        assert_eq!(
            checkpoint_status(&pool, &scope).await,
            CheckpointStatus::Waiting
        );
        let mut restarted = Executor::new(Vec::new());
        let done = resume(&pool, &scope, &valid, &mut restarted).await;
        assert_eq!(done.kind, ResumeKind::Completed);
        assert_eq!(done.steps_executed, 3);
        assert_eq!(restarted.nodes(), ["b"]);
        assert_eq!(run_row(&pool, "run-1").await.unwrap().0, "completed");
        assert_eq!(step_rows(&pool, "run-1").await.len(), 3);
        assert_eq!(branch_rows(&pool, "run-1").await.len(), 2);
        let joined = join_row(&pool, "run-1").await.unwrap();
        assert_eq!(joined.0, "joined");
        assert_eq!(joined.4, 2);
    })
    .await;
}

#[tokio::test]
async fn cross_tenant_scope_never_resumes_valid_run_after_durable_restart() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let scope = seed_at_split(&pool, "run-1").await;
        let valid = authority(db_now(&pool).await + LEASE_SPAN);
        let mut first = Executor::new(vec!["b".to_owned()]);
        let waiting = resume(&pool, &scope, &valid, &mut first).await;
        assert_eq!(waiting.kind, ResumeKind::Waiting);
        assert_eq!(waiting.node_id.as_deref(), Some("b"));
        assert_eq!(waiting.steps_executed, 1);
        assert_eq!(first.nodes(), ["a", "b"]);
        let before_run = run_row(&pool, "run-1").await;
        let before_steps = step_rows(&pool, "run-1").await;
        let before_branches = branch_rows(&pool, "run-1").await;
        let before_join = join_row(&pool, "run-1").await;
        assert_eq!(before_run.as_ref().unwrap().0, "paused");
        assert_eq!(before_steps.len(), 1);
        assert_eq!(before_branches.len(), 1);
        assert!(before_join.is_some());
        let mut foreign_scope = scope.clone();
        foreign_scope.company = CompanyId::new("company-2").unwrap();
        let mut foreign_authority = authority(db_now(&pool).await + LEASE_SPAN);
        foreign_authority.company = CompanyId::new("company-2").unwrap();
        let mut foreign_executor = Executor::new(Vec::new());
        let missing =
            resume(&pool, &foreign_scope, &foreign_authority, &mut foreign_executor).await;
        assert_eq!(missing.company, "company-2");
        assert_eq!(missing.product, "finance");
        assert_eq!(missing.workflow, "approve");
        assert_eq!(missing.run_key, "run-1");
        assert_eq!(missing.kind, ResumeKind::Missing);
        assert_eq!(missing.node_id, None);
        assert_eq!(missing.lease_fence, None);
        assert_eq!(missing.steps_executed, 0);
        assert_eq!(missing.cursor_node, None);
        assert!(foreign_executor.seen.is_empty());
        assert_eq!(run_row(&pool, "run-1").await, before_run);
        assert_eq!(step_rows(&pool, "run-1").await, before_steps);
        assert_eq!(branch_rows(&pool, "run-1").await, before_branches);
        assert_eq!(join_row(&pool, "run-1").await, before_join);
        let mut denied_executor = Executor::new(Vec::new());
        let denied = resume(&pool, &foreign_scope, &valid, &mut denied_executor).await;
        assert_eq!(denied.company, "company-2");
        assert_eq!(denied.kind, ResumeKind::Denied);
        assert_eq!(denied.node_id, None);
        assert_eq!(denied.lease_fence, None);
        assert_eq!(denied.steps_executed, 0);
        assert_eq!(denied.cursor_node, None);
        assert!(denied_executor.seen.is_empty());
        assert_eq!(run_row(&pool, "run-1").await, before_run);
        assert_eq!(step_rows(&pool, "run-1").await, before_steps);
        assert_eq!(branch_rows(&pool, "run-1").await, before_branches);
        assert_eq!(join_row(&pool, "run-1").await, before_join);
        let mut product_scope = scope.clone();
        product_scope.product = "crm".to_owned();
        let denied = resume(&pool, &product_scope, &valid, &mut denied_executor).await;
        assert_eq!(denied.product, "crm");
        assert_eq!(denied.kind, ResumeKind::Denied);
        assert_eq!(denied.steps_executed, 0);
        assert!(denied_executor.seen.is_empty());
        assert_eq!(run_row(&pool, "run-1").await, before_run);
        assert_eq!(step_rows(&pool, "run-1").await, before_steps);
        assert_eq!(branch_rows(&pool, "run-1").await, before_branches);
        assert_eq!(join_row(&pool, "run-1").await, before_join);
        let mut workflow_scope = scope.clone();
        workflow_scope.workflow = "settle".to_owned();
        let denied = resume(&pool, &workflow_scope, &valid, &mut denied_executor).await;
        assert_eq!(denied.workflow, "settle");
        assert_eq!(denied.kind, ResumeKind::Denied);
        assert_eq!(denied.steps_executed, 0);
        assert!(denied_executor.seen.is_empty());
        assert_eq!(run_row(&pool, "run-1").await, before_run);
        assert_eq!(step_rows(&pool, "run-1").await, before_steps);
        assert_eq!(branch_rows(&pool, "run-1").await, before_branches);
        assert_eq!(join_row(&pool, "run-1").await, before_join);
        let mut unscoped = authority(db_now(&pool).await + LEASE_SPAN);
        unscoped.workflows = vec!["settle".to_owned()];
        let denied = resume(&pool, &scope, &unscoped, &mut denied_executor).await;
        assert_eq!(denied.kind, ResumeKind::Denied);
        assert_eq!(denied.steps_executed, 0);
        assert!(denied_executor.seen.is_empty());
        assert_eq!(run_row(&pool, "run-1").await, before_run);
        assert_eq!(step_rows(&pool, "run-1").await, before_steps);
        assert_eq!(branch_rows(&pool, "run-1").await, before_branches);
        assert_eq!(join_row(&pool, "run-1").await, before_join);
        let mut restarted = Executor::new(Vec::new());
        let done = resume(&pool, &scope, &valid, &mut restarted).await;
        assert_eq!(done.kind, ResumeKind::Completed);
        assert_eq!(done.steps_executed, 3);
        assert_eq!(restarted.nodes(), ["b"]);
        let run = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(run.0, "completed");
        let steps = step_rows(&pool, "run-1").await;
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[1].5, json!("split:j:0"));
        assert_eq!(steps[2].5, json!("joined:j:0:2"));
        let joined = join_row(&pool, "run-1").await.unwrap();
        assert_eq!(joined.0, "joined");
        assert_eq!(joined.4, 2);
    })
    .await;
}

#[tokio::test]
async fn stale_authority_is_denied_before_any_effect() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let scope = seed_at_split(&pool, "run-1").await;
        let before_run = run_row(&pool, "run-1").await;
        let before_steps = step_rows(&pool, "run-1").await;
        let stale = authority(db_now(&pool).await - 1);
        let mut executor = Executor::new(Vec::new());
        let denied = resume(&pool, &scope, &stale, &mut executor).await;
        assert_eq!(denied.company, "company-1");
        assert_eq!(denied.product, "finance");
        assert_eq!(denied.workflow, "approve");
        assert_eq!(denied.run_key, "run-1");
        assert_eq!(denied.kind, ResumeKind::Denied);
        assert_eq!(denied.node_id, None);
        assert_eq!(denied.lease_fence, None);
        assert_eq!(denied.steps_executed, 0);
        assert_eq!(denied.cursor_node, None);
        assert!(executor.seen.is_empty());
        assert_eq!(run_row(&pool, "run-1").await, before_run);
        assert_eq!(step_rows(&pool, "run-1").await, before_steps);
        assert_eq!(join_row(&pool, "run-1").await, None);
        let mut refused_authority = authority(db_now(&pool).await + LEASE_SPAN);
        refused_authority.permissions = vec!["workflow.graph.read".to_owned()];
        let refused = resume(&pool, &scope, &refused_authority, &mut executor).await;
        assert_eq!(refused.kind, ResumeKind::Denied);
        assert_eq!(refused.node_id, None);
        assert_eq!(refused.lease_fence, None);
        assert_eq!(refused.steps_executed, 0);
        assert_eq!(refused.cursor_node, None);
        assert!(executor.seen.is_empty());
        assert_eq!(run_row(&pool, "run-1").await, before_run);
        assert_eq!(step_rows(&pool, "run-1").await, before_steps);
        assert_eq!(join_row(&pool, "run-1").await, None);
        let valid = authority(db_now(&pool).await + LEASE_SPAN);
        let finished = resume(&pool, &scope, &valid, &mut executor).await;
        assert_eq!(finished.kind, ResumeKind::Completed);
        assert_eq!(executor.nodes(), ["a", "b"]);
        assert_eq!(run_row(&pool, "run-1").await.unwrap().0, "completed");
    })
    .await;
}

#[tokio::test]
async fn foreign_live_lease_holds_resume_without_effects() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let scope = seed_at_split(&pool, "run-1").await;
        let seeded = run_row(&pool, "run-1").await.unwrap();
        let before_steps = step_rows(&pool, "run-1").await;
        lease_as(&pool, &scope, FOREIGN, LEASE_SPAN).await;
        let held = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(held.0, "running");
        assert_eq!(held.2, seeded.2 + 1);
        assert!(held.4.is_some());
        assert!(held.5);
        let valid = authority(db_now(&pool).await + LEASE_SPAN);
        let mut executor = Executor::new(Vec::new());
        let blocked = resume(&pool, &scope, &valid, &mut executor).await;
        assert_eq!(blocked.kind, ResumeKind::LeaseHeld);
        assert_eq!(blocked.node_id, None);
        assert_eq!(blocked.lease_fence, None);
        assert_eq!(blocked.steps_executed, 0);
        assert_eq!(blocked.cursor_node, None);
        assert!(executor.seen.is_empty());
        assert_eq!(run_row(&pool, "run-1").await.unwrap(), held);
        assert_eq!(step_rows(&pool, "run-1").await, before_steps);
        assert_eq!(join_row(&pool, "run-1").await, None);
        let now = db_now(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        PgGraphRunStore::new()
            .release_lease(&mut *tx, &scope, FOREIGN, now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        drop(connection);
        let finished = resume(&pool, &scope, &valid, &mut executor).await;
        assert_eq!(finished.kind, ResumeKind::Completed);
        assert_eq!(executor.nodes(), ["a", "b"]);
        assert_eq!(run_row(&pool, "run-1").await.unwrap().0, "completed");
    })
    .await;
}

#[tokio::test]
async fn expired_foreign_lease_is_taken_over_without_reexecuting_committed_step() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let scope = seed_at_split(&pool, "run-1").await;
        let seeded = run_row(&pool, "run-1").await.unwrap();
        let until = lease_as(&pool, &scope, FOREIGN, 50).await;
        for _ in 0..100 {
            if db_now(&pool).await > until {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(db_now(&pool).await > until);
        let valid = authority(db_now(&pool).await + LEASE_SPAN);
        let mut executor = Executor::new(Vec::new());
        let report = resume(&pool, &scope, &valid, &mut executor).await;
        assert_eq!(report.kind, ResumeKind::Completed);
        assert_eq!(executor.nodes(), ["a", "b"]);
        let steps = step_rows(&pool, "run-1").await;
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[0].2, "s");
        assert_eq!(steps[0].5, json!("out-s"));
        let run = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(run.0, "completed");
        assert!(run.2 > seeded.2);
    })
    .await;
}

#[tokio::test]
async fn multi_step_branch_resumes_after_first_action_without_duplicates() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let scope = seed_at_split2(&pool, "run-1").await;
        let seeded = run_row(&pool, "run-1").await.unwrap();
        let valid = authority(db_now(&pool).await + LEASE_SPAN);
        let mut first = Chain::new(vec!["a2".to_owned()]);
        let waiting = resume_chain(&pool, &scope, &valid, &mut first).await;
        assert_eq!(waiting.kind, ResumeKind::Waiting);
        assert_eq!(waiting.node_id.as_deref(), Some("a2"));
        assert_eq!(waiting.steps_executed, 1);
        assert_eq!(first.nodes(), ["a", "a2"]);
        assert_eq!(
            first.seen[0].step_key,
            branch_step_key(&scope, "j", 0, "a", 1, "a")
        );
        assert_eq!(
            first.seen[1].step_key,
            branch_step_key(&scope, "j", 0, "a", 2, "a2")
        );
        assert!(
            first.seen[1]
                .prior_outputs
                .contains(&("a".to_owned(), "out-a".to_owned()))
        );
        let key_a1 = branch_step_key(&scope, "j", 0, "a", 1, "a");
        let key_a2 = branch_step_key(&scope, "j", 0, "a", 2, "a2");
        let key_b1 = branch_step_key(&scope, "j", 0, "b", 1, "b");
        let paused_branches = branch_rows(&pool, "run-1").await;
        assert_eq!(
            paused_branches,
            vec![(
                "a".to_owned(),
                1,
                key_a1.clone(),
                "a".to_owned(),
                Some("a2".to_owned()),
                json!("out-a")
            )]
        );
        let paused = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(paused.0, "paused");
        assert_eq!(paused.1.as_deref(), Some("sp"));
        assert_eq!(paused.2, seeded.2 + 2);
        assert_eq!(paused.4, None);
        assert!(!paused.5);
        assert_eq!(step_rows(&pool, "run-1").await.len(), 1);
        let pending = join_row(&pool, "run-1").await.unwrap();
        assert_eq!(pending.0, "pending");
        assert_eq!(pending.3, None);
        assert_eq!(pending.4, 0);
        let mut wrong = authority(db_now(&pool).await + LEASE_SPAN);
        wrong.company = CompanyId::new("company-2").unwrap();
        let mut intruder = Chain::new(Vec::new());
        let denied = resume_chain(&pool, &scope, &wrong, &mut intruder).await;
        assert_eq!(denied.kind, ResumeKind::Denied);
        assert_eq!(denied.node_id, None);
        assert_eq!(denied.lease_fence, None);
        assert_eq!(denied.steps_executed, 0);
        assert_eq!(denied.cursor_node, None);
        assert!(intruder.seen.is_empty());
        assert_eq!(run_row(&pool, "run-1").await.unwrap(), paused);
        assert_eq!(branch_rows(&pool, "run-1").await, paused_branches);
        assert_eq!(join_row(&pool, "run-1").await.unwrap(), pending);
        let mut restarted = Chain::new(Vec::new());
        let done = resume_chain(&pool, &scope, &valid, &mut restarted).await;
        assert_eq!(done.kind, ResumeKind::Completed);
        assert_eq!(done.steps_executed, 4);
        assert_eq!(restarted.nodes(), ["a2", "b"]);
        assert_eq!(restarted.seen[0].step_key, key_a2);
        assert_eq!(restarted.seen[1].step_key, key_b1);
        assert!(
            restarted.seen[0]
                .prior_outputs
                .contains(&("a".to_owned(), "out-a".to_owned()))
        );
        let run = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(run.0, "completed");
        assert_eq!(run.1, None);
        assert!(run.2 > paused.2);
        assert_eq!(run.4, None);
        assert!(!run.5);
        let branches = branch_rows(&pool, "run-1").await;
        assert_eq!(
            branches,
            vec![
                (
                    "a".to_owned(),
                    1,
                    key_a1.clone(),
                    "a".to_owned(),
                    Some("a2".to_owned()),
                    json!("out-a")
                ),
                (
                    "a".to_owned(),
                    2,
                    key_a2.clone(),
                    "a2".to_owned(),
                    Some("j".to_owned()),
                    json!("out-a2")
                ),
                (
                    "b".to_owned(),
                    1,
                    key_b1.clone(),
                    "b".to_owned(),
                    Some("j".to_owned()),
                    json!("out-b")
                ),
            ]
        );
        let steps = step_rows(&pool, "run-1").await;
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[0].2, "s");
        assert_eq!(steps[0].5, json!("out-s"));
        assert_eq!(steps[1].2, "sp");
        assert_eq!(steps[1].5, json!("split:j:0"));
        assert_eq!(steps[2].2, "j");
        assert_eq!(steps[2].5, json!("joined:j:0:2"));
        let joined = join_row(&pool, "run-1").await.unwrap();
        assert_eq!(joined.0, "joined");
        assert_eq!(joined.1, 2);
        assert_eq!(joined.2, 3);
        assert!(joined.3.is_some());
        assert_eq!(joined.4, 2);
        let mut again = Chain::new(Vec::new());
        let replay = resume_chain(&pool, &scope, &valid, &mut again).await;
        assert_eq!(replay.kind, ResumeKind::Terminal);
        assert_eq!(replay.steps_executed, 0);
        assert!(again.seen.is_empty());
        assert_eq!(run_row(&pool, "run-1").await.unwrap(), run);
        assert_eq!(step_rows(&pool, "run-1").await, steps);
        assert_eq!(branch_rows(&pool, "run-1").await, branches);
        assert_eq!(join_row(&pool, "run-1").await.unwrap(), joined);
    })
    .await;
}

#[tokio::test]
async fn forged_receipts_without_branch_steps_never_skip_or_complete() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let scope = seed_at_split(&pool, "run-1").await;
        let valid = authority(db_now(&pool).await + LEASE_SPAN);
        let mut waiting = Executor::new(vec!["a".to_owned()]);
        let paused = resume(&pool, &scope, &valid, &mut waiting).await;
        assert_eq!(paused.kind, ResumeKind::Waiting);
        assert_eq!(paused.node_id.as_deref(), Some("a"));
        assert_eq!(paused.steps_executed, 0);
        assert_eq!(waiting.nodes(), ["a"]);
        let pending = join_row(&pool, "run-1").await.unwrap();
        assert_eq!(pending.0, "pending");
        assert_eq!(pending.1, 0);
        assert_eq!(pending.2, 1);
        assert_eq!(pending.3, None);
        assert_eq!(pending.4, 0);
        assert!(branch_rows(&pool, "run-1").await.is_empty());
        let before_steps = step_rows(&pool, "run-1").await;
        assert_eq!(before_steps.len(), 1);
        let join_scope = GraphJoinScope {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            run_key: "run-1".to_owned(),
            node_id: "j".to_owned(),
            iteration: 0,
        };
        let pending_join = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let join = PgGraphJoinStore::new()
                .load(&mut *tx, &join_scope)
                .await
                .unwrap()
                .unwrap();
            tx.rollback().await.unwrap();
            join
        };
        let mut minted = pending_join.state.clone();
        let mut states = Vec::new();
        for branch in ["a", "b"] {
            let token = minted.token(branch);
            let revision = minted.revision();
            minted = minted
                .receive(revision, minted.scope(), branch, &token)
                .unwrap();
            states.push(minted.clone());
        }
        for state in &states {
            let now = db_now(&pool).await;
            let joined = state.is_joined();
            let status = if joined { "joined" } else { "pending" };
            let count = state.revision();
            let updated = sqlx::query(
                "UPDATE workflow_graph_joins SET state=$1,status=$2,revision=$3,version=$4,updated_at=$5,joined_at=$6 \
                 WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1' \
                 AND node_id='j' AND iteration=0",
            )
            .bind(serde_json::to_value(state).unwrap())
            .bind(status)
            .bind(count as i64)
            .bind(count as i64 + 1)
            .bind(now)
            .bind(joined.then_some(now))
            .execute(pool.raw())
            .await
            .unwrap();
            assert_eq!(updated.rows_affected(), 1);
        }
        let forged = join_row(&pool, "run-1").await.unwrap();
        assert_eq!(forged.0, "joined");
        assert_eq!(forged.1, 2);
        assert_eq!(forged.2, 3);
        assert!(forged.3.is_some());
        assert_eq!(forged.4, 2);
        assert!(branch_rows(&pool, "run-1").await.is_empty());
        let mut attacker = Executor::new(Vec::new());
        let report = resume(&pool, &scope, &valid, &mut attacker).await;
        assert_eq!(report.kind, ResumeKind::Invalid);
        assert_eq!(report.node_id.as_deref(), None);
        assert_eq!(report.steps_executed, 0);
        assert!(attacker.seen.is_empty());
        let run = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(run.0, "paused");
        assert_eq!(run.1.as_deref(), Some("sp"));
        assert_eq!(run.4, None);
        assert!(!run.5);
        assert_eq!(step_rows(&pool, "run-1").await, before_steps);
        assert!(branch_rows(&pool, "run-1").await.is_empty());
        assert_eq!(join_row(&pool, "run-1").await.unwrap(), forged);
        let again = resume(&pool, &scope, &valid, &mut attacker).await;
        assert_eq!(again.kind, ResumeKind::Invalid);
        assert_eq!(again.node_id.as_deref(), None);
        assert_eq!(again.steps_executed, 0);
        assert!(attacker.seen.is_empty());
        let run = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(run.0, "paused");
        assert_eq!(run.1.as_deref(), Some("sp"));
        assert_eq!(run.4, None);
        assert!(!run.5);
        assert_eq!(step_rows(&pool, "run-1").await, before_steps);
        assert!(branch_rows(&pool, "run-1").await.is_empty());
        assert_eq!(join_row(&pool, "run-1").await.unwrap(), forged);
    })
    .await;
}

#[tokio::test]
async fn restart_with_pre1144_receipt_lacking_instance_never_executes_grants_or_rolls_back() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let scope = seed_at_split(&pool, "run-1").await;
        let valid = authority(db_now(&pool).await + LEASE_SPAN);
        let mut first = Executor::new(vec!["b".to_owned()]);
        let waiting = resume(&pool, &scope, &valid, &mut first).await;
        assert_eq!(waiting.kind, ResumeKind::Waiting);
        assert_eq!(waiting.node_id.as_deref(), Some("b"));
        assert_eq!(waiting.steps_executed, 1);
        assert_eq!(first.nodes(), ["a", "b"]);
        let paused = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(paused.0, "paused");
        assert_eq!(paused.1.as_deref(), Some("sp"));
        assert_eq!(paused.4, None);
        assert!(!paused.5);
        let before_steps = step_rows(&pool, "run-1").await;
        assert_eq!(before_steps.len(), 1);
        let before_branches = branch_rows(&pool, "run-1").await;
        assert_eq!(before_branches.len(), 1);
        assert_eq!(before_branches[0].0, "a");
        let pending = join_row(&pool, "run-1").await.unwrap();
        assert_eq!(pending.0, "pending");
        assert_eq!(pending.1, 1);
        assert_eq!(pending.2, 2);
        assert_eq!(pending.3, None);
        assert_eq!(pending.4, 1);
        let mut state: serde_json::Value = sqlx::query_scalar(
            "SELECT state FROM workflow_graph_joins \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
             AND run_key='run-1' AND node_id='j' AND iteration=0",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        let receipt = state.pointer_mut("/receipts/0").unwrap();
        assert_eq!(receipt["branch"], json!("a"));
        assert!(receipt["key"].is_string());
        assert!(receipt.get("instance").is_some_and(|value| value.is_string()));
        receipt
            .as_object_mut()
            .unwrap()
            .remove("instance");
        receipt["key"] = json!("k1");
        state["receipts"]
            .as_array_mut()
            .unwrap()
            .push(json!({"branch": "b", "key": "k2"}));
        state["status"] = json!("joined");
        state["revision"] = json!(pending.1 + 1);
        let forged_at = db_now(&pool).await;
        let updated = sqlx::query(
            "UPDATE workflow_graph_joins SET state=$1,revision=$2,version=$3,updated_at=$4,status='joined',joined_at=$5 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
             AND run_key='run-1' AND node_id='j' AND iteration=0",
        )
        .bind(state)
        .bind(pending.1 + 1)
        .bind(pending.2 + 1)
        .bind(forged_at)
        .bind(forged_at)
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(updated.rows_affected(), 1);
        let legacy = join_row(&pool, "run-1").await.unwrap();
        assert_eq!(legacy.0, "joined");
        assert_eq!(legacy.1, pending.1 + 1);
        assert_eq!(legacy.2, pending.2 + 1);
        assert_eq!(legacy.3, Some(forged_at));
        assert_eq!(legacy.4, 2);
        let legacy_state: serde_json::Value = sqlx::query_scalar(
            "SELECT state FROM workflow_graph_joins \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
             AND run_key='run-1' AND node_id='j' AND iteration=0",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        let legacy_receipt = &legacy_state["receipts"][0];
        assert_eq!(legacy_receipt["branch"], json!("a"));
        assert_eq!(legacy_receipt["key"], json!("k1"));
        assert!(legacy_receipt.get("instance").is_none());
        let legacy_receipt_b = &legacy_state["receipts"][1];
        assert_eq!(legacy_receipt_b["branch"], json!("b"));
        assert_eq!(legacy_receipt_b["key"], json!("k2"));
        assert!(legacy_receipt_b.get("instance").is_none());
        let legacy_joins: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM workflow_graph_joins \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
             AND run_key='run-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(legacy_joins, 1);
        let join_scope = GraphJoinScope {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            run_key: "run-1".to_owned(),
            node_id: "j".to_owned(),
            iteration: 0,
        };
        let blocked = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let result = PgGraphJoinStore::new()
                .require_cutover_ready(&mut tx, &join_scope)
                .await;
            tx.rollback().await.unwrap();
            result.unwrap_err()
        };
        match blocked {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "GRAPH_JOIN_LEGACY_RECEIPTS_BLOCKED")
            }
            PgTransactionError::Persistence(error) => {
                panic!("expected legacy blocker, got persistence {error:?}")
            }
        }
        let mut restarted = Executor::new(Vec::new());
        for _ in 0..2 {
            let refused = resume(&pool, &scope, &valid, &mut restarted).await;
            assert_eq!(refused.kind, ResumeKind::Invalid);
            assert_eq!(refused.node_id.as_deref(), None);
            assert_eq!(refused.steps_executed, 0);
            assert_eq!(refused.cursor_node.as_deref(), Some("sp"));
            assert!(restarted.seen.is_empty());
            let run = run_row(&pool, "run-1").await.unwrap();
            assert_eq!(run.0, "paused");
            assert_eq!(run.1.as_deref(), Some("sp"));
            assert_eq!(run.4, None);
            assert!(!run.5);
            assert_eq!(step_rows(&pool, "run-1").await, before_steps);
            assert_eq!(branch_rows(&pool, "run-1").await, before_branches);
            assert_eq!(join_row(&pool, "run-1").await.unwrap(), legacy);
            let persisted: serde_json::Value = sqlx::query_scalar(
                "SELECT state FROM workflow_graph_joins \
                 WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
                 AND run_key='run-1' AND node_id='j' AND iteration=0",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(persisted, legacy_state);
            let joins: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM workflow_graph_joins \
                 WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
                 AND run_key='run-1'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(joins, legacy_joins);
        }
    })
    .await;
}

#[tokio::test]
async fn restart_after_lease_expiry_fences_stale_late_completion() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let scope = seed_at_split(&pool, "run-1").await;
        let seeded = run_row(&pool, "run-1").await.unwrap();
        let valid = authority(db_now(&pool).await + LEASE_SPAN);
        let mut first = Executor::new(vec!["b".to_owned()]);
        let waiting = resume(&pool, &scope, &valid, &mut first).await;
        assert_eq!(waiting.kind, ResumeKind::Waiting);
        assert_eq!(waiting.node_id.as_deref(), Some("b"));
        assert_eq!(waiting.steps_executed, 1);
        assert_eq!(first.nodes(), ["a", "b"]);
        let paused = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(paused.0, "paused");
        assert_eq!(paused.1.as_deref(), Some("sp"));
        assert_eq!(paused.4, None);
        assert!(!paused.5);
        let key_a = branch_step_key(&scope, "j", 0, "a", 1, "a");
        let key_b = branch_step_key(&scope, "j", 0, "b", 1, "b");
        let paused_branches = branch_rows(&pool, "run-1").await;
        assert_eq!(
            paused_branches,
            vec![(
                "a".to_owned(),
                1,
                key_a.clone(),
                "a".to_owned(),
                Some("j".to_owned()),
                json!("out-a")
            )]
        );
        let pending = join_row(&pool, "run-1").await.unwrap();
        assert_eq!(pending.0, "pending");
        assert_eq!(pending.4, 1);
        let until = lease_as(&pool, &scope, FOREIGN, 50).await;
        let held = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(held.0, "running");
        assert!(held.3 > paused.3);
        assert!(held.4.is_some());
        assert!(held.5);
        for _ in 0..100 {
            if db_now(&pool).await > until {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(db_now(&pool).await > until);
        let mut restarted = Executor::new(Vec::new());
        let done = resume(&pool, &scope, &valid, &mut restarted).await;
        assert_eq!(done.kind, ResumeKind::Completed);
        assert_eq!(done.steps_executed, 3);
        assert_eq!(restarted.nodes(), ["b"]);
        assert_eq!(first.nodes(), ["a", "b"]);
        let run = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(run.0, "completed");
        assert_eq!(run.1, None);
        assert!(run.3 > held.3);
        assert!(run.2 > held.2);
        assert_eq!(run.4, None);
        assert!(!run.5);
        let steps = step_rows(&pool, "run-1").await;
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[0].2, "s");
        assert_eq!(steps[0].5, json!("out-s"));
        assert_eq!(steps[1].2, "sp");
        assert_eq!(steps[1].5, json!("split:j:0"));
        assert_eq!(steps[2].2, "j");
        assert_eq!(steps[2].5, json!("joined:j:0:2"));
        assert_eq!(steps[2].6, run.3);
        let branches = branch_rows(&pool, "run-1").await;
        assert_eq!(
            branches,
            vec![
                (
                    "a".to_owned(),
                    1,
                    key_a.clone(),
                    "a".to_owned(),
                    Some("j".to_owned()),
                    json!("out-a")
                ),
                (
                    "b".to_owned(),
                    1,
                    key_b.clone(),
                    "b".to_owned(),
                    Some("j".to_owned()),
                    json!("out-b")
                ),
            ]
        );
        let joined = join_row(&pool, "run-1").await.unwrap();
        assert_eq!(joined.0, "joined");
        assert_eq!(joined.1, 2);
        assert_eq!(joined.2, 3);
        assert!(joined.3.is_some());
        assert_eq!(joined.4, 2);
        let stale_revision = u64::try_from(seeded.2).unwrap();
        let now = db_now(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let stale_foreign = PgGraphRunStore::new()
            .complete_step(
                &mut *tx,
                RunCompleteStepArgs {
                    scope: &scope,
                    owner_token: FOREIGN,
                    expected_revision: stale_revision,
                    node_id: "j",
                    step_key: &step_key(&scope, "j", 2),
                    output: "joined:j:0:2",
                    next_node: Some("e"),
                    now,
                },
            )
            .await;
        assert!(stale_foreign.is_err());
        tx.commit().await.unwrap();
        drop(connection);
        let now = db_now(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let stale_owner = PgGraphRunStore::new()
            .complete_step(
                &mut *tx,
                RunCompleteStepArgs {
                    scope: &scope,
                    owner_token: OWNER,
                    expected_revision: stale_revision,
                    node_id: "b",
                    step_key: &key_b,
                    output: "out-b",
                    next_node: Some("j"),
                    now,
                },
            )
            .await;
        assert!(stale_owner.is_err());
        tx.commit().await.unwrap();
        drop(connection);
        assert_eq!(run_row(&pool, "run-1").await.unwrap(), run);
        assert_eq!(step_rows(&pool, "run-1").await, steps);
        assert_eq!(branch_rows(&pool, "run-1").await, branches);
        assert_eq!(join_row(&pool, "run-1").await.unwrap(), joined);
        assert_eq!(restarted.nodes(), ["b"]);
    })
    .await;
}

#[tokio::test]
async fn conflicting_checkpoint_revision_never_reissues_completed_action() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let scope = seed_at_split(&pool, "run-1").await;
        let seeded_steps = step_rows(&pool, "run-1").await;
        assert_eq!(seeded_steps.len(), 1);
        assert_eq!(seeded_steps[0].2, "s");
        assert_eq!(seeded_steps[0].3.as_deref(), Some("sp"));
        assert_eq!(seeded_steps[0].5, json!("out-s"));
        let now = db_now(&pool).await;
        let leased = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let run = PgGraphRunStore::new()
                .acquire_lease(&mut *tx, &scope, OWNER, now, now + LEASE_SPAN)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        let current = leased.checkpoint.revision();
        assert!(current > 0);
        let held = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(held.0, "running");
        assert_eq!(held.2, i64::try_from(current).unwrap());
        for expected_revision in [current - 1, current + 1] {
            let now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let replay = PgGraphRunStore::new()
                .complete_step(
                    &mut *tx,
                    RunCompleteStepArgs {
                        scope: &scope,
                        owner_token: OWNER,
                        expected_revision,
                        node_id: "s",
                        step_key: "k-s",
                        output: "out-s",
                        next_node: Some("sp"),
                        now,
                    },
                )
                .await;
            assert!(replay.is_err());
            tx.commit().await.unwrap();
            assert_eq!(run_row(&pool, "run-1").await.unwrap(), held);
            assert_eq!(step_rows(&pool, "run-1").await, seeded_steps);
        }
        let now = db_now(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        PgGraphRunStore::new()
            .complete_step(
                &mut *tx,
                RunCompleteStepArgs {
                    scope: &scope,
                    owner_token: OWNER,
                    expected_revision: current,
                    node_id: "s",
                    step_key: "k-s",
                    output: "out-s",
                    next_node: Some("sp"),
                    now,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(run_row(&pool, "run-1").await.unwrap(), held);
        assert_eq!(step_rows(&pool, "run-1").await, seeded_steps);
    })
    .await;
}

#[tokio::test]
async fn stale_checkpoint_from_other_company_or_graph_cannot_replace_active_cursor() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let scope = seed_at_split(&pool, "run-1").await;
        let now = db_now(&pool).await;
        let stale_revision = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let run = PgGraphRunStore::new()
                .acquire_lease(&mut *tx, &scope, OWNER, now, now + LEASE_SPAN)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run.checkpoint.revision()
        };
        let now = db_now(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        PgGraphRunStore::new()
            .release_lease(&mut *tx, &scope, OWNER, now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        drop(connection);
        lease_as(&pool, &scope, OWNER, LEASE_SPAN).await;
        let home_before = run_row_in(&pool, &scope).await.unwrap();
        let home_steps_before = step_rows_in(&pool, &scope).await;
        assert_eq!(home_before.0, "running");
        assert_eq!(home_before.1.as_deref(), Some("sp"));
        let mut foreign_company_scope = scope.clone();
        foreign_company_scope.company = CompanyId::new("company-2").unwrap();
        let mut foreign_graph_scope = scope.clone();
        foreign_graph_scope.workflow = "settle".to_owned();
        let mut foreign_product_scope = scope.clone();
        foreign_product_scope.product = "payroll".to_owned();
        let targets = [
            foreign_company_scope,
            foreign_graph_scope,
            foreign_product_scope,
        ];
        for target in &targets {
            seed_at_split_scoped(&pool, target).await;
        }
        let mut befores = Vec::new();
        for target in &targets {
            lease_as(&pool, target, OWNER, LEASE_SPAN).await;
            release_as(&pool, target, OWNER).await;
            lease_as(&pool, target, OWNER, LEASE_SPAN).await;
            let before = run_row_in(&pool, target).await.unwrap();
            assert_eq!(before.0, "running");
            assert_eq!(before.1.as_deref(), Some("sp"));
            assert!(before.5);
            assert_ne!(stale_revision, u64::try_from(before.2).unwrap());
            befores.push((before, step_rows_in(&pool, target).await));
        }
        for (target, (before_run, before_steps)) in targets.iter().zip(&befores) {
            let now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let forged = PgGraphRunStore::new()
                .complete_step(
                    &mut *tx,
                    RunCompleteStepArgs {
                        scope: target,
                        owner_token: OWNER,
                        expected_revision: stale_revision,
                        node_id: "sp",
                        step_key: "k-sp-stale-foreign",
                        output: "split:j:0",
                        next_node: Some("a"),
                        now,
                    },
                )
                .await;
            match forged {
                Err(PgTransactionError::Business(error)) => {
                    assert_eq!(error.code, "GRAPH_RUN_REVISION_CONFLICT");
                }
                Err(PgTransactionError::Persistence(error)) => {
                    panic!("expected revision conflict, got persistence {error:?}")
                }
                Ok(_) => panic!("expected revision conflict, got success"),
            }
            tx.commit().await.unwrap();
            assert_eq!(run_row_in(&pool, target).await.unwrap(), *before_run);
            assert_eq!(step_rows_in(&pool, target).await, *before_steps);
            assert_eq!(
                run_row_in(&pool, &scope).await.unwrap(),
                home_before
            );
            assert_eq!(step_rows_in(&pool, &scope).await, home_steps_before);
        }
        let now = db_now(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        PgGraphRunStore::new()
            .release_lease(&mut *tx, &scope, OWNER, now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        drop(connection);
        let valid = authority(db_now(&pool).await + LEASE_SPAN);
        let mut executor = Executor::new(Vec::new());
        let done = resume(&pool, &scope, &valid, &mut executor).await;
        assert_eq!(done.kind, ResumeKind::Completed);
        assert_eq!(executor.nodes(), ["a", "b"]);
        assert_eq!(run_row_in(&pool, &scope).await.unwrap().0, "completed");
        for (target, (before_run, before_steps)) in targets.iter().zip(&befores) {
            assert_eq!(run_row_in(&pool, target).await.unwrap(), *before_run);
            assert_eq!(step_rows_in(&pool, target).await, *before_steps);
        }
    })
    .await;
}

#[tokio::test]
async fn pg_subflow_durable_resume_after_process_loss_never_replays_committed_effect() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, root_digest, child_digest) = seed_at_subflow(&pool, "run-1").await;
        let seeded = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(seeded.1.as_deref(), Some("sf"));
        let valid = authority(db_now(&pool).await + LEASE_SPAN);
        let invoke_key = subflow_step_key(&scope, "sf", 1);
        let complete_key = subflow_complete_key(&scope, "sf", 1);
        let mut first_exec = Executor::new(Vec::new());
        let mut first_sub = pg_subflow(&pool, &valid, &root_digest, &child_digest);
        let catalogue = catalogue();
        let waiting = resume_run_pg_subflow(
            pool.raw(),
            &PgGraphRunStore::new(),
            &PgGraphRevisionStore::new(),
            &catalogue,
            &scope,
            &config(),
            &mut first_exec,
            &mut first_sub,
        )
        .await
        .unwrap();
        assert_eq!(waiting.kind, ResumeKind::Waiting);
        assert_eq!(waiting.node_id.as_deref(), Some("sf"));
        assert_eq!(waiting.steps_executed, 0);
        assert!(first_exec.seen.is_empty());
        let fence_a = waiting.lease_fence.unwrap();
        let rows_a = subflow_rows(&pool, "run-1").await;
        assert_eq!(rows_a.len(), 1);
        assert_eq!(rows_a[0].0, 1);
        assert_eq!(rows_a[0].1, invoke_key);
        assert_eq!(rows_a[0].2, "subflow-1");
        assert_eq!(rows_a[0].3, None);
        assert_eq!(rows_a[0].4, "completed");
        assert_eq!(rows_a[0].6, fence_a);
        assert_eq!(rows_a[0].5["kind"], json!("graphSubflowInvoke"));
        assert_eq!(rows_a[0].5["leaseFence"], json!(fence_a));
        assert_eq!(rows_a[0].5["stack"]["revision"], json!(1));
        assert_eq!(rows_a[0].5["stack"]["lastKey"], json!(invoke_key));
        assert_eq!(rows_a[0].5["stack"]["frames"].as_array().unwrap().len(), 2);
        assert_eq!(
            rows_a[0].5["stack"]["frames"][0]["workflowId"],
            json!("approve")
        );
        assert_eq!(
            rows_a[0].5["stack"]["frames"][0]["digest"],
            json!(root_digest)
        );
        assert_eq!(
            rows_a[0].5["stack"]["frames"][1]["workflowId"],
            json!("child")
        );
        assert_eq!(
            rows_a[0].5["stack"]["frames"][1]["digest"],
            json!(child_digest)
        );
        assert_eq!(step_rows(&pool, "run-1").await.len(), 1);
        let paused = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(paused.0, "paused");
        assert_eq!(paused.1.as_deref(), Some("sf"));
        assert_eq!(paused.4, None);
        assert!(!paused.5);
        drop(first_sub);
        drop(first_exec);
        let mut second_exec = Executor::new(Vec::new());
        let mut second_sub = pg_subflow(&pool, &valid, &root_digest, &child_digest);
        let uncertain = resume_run_pg_subflow(
            pool.raw(),
            &PgGraphRunStore::new(),
            &PgGraphRevisionStore::new(),
            &catalogue,
            &scope,
            &config(),
            &mut second_exec,
            &mut second_sub,
        )
        .await
        .unwrap();
        assert_eq!(uncertain.kind, ResumeKind::Waiting);
        assert_eq!(uncertain.node_id.as_deref(), Some("sf"));
        assert_eq!(uncertain.steps_executed, 0);
        let fence_b = uncertain.lease_fence.unwrap();
        assert!(fence_b > fence_a);
        assert!(second_exec.seen.is_empty());
        assert_eq!(subflow_rows(&pool, "run-1").await, rows_a);
        assert_eq!(step_rows(&pool, "run-1").await.len(), 1);
        let paused = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(paused.0, "paused");
        assert_eq!(paused.1.as_deref(), Some("sf"));
        assert_eq!(paused.4, None);
        assert!(!paused.5);
        drop(second_sub);
        drop(second_exec);
        lease_as(&pool, &scope, OWNER, LEASE_SPAN).await;
        let (fence_c, revision) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let loaded = PgGraphRunStore::new()
                .load(&mut *tx, &scope)
                .await
                .unwrap()
                .unwrap();
            let loaded_run = (loaded.lease_fence, loaded.checkpoint.revision());
            tx.rollback().await.unwrap();
            loaded_run
        };
        assert!(fence_c > fence_b);
        assert_eq!(run_row(&pool, "run-1").await.unwrap().3, fence_c);
        let step_c = SubflowStep {
            scope: scope.clone(),
            node_id: "sf".to_owned(),
            step_key: invoke_key.clone(),
            revision,
            prior_outputs: vec![("s".to_owned(), "out-s".to_owned())],
            workflow_id: "child".to_owned(),
            version: 1,
            digest: child_digest.clone(),
            lease_fence: fence_c,
            pinned_version: 1,
            completed_steps: 1,
        };
        let held_c = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(held_c.3, fence_c);
        let mut stale_a = step_c.clone();
        stale_a.lease_fence = fence_a;
        let mut stale_b = step_c.clone();
        stale_b.lease_fence = fence_b;
        let mut stale_sub = pg_subflow(&pool, &valid, &root_digest, &child_digest);
        assert!(
            stale_sub
                .complete(
                    &stale_a,
                    BTreeMap::from([("result".to_owned(), json!("ok"))])
                )
                .await
                .is_err()
        );
        assert!(
            stale_sub
                .complete(
                    &stale_b,
                    BTreeMap::from([("result".to_owned(), json!("ok"))])
                )
                .await
                .is_err()
        );
        drop(stale_sub);
        assert_eq!(run_row(&pool, "run-1").await.unwrap(), held_c);
        assert_eq!(subflow_rows(&pool, "run-1").await, rows_a);
        assert_eq!(step_rows(&pool, "run-1").await.len(), 1);
        let mut third_sub = pg_subflow(&pool, &valid, &root_digest, &child_digest);
        let completed = third_sub
            .complete(
                &step_c,
                BTreeMap::from([("result".to_owned(), json!("ok"))]),
            )
            .await
            .unwrap();
        assert_eq!(completed.transition, GraphSubflowTransition::Applied);
        assert_eq!(completed.stack.depth(), 1);
        assert_eq!(completed.stack.revision(), 2);
        assert_eq!(
            completed.outputs,
            BTreeMap::from([("result".to_owned(), json!("ok"))])
        );
        assert_eq!(step_rows(&pool, "run-1").await.len(), 1);
        let rows_c = subflow_rows(&pool, "run-1").await;
        assert_eq!(rows_c.len(), 2);
        assert_eq!(rows_c[0], rows_a[0]);
        assert_eq!(rows_c[1].0, 2);
        assert_eq!(rows_c[1].1, complete_key);
        assert_eq!(rows_c[1].2, "subflow-2");
        assert_eq!(rows_c[1].3, None);
        assert_eq!(rows_c[1].4, "completed");
        assert_eq!(rows_c[1].6, fence_c);
        assert_eq!(rows_c[1].5["kind"], json!("graphSubflowComplete"));
        assert_eq!(rows_c[1].5["leaseFence"], json!(fence_c));
        assert_eq!(rows_c[1].5["stack"]["revision"], json!(2));
        assert_eq!(rows_c[1].5["stack"]["lastKey"], json!(complete_key));
        assert_eq!(rows_c[1].5["stack"]["frames"].as_array().unwrap().len(), 1);
        drop(third_sub);
        let now = db_now(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        PgGraphRunStore::new()
            .release_lease(&mut *tx, &scope, OWNER, now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        drop(connection);
        lease_as(&pool, &scope, OWNER, LEASE_SPAN).await;
        let (fence_d, revision_d) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let loaded = PgGraphRunStore::new()
                .load(&mut *tx, &scope)
                .await
                .unwrap()
                .unwrap();
            let loaded_run = (loaded.lease_fence, loaded.checkpoint.revision());
            tx.rollback().await.unwrap();
            loaded_run
        };
        assert!(fence_d > fence_c);
        assert_eq!(run_row(&pool, "run-1").await.unwrap().3, fence_d);
        assert_ne!(revision_d, revision);
        let mut step_d = step_c.clone();
        step_d.lease_fence = fence_d;
        step_d.revision = revision_d;
        let held_d = run_row(&pool, "run-1").await.unwrap();
        let mut fourth_sub = pg_subflow(&pool, &valid, &root_digest, &child_digest);
        let replayed_d = fourth_sub
            .complete(
                &step_d,
                BTreeMap::from([("result".to_owned(), json!("ok"))]),
            )
            .await
            .unwrap();
        assert_eq!(replayed_d.transition, GraphSubflowTransition::Replayed);
        assert_eq!(replayed_d.stack.depth(), 1);
        assert_eq!(replayed_d.stack.revision(), 2);
        assert_eq!(
            replayed_d.outputs,
            BTreeMap::from([("result".to_owned(), json!("ok"))])
        );
        assert!(
            fourth_sub
                .complete(
                    &step_c,
                    BTreeMap::from([("result".to_owned(), json!("ok"))])
                )
                .await
                .is_err()
        );
        assert_eq!(run_row(&pool, "run-1").await.unwrap(), held_d);
        assert_eq!(subflow_rows(&pool, "run-1").await, rows_c);
        assert_eq!(step_rows(&pool, "run-1").await.len(), 1);
        drop(fourth_sub);
        let encoded = completed.stack.encode().unwrap();
        let now = db_now(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        PgGraphRunStore::new()
            .complete_step(
                &mut *tx,
                RunCompleteStepArgs {
                    scope: &scope,
                    owner_token: OWNER,
                    expected_revision: revision_d,
                    node_id: "sf",
                    step_key: &complete_key,
                    output: &encoded,
                    next_node: Some("e"),
                    now,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        drop(connection);
        let steps = step_rows(&pool, "run-1").await;
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[1].2, "sf");
        assert_eq!(steps[1].3.as_deref(), Some("e"));
        assert_eq!(steps[1].4, "completed");
        assert_eq!(steps[1].5, json!(encoded));
        let now = db_now(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        PgGraphRunStore::new()
            .release_lease(&mut *tx, &scope, OWNER, now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        drop(connection);
        let mut fin_exec = Executor::new(Vec::new());
        let done = resume(&pool, &scope, &valid, &mut fin_exec).await;
        assert_eq!(done.kind, ResumeKind::Completed);
        assert_eq!(done.steps_executed, 0);
        assert!(fin_exec.seen.is_empty());
        assert_eq!(run_row(&pool, "run-1").await.unwrap().0, "completed");
        assert_eq!(subflow_rows(&pool, "run-1").await, rows_c);
        let mut again_exec = Executor::new(Vec::new());
        let replay = resume(&pool, &scope, &valid, &mut again_exec).await;
        assert_eq!(replay.kind, ResumeKind::Terminal);
        assert_eq!(replay.steps_executed, 0);
        assert!(again_exec.seen.is_empty());
        assert_eq!(subflow_rows(&pool, "run-1").await, rows_c);
        assert_eq!(step_rows(&pool, "run-1").await, steps);
    })
    .await;
}

async fn race_activate(pool: PgPool, target: i64) -> Result<GraphActivePointer, String> {
    let company = CompanyId::new("company-1").unwrap();
    let store = PgGraphRevisionStore::new();
    let mut connection = pool.acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    match store
        .activate(
            &mut *tx,
            ActivateArgs {
                company: &company,
                product: "finance",
                workflow: "approve",
                target_version: target,
                expected_pointer: 1,
                now: 200,
            },
        )
        .await
    {
        Ok(pointer) => {
            tx.commit().await.unwrap();
            Ok(pointer)
        }
        Err(error) => {
            let code = match error {
                PgTransactionError::Business(error) => error.code.to_owned(),
                PgTransactionError::Persistence(_) => "PERSISTENCE".to_owned(),
            };
            let probe = GraphRevision {
                company: company.clone(),
                product: "finance".to_owned(),
                workflow: "approve".to_owned(),
                version: 4,
                document: GraphDocument::parse(DOC).unwrap(),
                created_by: UserId::new("user-1").unwrap(),
                created_at: 100,
            };
            assert_eq!(
                store.insert_revision(&mut *tx, &probe).await.unwrap(),
                GraphRevisionInsert::Inserted
            );
            tx.rollback().await.unwrap();
            Err(code)
        }
    }
}

#[tokio::test]
async fn concurrent_graph_activation_cas_has_exactly_one_winner() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let company = CompanyId::new("company-1").unwrap();
        let store = PgGraphRevisionStore::new();
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            for (version, document) in [(1, DOC), (2, DOC2), (3, DOC)] {
                let revision = GraphRevision {
                    company: company.clone(),
                    product: "finance".to_owned(),
                    workflow: "approve".to_owned(),
                    version,
                    document: GraphDocument::parse(document).unwrap(),
                    created_by: UserId::new("user-1").unwrap(),
                    created_at: 100,
                };
                assert_eq!(
                    store.insert_revision(&mut *tx, &revision).await.unwrap(),
                    GraphRevisionInsert::Inserted
                );
            }
            let pointer = store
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
            assert_eq!(pointer.version, 1);
            assert_eq!(pointer.pointer_version, 1);
            assert_eq!(pointer.created_at, 100);
            assert_eq!(pointer.updated_at, 100);
            tx.commit().await.unwrap();
        }
        let first = tokio::spawn(race_activate(pool.raw().clone(), 2));
        let second = tokio::spawn(race_activate(pool.raw().clone(), 3));
        let results = vec![first.await.unwrap(), second.await.unwrap()];
        let mut winners = Vec::new();
        let mut codes = Vec::new();
        for result in results {
            match result {
                Ok(pointer) => winners.push(pointer),
                Err(code) => codes.push(code),
            }
        }
        assert_eq!(winners.len(), 1);
        assert_eq!(codes, vec!["GRAPH_ACTIVE_STALE".to_owned()]);
        let winner = winners.remove(0);
        assert!(winner.version == 2 || winner.version == 3);
        assert_eq!(winner.pointer_version, 2);
        assert_eq!(winner.created_at, 100);
        assert_eq!(winner.updated_at, 200);
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        assert_eq!(
            store
                .active(&mut *tx, &company, "finance", "approve")
                .await
                .unwrap(),
            Some(winner)
        );
        assert_eq!(
            store
                .revision(&mut *tx, &company, "finance", "approve", 4)
                .await
                .unwrap(),
            None
        );
        tx.rollback().await.unwrap();
    })
    .await;
}
