use super::*;
use crate::agent_supplementary_menu::ApprovedByScope;
use crate::finance_journal_detail_http::FinanceJournalReadScopeHeaders;
use crate::workspace_publication::{
    TrustedWorkspacePublisher, WorkspacePublicationLookup, WorkspacePublicationService,
};
#[path = "../../support/finance/review-composition.rs"]
mod review;
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_agent_server::public::supplementary_menu::{
    MenuDefinition, MenuDefinitionState, MenuHumanDecision, MenuPublishGate, MenuPublishGateReason,
    MenuPublishInput, MenuPublishOutcome, PgSupplementaryMenu, SupplementaryMenuPorts,
    permission_impact, publish_initial_menu_definition,
};
use erpx_agent_server::public::workspace_revision::{
    DocumentNode, PageDocument, PgWorkspaceRevision, WorkspaceActivePointer, WorkspaceDocument,
    WorkspaceRevisionInsert, WorkspaceRevisionRecord,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, PgTransactionError, PgUnitOfWork, PoolLimits, TransactionOptions,
    connect_pool,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use serde_json::{Value, json};
use sqlx::postgres::PgConnectOptions;
use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;
use tower::ServiceExt;

const HOST: &str = "acme.example.test";
const HOLDING_SLUG: &str = "acme";
const COMPANY: &str = "company";
const MENU: &str = "menu-shift-record";
const WORKSPACE: &str = "workspace-shift";
const AUTHOR: &str = "editor-1";
const PUBLISH_PATH: &str =
    "/api/v1/holdings/acme/workspaces/workspace-shift/publications";
const ROLLBACK_PATH: &str = "/api/v1/holdings/acme/workspaces/workspace-shift/rollbacks";
fn require_admin_url() {
    std::env::var("ERPX_TEST_ADMIN_URL")
        .expect("ERPX_TEST_ADMIN_URL required for workspace-publication-http integration tests");
}

fn approved_set() -> BTreeSet<String> {
    ["shift.note".to_owned(), "shift.hours".to_owned()]
        .into_iter()
        .collect()
}

fn node(id: &str, component: &str) -> DocumentNode {
    DocumentNode {
        id: id.to_owned(),
        component: component.to_owned(),
        field: None,
        label: None,
        text: None,
        props: BTreeMap::new(),
        children: Vec::new(),
    }
}

fn field_node(id: &str, field: &str) -> DocumentNode {
    let mut value = node(id, "menu_field_value");
    value.field = Some(field.to_owned());
    value.label = Some("Note".to_owned());
    value
}

fn document(version: i64) -> WorkspaceDocument {
    let mut section = node("node-main", "section");
    section.children = vec![field_node("node-note", "note"), node("node-intro", "text")];
    WorkspaceDocument {
        id: WORKSPACE.to_owned(),
        company_id: COMPANY.to_owned(),
        title: "Shift workspace".to_owned(),
        version,
        state: MenuDefinitionState::Draft,
        menu_id: MENU.to_owned(),
        pages: vec![PageDocument {
            id: "page-main".to_owned(),
            title: "Main".to_owned(),
            route: "ext/shift-record".to_owned(),
            children: vec![section],
        }],
    }
}

fn published(version: i64) -> WorkspaceDocument {
    let mut value = document(version);
    value.state = MenuDefinitionState::Published;
    value
}

async fn assert_migrated(pool: &DatabasePool) {
    for (id, module, label) in [
        ("agent.menu.publish", "agent", "Publish supplementary menus"),
        (
            "agent.menu.organization_approve",
            "agent",
            "Approve agent menu organization changes",
        ),
        (
            "organization.manage",
            "organization",
            "Manage organization and approval templates",
        ),
    ] {
        let row: Option<(String, String, String, String, String)> = sqlx::query_as(
            "SELECT definition->>'id',definition->>'availability',definition->>'namespace',definition->>'module',definition->>'label' FROM public.iam_permissions WHERE id=$1",
        )
        .bind(id)
        .fetch_optional(pool.raw())
        .await
        .unwrap();
        let (found, availability, namespace, found_module, found_label) =
            row.unwrap_or_else(|| panic!("migrated permission missing: {id}"));
        assert_eq!(found, id);
        assert_eq!(availability, "live");
        assert_eq!(namespace, "customer");
        assert_eq!(found_module, module);
        assert_eq!(found_label, label);
    }
}

async fn seed_principals(pool: &DatabasePool) {
    assert_migrated(pool).await;
    sqlx::raw_sql(
        "INSERT INTO public.iam_permissions VALUES('auditors','{\"id\":\"auditors\",\"label\":\"Auditors\",\"module\":\"agent\",\"roles\":[],\"conditions\":[],\"risk\":\"privileged\",\"availability\":\"live\",\"namespace\":\"customer\"}');\
         INSERT INTO public.iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES('company','editor-1','local:editor-1',NULL,'active','local',1),('company','author-1','local:author-1',NULL,'active','local',1),('company','fixture-a','local:fixture-a',NULL,'active','local',1);\
         INSERT INTO public.assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES('assignment-editor-1','editor-1','custom_finance_review','[\"agent\"]','company',0,9999999999999,1,'holding'),('assignment-author-1','author-1','custom_finance_review','[\"agent\"]','company',0,9999999999999,1,'holding')",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    let widened = sqlx::query(
        "UPDATE public.assignments SET valid_from=0,valid_until=9999999999999 WHERE id='finance-fixture-a'",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    assert_eq!(widened.rows_affected(), 1);
}

async fn set_permission(pool: &DatabasePool, permission: &str, add: bool) {
    let mut tx = pool.raw().begin().await.unwrap();
    let current: i32 = sqlx::query_scalar(
        "SELECT published_revision FROM public.iam_roles WHERE company_id='*' AND id='custom_finance_review' FOR UPDATE",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let stored: Value = sqlx::query_scalar(
        "SELECT permissions_json FROM public.iam_role_revisions WHERE company_id='*' AND role_id='custom_finance_review' AND revision=$1",
    )
    .bind(current)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let mut permissions: Vec<String> = stored
        .as_array()
        .expect("role permissions_json must be an array")
        .iter()
        .filter_map(|value| value.as_str().map(str::to_owned))
        .collect();
    if permissions.iter().any(|value| value == permission) == add {
        tx.commit().await.unwrap();
        return;
    }
    if add {
        permissions.push(permission.to_owned());
    } else {
        permissions.retain(|value| value != permission);
    }
    let next = current + 1;
    let inserted = sqlx::query(
        "INSERT INTO public.iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) SELECT '*','custom_finance_review',$1,$2::jsonb,v.grantable_json,v.scopes_json,'synthetic-fixture',0 FROM public.iam_role_revisions v WHERE v.company_id='*' AND v.role_id='custom_finance_review' AND v.revision=$3",
    )
    .bind(next)
    .bind(serde_json::to_string(&permissions).unwrap())
    .bind(current)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(inserted.rows_affected(), 1);
    let published = sqlx::query(
        "UPDATE public.iam_roles SET published_revision=$2 WHERE company_id='*' AND id='custom_finance_review' AND published_revision=$1",
    )
    .bind(current)
    .bind(next)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(published.rows_affected(), 1);
    tx.commit().await.unwrap();
}

async fn grant(pool: &DatabasePool, permissions: &[&str]) {
    for permission in permissions {
        set_permission(pool, permission, true).await;
    }
}

async fn revoke(pool: &DatabasePool, permissions: &[&str]) {
    for permission in permissions {
        set_permission(pool, permission, false).await;
    }
}

fn draft_json() -> Value {
    json!({
        "id": MENU,
        "companyId": COMPANY,
        "title": "Shift record",
        "version": 1,
        "state": "draft",
        "storage": {"collection": "ext_shift_records"},
        "fields": [
            {"name": "note", "label": "Note", "kind": "text", "required": true, "extensionField": "shift.note", "audience": ["managers"]},
            {"name": "hours", "label": "Hours", "kind": "number", "required": false, "extensionField": "shift.hours"}
        ]
    })
}

fn menu_input(
    decision: MenuHumanDecision,
    actor_id: &str,
    organization_approver: bool,
) -> MenuPublishInput {
    MenuPublishInput {
        draft: draft_json(),
        approved_extension_fields: approved_set(),
        decision,
        actor_id: Some(actor_id.to_owned()),
        has_publish_permission: true,
        version_in_use: 0,
        approver_roles: BTreeSet::new(),
        organization_approver,
        author_id: None,
    }
}

async fn bootstrap_menu(pool: &DatabasePool) {
    for (decision, actor, organization) in [
        (MenuHumanDecision::SentForReview, "author-1", false),
        (MenuHumanDecision::PublishApproved, AUTHOR, true),
    ] {
        let value = menu_input(decision, actor, organization);
        PgUnitOfWork::new(pool.clone())
            .run::<MenuPublishGate, BusinessError, _>(
                TransactionOptions::default(),
                move |connection| {
                    let value = value.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(connection);
                        publish_initial_menu_definition(&mut ports, &value).await
                    })
                },
            )
            .await
            .unwrap();
    }
}

async fn insert_document(pool: &DatabasePool, value: WorkspaceDocument) {
    let record = WorkspaceRevisionRecord {
        created_at: 1_700_000_000 + value.version,
        document: value,
        created_by: AUTHOR.to_owned(),
    };
    let approved = approved_set();
    let inserted: WorkspaceRevisionInsert = PgUnitOfWork::new(pool.clone())
        .run::<WorkspaceRevisionInsert, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let record = record.clone();
                let approved = approved.clone();
                Box::pin(async move {
                    let mut ports = PgWorkspaceRevision::new(connection);
                    ports.insert_revision(&record, &approved).await
                })
            },
        )
        .await
        .unwrap();
    assert_eq!(inserted, WorkspaceRevisionInsert::Inserted);
}

async fn active_pointer(pool: &DatabasePool) -> Option<WorkspaceActivePointer> {
    PgUnitOfWork::new(pool.clone())
        .run::<Option<WorkspaceActivePointer>, BusinessError, _>(
            TransactionOptions::default(),
            |connection| {
                Box::pin(async move {
                    let mut ports = PgWorkspaceRevision::new(connection);
                    ports.active(COMPANY, WORKSPACE).await
                })
            },
        )
        .await
        .unwrap()
}

async fn assert_pointer(pool: &DatabasePool, version: i64, pointer_version: i64) {
    let pointer = active_pointer(pool).await.expect("active pointer");
    assert_eq!(
        (pointer.version, pointer.pointer_version),
        (version, pointer_version)
    );
}

async fn fetch_menu(pool: &DatabasePool) -> MenuDefinition {
    PgUnitOfWork::new(pool.clone())
        .run::<Option<MenuDefinition>, BusinessError, _>(
            TransactionOptions::default(),
            |connection| {
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    ports.published(MENU, COMPANY).await
                })
            },
        )
        .await
        .unwrap()
        .expect("published menu")
}

fn publications(pool: &DatabasePool) -> Arc<WorkspacePublicationService> {
    let mut scoped = ApprovedByScope::new();
    scoped.insert(
        (HOLDING_SLUG.to_owned(), COMPANY.to_owned()),
        approved_set(),
    );
    Arc::new(WorkspacePublicationService::new(
        [(HOLDING_SLUG.to_owned(), pool.clone())],
        scoped,
    ))
}

fn app(p: &review::Prepared, service: Arc<WorkspacePublicationService>) -> Router {
    let policy = review::account::fixture::account::policy();
    let target = WorkspacePublicationRegistration::new(
        HOST.to_owned(),
        HOLDING_SLUG.to_owned(),
        HoldingId::new("h001").unwrap(),
        CompanyId::new(COMPANY).unwrap(),
        p.authorizer.clone(),
        service,
        p.system.scenario.clock.clone(),
    )
    .into_target()
    .unwrap();
    workspace_publication_http_router(
        Arc::new(policy),
        Arc::new(FinanceJournalReadScopeHeaders),
        vec![target],
    )
    .unwrap()
}

fn request(token: Option<&str>, path: &str, payload: String) -> Request<Body> {
    let mut builder = Request::builder()
        .method("POST")
        .uri(path)
        .header("host", HOST)
        .header("origin", "https://acme.example.test")
        .header("content-type", "application/json")
        .header("x-erpx-context-company", COMPANY)
        .header("x-erpx-context-assignment", "finance-fixture-a")
        .header("x-erpx-context-revision", "7")
        .header("x-erpx-context-assignment-version", "3");
    if let Some(token) = token {
        builder = builder.header("cookie", format!("__Host-erpx-product={token}"));
    }
    builder.body(Body::from(payload)).unwrap()
}

fn payload(candidate_version: i64, expected_pointer_version: i64) -> String {
    format!(
        r#"{{"candidateVersion":{candidate_version},"expectedPointerVersion":{expected_pointer_version}}}"#
    )
}

async fn call(app: &Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

fn err_code(value: &Value) -> &str {
    value["error"]["code"].as_str().unwrap()
}

fn gate_for(
    published: &MenuDefinition,
    draft: &MenuDefinition,
    decision: MenuHumanDecision,
    outcome: MenuPublishOutcome,
    actor: Option<&str>,
) -> MenuPublishGate {
    MenuPublishGate {
        assessment: permission_impact(published, draft).unwrap().assessment,
        decision,
        actor_id: actor.map(str::to_owned),
        has_publish_permission: true,
        version_in_use: published.version,
        outcome,
        reason: MenuPublishGateReason::ApprovedToPublish,
    }
}

async fn put_pending(pool: &DatabasePool, draft: &MenuDefinition, gate: &MenuPublishGate) {
    sqlx::query(
        "INSERT INTO public.supplementary_menu_pending_review(company_id,menu_id,draft_version,definition_json,gate_json,actor_id,decision,created_at,updated_at) VALUES($1,$2,$3,$4::jsonb,$5::jsonb,$6,$7,1800000000000,1800000000000) ON CONFLICT(company_id,menu_id) DO UPDATE SET draft_version=EXCLUDED.draft_version,definition_json=EXCLUDED.definition_json,gate_json=EXCLUDED.gate_json,actor_id=EXCLUDED.actor_id,decision=EXCLUDED.decision,updated_at=EXCLUDED.updated_at",
    )
    .bind(COMPANY)
    .bind(MENU)
    .bind(draft.version)
    .bind(serde_json::to_string(draft).unwrap())
    .bind(serde_json::to_string(gate).unwrap())
    .bind(gate.actor_id.as_deref())
    .bind(gate.decision.as_str())
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn http_publishes_rolls_back_and_rejects_stale_and_unauthorized() {
    require_admin_url();
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed_principals(&p.pool).await;
        grant(&p.pool, &["agent.menu.publish"]).await;
        bootstrap_menu(&p.pool).await;
        let doc1 = published(1);
        let mut doc2 = published(2);
        doc2.title = "Shift boards".to_owned();
        let hash1 = doc1.content_hash();
        let hash2 = doc2.content_hash();
        insert_document(&p.pool, doc1).await;
        insert_document(&p.pool, doc2).await;
        let app = app(&p, publications(&p.pool));
        let token = p.maker_token.expose().to_owned();

        let (status, value) = call(&app, request(None, PUBLISH_PATH, payload(1, 0))).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{value}");
        assert!(active_pointer(&p.pool).await.is_none());

        let garbage = "a".repeat(64);
        let (status, value) =
            call(&app, request(Some(&garbage), PUBLISH_PATH, payload(1, 0))).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{value}");
        assert!(active_pointer(&p.pool).await.is_none());

        let forged = r#"{"candidateVersion":1,"expectedPointerVersion":0,"actorId":"fixture-a"}"#
            .to_owned();
        let (status, value) = call(&app, request(Some(&token), PUBLISH_PATH, forged)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{value}");
        assert_eq!(err_code(&value), "WORKSPACE_PUBLICATION_HTTP_INVALID");
        assert!(active_pointer(&p.pool).await.is_none());

        let mut mismatched = request(Some(&token), PUBLISH_PATH, payload(1, 0));
        mismatched
            .headers_mut()
            .insert("x-erpx-context-user", "fixture-b".parse().unwrap());
        let (status, value) = call(&app, mismatched).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{value}");
        assert_eq!(err_code(&value), "WORKSPACE_PUBLICATION_ACTOR_FORBIDDEN");
        assert!(active_pointer(&p.pool).await.is_none());

        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(1, 0))).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(value["data"]["companyId"], COMPANY);
        assert_eq!(value["data"]["workspaceId"], WORKSPACE);
        assert_eq!(value["data"]["menuId"], MENU);
        assert_eq!(value["data"]["candidateVersion"], 1);
        assert_eq!(value["data"]["candidateHash"], hash1);
        assert_eq!(value["data"]["baselineVersion"], 1);
        assert_eq!(value["data"]["pointerVersion"], 1);
        assert_eq!(value["data"]["actorId"], "fixture-a");
        assert_pointer(&p.pool, 1, 1).await;

        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(2, 1))).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(value["data"]["candidateVersion"], 2);
        assert_eq!(value["data"]["candidateHash"], hash2);
        assert_eq!(value["data"]["baselineHash"], hash1);
        assert_eq!(value["data"]["pointerVersion"], 2);
        assert_pointer(&p.pool, 2, 2).await;

        let (status, value) =
            call(&app, request(Some(&token), ROLLBACK_PATH, payload(1, 2))).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{value}");
        assert_eq!(err_code(&value), "WORKSPACE_PUBLICATION_NOT_AUTHORIZED");
        assert_pointer(&p.pool, 2, 2).await;

        grant(&p.pool, &["agent.menu.organization_approve", "organization.manage"]).await;
        let (status, value) =
            call(&app, request(Some(&token), ROLLBACK_PATH, payload(1, 2))).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(value["data"]["candidateVersion"], 1);
        assert_eq!(value["data"]["candidateHash"], hash1);
        assert_eq!(value["data"]["baselineVersion"], 2);
        assert_eq!(value["data"]["baselineHash"], hash2);
        assert_eq!(value["data"]["pointerVersion"], 3);
        assert_pointer(&p.pool, 1, 3).await;

        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(2, 1))).await;
        assert_eq!(status, StatusCode::CONFLICT, "{value}");
        assert_eq!(err_code(&value), "WORKSPACE_PUBLICATION_STALE_POINTER");
        assert_pointer(&p.pool, 1, 3).await;

        let (status, value) =
            call(&app, request(Some(&token), ROLLBACK_PATH, payload(1, 2))).await;
        assert_eq!(status, StatusCode::CONFLICT, "{value}");
        assert_eq!(err_code(&value), "WORKSPACE_PUBLICATION_STALE_POINTER");
        assert_pointer(&p.pool, 1, 3).await;
    })
    .await;
}

#[tokio::test]
async fn http_rejects_schema_direction_and_menu_negatives() {
    require_admin_url();
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed_principals(&p.pool).await;
        grant(&p.pool, &["agent.menu.publish"]).await;
        bootstrap_menu(&p.pool).await;
        let mut doc2 = published(2);
        doc2.title = "Shift boards".to_owned();
        let mut doc3 = published(3);
        doc3.title = "Shift boards archive".to_owned();
        let draft4 = document(4);
        insert_document(&p.pool, published(1)).await;
        insert_document(&p.pool, doc2.clone()).await;
        insert_document(&p.pool, doc3).await;
        insert_document(&p.pool, draft4).await;
        let app = app(&p, publications(&p.pool));
        let token = p.maker_token.expose().to_owned();

        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(1, 0))).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(2, 1))).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_pointer(&p.pool, 2, 2).await;

        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(4, 2))).await;
        assert_eq!(status, StatusCode::CONFLICT, "{value}");
        assert_eq!(err_code(&value), "WORKSPACE_PUBLICATION_NOT_PUBLISHED");
        assert_pointer(&p.pool, 2, 2).await;

        let (status, value) =
            call(&app, request(Some(&token), ROLLBACK_PATH, payload(99, 2))).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{value}");
        assert_eq!(err_code(&value), "WORKSPACE_PUBLICATION_NOT_FOUND");
        assert_pointer(&p.pool, 2, 2).await;

        let (status, value) =
            call(&app, request(Some(&token), ROLLBACK_PATH, payload(3, 2))).await;
        assert_eq!(status, StatusCode::CONFLICT, "{value}");
        assert_eq!(err_code(&value), "WORKSPACE_PUBLICATION_NOT_A_ROLLBACK");
        assert_pointer(&p.pool, 2, 2).await;

        let (status, value) =
            call(&app, request(Some(&token), ROLLBACK_PATH, payload(2, 2))).await;
        assert_eq!(status, StatusCode::CONFLICT, "{value}");
        assert_eq!(err_code(&value), "WORKSPACE_PUBLICATION_NOT_A_ROLLBACK");
        assert_pointer(&p.pool, 2, 2).await;

        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(1, 2))).await;
        assert_eq!(status, StatusCode::CONFLICT, "{value}");
        assert_eq!(
            err_code(&value),
            "WORKSPACE_PUBLICATION_VERSION_NOT_ADVANCING"
        );
        assert_pointer(&p.pool, 2, 2).await;

        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(3, 2))).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_pointer(&p.pool, 3, 3).await;

        let mut gone = published(6);
        gone.pages[0].children[0].children[0].field = Some("gone".to_owned());
        sqlx::query(
            "INSERT INTO public.workspace_document_revisions(company_id,workspace_id,menu_id,version,state,content_hash,document_json,created_by,created_at) VALUES($1,$2,$3,$4,$5,$6,$7::jsonb,$8,$9)",
        )
        .bind(COMPANY)
        .bind(WORKSPACE)
        .bind(MENU)
        .bind(6)
        .bind("published")
        .bind(gone.content_hash())
        .bind(serde_json::to_string(&gone).unwrap())
        .bind(AUTHOR)
        .bind(1_700_000_006)
        .execute(p.pool.raw())
        .await
        .unwrap();
        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(6, 3))).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{value}");
        assert_eq!(err_code(&value), "WORKSPACE_DOCUMENT_UNKNOWN_FIELD");
        assert_pointer(&p.pool, 3, 3).await;

        let mut orphan = published(5);
        orphan.menu_id = "menu-missing".to_owned();
        sqlx::query(
            "INSERT INTO public.workspace_document_revisions(company_id,workspace_id,menu_id,version,state,content_hash,document_json,created_by,created_at) VALUES($1,$2,$3,$4,$5,$6,$7::jsonb,$8,$9)",
        )
        .bind(COMPANY)
        .bind(WORKSPACE)
        .bind("menu-missing")
        .bind(5)
        .bind("published")
        .bind(orphan.content_hash())
        .bind(serde_json::to_string(&orphan).unwrap())
        .bind(AUTHOR)
        .bind(1_700_000_005)
        .execute(p.pool.raw())
        .await
        .unwrap();
        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(5, 3))).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{value}");
        assert_eq!(err_code(&value), "WORKSPACE_PUBLICATION_MENU_NOT_FOUND");
        assert_pointer(&p.pool, 3, 3).await;

        sqlx::query(
            "UPDATE public.supplementary_menu_published SET definition_json=jsonb_set(definition_json,'{state}','\"draft\"') WHERE company_id=$1 AND menu_id=$2",
        )
        .bind(COMPANY)
        .bind(MENU)
        .execute(p.pool.raw())
        .await
        .unwrap();
        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(3, 3))).await;
        assert_eq!(status, StatusCode::CONFLICT, "{value}");
        assert_eq!(err_code(&value), "WORKSPACE_DOCUMENT_MENU_NOT_PUBLISHED");
        assert_pointer(&p.pool, 3, 3).await;
    })
    .await;
}

#[tokio::test]
async fn http_reapproval_routes_for_structural_and_widened_candidates() {
    require_admin_url();
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed_principals(&p.pool).await;
        grant(&p.pool, &["agent.menu.publish"]).await;
        bootstrap_menu(&p.pool).await;
        let mut structural = published(2);
        structural.pages[0].children[0].children[0].field = Some("hours".to_owned());
        let mut widened_doc = structural.clone();
        widened_doc.version = 3;
        widened_doc.title = "Shift boards".to_owned();
        insert_document(&p.pool, published(1)).await;
        insert_document(&p.pool, structural).await;
        insert_document(&p.pool, widened_doc).await;
        let app = app(&p, publications(&p.pool));
        let token = p.maker_token.expose().to_owned();

        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(1, 0))).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_pointer(&p.pool, 1, 1).await;

        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(2, 1))).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{value}");
        assert_eq!(err_code(&value), "WORKSPACE_PUBLICATION_NOT_AUTHORIZED");
        assert_pointer(&p.pool, 1, 1).await;

        grant(&p.pool, &["agent.menu.organization_approve"]).await;
        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(2, 1))).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{value}");
        assert_eq!(err_code(&value), "WORKSPACE_REVISION_NOT_AUTHORIZED");
        assert_pointer(&p.pool, 1, 1).await;

        revoke(&p.pool, &["agent.menu.organization_approve"]).await;
        grant(&p.pool, &["organization.manage"]).await;
        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(2, 1))).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{value}");
        assert_eq!(err_code(&value), "WORKSPACE_PUBLICATION_NOT_AUTHORIZED");
        assert_pointer(&p.pool, 1, 1).await;

        grant(&p.pool, &["agent.menu.organization_approve"]).await;
        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(2, 1))).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_pointer(&p.pool, 2, 2).await;

        let published_menu = fetch_menu(&p.pool).await;
        let mut draft_menu = published_menu.clone();
        draft_menu.version = 2;
        draft_menu.state = MenuDefinitionState::Draft;
        draft_menu.fields[0].audience.push("auditors".to_owned());

        let denied = gate_for(
            &published_menu,
            &draft_menu,
            MenuHumanDecision::PublishDenied,
            MenuPublishOutcome::Denied,
            Some(AUTHOR),
        );
        put_pending(&p.pool, &draft_menu, &denied).await;
        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(3, 2))).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{value}");
        assert_eq!(err_code(&value), "WORKSPACE_PUBLICATION_NOT_AUTHORIZED");
        assert_pointer(&p.pool, 2, 2).await;

        let unapproved = gate_for(
            &published_menu,
            &draft_menu,
            MenuHumanDecision::SentForReview,
            MenuPublishOutcome::RequiresReview,
            Some(AUTHOR),
        );
        put_pending(&p.pool, &draft_menu, &unapproved).await;
        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(3, 2))).await;
        assert_eq!(status, StatusCode::CONFLICT, "{value}");
        assert_eq!(
            err_code(&value),
            "WORKSPACE_PUBLICATION_REAPPROVAL_REQUIRED"
        );
        assert_pointer(&p.pool, 2, 2).await;

        let mut stale = gate_for(
            &published_menu,
            &draft_menu,
            MenuHumanDecision::PublishApproved,
            MenuPublishOutcome::Allowed,
            Some("fixture-a"),
        );
        stale.assessment.published_version = 99;
        stale.version_in_use = 99;
        put_pending(&p.pool, &draft_menu, &stale).await;
        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(3, 2))).await;
        assert_eq!(status, StatusCode::CONFLICT, "{value}");
        assert_eq!(err_code(&value), "WORKSPACE_PUBLICATION_STALE_APPROVAL");
        assert_pointer(&p.pool, 2, 2).await;

        grant(&p.pool, &["auditors"]).await;
        let fresh = gate_for(
            &published_menu,
            &draft_menu,
            MenuHumanDecision::PublishApproved,
            MenuPublishOutcome::Allowed,
            Some("fixture-a"),
        );
        put_pending(&p.pool, &draft_menu, &fresh).await;
        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(3, 2))).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_pointer(&p.pool, 3, 3).await;
    })
    .await;
}

#[tokio::test]
async fn http_concurrent_publish_serializes_on_pointer() {
    require_admin_url();
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed_principals(&p.pool).await;
        grant(&p.pool, &["agent.menu.publish"]).await;
        bootstrap_menu(&p.pool).await;
        let mut doc2 = published(2);
        doc2.title = "Shift boards".to_owned();
        insert_document(&p.pool, published(1)).await;
        insert_document(&p.pool, doc2).await;
        let app = app(&p, publications(&p.pool));
        let token = p.maker_token.expose().to_owned();

        let first = request(Some(&token), PUBLISH_PATH, payload(1, 0));
        let second = request(Some(&token), PUBLISH_PATH, payload(1, 0));
        let (left, right) = tokio::join!(
            app.clone().oneshot(first),
            app.clone().oneshot(second)
        );
        let mut results = Vec::new();
        for response in [left.unwrap(), right.unwrap()] {
            let status = response.status();
            let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
            results.push((status, serde_json::from_slice(&bytes).unwrap()));
        }
        let mut statuses: Vec<u16> = results.iter().map(|(status, _)| status.as_u16()).collect();
        statuses.sort_unstable();
        assert_eq!(statuses, [200, 409]);
        let loser = results
            .iter()
            .find(|(status, _)| *status == StatusCode::CONFLICT)
            .unwrap();
        assert_eq!(
            err_code(&loser.1),
            "WORKSPACE_PUBLICATION_STALE_POINTER"
        );
        let winner = results
            .iter()
            .find(|(status, _)| *status == StatusCode::OK)
            .unwrap();
        assert_eq!(winner.1["data"]["pointerVersion"], 1);
        assert_pointer(&p.pool, 1, 1).await;

        let first = request(Some(&token), PUBLISH_PATH, payload(2, 1));
        let second = request(Some(&token), PUBLISH_PATH, payload(2, 1));
        let (left, right) = tokio::join!(
            app.clone().oneshot(first),
            app.clone().oneshot(second)
        );
        let mut results = Vec::new();
        for response in [left.unwrap(), right.unwrap()] {
            let status = response.status();
            let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
            results.push((status, serde_json::from_slice(&bytes).unwrap()));
        }
        let mut statuses: Vec<u16> = results.iter().map(|(status, _)| status.as_u16()).collect();
        statuses.sort_unstable();
        assert_eq!(statuses, [200, 409]);
        let loser = results
            .iter()
            .find(|(status, _)| *status == StatusCode::CONFLICT)
            .unwrap();
        assert_eq!(
            err_code(&loser.1),
            "WORKSPACE_PUBLICATION_STALE_POINTER"
        );
        let winner = results
            .iter()
            .find(|(status, _)| *status == StatusCode::OK)
            .unwrap();
        assert_eq!(winner.1["data"]["pointerVersion"], 2);
        assert_pointer(&p.pool, 2, 2).await;
    })
    .await;
}

#[tokio::test]
#[ignore = "requires operator pre-provisioned restricted app role via ERPX_TEST_PUBLICATION_APP_URL with CONNECT/TEMPORARY and public-schema DML grants on the leased database; fixture provides no such role and this case performs no role mutation; unverified until run with --ignored"]
async fn http_restricted_role_and_poisoned_search_path() {
    require_admin_url();
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed_principals(&p.pool).await;
        grant(&p.pool, &["agent.menu.publish"]).await;
        bootstrap_menu(&p.pool).await;
        let mut doc2 = published(2);
        doc2.title = "Shift boards".to_owned();
        insert_document(&p.pool, published(1)).await;
        insert_document(&p.pool, doc2).await;

        let db: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(p.pool.raw())
            .await
            .unwrap();
        let app_url = std::env::var("ERPX_TEST_PUBLICATION_APP_URL")
            .expect("ERPX_TEST_PUBLICATION_APP_URL required for the ignored restricted-role case");
        let options = PgConnectOptions::from_str(&app_url)
            .expect("invalid ERPX_TEST_PUBLICATION_APP_URL")
            .database(&db);
        assert_eq!(options.get_host(), "127.0.0.1");
        assert!(matches!(options.get_port(), 5432 | 49152));
        assert_ne!(options.get_username(), "erpx_test_admin");
        let expected_role = options.get_username().to_owned();
        let restricted = connect_pool(
            &DatabaseConfig::from_options(options).unwrap(),
            PoolLimits {
                max_connections: 1,
                acquire_timeout: Duration::from_secs(30),
            },
        )
        .await
        .unwrap();
        let role: String = sqlx::query_scalar("SELECT current_user::text")
            .fetch_one(restricted.raw())
            .await
            .unwrap();
        assert_eq!(role, expected_role);

        let app = app(&p, publications(&restricted));
        let token = p.maker_token.expose().to_owned();
        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(1, 0))).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_pointer(&p.pool, 1, 1).await;

        {
            let mut conn = restricted.raw().acquire().await.unwrap();
            sqlx::query(
                "CREATE TEMP TABLE assignments(company_id text,user_id text,revoked_at bigint,scope_kind text,id text,role text)",
            )
            .execute(&mut *conn)
            .await
            .unwrap();
        }
        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(2, 1))).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{value}");
        assert_eq!(err_code(&value), "WORKSPACE_PUBLICATION_NOT_AUTHORIZED");
        assert_pointer(&p.pool, 1, 1).await;

        {
            let mut conn = restricted.raw().acquire().await.unwrap();
            sqlx::query("DROP TABLE IF EXISTS pg_temp.assignments")
                .execute(&mut *conn)
                .await
                .unwrap();
        }
        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(2, 1))).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_pointer(&p.pool, 2, 2).await;
        restricted.close().await;
    })
    .await;
}

async fn mint_publisher(p: &review::Prepared, slug: &str) -> TrustedWorkspacePublisher {
    let slug = slug.to_owned();
    let minted = p
        .authorizer
        .execute(
            HOST,
            p.maker.clone(),
            p.maker_selection.clone(),
            publication_access(),
            move |_connection, current| {
                let slug = slug.clone();
                Box::pin(async move {
                    Ok(TrustedWorkspacePublisher::from_context(current, slug))
                })
            },
        )
        .await;
    match minted {
        Ok(port) => port,
        Err(PgTransactionError::Business(error)) => panic!("mint publisher: {error:?}"),
        Err(error) => panic!("mint publisher: {error:?}"),
    }
}

#[tokio::test]
async fn service_lookup_negatives() {
    require_admin_url();
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed_principals(&p.pool).await;
        grant(&p.pool, &["agent.menu.publish"]).await;
        bootstrap_menu(&p.pool).await;
        insert_document(&p.pool, published(1)).await;
        insert_document(&p.pool, published(2)).await;
        let app = app(&p, publications(&p.pool));
        let token = p.maker_token.expose().to_owned();
        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(1, 0))).await;
        assert_eq!(status, StatusCode::OK, "{value}");

        let service = publications(&p.pool);
        let now = p.system.scenario.clock.now().get();
        let mut port = mint_publisher(&p, HOLDING_SLUG).await;
        let lookup = |revision: i64, menu_id: &str| WorkspacePublicationLookup {
            workspace_id: WORKSPACE.to_owned(),
            menu_id: menu_id.to_owned(),
            revision,
            now,
        };

        let current = service
            .current_approved_publication(&mut port, &lookup(1, MENU))
            .await
            .unwrap()
            .expect("current approved publication");
        assert_eq!(current.revision, 1);
        assert_eq!(current.pointer_version, 1);

        let stale = service
            .current_approved_publication(&mut port, &lookup(2, MENU))
            .await
            .unwrap();
        assert!(stale.is_none());

        let mismatched = service
            .current_approved_publication(&mut port, &lookup(1, "menu-other"))
            .await
            .unwrap();
        assert!(mismatched.is_none());

        let mut scoped = ApprovedByScope::new();
        scoped.insert(
            (HOLDING_SLUG.to_owned(), COMPANY.to_owned()),
            BTreeSet::new(),
        );
        let revoked = WorkspacePublicationService::new(
            [(HOLDING_SLUG.to_owned(), p.pool.clone())],
            scoped,
        );
        let revoked_result = revoked
            .current_approved_publication(&mut port, &lookup(1, MENU))
            .await
            .unwrap();
        assert!(revoked_result.is_none());

        let mut unknown = mint_publisher(&p, "no-such-holding").await;
        let error = service
            .current_approved_publication(&mut unknown, &lookup(1, MENU))
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PUBLICATION_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    })
    .await;
}

#[tokio::test]
async fn http_rejects_wrong_origin_and_revoked_assignment_or_permission() {
    require_admin_url();
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed_principals(&p.pool).await;
        grant(&p.pool, &["agent.menu.publish"]).await;
        bootstrap_menu(&p.pool).await;
        let mut doc2 = published(2);
        doc2.title = "Shift boards".to_owned();
        insert_document(&p.pool, published(1)).await;
        insert_document(&p.pool, doc2).await;
        let app = app(&p, publications(&p.pool));
        let token = p.maker_token.expose().to_owned();

        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(1, 0))).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_pointer(&p.pool, 1, 1).await;

        let mut wrong_origin = request(Some(&token), PUBLISH_PATH, payload(2, 1));
        wrong_origin
            .headers_mut()
            .insert("origin", "https://other.example.test".parse().unwrap());
        let (status, value) = call(&app, wrong_origin).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{value}");
        assert_eq!(err_code(&value), "ORIGIN_FORBIDDEN");
        assert_pointer(&p.pool, 1, 1).await;

        let mut wrong_origin = request(Some(&token), ROLLBACK_PATH, payload(1, 1));
        wrong_origin
            .headers_mut()
            .insert("origin", "https://other.example.test".parse().unwrap());
        let (status, value) = call(&app, wrong_origin).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{value}");
        assert_eq!(err_code(&value), "ORIGIN_FORBIDDEN");
        assert_pointer(&p.pool, 1, 1).await;

        revoke(&p.pool, &["agent.menu.publish"]).await;
        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(2, 1))).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{value}");
        assert_eq!(err_code(&value), "PERMISSION_REQUIRED");
        assert_pointer(&p.pool, 1, 1).await;

        let (status, value) =
            call(&app, request(Some(&token), ROLLBACK_PATH, payload(1, 1))).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{value}");
        assert_eq!(err_code(&value), "PERMISSION_REQUIRED");
        assert_pointer(&p.pool, 1, 1).await;

        grant(&p.pool, &["agent.menu.publish"]).await;
        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(2, 1))).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_pointer(&p.pool, 2, 2).await;

        sqlx::query(
            "UPDATE public.assignments SET revoked_at=1800000000000,version=version+1 WHERE id='finance-fixture-a'",
        )
        .execute(p.pool.raw())
        .await
        .unwrap();
        let (status, value) =
            call(&app, request(Some(&token), ROLLBACK_PATH, payload(1, 2))).await;
        assert_eq!(status, StatusCode::CONFLICT, "{value}");
        assert_eq!(err_code(&value), "WORK_ROLE_UNAVAILABLE");
        assert_pointer(&p.pool, 2, 2).await;

        let (status, value) =
            call(&app, request(Some(&token), PUBLISH_PATH, payload(2, 2))).await;
        assert_eq!(status, StatusCode::CONFLICT, "{value}");
        assert_eq!(err_code(&value), "WORK_ROLE_UNAVAILABLE");
        assert_pointer(&p.pool, 2, 2).await;

        sqlx::query(
            "UPDATE public.assignments SET revoked_at=NULL,version=3 WHERE id='finance-fixture-a'",
        )
        .execute(p.pool.raw())
        .await
        .unwrap();
        let (status, value) =
            call(&app, request(Some(&token), ROLLBACK_PATH, payload(1, 2))).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{value}");
        assert_eq!(err_code(&value), "WORKSPACE_PUBLICATION_NOT_AUTHORIZED");
        assert_pointer(&p.pool, 2, 2).await;

        grant(&p.pool, &["agent.menu.organization_approve", "organization.manage"]).await;
        let (status, value) =
            call(&app, request(Some(&token), ROLLBACK_PATH, payload(1, 2))).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_pointer(&p.pool, 1, 3).await;
    })
    .await;
}
