#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, UserId};
use erpx_workflow_server::public::graph::GraphDocument;

use erpx_workflow_server::public::graph_revision::ActivateArgs;
use erpx_workflow_server::public::graph_revision::{
    GraphRevision, GraphRevisionInsert, PgGraphRevisionStore,
};
use erpx_workflow_server::public::graph_run::{GraphRunScope, PgGraphRunStore};
use erpx_workflow_server::public::graph_subflow::SubflowCompleteArgs;
use erpx_workflow_server::public::graph_subflow::{
    GraphSubflowScope, GraphSubflowTransition, InputBinding, OutputBinding, PgGraphSubflowStore,
    Port, Privilege, SubflowContract, SubflowInvocation, SubflowOperation, SubflowStack, ValueKind,
};
use serde_json::json;
use sqlx::Connection;
use std::collections::BTreeMap;
use std::path::Path;

type Error = PgTransactionError<BusinessError>;

const OWNER: &str = "owner-1-token-0001";
const OTHER: &str = "owner-2-token-0002";
const DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"e\",\"kind\":\"next\"}]}";
const PINNED_CHILD_DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\",\"config\":{\"zz\":1,\"b\":2,\"nested\":{\"token\":\"x\",\"a\":true,\"zzTop\":3}}},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"e\",\"kind\":\"next\"}]}";
const PINNED_CHILD_CHANGED_DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\",\"config\":{\"zz\":1,\"b\":99,\"nested\":{\"token\":\"x\",\"a\":true,\"zzTop\":3}}},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"e\",\"kind\":\"next\"}]}";

fn business(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(error) => panic!("expected business error, got {error:?}"),
    }
}

fn port(name: &str, kind: ValueKind, required: bool) -> Port {
    Port::new(name, kind, required).unwrap()
}

fn subflow_scope(company_id: &str, run_key: &str) -> GraphSubflowScope {
    GraphSubflowScope {
        company: CompanyId::new(company_id).unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    }
}

fn run_scope(run_key: &str) -> GraphRunScope {
    GraphRunScope {
        company: CompanyId::new("company-1").unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    }
}

fn root_contract(digest: &str, privilege: Privilege) -> SubflowContract {
    SubflowContract::new(
        "approve",
        1,
        digest,
        "company-1",
        privilege,
        vec![port("title", ValueKind::Text, true)],
        vec![port("result", ValueKind::Text, true)],
    )
    .unwrap()
}

fn child_contract(version: u32, digest: &str) -> SubflowContract {
    SubflowContract::new(
        "child",
        version,
        digest,
        "company-1",
        Privilege::Operator,
        vec![
            port("title", ValueKind::Text, true),
            port("count", ValueKind::Integer, true),
        ],
        vec![
            port("result", ValueKind::Text, true),
            port("done", ValueKind::Boolean, true),
        ],
    )
    .unwrap()
}

fn child_invocation(version: u32, privilege: Privilege, digest: &str) -> SubflowInvocation {
    SubflowInvocation {
        workflow_id: "child".to_owned(),
        version,
        digest: digest.to_owned(),
        tenant_id: "company-1".to_owned(),
        privilege,
        caller_node: "s".to_owned(),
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

fn pinned_contract(digest: &str) -> SubflowContract {
    SubflowContract::new(
        "pinned-child",
        1,
        digest,
        "company-1",
        Privilege::Operator,
        vec![
            port("title", ValueKind::Text, true),
            port("count", ValueKind::Integer, true),
        ],
        vec![
            port("result", ValueKind::Text, true),
            port("done", ValueKind::Boolean, true),
        ],
    )
    .unwrap()
}

fn pinned_invocation(digest: &str) -> SubflowInvocation {
    SubflowInvocation {
        workflow_id: "pinned-child".to_owned(),
        version: 1,
        digest: digest.to_owned(),
        tenant_id: "company-1".to_owned(),
        privilege: Privilege::Operator,
        caller_node: "s".to_owned(),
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

fn simple_contract(workflow_id: &str, digest: &str) -> SubflowContract {
    SubflowContract::new(
        workflow_id,
        1,
        digest,
        "company-1",
        Privilege::Operator,
        vec![port("title", ValueKind::Text, true)],
        vec![port("result", ValueKind::Text, true)],
    )
    .unwrap()
}

fn simple_invocation(workflow_id: &str, digest: &str) -> SubflowInvocation {
    SubflowInvocation {
        workflow_id: workflow_id.to_owned(),
        version: 1,
        digest: digest.to_owned(),
        tenant_id: "company-1".to_owned(),
        privilege: Privilege::Operator,
        caller_node: "s".to_owned(),
        input_bindings: vec![InputBinding {
            from: "title".to_owned(),
            to: "title".to_owned(),
        }],
        output_bindings: vec![OutputBinding {
            from: "result".to_owned(),
            to: "outcome".to_owned(),
        }],
    }
}

fn root_stack(digest: &str) -> SubflowStack {
    SubflowStack::new("company-1", "approve", 1, digest, Privilege::Administrator).unwrap()
}

fn values() -> BTreeMap<String, serde_json::Value> {
    BTreeMap::from([
        ("title".to_owned(), json!("hello")),
        ("count".to_owned(), json!(2)),
    ])
}

fn outputs() -> BTreeMap<String, serde_json::Value> {
    BTreeMap::from([
        ("result".to_owned(), json!("ok")),
        ("done".to_owned(), json!(true)),
    ])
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

async fn prepare(pool: &DatabasePool, run_key: &str) -> GraphSubflowScope {
    let company = CompanyId::new("company-1").unwrap();
    let mut children = vec![("child".to_owned(), 3_i64)];
    for index in 1..=16_u32 {
        children.push((format!("child-{index:02}"), 1));
    }
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let revisions = PgGraphRevisionStore::new();
        let root = GraphRevision {
            company: company.clone(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            version: 1,
            document: GraphDocument::parse(DOC).unwrap(),
            created_by: UserId::new("user-1").unwrap(),
            created_at: 100,
        };
        assert_eq!(
            revisions.insert_revision(&mut tx, &root).await.unwrap(),
            GraphRevisionInsert::Inserted
        );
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
        for (workflow, version) in children {
            let revision = GraphRevision {
                company: company.clone(),
                product: "finance".to_owned(),
                workflow,
                version,
                document: GraphDocument::parse(DOC).unwrap(),
                created_by: UserId::new("user-1").unwrap(),
                created_at: 100,
            };
            assert_eq!(
                revisions.insert_revision(&mut tx, &revision).await.unwrap(),
                GraphRevisionInsert::Inserted
            );
        }
        tx.commit().await.unwrap();
    }
    let now = db_now(pool).await;
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        PgGraphRunStore::new()
            .start(&mut tx, &run_scope(run_key), "s", now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let now = db_now(pool).await;
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        PgGraphRunStore::new()
            .acquire_lease(&mut tx, &run_scope(run_key), OWNER, now, now + 600_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    subflow_scope("company-1", run_key)
}

async fn pin_digest(pool: &DatabasePool, workflow: &str, version: i64) -> String {
    let stored: String = sqlx::query_scalar(
        "SELECT graph_doc::text FROM workflow_graph_revisions \
         WHERE company_id='company-1' AND product='finance' AND workflow=$1 AND version=$2",
    )
    .bind(workflow)
    .bind(version)
    .fetch_one(pool.raw())
    .await
    .unwrap();
    let digest = PgGraphSubflowStore::pin_digest(&stored).unwrap();
    assert_ne!(stored, DOC);
    assert_eq!(digest, PgGraphSubflowStore::pin_digest(DOC).unwrap());
    digest
}

#[allow(clippy::too_many_arguments)]
async fn invoke_attempt(
    pool: &DatabasePool,
    scope: &GraphSubflowScope,
    owner: &str,
    root: &SubflowContract,
    encoded_stack: &str,
    key: &str,
    contract: &SubflowContract,
    invocation: &SubflowInvocation,
    values: &BTreeMap<String, serde_json::Value>,
) -> Result<(SubflowStack, GraphSubflowTransition), Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let result = PgGraphSubflowStore::new()
        .invoke(
            &mut tx,
            scope,
            owner,
            root,
            encoded_stack,
            key,
            contract,
            invocation,
            values,
        )
        .await;
    match result {
        Ok(restored) => {
            tx.commit().await.unwrap();
            Ok(restored)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn complete_attempt(
    pool: &DatabasePool,
    scope: &GraphSubflowScope,
    owner: &str,
    root: &SubflowContract,
    encoded_stack: &str,
    key: &str,
    contract: &SubflowContract,
    outputs: &BTreeMap<String, serde_json::Value>,
) -> Result<
    (
        SubflowStack,
        BTreeMap<String, serde_json::Value>,
        GraphSubflowTransition,
    ),
    Error,
> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let result = PgGraphSubflowStore::new()
        .complete(
            &mut tx,
            SubflowCompleteArgs {
                scope,
                owner_token: owner,
                root_contract: root,
                encoded_stack,
                key,
                contract,
                outputs,
            },
        )
        .await;
    match result {
        Ok(restored) => {
            tx.commit().await.unwrap();
            Ok(restored)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn invoke_persisted_attempt(
    pool: &DatabasePool,
    scope: &GraphSubflowScope,
    owner: &str,
    root: &SubflowContract,
    encoded_stack: &str,
    key: &str,
    contract: &SubflowContract,
    invocation: &SubflowInvocation,
    values: &BTreeMap<String, serde_json::Value>,
) -> Result<(SubflowStack, GraphSubflowTransition), Error> {
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let result = PgGraphSubflowStore::new()
        .invoke_persisted(
            &mut tx,
            scope,
            owner,
            root,
            encoded_stack,
            key,
            contract,
            invocation,
            values,
            now,
        )
        .await;
    match result {
        Ok(restored) => {
            tx.commit().await.unwrap();
            Ok(restored)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn complete_persisted_attempt(
    pool: &DatabasePool,
    scope: &GraphSubflowScope,
    owner: &str,
    root: &SubflowContract,
    encoded_stack: &str,
    key: &str,
    contract: &SubflowContract,
    outputs: &BTreeMap<String, serde_json::Value>,
) -> Result<
    (
        SubflowStack,
        BTreeMap<String, serde_json::Value>,
        GraphSubflowTransition,
    ),
    Error,
> {
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let result = PgGraphSubflowStore::new()
        .complete_persisted(
            &mut tx,
            scope,
            owner,
            root,
            encoded_stack,
            key,
            contract,
            outputs,
            now,
        )
        .await;
    match result {
        Ok(restored) => {
            tx.commit().await.unwrap();
            Ok(restored)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn load_persisted(
    pool: &DatabasePool,
    scope: &GraphSubflowScope,
    owner: &str,
    root: &SubflowContract,
) -> Result<Option<SubflowStack>, Error> {
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let result = PgGraphSubflowStore::new()
        .load_persisted_stack(&mut tx, scope, owner, root, now)
        .await;
    match result {
        Ok(loaded) => {
            tx.commit().await.unwrap();
            Ok(loaded)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn load_persisted_at(
    pool: &DatabasePool,
    scope: &GraphSubflowScope,
    owner: &str,
    root: &SubflowContract,
    now: i64,
) -> Result<Option<SubflowStack>, Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let result = PgGraphSubflowStore::new()
        .load_persisted_stack(&mut tx, scope, owner, root, now)
        .await;
    match result {
        Ok(loaded) => {
            tx.commit().await.unwrap();
            Ok(loaded)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn subflow_step_count(pool: &DatabasePool, run_key: &str, step_key: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM workflow_graph_subflow_steps \
         WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key=$1 AND step_key=$2",
    )
    .bind(run_key)
    .bind(step_key)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn parent_step_count(pool: &DatabasePool, run_key: &str, step_key: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM workflow_graph_run_steps \
         WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key=$1 AND step_key=$2",
    )
    .bind(run_key)
    .bind(step_key)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn run_row(pool: &DatabasePool, run_key: &str) -> (i64, i64, String) {
    sqlx::query_as(
        "SELECT version,lease_fence,status FROM workflow_graph_runs \
         WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key=$1",
    )
    .bind(run_key)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn run_state(
    pool: &DatabasePool,
    run_key: &str,
) -> (i64, i64, String, i64, serde_json::Value) {
    sqlx::query_as(
        "SELECT version,lease_fence,status,cursor_seq,output FROM workflow_graph_runs \
         WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key=$1",
    )
    .bind(run_key)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

#[tokio::test]
async fn pinned_child_invocation_maps_io_and_replays() {
    fixture::with_database_scoped(2, "graph_subflow_a", |pool| async move {
        migrate(&pool).await;
        let scope = prepare(&pool, "run-1").await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let revision = GraphRevision {
                company: CompanyId::new("company-1").unwrap(),
                product: "finance".to_owned(),
                workflow: "pinned-child".to_owned(),
                version: 1,
                document: GraphDocument::parse(PINNED_CHILD_DOC).unwrap(),
                created_by: UserId::new("user-1").unwrap(),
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
        let stored: String = sqlx::query_scalar(
            "SELECT graph_doc::text FROM workflow_graph_revisions \
             WHERE company_id='company-1' AND product='finance' AND workflow='pinned-child' AND version=1",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_ne!(stored, PINNED_CHILD_DOC);
        assert!(
            PINNED_CHILD_DOC.find("\"zz\":").unwrap() < PINNED_CHILD_DOC.find("\"b\":").unwrap()
        );
        assert!(stored.find("\"b\":").unwrap() < stored.find("\"zz\":").unwrap());
        let digest = PgGraphSubflowStore::pin_digest(PINNED_CHILD_DOC).unwrap();
        assert_eq!(digest, PgGraphSubflowStore::pin_digest(&stored).unwrap());
        let changed_digest = PgGraphSubflowStore::pin_digest(PINNED_CHILD_CHANGED_DOC).unwrap();
        assert_ne!(changed_digest, digest);
        let approve_digest = pin_digest(&pool, "approve", 1).await;
        let root = root_contract(&approve_digest, Privilege::Administrator);
        let before = run_row(&pool, "run-1").await;
        let encoded_root = root_stack(&approve_digest).encode().unwrap();
        let error = business(
            invoke_attempt(
                &pool,
                &scope,
                OWNER,
                &root,
                &encoded_root,
                "k-changed-config",
                &pinned_contract(&changed_digest),
                &pinned_invocation(&changed_digest),
                &values(),
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_PIN_MISMATCH");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let (invoked, transition) = invoke_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_root,
            "k-invoke",
            &pinned_contract(&digest),
            &pinned_invocation(&digest),
            &values(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(invoked.depth(), 2);
        assert_eq!(invoked.revision(), 1);
        assert_eq!(invoked.last_key(), Some("k-invoke"));
        assert_eq!(invoked.last_operation(), Some(SubflowOperation::Invoke));
        let top = invoked.top().unwrap();
        assert_eq!(top.workflow_id(), "pinned-child");
        assert_eq!(top.version(), 1);
        assert_eq!(top.digest(), digest.as_str());
        assert_eq!(top.tenant_id(), "company-1");
        assert_eq!(top.privilege(), Privilege::Operator);
        assert_eq!(top.caller_node(), Some("s"));
        assert_eq!(top.inputs(), &values());
        assert_eq!(top.output_bindings().len(), 2);
        let encoded_invoked = invoked.encode().unwrap();
        let (replayed, transition) = invoke_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_invoked,
            "k-invoke",
            &pinned_contract(&digest),
            &pinned_invocation(&digest),
            &values(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Replayed);
        assert_eq!(replayed, invoked);
        let mut changed = values();
        changed.insert("title".to_owned(), json!("changed"));
        let error = business(
            invoke_attempt(
                &pool,
                &scope,
                OWNER,
                &root,
                &encoded_invoked,
                "k-invoke",
                &pinned_contract(&digest),
                &pinned_invocation(&digest),
                &changed,
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_REVISION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        let (done, mapped, transition) = complete_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_invoked,
            "k-complete",
            &pinned_contract(&digest),
            &outputs(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(done.depth(), 1);
        assert_eq!(done.revision(), 2);
        assert_eq!(done.last_operation(), Some(SubflowOperation::Complete));
        let expected = BTreeMap::from([
            ("outcome".to_owned(), json!("ok")),
            ("finished".to_owned(), json!(true)),
        ]);
        assert_eq!(mapped, expected);
        let popped = done.last_frame().unwrap();
        assert_eq!(popped.workflow_id(), "pinned-child");
        assert_eq!(popped.version(), 1);
        assert_eq!(popped.digest(), digest.as_str());
        assert_eq!(popped.tenant_id(), "company-1");
        let encoded_done = done.encode().unwrap();
        let (replayed, mapped_again, transition) = complete_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_done,
            "k-complete",
            &pinned_contract(&digest),
            &outputs(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Replayed);
        assert_eq!(replayed, done);
        assert_eq!(mapped_again, expected);
        let mut wrong = outputs();
        wrong.insert("result".to_owned(), json!("changed"));
        let error = business(
            complete_attempt(
                &pool,
                &scope,
                OWNER,
                &root,
                &encoded_done,
                "k-complete",
                &pinned_contract(&digest),
                &wrong,
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_OUTPUT_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(run_row(&pool, "run-1").await, before);
    })
    .await;
}

#[tokio::test]
async fn pinned_child_rejects_stale_pin_recursion_privilege_and_depth() {
    fixture::with_database_scoped(2, "graph_subflow_b", |pool| async move {
        migrate(&pool).await;
        let scope = prepare(&pool, "run-1").await;
        let digest = pin_digest(&pool, "child", 3).await;
        let approve_digest = pin_digest(&pool, "approve", 1).await;
        let root = root_contract(&approve_digest, Privilege::Administrator);
        let before = run_row(&pool, "run-1").await;
        let encoded_root = root_stack(&approve_digest).encode().unwrap();
        let error = business(
            invoke_attempt(
                &pool,
                &scope,
                OTHER,
                &root,
                &encoded_root,
                "k-invoke",
                &child_contract(3, &digest),
                &child_invocation(3, Privilege::Operator, &digest),
                &values(),
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let foreign = subflow_scope("company-2", "run-1");
        let error = business(
            invoke_attempt(
                &pool,
                &foreign,
                OWNER,
                &root,
                &encoded_root,
                "k-invoke",
                &child_contract(3, &digest),
                &child_invocation(3, Privilege::Operator, &digest),
                &values(),
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_RUN_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
        let error = business(
            invoke_attempt(
                &pool,
                &scope,
                OWNER,
                &root,
                &encoded_root,
                "k-stale",
                &child_contract(99, &digest),
                &child_invocation(99, Privilege::Operator, &digest),
                &values(),
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_PIN_MISMATCH");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let error = business(
            invoke_attempt(
                &pool,
                &scope,
                OWNER,
                &root,
                &encoded_root,
                "k-recursive",
                &root_contract(&digest, Privilege::Administrator),
                &SubflowInvocation {
                    workflow_id: "approve".to_owned(),
                    version: 1,
                    digest: digest.clone(),
                    tenant_id: "company-1".to_owned(),
                    privilege: Privilege::Operator,
                    caller_node: "s".to_owned(),
                    input_bindings: vec![InputBinding {
                        from: "title".to_owned(),
                        to: "title".to_owned(),
                    }],
                    output_bindings: vec![OutputBinding {
                        from: "result".to_owned(),
                        to: "outcome".to_owned(),
                    }],
                },
                &BTreeMap::from([("title".to_owned(), json!("hello"))]),
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_RECURSIVE");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let error = business(
            invoke_attempt(
                &pool,
                &scope,
                OWNER,
                &root,
                &encoded_root,
                "k-escalate",
                &child_contract(3, &digest),
                &child_invocation(3, Privilege::Administrator, &digest),
                &values(),
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_PRIVILEGE_INCREASE");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let operator_root = root_contract(&approve_digest, Privilege::Operator);
        let error = business(
            invoke_attempt(
                &pool,
                &scope,
                OWNER,
                &operator_root,
                &encoded_root,
                "k-forged-root",
                &child_contract(3, &digest),
                &child_invocation(3, Privilege::Operator, &digest),
                &values(),
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_PRIVILEGE_INCREASE");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let mut encoded = encoded_root.clone();
        for index in 1..=15_u32 {
            let workflow = format!("child-{index:02}");
            let step_values =
                BTreeMap::from([("title".to_owned(), json!(format!("step-{index}")))]);
            let (next, transition) = invoke_attempt(
                &pool,
                &scope,
                OWNER,
                &root,
                &encoded,
                &format!("k-{index}"),
                &simple_contract(&workflow, &digest),
                &simple_invocation(&workflow, &digest),
                &step_values,
            )
            .await
            .unwrap();
            assert_eq!(transition, GraphSubflowTransition::Applied);
            assert_eq!(next.depth(), index as usize + 1);
            assert_eq!(next.revision(), u64::from(index));
            encoded = next.encode().unwrap();
        }
        assert_eq!(SubflowStack::parse(&encoded).unwrap().depth(), 16);
        let deepest_values = BTreeMap::from([("title".to_owned(), json!("step-16"))]);
        let error = business(
            invoke_attempt(
                &pool,
                &scope,
                OWNER,
                &root,
                &encoded,
                "k-16",
                &simple_contract("child-16", &digest),
                &simple_invocation("child-16", &digest),
                &deepest_values,
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_DEPTH_EXCEEDED");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(run_row(&pool, "run-1").await, before);
    })
    .await;
}

#[tokio::test]
async fn resumed_child_rejects_changed_parent_version_and_negative_scopes() {
    fixture::with_database_scoped(2, "graph_subflow_c", |pool| async move {
        migrate(&pool).await;
        let scope = prepare(&pool, "run-1").await;
        let digest = pin_digest(&pool, "child", 3).await;
        let approve_digest = pin_digest(&pool, "approve", 1).await;
        let root = root_contract(&approve_digest, Privilege::Administrator);
        let encoded_root = root_stack(&approve_digest).encode().unwrap();
        let (invoked, transition) = invoke_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_root,
            "k-invoke",
            &child_contract(3, &digest),
            &child_invocation(3, Privilege::Operator, &digest),
            &values(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(invoked.depth(), 2);
        assert_eq!(invoked.frames()[0].version(), 1);
        assert_eq!(invoked.top().unwrap().version(), 3);
        let resumed = SubflowStack::parse(&invoked.encode().unwrap())
            .unwrap()
            .encode()
            .unwrap();
        let before = run_state(&pool, "run-1").await;
        let repinned_root = SubflowStack::new(
            "company-1",
            "approve",
            2,
            &approve_digest,
            Privilege::Administrator,
        )
        .unwrap();
        let repinned = repinned_root
            .invoke(
                0,
                "k-invoke",
                &child_contract(3, &digest),
                &child_invocation(3, Privilege::Operator, &digest),
                &values(),
            )
            .unwrap();
        assert_eq!(repinned.frames()[0].version(), 2);
        assert_eq!(
            repinned.top().unwrap().output_bindings(),
            invoked.top().unwrap().output_bindings()
        );
        let encoded_repinned = repinned.encode().unwrap();
        let error = business(
            complete_attempt(
                &pool,
                &scope,
                OWNER,
                &root,
                &encoded_repinned,
                "k-complete",
                &child_contract(3, &digest),
                &outputs(),
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_SOURCE_INVALID");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(run_state(&pool, "run-1").await, before);
        let updated = sqlx::query(
            "UPDATE workflow_graph_runs SET output=jsonb_set(output,'{pin,graphRevision}','2'::jsonb),cursor_seq=cursor_seq+1 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(updated.rows_affected(), 1);
        let changed = run_state(&pool, "run-1").await;
        assert_ne!(changed, before);
        assert_eq!(changed.0, before.0);
        assert_eq!(changed.1, before.1);
        assert_eq!(changed.2, before.2);
        assert_eq!(changed.3, before.3 + 1);
        assert_eq!(changed.4["pin"]["graphRevision"], json!(2));
        for error in [
            business(
                complete_attempt(
                    &pool,
                    &scope,
                    OWNER,
                    &root,
                    &resumed,
                    "k-complete",
                    &child_contract(3, &digest),
                    &outputs(),
                )
                .await
                .unwrap_err(),
            ),
            business(
                invoke_attempt(
                    &pool,
                    &scope,
                    OWNER,
                    &root,
                    &resumed,
                    "k-invoke",
                    &child_contract(3, &digest),
                    &child_invocation(3, Privilege::Operator, &digest),
                    &values(),
                )
                .await
                .unwrap_err(),
            ),
        ] {
            assert_eq!(error.code, "GRAPH_SUBFLOW_SOURCE_INVALID");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
        assert_eq!(run_state(&pool, "run-1").await, changed);
        for foreign in [
            subflow_scope("company-2", "run-1"),
            GraphSubflowScope {
                product: "hr".to_owned(),
                ..scope.clone()
            },
            GraphSubflowScope {
                workflow: "payroll".to_owned(),
                ..scope.clone()
            },
            subflow_scope("company-1", "run-2"),
        ] {
            let error = business(
                complete_attempt(
                    &pool,
                    &foreign,
                    OWNER,
                    &root,
                    &resumed,
                    "k-complete",
                    &child_contract(3, &digest),
                    &outputs(),
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_SUBFLOW_RUN_NOT_FOUND");
            assert_eq!(error.kind, FailureKind::NotFound);
        }
        let error = business(
            complete_attempt(
                &pool,
                &scope,
                OTHER,
                &root,
                &resumed,
                "k-complete",
                &child_contract(3, &digest),
                &outputs(),
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(run_state(&pool, "run-1").await, changed);
    })
    .await;
}

#[tokio::test]
async fn persisted_child_restart_replays_invoke_and_complete() {
    fixture::with_database_scoped(2, "graph_subflow_d", |pool| async move {
        migrate(&pool).await;
        let scope = prepare(&pool, "run-1").await;
        let digest = pin_digest(&pool, "child", 3).await;
        let approve_digest = pin_digest(&pool, "approve", 1).await;
        let root = root_contract(&approve_digest, Privilege::Administrator);
        let before = run_row(&pool, "run-1").await;
        let checkpoint = run_state(&pool, "run-1").await;
        let encoded_root = root_stack(&approve_digest).encode().unwrap();
        assert_eq!(
            load_persisted(&pool, &scope, OWNER, &root).await.unwrap(),
            None
        );
        let (invoked, transition) = invoke_persisted_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_root,
            "k-invoke",
            &child_contract(3, &digest),
            &child_invocation(3, Privilege::Operator, &digest),
            &values(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(invoked.depth(), 2);
        assert_eq!(invoked.revision(), 1);
        assert_eq!(invoked.last_key(), Some("k-invoke"));
        assert_eq!(invoked.last_operation(), Some(SubflowOperation::Invoke));
        assert_eq!(subflow_step_count(&pool, "run-1", "k-invoke").await, 1);
        assert_eq!(parent_step_count(&pool, "run-1", "k-invoke").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, checkpoint);
        let loaded = load_persisted(&pool, &scope, OWNER, &root)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(loaded, invoked);
        let encoded_invoked = loaded.encode().unwrap();
        let company = CompanyId::new("company-1").unwrap();
        let newer_digest = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let revision = GraphRevision {
                company: company.clone(),
                product: "finance".to_owned(),
                workflow: "child".to_owned(),
                version: 4,
                document: GraphDocument::parse(PINNED_CHILD_CHANGED_DOC).unwrap(),
                created_by: UserId::new("user-1").unwrap(),
                created_at: 100,
            };
            assert_eq!(
                PgGraphRevisionStore::new()
                    .insert_revision(&mut tx, &revision)
                    .await
                    .unwrap(),
                GraphRevisionInsert::Inserted
            );
            PgGraphRevisionStore::new()
                .activate(
                    &mut tx,
                    ActivateArgs {
                        company: &company,
                        product: "finance",
                        workflow: "child",
                        target_version: 4,
                        expected_pointer: 0,
                        now: 100,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            let stored: String = sqlx::query_scalar(
                "SELECT graph_doc::text FROM workflow_graph_revisions \
                 WHERE company_id='company-1' AND product='finance' AND workflow='child' AND version=4",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            let digest = PgGraphSubflowStore::pin_digest(&stored).unwrap();
            assert_eq!(
                digest,
                PgGraphSubflowStore::pin_digest(PINNED_CHILD_CHANGED_DOC).unwrap()
            );
            digest
        };
        assert_ne!(newer_digest, digest);
        let pinned_top = invoked.top().unwrap();
        assert_eq!(pinned_top.version(), 3);
        assert_eq!(pinned_top.digest(), digest.as_str());
        assert_eq!(
            load_persisted(&pool, &scope, OWNER, &root)
                .await
                .unwrap()
                .unwrap(),
            invoked
        );
        let (replayed, transition) = invoke_persisted_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_root,
            "k-invoke",
            &child_contract(3, &digest),
            &child_invocation(3, Privilege::Operator, &digest),
            &values(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Replayed);
        assert_eq!(replayed, invoked);
        let (replayed, transition) = invoke_persisted_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_invoked,
            "k-invoke",
            &child_contract(3, &digest),
            &child_invocation(3, Privilege::Operator, &digest),
            &values(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Replayed);
        assert_eq!(replayed, invoked);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-invoke").await, 1);
        assert_eq!(parent_step_count(&pool, "run-1", "k-invoke").await, 0);
        let mut changed = values();
        changed.insert("title".to_owned(), json!("changed"));
        let error = business(
            invoke_persisted_attempt(
                &pool,
                &scope,
                OWNER,
                &root,
                &encoded_root,
                "k-invoke",
                &child_contract(3, &digest),
                &child_invocation(3, Privilege::Operator, &digest),
                &changed,
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_REVISION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-invoke").await, 1);
        assert_eq!(parent_step_count(&pool, "run-1", "k-invoke").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, checkpoint);
        let error = business(
            invoke_persisted_attempt(
                &pool,
                &scope,
                OWNER,
                &root,
                &encoded_invoked,
                "k-invoke",
                &child_contract(4, &newer_digest),
                &child_invocation(4, Privilege::Operator, &newer_digest),
                &values(),
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_PIN_MISMATCH");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-invoke").await, 1);
        assert_eq!(run_state(&pool, "run-1").await, checkpoint);
        let error = business(
            complete_persisted_attempt(
                &pool,
                &scope,
                OWNER,
                &root,
                &encoded_invoked,
                "k-complete",
                &child_contract(4, &newer_digest),
                &outputs(),
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_PIN_MISMATCH");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-complete").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, checkpoint);
        assert_eq!(
            load_persisted(&pool, &scope, OWNER, &root)
                .await
                .unwrap()
                .unwrap(),
            invoked
        );
        let (done, mapped, transition) = complete_persisted_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_invoked,
            "k-complete",
            &child_contract(3, &digest),
            &outputs(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(done.depth(), 1);
        assert_eq!(done.revision(), 2);
        assert_eq!(done.last_operation(), Some(SubflowOperation::Complete));
        let expected = BTreeMap::from([
            ("outcome".to_owned(), json!("ok")),
            ("finished".to_owned(), json!(true)),
        ]);
        assert_eq!(mapped, expected);
        let popped = done.last_frame().unwrap();
        assert_eq!(popped.workflow_id(), "child");
        assert_eq!(popped.version(), 3);
        assert_eq!(popped.digest(), digest.as_str());
        assert_eq!(subflow_step_count(&pool, "run-1", "k-complete").await, 1);
        assert_eq!(parent_step_count(&pool, "run-1", "k-complete").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, checkpoint);
        let loaded = load_persisted(&pool, &scope, OWNER, &root)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(loaded, done);
        let encoded_done = loaded.encode().unwrap();
        let (replayed, mapped_again, transition) = complete_persisted_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_invoked,
            "k-complete",
            &child_contract(3, &digest),
            &outputs(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Replayed);
        assert_eq!(replayed, done);
        assert_eq!(mapped_again, expected);
        let (replayed, mapped_again, transition) = complete_persisted_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_done,
            "k-complete",
            &child_contract(3, &digest),
            &outputs(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Replayed);
        assert_eq!(replayed, done);
        assert_eq!(mapped_again, expected);
        let error = business(
            complete_persisted_attempt(
                &pool,
                &scope,
                OWNER,
                &root,
                &encoded_done,
                "k-complete",
                &child_contract(4, &newer_digest),
                &outputs(),
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_PIN_MISMATCH");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-invoke").await, 1);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-complete").await, 1);
        assert_eq!(parent_step_count(&pool, "run-1", "k-invoke").await, 0);
        assert_eq!(parent_step_count(&pool, "run-1", "k-complete").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, checkpoint);
        assert_eq!(run_row(&pool, "run-1").await, before);
    })
    .await;
}

#[tokio::test]
async fn persisted_child_rejects_stale_lease_and_fence() {
    fixture::with_database_scoped(2, "graph_subflow_e", |pool| async move {
        migrate(&pool).await;
        let scope = prepare(&pool, "run-1").await;
        let digest = pin_digest(&pool, "child", 3).await;
        let approve_digest = pin_digest(&pool, "approve", 1).await;
        let root = root_contract(&approve_digest, Privilege::Administrator);
        let before = run_row(&pool, "run-1").await;
        let encoded_root = root_stack(&approve_digest).encode().unwrap();
        let (invoked, transition) = invoke_persisted_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_root,
            "k-invoke",
            &child_contract(3, &digest),
            &child_invocation(3, Privilege::Operator, &digest),
            &values(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        let encoded_invoked = invoked.encode().unwrap();
        for error in [
            business(
                invoke_persisted_attempt(
                    &pool,
                    &scope,
                    OTHER,
                    &root,
                    &encoded_root,
                    "k-other-invoke",
                    &child_contract(3, &digest),
                    &child_invocation(3, Privilege::Operator, &digest),
                    &values(),
                )
                .await
                .unwrap_err(),
            ),
            business(
                complete_persisted_attempt(
                    &pool,
                    &scope,
                    OTHER,
                    &root,
                    &encoded_invoked,
                    "k-complete",
                    &child_contract(3, &digest),
                    &outputs(),
                )
                .await
                .unwrap_err(),
            ),
        ] {
            assert_eq!(error.code, "GRAPH_SUBFLOW_LEASE_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
        let error = business(load_persisted(&pool, &scope, OTHER, &root).await.unwrap_err());
        assert_eq!(error.code, "GRAPH_SUBFLOW_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(
            load_persisted(&pool, &scope, OWNER, &root).await.unwrap(),
            Some(invoked.clone())
        );
        assert_eq!(subflow_step_count(&pool, "run-1", "k-invoke").await, 1);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-other-invoke").await, 0);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-complete").await, 0);
        assert_eq!(parent_step_count(&pool, "run-1", "k-invoke").await, 0);
        assert_eq!(parent_step_count(&pool, "run-1", "k-other-invoke").await, 0);
        assert_eq!(parent_step_count(&pool, "run-1", "k-complete").await, 0);
        assert_eq!(run_row(&pool, "run-1").await, before);
        let expired = db_now(&pool).await - 1000;
        let updated = sqlx::query(
            "UPDATE workflow_graph_runs SET lease_until=$1 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .bind(expired)
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(updated.rows_affected(), 1);
        for error in [
            business(
                invoke_persisted_attempt(
                    &pool,
                    &scope,
                    OWNER,
                    &root,
                    &encoded_root,
                    "k-expired-invoke",
                    &child_contract(3, &digest),
                    &child_invocation(3, Privilege::Operator, &digest),
                    &values(),
                )
                .await
                .unwrap_err(),
            ),
            business(
                complete_persisted_attempt(
                    &pool,
                    &scope,
                    OWNER,
                    &root,
                    &encoded_invoked,
                    "k-complete",
                    &child_contract(3, &digest),
                    &outputs(),
                )
                .await
                .unwrap_err(),
            ),
        ] {
            assert_eq!(error.code, "GRAPH_SUBFLOW_LEASE_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
        let error = business(load_persisted(&pool, &scope, OWNER, &root).await.unwrap_err());
        assert_eq!(error.code, "GRAPH_SUBFLOW_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-expired-invoke").await, 0);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-complete").await, 0);
        assert_eq!(parent_step_count(&pool, "run-1", "k-expired-invoke").await, 0);
        assert_eq!(parent_step_count(&pool, "run-1", "k-complete").await, 0);
        assert_eq!(run_row(&pool, "run-1").await, before);
        let now = db_now(&pool).await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            PgGraphRunStore::new()
                .acquire_lease(&mut tx, &run_scope("run-1"), OWNER, now, now + 600_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let renewed = run_row(&pool, "run-1").await;
        assert_eq!(renewed.0, before.0);
        assert_eq!(renewed.1, before.1 + 1);
        assert_eq!(renewed.2, before.2);
        let checkpoint = run_state(&pool, "run-1").await;
        assert_eq!(checkpoint.1, renewed.1);
        assert_eq!(
            load_persisted(&pool, &scope, OWNER, &root).await.unwrap(),
            Some(invoked.clone())
        );
        let error = business(
            invoke_persisted_attempt(
                &pool,
                &scope,
                OWNER,
                &root,
                &encoded_root,
                "k-invoke",
                &child_contract(3, &digest),
                &child_invocation(3, Privilege::Operator, &digest),
                &values(),
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_REVISION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-invoke").await, 1);
        assert_eq!(parent_step_count(&pool, "run-1", "k-invoke").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, checkpoint);
        let (done, mapped, transition) = complete_persisted_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_invoked,
            "k-complete",
            &child_contract(3, &digest),
            &outputs(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(done.depth(), 1);
        assert_eq!(done.revision(), 2);
        assert_eq!(mapped["outcome"], json!("ok"));
        assert_eq!(mapped["finished"], json!(true));
        assert_eq!(subflow_step_count(&pool, "run-1", "k-complete").await, 1);
        assert_eq!(parent_step_count(&pool, "run-1", "k-complete").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, checkpoint);
        let (replayed, _, transition) = complete_persisted_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_invoked,
            "k-complete",
            &child_contract(3, &digest),
            &outputs(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Replayed);
        assert_eq!(replayed, done);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-complete").await, 1);
        assert_eq!(parent_step_count(&pool, "run-1", "k-complete").await, 0);
        assert_eq!(
            load_persisted(&pool, &scope, OWNER, &root).await.unwrap(),
            Some(done)
        );
        assert_eq!(run_state(&pool, "run-1").await, checkpoint);
        assert_eq!(run_row(&pool, "run-1").await, renewed);
    })
    .await;
}

#[tokio::test]
async fn persisted_child_rejects_wrong_scope_and_forged_proof() {
    fixture::with_database_scoped(2, "graph_subflow_f", |pool| async move {
        migrate(&pool).await;
        let scope = prepare(&pool, "run-1").await;
        let digest = pin_digest(&pool, "child", 3).await;
        let approve_digest = pin_digest(&pool, "approve", 1).await;
        let root = root_contract(&approve_digest, Privilege::Administrator);
        let checkpoint = run_state(&pool, "run-1").await;
        let encoded_root = root_stack(&approve_digest).encode().unwrap();
        let (invoked, transition) = invoke_persisted_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_root,
            "k-invoke",
            &child_contract(3, &digest),
            &child_invocation(3, Privilege::Operator, &digest),
            &values(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(invoked.depth(), 2);
        let encoded_invoked = invoked.encode().unwrap();
        assert_eq!(subflow_step_count(&pool, "run-1", "k-invoke").await, 1);
        assert_eq!(parent_step_count(&pool, "run-1", "k-invoke").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, checkpoint);
        for foreign in [
            subflow_scope("company-2", "run-1"),
            GraphSubflowScope {
                product: "hr".to_owned(),
                ..scope.clone()
            },
            GraphSubflowScope {
                workflow: "payroll".to_owned(),
                ..scope.clone()
            },
            subflow_scope("company-1", "run-2"),
        ] {
            for error in [
                business(
                    invoke_persisted_attempt(
                        &pool,
                        &foreign,
                        OWNER,
                        &root,
                        &encoded_root,
                        "k-wrong-scope",
                        &child_contract(3, &digest),
                        &child_invocation(3, Privilege::Operator, &digest),
                        &values(),
                    )
                    .await
                    .unwrap_err(),
                ),
                business(
                    complete_persisted_attempt(
                        &pool,
                        &foreign,
                        OWNER,
                        &root,
                        &encoded_invoked,
                        "k-complete",
                        &child_contract(3, &digest),
                        &outputs(),
                    )
                    .await
                    .unwrap_err(),
                ),
                business(load_persisted(&pool, &foreign, OWNER, &root).await.unwrap_err()),
            ] {
                assert_eq!(error.code, "GRAPH_SUBFLOW_RUN_NOT_FOUND");
                assert_eq!(error.kind, FailureKind::NotFound);
            }
        }
        assert_eq!(subflow_step_count(&pool, "run-1", "k-wrong-scope").await, 0);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-complete").await, 0);
        assert_eq!(parent_step_count(&pool, "run-1", "k-wrong-scope").await, 0);
        assert_eq!(parent_step_count(&pool, "run-1", "k-complete").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, checkpoint);
        let operator_root = root_contract(&approve_digest, Privilege::Operator);
        let error = business(
            invoke_persisted_attempt(
                &pool,
                &scope,
                OWNER,
                &operator_root,
                &encoded_root,
                "k-forged-root",
                &child_contract(3, &digest),
                &child_invocation(3, Privilege::Operator, &digest),
                &values(),
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_PRIVILEGE_INCREASE");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-forged-root").await, 0);
        assert_eq!(parent_step_count(&pool, "run-1", "k-forged-root").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, checkpoint);
        let stored: (serde_json::Value, i64, i64, String) = sqlx::query_as(
            "SELECT output,lease_fence,seq,node_id FROM workflow_graph_subflow_steps \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1' AND step_key='k-invoke'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        let (mut forged, fence, seq, node_id) = stored;
        let proof = forged["stackDigest"].as_str().unwrap().to_owned();
        assert_eq!(proof.len(), 64);
        assert_ne!(proof, "a".repeat(64));
        forged["stackDigest"] = json!("a".repeat(64));
        let now = db_now(&pool).await;
        let inserted = sqlx::query(
            "INSERT INTO workflow_graph_subflow_steps(company_id,product,workflow,run_key,seq,step_key,node_id,next_node,status,output,lease_fence,created_at) \
             VALUES('company-1','finance','approve','run-1',$1,'k-forged-proof',$2,NULL,'completed',$3,$4,$5)",
        )
        .bind(seq + 1)
        .bind(node_id)
        .bind(&forged)
        .bind(fence)
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(inserted.rows_affected(), 1);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-forged-proof").await, 1);
        assert_eq!(parent_step_count(&pool, "run-1", "k-forged-proof").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, checkpoint);
        for error in [
            business(load_persisted(&pool, &scope, OWNER, &root).await.unwrap_err()),
            business(
                invoke_persisted_attempt(
                    &pool,
                    &scope,
                    OWNER,
                    &root,
                    &encoded_root,
                    "k-forged-proof",
                    &child_contract(3, &digest),
                    &child_invocation(3, Privilege::Operator, &digest),
                    &values(),
                )
                .await
                .unwrap_err(),
            ),
        ] {
            assert_eq!(error.code, "GRAPH_SUBFLOW_SOURCE_INVALID");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
        assert_eq!(subflow_step_count(&pool, "run-1", "k-invoke").await, 1);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-forged-proof").await, 1);
        assert_eq!(parent_step_count(&pool, "run-1", "k-invoke").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, checkpoint);
    })
    .await;
}

#[tokio::test]
async fn expired_lease_forged_epoch_load_rejected() {
    fixture::with_database_scoped(2, "graph_subflow_g", |pool| async move {
        migrate(&pool).await;
        let scope = prepare(&pool, "run-1").await;
        let digest = pin_digest(&pool, "child", 3).await;
        let approve_digest = pin_digest(&pool, "approve", 1).await;
        let root = root_contract(&approve_digest, Privilege::Administrator);
        let before = run_row(&pool, "run-1").await;
        let encoded_root = root_stack(&approve_digest).encode().unwrap();
        let (invoked, transition) = invoke_persisted_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_root,
            "k-invoke",
            &child_contract(3, &digest),
            &child_invocation(3, Privilege::Operator, &digest),
            &values(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(
            load_persisted(&pool, &scope, OWNER, &root).await.unwrap(),
            Some(invoked.clone())
        );
        let expired = db_now(&pool).await - 1000;
        let updated = sqlx::query(
            "UPDATE workflow_graph_runs SET lease_until=$1 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .bind(expired)
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(updated.rows_affected(), 1);
        let error = business(
            load_persisted_at(&pool, &scope, OWNER, &root, 1)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let error = business(load_persisted(&pool, &scope, OWNER, &root).await.unwrap_err());
        assert_eq!(error.code, "GRAPH_SUBFLOW_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-invoke").await, 1);
        assert_eq!(parent_step_count(&pool, "run-1", "k-invoke").await, 0);
        assert_eq!(run_row(&pool, "run-1").await, before);
        let now = db_now(&pool).await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            PgGraphRunStore::new()
                .acquire_lease(&mut tx, &run_scope("run-1"), OWNER, now, now + 600_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let renewed = run_row(&pool, "run-1").await;
        assert_eq!(renewed.0, before.0);
        assert_eq!(renewed.1, before.1 + 1);
        assert_eq!(renewed.2, before.2);
        assert_eq!(
            load_persisted(&pool, &scope, OWNER, &root).await.unwrap(),
            Some(invoked)
        );
        assert_eq!(run_row(&pool, "run-1").await, renewed);
    })
    .await;
}

#[tokio::test]
async fn terminal_parent_cancellation_rejects_child_completion() {
    fixture::with_database_scoped(2, "graph_subflow_h", |pool| async move {
        migrate(&pool).await;
        let scope = prepare(&pool, "run-1").await;
        let digest = pin_digest(&pool, "child", 3).await;
        let approve_digest = pin_digest(&pool, "approve", 1).await;
        let root = root_contract(&approve_digest, Privilege::Administrator);
        let encoded_root = root_stack(&approve_digest).encode().unwrap();
        let (invoked, transition) = invoke_persisted_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_root,
            "k-invoke",
            &child_contract(3, &digest),
            &child_invocation(3, Privilege::Operator, &digest),
            &values(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(invoked.depth(), 2);
        let encoded_invoked = invoked.encode().unwrap();
        assert_eq!(
            load_persisted(&pool, &scope, OWNER, &root).await.unwrap(),
            Some(invoked.clone())
        );
        let checkpoint = run_state(&pool, "run-1").await;
        assert_eq!(subflow_step_count(&pool, "run-1", "k-invoke").await, 1);
        assert_eq!(parent_step_count(&pool, "run-1", "k-invoke").await, 0);
        let updated = sqlx::query(
            "UPDATE workflow_graph_runs SET status='cancelled',updated_at=$1 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .bind(db_now(&pool).await)
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(updated.rows_affected(), 1);
        let cancelled = run_state(&pool, "run-1").await;
        assert_eq!(cancelled.2, "cancelled");
        assert_eq!(cancelled.0, checkpoint.0);
        assert_eq!(cancelled.1, checkpoint.1);
        assert_eq!(cancelled.3, checkpoint.3);
        assert_eq!(cancelled.4, checkpoint.4);
        for error in [
            business(
                complete_persisted_attempt(
                    &pool,
                    &scope,
                    OWNER,
                    &root,
                    &encoded_invoked,
                    "k-complete",
                    &child_contract(3, &digest),
                    &outputs(),
                )
                .await
                .unwrap_err(),
            ),
            business(
                complete_attempt(
                    &pool,
                    &scope,
                    OWNER,
                    &root,
                    &encoded_invoked,
                    "k-complete",
                    &child_contract(3, &digest),
                    &outputs(),
                )
                .await
                .unwrap_err(),
            ),
            business(
                invoke_persisted_attempt(
                    &pool,
                    &scope,
                    OWNER,
                    &root,
                    &encoded_root,
                    "k-invoke",
                    &child_contract(3, &digest),
                    &child_invocation(3, Privilege::Operator, &digest),
                    &values(),
                )
                .await
                .unwrap_err(),
            ),
            business(
                invoke_persisted_attempt(
                    &pool,
                    &scope,
                    OWNER,
                    &root,
                    &encoded_root,
                    "k-after-cancel",
                    &child_contract(3, &digest),
                    &child_invocation(3, Privilege::Operator, &digest),
                    &values(),
                )
                .await
                .unwrap_err(),
            ),
            business(load_persisted(&pool, &scope, OWNER, &root).await.unwrap_err()),
        ] {
            assert_eq!(error.code, "GRAPH_SUBFLOW_RUN_TERMINATED");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        assert_eq!(subflow_step_count(&pool, "run-1", "k-invoke").await, 1);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-complete").await, 0);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-after-cancel").await, 0);
        assert_eq!(parent_step_count(&pool, "run-1", "k-invoke").await, 0);
        assert_eq!(parent_step_count(&pool, "run-1", "k-complete").await, 0);
        assert_eq!(parent_step_count(&pool, "run-1", "k-after-cancel").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, cancelled);
        assert_eq!(
            run_row(&pool, "run-1").await,
            (cancelled.0, cancelled.1, cancelled.2.clone())
        );
    })
    .await;
}

#[tokio::test]
async fn persisted_child_cycle_rejection_and_terminal_completion_leave_no_mutation() {
    fixture::with_database_scoped(2, "graph_subflow_i", |pool| async move {
        migrate(&pool).await;
        let scope = prepare(&pool, "run-1").await;
        let digest = pin_digest(&pool, "child", 3).await;
        let approve_digest = pin_digest(&pool, "approve", 1).await;
        let root = root_contract(&approve_digest, Privilege::Administrator);
        let checkpoint = run_state(&pool, "run-1").await;
        let encoded_root = root_stack(&approve_digest).encode().unwrap();
        let title_only = BTreeMap::from([("title".to_owned(), json!("hello"))]);
        let error = business(
            invoke_persisted_attempt(
                &pool,
                &scope,
                OWNER,
                &root,
                &encoded_root,
                "k-direct-cycle",
                &simple_contract("approve", &approve_digest),
                &simple_invocation("approve", &approve_digest),
                &title_only,
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_RECURSIVE");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-direct-cycle").await, 0);
        assert_eq!(parent_step_count(&pool, "run-1", "k-direct-cycle").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, checkpoint);
        assert_eq!(load_persisted(&pool, &scope, OWNER, &root).await.unwrap(), None);
        let (invoked, transition) = invoke_persisted_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_root,
            "k-invoke",
            &child_contract(3, &digest),
            &child_invocation(3, Privilege::Operator, &digest),
            &values(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(invoked.depth(), 2);
        let encoded_invoked = invoked.encode().unwrap();
        assert_eq!(subflow_step_count(&pool, "run-1", "k-invoke").await, 1);
        assert_eq!(parent_step_count(&pool, "run-1", "k-invoke").await, 0);
        for error in [
            business(
                invoke_persisted_attempt(
                    &pool,
                    &scope,
                    OWNER,
                    &root,
                    &encoded_invoked,
                    "k-indirect-cycle",
                    &simple_contract("approve", &approve_digest),
                    &simple_invocation("approve", &approve_digest),
                    &title_only,
                )
                .await
                .unwrap_err(),
            ),
            business(
                invoke_persisted_attempt(
                    &pool,
                    &scope,
                    OWNER,
                    &root,
                    &encoded_invoked,
                    "k-self-cycle",
                    &child_contract(3, &digest),
                    &child_invocation(3, Privilege::Operator, &digest),
                    &values(),
                )
                .await
                .unwrap_err(),
            ),
        ] {
            assert_eq!(error.code, "GRAPH_SUBFLOW_RECURSIVE");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        assert_eq!(subflow_step_count(&pool, "run-1", "k-invoke").await, 1);
        assert_eq!(
            subflow_step_count(&pool, "run-1", "k-indirect-cycle").await,
            0
        );
        assert_eq!(subflow_step_count(&pool, "run-1", "k-self-cycle").await, 0);
        assert_eq!(
            parent_step_count(&pool, "run-1", "k-indirect-cycle").await,
            0
        );
        assert_eq!(parent_step_count(&pool, "run-1", "k-self-cycle").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, checkpoint);
        assert_eq!(
            load_persisted(&pool, &scope, OWNER, &root).await.unwrap(),
            Some(invoked.clone())
        );
        let (done, mapped, transition) = complete_persisted_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_invoked,
            "k-complete",
            &child_contract(3, &digest),
            &outputs(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(done.depth(), 1);
        assert_eq!(done.revision(), 2);
        assert_eq!(
            mapped,
            BTreeMap::from([
                ("outcome".to_owned(), json!("ok")),
                ("finished".to_owned(), json!(true)),
            ])
        );
        assert_eq!(subflow_step_count(&pool, "run-1", "k-complete").await, 1);
        assert_eq!(parent_step_count(&pool, "run-1", "k-complete").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, checkpoint);
        assert_eq!(
            load_persisted(&pool, &scope, OWNER, &root).await.unwrap(),
            Some(done)
        );
        for (status, run_key) in [("completed", "run-1"), ("failed", "run-2")] {
            if run_key == "run-2" {
                let now = db_now(&pool).await;
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                PgGraphRunStore::new()
                    .start(&mut tx, &run_scope(run_key), "s", now)
                    .await
                    .unwrap();
                tx.commit().await.unwrap();
                let now = db_now(&pool).await;
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                PgGraphRunStore::new()
                    .acquire_lease(&mut tx, &run_scope(run_key), OWNER, now, now + 600_000)
                    .await
                    .unwrap();
                tx.commit().await.unwrap();
            }
            let attempt_scope = subflow_scope("company-1", run_key);
            let active = run_state(&pool, run_key).await;
            let updated = sqlx::query(
                "UPDATE workflow_graph_runs SET status=$1,updated_at=$2 \
                 WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key=$3",
            )
            .bind(status)
            .bind(db_now(&pool).await)
            .bind(run_key)
            .execute(pool.raw())
            .await
            .unwrap();
            assert_eq!(updated.rows_affected(), 1);
            let ended = run_state(&pool, run_key).await;
            assert_eq!(
                ended,
                (
                    active.0,
                    active.1,
                    status.to_owned(),
                    active.3,
                    active.4.clone()
                )
            );
            for error in [
                business(
                    complete_persisted_attempt(
                        &pool,
                        &attempt_scope,
                        OWNER,
                        &root,
                        &encoded_invoked,
                        &format!("k-complete-{status}"),
                        &child_contract(3, &digest),
                        &outputs(),
                    )
                    .await
                    .unwrap_err(),
                ),
                business(
                    invoke_persisted_attempt(
                        &pool,
                        &attempt_scope,
                        OWNER,
                        &root,
                        &encoded_root,
                        &format!("k-invoke-{status}"),
                        &child_contract(3, &digest),
                        &child_invocation(3, Privilege::Operator, &digest),
                        &values(),
                    )
                    .await
                    .unwrap_err(),
                ),
                business(load_persisted(&pool, &attempt_scope, OWNER, &root).await.unwrap_err()),
            ] {
                assert_eq!(error.code, "GRAPH_SUBFLOW_RUN_TERMINATED");
                assert_eq!(error.kind, FailureKind::InvalidInput);
            }
            let kept_steps = if run_key == "run-1" { 1 } else { 0 };
            assert_eq!(subflow_step_count(&pool, run_key, "k-invoke").await, kept_steps);
            assert_eq!(subflow_step_count(&pool, run_key, "k-complete").await, kept_steps);
            assert_eq!(
                subflow_step_count(&pool, run_key, &format!("k-complete-{status}")).await,
                0
            );
            assert_eq!(
                subflow_step_count(&pool, run_key, &format!("k-invoke-{status}")).await,
                0
            );
            assert_eq!(
                parent_step_count(&pool, run_key, &format!("k-complete-{status}")).await,
                0
            );
            assert_eq!(
                parent_step_count(&pool, run_key, &format!("k-invoke-{status}")).await,
                0
            );
            assert_eq!(run_state(&pool, run_key).await, ended);
        }
    })
    .await;
}

#[tokio::test]
async fn persisted_same_child_id_in_other_scope_cannot_resume_original_parent() {
    fixture::with_database_scoped(2, "graph_subflow_j", |pool| async move {
        migrate(&pool).await;
        let scope = prepare(&pool, "run-1").await;
        let other_scope = subflow_scope("company-1", "run-2");
        {
            let now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            PgGraphRunStore::new()
                .start(&mut tx, &run_scope("run-2"), "s", now)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            let now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            PgGraphRunStore::new()
                .acquire_lease(&mut tx, &run_scope("run-2"), OWNER, now, now + 600_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let digest = pin_digest(&pool, "child", 3).await;
        let approve_digest = pin_digest(&pool, "approve", 1).await;
        let root = root_contract(&approve_digest, Privilege::Administrator);
        let encoded_root = root_stack(&approve_digest).encode().unwrap();
        let checkpoint = run_state(&pool, "run-1").await;
        let other_checkpoint = run_state(&pool, "run-2").await;
        let (invoked, transition) = invoke_persisted_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_root,
            "k-invoke",
            &child_contract(3, &digest),
            &child_invocation(3, Privilege::Operator, &digest),
            &values(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(invoked.depth(), 2);
        assert_eq!(invoked.last_key(), Some("k-invoke"));
        let encoded_invoked = invoked.encode().unwrap();
        assert_eq!(subflow_step_count(&pool, "run-1", "k-invoke").await, 1);
        assert_eq!(subflow_step_count(&pool, "run-2", "k-invoke").await, 0);
        assert_eq!(load_persisted(&pool, &other_scope, OWNER, &root).await.unwrap(), None);
        for error in [
            business(
                complete_persisted_attempt(
                    &pool,
                    &other_scope,
                    OWNER,
                    &root,
                    &encoded_invoked,
                    "k-complete",
                    &child_contract(3, &digest),
                    &outputs(),
                )
                .await
                .unwrap_err(),
            ),
            business(
                invoke_persisted_attempt(
                    &pool,
                    &other_scope,
                    OWNER,
                    &root,
                    &encoded_invoked,
                    "k-invoke",
                    &child_contract(3, &digest),
                    &child_invocation(3, Privilege::Operator, &digest),
                    &values(),
                )
                .await
                .unwrap_err(),
            ),
        ] {
            assert_eq!(error.code, "GRAPH_SUBFLOW_REVISION_CONFLICT");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
        assert_eq!(subflow_step_count(&pool, "run-2", "k-invoke").await, 0);
        assert_eq!(subflow_step_count(&pool, "run-2", "k-complete").await, 0);
        assert_eq!(parent_step_count(&pool, "run-2", "k-invoke").await, 0);
        assert_eq!(parent_step_count(&pool, "run-2", "k-complete").await, 0);
        assert_eq!(run_state(&pool, "run-2").await, other_checkpoint);
        assert_eq!(run_state(&pool, "run-1").await, checkpoint);
        assert_eq!(
            load_persisted(&pool, &scope, OWNER, &root).await.unwrap(),
            Some(invoked.clone())
        );
        let (own_invoked, transition) = invoke_persisted_attempt(
            &pool,
            &other_scope,
            OWNER,
            &root,
            &encoded_root,
            "k-own-invoke",
            &child_contract(3, &digest),
            &child_invocation(3, Privilege::Operator, &digest),
            &values(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(own_invoked.depth(), 2);
        assert_eq!(own_invoked.last_key(), Some("k-own-invoke"));
        assert_ne!(own_invoked, invoked);
        let error = business(
            complete_persisted_attempt(
                &pool,
                &other_scope,
                OWNER,
                &root,
                &encoded_invoked,
                "k-complete",
                &child_contract(3, &digest),
                &outputs(),
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_REVISION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(subflow_step_count(&pool, "run-2", "k-complete").await, 0);
        assert_eq!(run_state(&pool, "run-2").await, other_checkpoint);
        assert_eq!(
            load_persisted(&pool, &other_scope, OWNER, &root).await.unwrap(),
            Some(own_invoked)
        );
        let (done, mapped, transition) = complete_persisted_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_invoked,
            "k-complete",
            &child_contract(3, &digest),
            &outputs(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(done.depth(), 1);
        assert_eq!(mapped["outcome"], json!("ok"));
        assert_eq!(subflow_step_count(&pool, "run-1", "k-complete").await, 1);
        assert_eq!(subflow_step_count(&pool, "run-2", "k-complete").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, checkpoint);
        assert_eq!(run_state(&pool, "run-2").await, other_checkpoint);
    })
    .await;
}

#[tokio::test]
async fn failed_parent_and_stale_child_leave_child_untouched() {
    fixture::with_database_scoped(2, "graph_subflow_k", |pool| async move {
        migrate(&pool).await;
        let scope = prepare(&pool, "run-1").await;
        let digest = pin_digest(&pool, "child", 3).await;
        let approve_digest = pin_digest(&pool, "approve", 1).await;
        let root = root_contract(&approve_digest, Privilege::Administrator);
        let wrong_digest = PgGraphSubflowStore::pin_digest(PINNED_CHILD_CHANGED_DOC).unwrap();
        assert_ne!(wrong_digest, digest);
        let before = run_row(&pool, "run-1").await;
        let checkpoint = run_state(&pool, "run-1").await;
        let child_doc: String = sqlx::query_scalar(
            "SELECT graph_doc::text FROM workflow_graph_revisions \
             WHERE company_id='company-1' AND product='finance' AND workflow='child' AND version=3",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        let child_revisions: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM workflow_graph_revisions \
             WHERE company_id='company-1' AND product='finance' AND workflow='child'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(child_revisions, 1);
        let encoded_root = root_stack(&approve_digest).encode().unwrap();
        let (invoked, transition) = invoke_persisted_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_root,
            "k-invoke",
            &child_contract(3, &digest),
            &child_invocation(3, Privilege::Operator, &digest),
            &values(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(invoked.depth(), 2);
        let encoded_invoked = invoked.encode().unwrap();
        let steps_after_invoke: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM workflow_graph_subflow_steps \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(steps_after_invoke, 1);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-invoke").await, 1);
        assert_eq!(parent_step_count(&pool, "run-1", "k-invoke").await, 0);
        assert_eq!(
            load_persisted(&pool, &scope, OWNER, &root).await.unwrap(),
            Some(invoked.clone())
        );
        let missing = subflow_scope("company-1", "run-999");
        for error in [
            business(
                invoke_persisted_attempt(
                    &pool,
                    &missing,
                    OWNER,
                    &root,
                    &encoded_root,
                    "k-parent-missing-invoke",
                    &child_contract(3, &digest),
                    &child_invocation(3, Privilege::Operator, &digest),
                    &values(),
                )
                .await
                .unwrap_err(),
            ),
            business(
                complete_persisted_attempt(
                    &pool,
                    &missing,
                    OWNER,
                    &root,
                    &encoded_invoked,
                    "k-parent-missing-complete",
                    &child_contract(3, &digest),
                    &outputs(),
                )
                .await
                .unwrap_err(),
            ),
            business(load_persisted(&pool, &missing, OWNER, &root).await.unwrap_err()),
        ] {
            assert_eq!(error.code, "GRAPH_SUBFLOW_RUN_NOT_FOUND");
            assert_eq!(error.kind, FailureKind::NotFound);
        }
        for error in [
            business(
                invoke_persisted_attempt(
                    &pool,
                    &scope,
                    OWNER,
                    &root,
                    &encoded_root,
                    "k-stale-child",
                    &child_contract(99, &digest),
                    &child_invocation(99, Privilege::Operator, &digest),
                    &values(),
                )
                .await
                .unwrap_err(),
            ),
            business(
                invoke_persisted_attempt(
                    &pool,
                    &scope,
                    OWNER,
                    &root,
                    &encoded_root,
                    "k-wrong-digest-child",
                    &child_contract(3, &wrong_digest),
                    &child_invocation(3, Privilege::Operator, &wrong_digest),
                    &values(),
                )
                .await
                .unwrap_err(),
            ),
            business(
                complete_persisted_attempt(
                    &pool,
                    &scope,
                    OWNER,
                    &root,
                    &encoded_invoked,
                    "k-stale-complete",
                    &child_contract(99, &digest),
                    &outputs(),
                )
                .await
                .unwrap_err(),
            ),
            business(
                complete_persisted_attempt(
                    &pool,
                    &scope,
                    OWNER,
                    &root,
                    &encoded_invoked,
                    "k-wrong-digest-complete",
                    &child_contract(3, &wrong_digest),
                    &outputs(),
                )
                .await
                .unwrap_err(),
            ),
        ] {
            assert_eq!(error.code, "GRAPH_SUBFLOW_PIN_MISMATCH");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        assert_eq!(run_state(&pool, "run-1").await, checkpoint);
        assert_eq!(run_row(&pool, "run-1").await, before);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-invoke").await, 1);
        assert_eq!(parent_step_count(&pool, "run-1", "k-invoke").await, 0);
        for key in [
            "k-parent-missing-invoke",
            "k-parent-missing-complete",
            "k-stale-child",
            "k-wrong-digest-child",
            "k-stale-complete",
            "k-wrong-digest-complete",
        ] {
            assert_eq!(subflow_step_count(&pool, "run-1", key).await, 0);
            assert_eq!(parent_step_count(&pool, "run-1", key).await, 0);
        }
        let steps_after_failures: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM workflow_graph_subflow_steps \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(steps_after_failures, steps_after_invoke);
        let child_doc_after: String = sqlx::query_scalar(
            "SELECT graph_doc::text FROM workflow_graph_revisions \
             WHERE company_id='company-1' AND product='finance' AND workflow='child' AND version=3",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(child_doc_after, child_doc);
        let child_revisions_after: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM workflow_graph_revisions \
             WHERE company_id='company-1' AND product='finance' AND workflow='child'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(child_revisions_after, child_revisions);
        assert_eq!(
            load_persisted(&pool, &scope, OWNER, &root).await.unwrap(),
            Some(invoked.clone())
        );
        let (done, mapped, transition) = complete_persisted_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_invoked,
            "k-complete",
            &child_contract(3, &digest),
            &outputs(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(done.depth(), 1);
        assert_eq!(done.revision(), 2);
        assert_eq!(mapped["outcome"], json!("ok"));
        assert_eq!(mapped["finished"], json!(true));
        assert_eq!(subflow_step_count(&pool, "run-1", "k-complete").await, 1);
        assert_eq!(parent_step_count(&pool, "run-1", "k-complete").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, checkpoint);
        assert_eq!(run_row(&pool, "run-1").await, before);
        assert_eq!(
            load_persisted(&pool, &scope, OWNER, &root).await.unwrap(),
            Some(done)
        );
    })
    .await;
}

#[tokio::test]
async fn persisted_child_completes_after_parent_owner_release_and_transfer() {
    fixture::with_database_scoped(2, "graph_subflow_l", |pool| async move {
        migrate(&pool).await;
        let scope = prepare(&pool, "run-1").await;
        let digest = pin_digest(&pool, "child", 3).await;
        let approve_digest = pin_digest(&pool, "approve", 1).await;
        let root = root_contract(&approve_digest, Privilege::Administrator);
        let encoded_root = root_stack(&approve_digest).encode().unwrap();
        let (invoked, transition) = invoke_persisted_attempt(
            &pool,
            &scope,
            OWNER,
            &root,
            &encoded_root,
            "k-invoke",
            &child_contract(3, &digest),
            &child_invocation(3, Privilege::Operator, &digest),
            &values(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(invoked.depth(), 2);
        let loaded = load_persisted(&pool, &scope, OWNER, &root)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(loaded, invoked);
        let encoded_invoked = loaded.encode().unwrap();
        let before_release = run_state(&pool, "run-1").await;
        assert_eq!(before_release.2, "running");
        assert_eq!(before_release.4["status"], json!("running"));
        assert_eq!(subflow_step_count(&pool, "run-1", "k-invoke").await, 1);
        assert_eq!(parent_step_count(&pool, "run-1", "k-invoke").await, 0);
        let now = db_now(&pool).await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            PgGraphRunStore::new()
                .release_lease(&mut tx, &run_scope("run-1"), OWNER, now)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let paused = run_state(&pool, "run-1").await;
        assert_eq!(paused.0, before_release.0);
        assert_eq!(paused.1, before_release.1);
        assert_eq!(paused.2, "paused");
        assert_eq!(paused.3, before_release.3 + 1);
        assert_eq!(paused.4["status"], json!("waiting"));
        assert_eq!(paused.4["currentNode"], json!("s"));
        for error in [
            business(load_persisted(&pool, &scope, OWNER, &root).await.unwrap_err()),
            business(
                complete_persisted_attempt(
                    &pool,
                    &scope,
                    OTHER,
                    &root,
                    &encoded_invoked,
                    "k-complete",
                    &child_contract(3, &digest),
                    &outputs(),
                )
                .await
                .unwrap_err(),
            ),
        ] {
            assert_eq!(error.code, "GRAPH_SUBFLOW_LEASE_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
        assert_eq!(subflow_step_count(&pool, "run-1", "k-complete").await, 0);
        assert_eq!(parent_step_count(&pool, "run-1", "k-complete").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, paused);
        let now = db_now(&pool).await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            PgGraphRunStore::new()
                .acquire_lease(&mut tx, &run_scope("run-1"), OTHER, now, now + 600_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let transferred = run_state(&pool, "run-1").await;
        assert_eq!(transferred.0, paused.0);
        assert_eq!(transferred.1, paused.1 + 1);
        assert_eq!(transferred.2, "running");
        assert_eq!(transferred.3, paused.3 + 1);
        assert_eq!(transferred.4["status"], json!("running"));
        assert_eq!(transferred.4["currentNode"], json!("s"));
        for error in [
            business(load_persisted(&pool, &scope, OWNER, &root).await.unwrap_err()),
            business(
                complete_persisted_attempt(
                    &pool,
                    &scope,
                    OWNER,
                    &root,
                    &encoded_invoked,
                    "k-complete",
                    &child_contract(3, &digest),
                    &outputs(),
                )
                .await
                .unwrap_err(),
            ),
        ] {
            assert_eq!(error.code, "GRAPH_SUBFLOW_LEASE_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
        assert_eq!(subflow_step_count(&pool, "run-1", "k-complete").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, transferred);
        let loaded = load_persisted(&pool, &scope, OTHER, &root)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(loaded, invoked);
        let (done, mapped, transition) = complete_persisted_attempt(
            &pool,
            &scope,
            OTHER,
            &root,
            &encoded_invoked,
            "k-complete",
            &child_contract(3, &digest),
            &outputs(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(done.depth(), 1);
        assert_eq!(done.revision(), 2);
        assert_eq!(done.last_operation(), Some(SubflowOperation::Complete));
        let expected = BTreeMap::from([
            ("outcome".to_owned(), json!("ok")),
            ("finished".to_owned(), json!(true)),
        ]);
        assert_eq!(mapped, expected);
        let popped = done.last_frame().unwrap();
        assert_eq!(popped.workflow_id(), "child");
        assert_eq!(popped.version(), 3);
        assert_eq!(popped.digest(), digest.as_str());
        assert_eq!(subflow_step_count(&pool, "run-1", "k-invoke").await, 1);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-complete").await, 1);
        assert_eq!(parent_step_count(&pool, "run-1", "k-invoke").await, 0);
        assert_eq!(parent_step_count(&pool, "run-1", "k-complete").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, transferred);
        let (replayed, mapped_again, transition) = complete_persisted_attempt(
            &pool,
            &scope,
            OTHER,
            &root,
            &encoded_invoked,
            "k-complete",
            &child_contract(3, &digest),
            &outputs(),
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Replayed);
        assert_eq!(replayed, done);
        assert_eq!(mapped_again, expected);
        let error = business(
            invoke_persisted_attempt(
                &pool,
                &scope,
                OTHER,
                &root,
                &encoded_root,
                "k-invoke",
                &child_contract(3, &digest),
                &child_invocation(3, Privilege::Operator, &digest),
                &values(),
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_SUBFLOW_REVISION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-invoke").await, 1);
        assert_eq!(subflow_step_count(&pool, "run-1", "k-complete").await, 1);
        assert_eq!(parent_step_count(&pool, "run-1", "k-invoke").await, 0);
        assert_eq!(parent_step_count(&pool, "run-1", "k-complete").await, 0);
        assert_eq!(run_state(&pool, "run-1").await, transferred);
        assert_eq!(
            load_persisted(&pool, &scope, OTHER, &root).await.unwrap(),
            Some(done)
        );
    })
    .await;
}
