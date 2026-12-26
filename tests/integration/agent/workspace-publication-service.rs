use super::tests::{document, published_document, publisher};
use super::*;
use erpx_agent_server::public::supplementary_menu::{
    MenuHumanDecision, MenuPublishGate, MenuPublishInput, PgSupplementaryMenu,
    SupplementaryMenuPorts, publish_initial_menu_definition,
};
use erpx_agent_server::public::workspace_revision::{
    PgWorkspaceRevision, WorkspaceImpactDecision, WorkspaceRevisionInsert, WorkspaceRevisionRecord,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use serde_json::json;

const MENU: &str = "menu-shift-record";
const COMPANY: &str = "company";
const HOLDING: &str = "acme";
const WORKSPACE: &str = "workspace-shift";
const ACTOR: &str = "approver-1";
const AUTHOR: &str = "editor-1";

fn approved_set() -> BTreeSet<String> {
    ["shift.note".to_owned(), "shift.hours".to_owned()]
        .into_iter()
        .collect()
}

struct FixedPublisher(VerifiedWorkspacePublisher);

impl WorkspacePublicationAuthorityPort for FixedPublisher {
    fn fresh_publisher<'a>(&'a mut self, _now: i64) -> WorkspacePublicationAuthorityFuture<'a> {
        let publisher = self.0.clone();
        Box::pin(async move { Ok(publisher) })
    }
}

async fn migrate(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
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
        "INSERT INTO public.iam_roles(company_id,id,name,built_in,published_revision,status) \
         VALUES('*','workspace_editor','Synthetic workspace editor',false,1,'active'), \
               ('*','workspace_approver','Synthetic workspace approver',false,1,'active');\
         INSERT INTO public.iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         VALUES('*','workspace_editor',1,'[]','[]','[\"holding\"]','fixture',0), \
               ('*','workspace_approver',1,'[\"agent.menu.publish\",\"agent.menu.organization_approve\",\"organization.manage\"]','[]','[\"holding\"]','fixture',0);\
         UPDATE public.iam_roles SET published_revision=1 WHERE company_id='*' AND id IN ('workspace_editor','workspace_approver');\
         INSERT INTO public.iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) \
         VALUES('company','editor-1','local:editor-1',NULL,'active','local',1), \
               ('company','approver-1','local:approver-1',NULL,'active','local',1), \
               ('company','author-1','local:author-1',NULL,'active','local',1);\
         INSERT INTO public.assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) \
         VALUES('assignment-editor-1','editor-1','workspace_editor','[\"agent\"]','company',0,9999999999999,1,'holding'), \
               ('assignment-approver-1','approver-1','workspace_approver','[\"agent\"]','company',0,9999999999999,1,'holding'), \
               ('assignment-author-1','author-1','workspace_editor','[\"agent\"]','company',0,9999999999999,1,'holding');",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn draft_json() -> serde_json::Value {
    json!({
        "id": MENU,
        "companyId": COMPANY,
        "title": "Shift record",
        "version": 1,
        "state": "draft",
        "storage": {"collection": "ext_shift_records"},
        "fields": [
            {"name": "note", "label": "Note", "kind": "text", "required": true, "extensionField": "shift.note"},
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

fn doc_v2() -> WorkspaceDocument {
    let mut value = document(2);
    value.state = MenuDefinitionState::Published;
    value.title = "Shift boards".to_owned();
    value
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

async fn seed_active(pool: &DatabasePool, baseline: &WorkspaceDocument) {
    let menu: MenuDefinition = PgUnitOfWork::new(pool.clone())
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
        .expect("published menu");
    let assessment = assess_workspace_revision(baseline, baseline, &menu, &menu).unwrap();
    let request = WorkspacePublishRequest {
        company_id: COMPANY.to_owned(),
        workspace_id: WORKSPACE.to_owned(),
        candidate_version: baseline.version,
        expected_pointer_version: 0,
        decision: assessment.decide(MenuHumanDecision::PublishApproved, Some(ACTOR.to_owned())),
        approved_fields: approved_set(),
        actor_id: ACTOR.to_owned(),
        now: 1_700_000_100,
    };
    PgUnitOfWork::new(pool.clone())
        .run::<WorkspaceImpactDecision, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let request = request.clone();
                Box::pin(async move {
                    let mut ports = PgWorkspaceRevision::new(connection);
                    ports.publish(&request).await
                })
            },
        )
        .await
        .unwrap();
}

fn command(
    candidate_version: i64,
    expected_pointer_version: i64,
    rollback: bool,
    now: i64,
) -> WorkspacePublicationCommand {
    WorkspacePublicationCommand {
        workspace_id: WORKSPACE.to_owned(),
        candidate_version,
        expected_pointer_version,
        now,
        rollback,
    }
}

#[tokio::test]
async fn service_publishes_rolls_back_and_rejects_stale_replay() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        return;
    }
    super::fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        seed_principals(&pool).await;
        bootstrap_menu(&pool).await;

        let doc1 = published_document();
        let doc2 = doc_v2();
        let hash1 = doc1.content_hash();
        let hash2 = doc2.content_hash();
        insert_document(&pool, doc1.clone()).await;
        insert_document(&pool, doc2.clone()).await;
        seed_active(&pool, &doc1).await;
        let pointer = active_pointer(&pool).await.expect("active pointer");
        assert_eq!(pointer.version, 1);
        assert_eq!(pointer.pointer_version, 1);

        let mut scoped = ApprovedByScope::new();
        scoped.insert((HOLDING.to_owned(), COMPANY.to_owned()), approved_set());
        let service =
            WorkspacePublicationService::new([(HOLDING.to_owned(), pool.clone())], scoped);
        let mut port = FixedPublisher(publisher());

        let receipt = service
            .publish(&mut port, &command(2, 1, false, 1_700_000_100))
            .await
            .unwrap();
        assert_eq!(receipt.company_id, COMPANY);
        assert_eq!(receipt.workspace_id, WORKSPACE);
        assert_eq!(receipt.menu_id, MENU);
        assert_eq!(receipt.candidate_version, 2);
        assert_eq!(receipt.candidate_hash, hash2);
        assert_eq!(receipt.baseline_version, 1);
        assert_eq!(receipt.baseline_hash, hash1);
        assert_eq!(receipt.pointer_version, 2);
        assert_eq!(receipt.actor_id, ACTOR);
        let pointer = active_pointer(&pool).await.expect("active pointer");
        assert_eq!(pointer.version, 2);
        assert_eq!(pointer.pointer_version, 2);

        let receipt = service
            .publish(&mut port, &command(1, 2, true, 1_700_000_200))
            .await
            .unwrap();
        assert_eq!(receipt.candidate_version, 1);
        assert_eq!(receipt.candidate_hash, hash1);
        assert_eq!(receipt.baseline_version, 2);
        assert_eq!(receipt.baseline_hash, hash2);
        assert_eq!(receipt.pointer_version, 3);
        let pointer = active_pointer(&pool).await.expect("active pointer");
        assert_eq!(pointer.version, 1);
        assert_eq!(pointer.pointer_version, 3);

        let error = service
            .publish(&mut port, &command(2, 1, false, 1_700_000_300))
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PUBLICATION_STALE_POINTER");
        assert_eq!(error.kind, FailureKind::Conflict);
        let error = service
            .publish(&mut port, &command(1, 2, true, 1_700_000_300))
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PUBLICATION_STALE_POINTER");
        let pointer = active_pointer(&pool).await.expect("active pointer");
        assert_eq!(pointer.version, 1);
        assert_eq!(pointer.pointer_version, 3);

        let current = service
            .current_approved_publication(
                &mut port,
                &WorkspacePublicationLookup {
                    workspace_id: WORKSPACE.to_owned(),
                    menu_id: MENU.to_owned(),
                    revision: 1,
                    now: 1_700_000_400,
                },
            )
            .await
            .unwrap()
            .expect("current approved publication");
        assert_eq!(current.revision, 1);
        assert_eq!(current.pointer_version, 3);
        assert_eq!(current.document, doc1);
    })
    .await;
}
