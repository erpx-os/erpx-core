#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_platform_composition::graph_resume::{
    EXECUTE_PERMISSION, ExecutionAuthority, NodeExecutor, NodeStep, PgSubflowExecutor,
    ResumeConfig, ResumeKind, StepEffect, StepFuture, SubflowStep, branch_key, branch_step_key,
    resume_run, resume_run_pg_subflow, step_key, subflow_complete_key, subflow_step_key,
};
use erpx_platform_composition::graph_subflow::PgGraphSubflowCommands;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, load_migrations,
    migrate_database,
};
use erpx_platform_shared_server::public::{CompanyId, UserId};
use erpx_workflow_server::public::graph::GraphDocument;
use erpx_workflow_server::public::graph_revision::{
    GraphActivePointer, GraphRevision, GraphRevisionInsert, PgGraphRevisionStore,
};
use erpx_workflow_server::public::graph_run::{GraphRunScope, PgGraphRunStore};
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
type JoinRow = (
    String,
    i64,
    i64,
    Option<i64>,
    i64,
);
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
            self.seen.push((step.node_id.clone(), step.step_key.clone()));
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
        .activate(&mut *tx, &company, "finance", "approve", 1, 0, 100)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .start(&mut *tx, &scope, "s", now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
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
            &scope,
            OWNER,
            leased.checkpoint.revision(),
            "s",
            "k-s",
            "out-s",
            Some("sp"),
            now,
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .release_lease(&mut *tx, &scope, OWNER, now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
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
        .activate(&mut *tx, &company, "finance", "approve", 1, 0, 100)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .start(&mut *tx, &scope, "s", now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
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
            &scope,
            OWNER,
            leased.checkpoint.revision(),
            "s",
            "k-s",
            "out-s",
            Some("sp"),
            now,
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .release_lease(&mut *tx, &scope, OWNER, now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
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
    resume_run(
        pool.raw(),
        &PgGraphRunStore::new(),
        &PgGraphRevisionStore::new(),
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
    resume_run(
        pool.raw(),
        &PgGraphRunStore::new(),
        &PgGraphRevisionStore::new(),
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
        .activate(&mut *tx, &company, "finance", "approve", 1, 0, 100)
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
    tx.commit().await.unwrap();
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .start(&mut *tx, &scope, "s", now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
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
            &scope,
            OWNER,
            leased.checkpoint.revision(),
            "s",
            "k-s",
            "out-s",
            Some("sf"),
            now,
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .release_lease(&mut *tx, &scope, OWNER, now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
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
        assert_eq!(paused.2, seeded.2 + 1);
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
        assert!(first
            .seen[1]
            .prior_outputs
            .contains(&("a".to_owned(), "out-a".to_owned())));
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
        assert_eq!(paused.2, seeded.2 + 1);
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
        assert!(restarted.seen[0]
            .prior_outputs
            .contains(&("a".to_owned(), "out-a".to_owned())));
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
        let keys = [
            branch_key(&scope, "j", 0, "a"),
            branch_key(&scope, "j", 0, "b"),
        ];
        let branches = ["a", "b"];
        for count in 1..=2usize {
            let now = db_now(&pool).await;
            let joined = count == 2;
            let status = if joined { "joined" } else { "pending" };
            let receipts: Vec<serde_json::Value> = branches[..count]
                .iter()
                .zip(&keys)
                .map(|(branch, key)| json!({"branch": branch, "key": key}))
                .collect();
            let state = json!({
                "version": 1,
                "scope": {"tenantId": "company-1", "runId": "run-1", "nodeId": "j", "iteration": 0},
                "expected": ["a", "b"],
                "receipts": receipts,
                "revision": count,
                "status": status
            });
            let updated = sqlx::query(
                "UPDATE workflow_graph_joins SET state=$1,status=$2,revision=$3,version=$4,updated_at=$5,joined_at=$6 \
                 WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1' \
                 AND node_id='j' AND iteration=0",
            )
            .bind(state)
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
        assert_eq!(report.node_id.as_deref(), Some("a"));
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
        assert_eq!(again.node_id.as_deref(), Some("a"));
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
                &scope,
                FOREIGN,
                stale_revision,
                "j",
                &step_key(&scope, "j", 2),
                "joined:j:0:2",
                Some("e"),
                now,
            )
            .await;
        let _ = tx.rollback().await;
        assert!(stale_foreign.is_err());
        let now = db_now(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let stale_owner = PgGraphRunStore::new()
            .complete_step(
                &mut *tx,
                &scope,
                OWNER,
                stale_revision,
                "b",
                &key_b,
                "out-b",
                Some("j"),
                now,
            )
            .await;
        let _ = tx.rollback().await;
        assert!(stale_owner.is_err());
        assert_eq!(run_row(&pool, "run-1").await.unwrap(), run);
        assert_eq!(step_rows(&pool, "run-1").await, steps);
        assert_eq!(branch_rows(&pool, "run-1").await, branches);
        assert_eq!(join_row(&pool, "run-1").await.unwrap(), joined);
        assert_eq!(restarted.nodes(), ["b"]);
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
        let waiting = resume_run_pg_subflow(
            pool.raw(),
            &PgGraphRunStore::new(),
            &PgGraphRevisionStore::new(),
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
        assert_eq!(rows_a[0].5["stack"]["frames"][0]["workflowId"], json!("approve"));
        assert_eq!(rows_a[0].5["stack"]["frames"][0]["digest"], json!(root_digest));
        assert_eq!(rows_a[0].5["stack"]["frames"][1]["workflowId"], json!("child"));
        assert_eq!(rows_a[0].5["stack"]["frames"][1]["digest"], json!(child_digest));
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
            &scope,
            &config(),
            &mut second_exec,
            &mut second_sub,
        )
        .await
        .unwrap();
        assert_eq!(uncertain.kind, ResumeKind::Uncertain);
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
                .complete(&stale_a, BTreeMap::from([("result".to_owned(), json!("ok"))]))
                .await
                .is_err()
        );
        assert!(
            stale_sub
                .complete(&stale_b, BTreeMap::from([("result".to_owned(), json!("ok"))]))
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
        let mut fourth_sub = pg_subflow(&pool, &valid, &root_digest, &child_digest);
        assert!(
            fourth_sub
                .complete(&step_d, BTreeMap::from([("result".to_owned(), json!("ok"))]))
                .await
                .is_err()
        );
        assert!(
            fourth_sub
                .complete(&step_c, BTreeMap::from([("result".to_owned(), json!("ok"))]))
                .await
                .is_err()
        );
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
                &scope,
                OWNER,
                revision_d,
                "sf",
                &complete_key,
                &encoded,
                Some("e"),
                now,
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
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

async fn race_activate(
    pool: PgPool,
    target: i64,
) -> Result<GraphActivePointer, String> {
    let company = CompanyId::new("company-1").unwrap();
    let store = PgGraphRevisionStore::new();
    let mut connection = pool.acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    match store
        .activate(&mut *tx, &company, "finance", "approve", target, 1, 200)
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
                .activate(&mut *tx, &company, "finance", "approve", 1, 0, 100)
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
