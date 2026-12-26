use erpx_agent_server::public::supplementary_menu::{
    ApprovedFields, FieldAccess, MenuDefinition, MenuDefinitionState, MenuDraftProvenance,
    MenuDraftRecord, MenuField, MenuFieldKind, MenuGenerationFunding, MenuGenerationInput,
    MenuGenerationPorts, MenuGenerationRecord, MenuHumanDecision, MenuProviderSnapshot,
    MenuPublishInput, MenuResolvedEndpoint, MenuStorageBinding, PgSupplementaryMenu,
    SupplementaryMenuPorts, generate_menu_draft, parse_menu_definition, project_schema,
    publish_initial_menu_definition,
};
use erpx_agent_server::public::transport::{
    AiEndpoint, AiMessage, AiMessageContent, GeneratedJson,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PoolLimits,
    TransactionOptions, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    collections::{BTreeMap, BTreeSet},
    str::FromStr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

const MENU: &str = "menu-shift-record";
const COMPANY: &str = "company";

fn approved_fields() -> BTreeSet<String> {
    ["shift.note".to_owned()].into_iter().collect()
}

fn draft_value(title: &str, version: i64) -> Value {
    json!({
        "id": MENU,
        "companyId": COMPANY,
        "title": title,
        "version": version,
        "state": "draft",
        "storage": {"collection": "ext_shift_records"},
        "fields": [
            {"name": "note", "label": "Note", "kind": "text", "required": true,
             "extensionField": "shift.note"}
        ]
    })
}

fn record(title: &str, version: i64, funding: MenuGenerationFunding) -> MenuDraftRecord {
    let definition =
        parse_menu_definition(&draft_value(title, version), &approved_fields()).unwrap();
    MenuDraftRecord {
        definition,
        provenance: MenuDraftProvenance {
            snapshot_id: "conn:conn-1:r3:s2".to_owned(),
            funding,
            provider: "api.example.com".to_owned(),
            model: "byok-model".to_owned(),
            feature: "menu-generation".to_owned(),
            connection_id: Some("conn-1".to_owned()),
            revision: 3,
            settings_version: 2,
            source_version: 1,
        },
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

async fn bootstrap(pool: &DatabasePool) {
    let draft = {
        let mut draft = draft_value("Shift record", 1);
        draft["state"] = json!("draft");
        draft
    };
    let submitted = MenuPublishInput {
        draft: draft.clone(),
        approved_extension_fields: approved_fields(),
        decision: MenuHumanDecision::SentForReview,
        actor_id: Some("author-1".to_owned()),
        has_publish_permission: true,
        version_in_use: 0,
        approver_roles: BTreeSet::new(),
        organization_approver: false,
        author_id: Some("author-1".to_owned()),
    };
    let approved = MenuPublishInput {
        draft,
        approved_extension_fields: approved_fields(),
        decision: MenuHumanDecision::PublishApproved,
        actor_id: Some("editor-1".to_owned()),
        has_publish_permission: true,
        version_in_use: 0,
        approver_roles: BTreeSet::new(),
        organization_approver: true,
        author_id: Some("author-1".to_owned()),
    };
    PgUnitOfWork::new(pool.clone())
        .run::<(), BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let submitted = submitted.clone();
                let approved = approved.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    publish_initial_menu_definition(&mut ports, &submitted).await?;
                    publish_initial_menu_definition(&mut ports, &approved).await?;
                    Ok(())
                })
            },
        )
        .await
        .unwrap();
}

async fn save_draft(pool: &DatabasePool, value: MenuDraftRecord) {
    PgUnitOfWork::new(pool.clone())
        .run::<(), BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let value = value.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    ports.save_draft(&value).await?;
                    Ok(())
                })
            },
        )
        .await
        .unwrap();
}

async fn load_draft(pool: &DatabasePool, company_id: &str) -> Option<MenuDraftRecord> {
    PgUnitOfWork::new(pool.clone())
        .run::<Option<MenuDraftRecord>, BusinessError, _>(
            TransactionOptions::default(),
            {
                let company_id = company_id.to_owned();
                move |connection| {
                    let company_id = company_id.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(connection);
                        ports.load_draft(MENU, &company_id).await
                    })
                }
            },
        )
        .await
        .unwrap()
}

async fn published_version(pool: &DatabasePool) -> Option<i64> {
    sqlx::query_scalar::<_, i64>(
        "SELECT version FROM supplementary_menu_published WHERE company_id=$1 AND menu_id=$2",
    )
    .bind(COMPANY)
    .bind(MENU)
    .fetch_optional(pool.raw())
    .await
    .unwrap()
}

async fn assessment_count(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM supplementary_menu_assessments WHERE company_id=$1 AND menu_id=$2",
    )
    .bind(COMPANY)
    .bind(MENU)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

fn with_database<F, Fut>(test: F)
where
    F: FnOnce(DatabasePool) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    sqlx::test_block_on(async move {
        let admin_url = std::env::var("ERPX_TEST_ADMIN_URL")
            .expect("ERPX_TEST_ADMIN_URL required for isolated native Postgres tests");
        let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
        assert_eq!(admin_options.get_host(), "127.0.0.1");
        assert!(
            matches!(admin_options.get_port(), 5432 | 49152),
            "only the shared or ERPX macOS development PostgreSQL port is authorized"
        );
        assert_eq!(admin_options.get_database(), Some("postgres"));
        assert_eq!(admin_options.get_username(), "erpx_test_admin");
        let mut admin = PgConnection::connect_with(&admin_options)
            .await
            .expect("test administrator unavailable");
        static NEXT_DATABASE: AtomicU64 = AtomicU64::new(0);
        let token = format!(
            "{}{}{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_DATABASE.fetch_add(1, Ordering::SeqCst)
        );
        let name = format!("erpx_dev_rust_menugen_{token}");
        let lease = format!("erpx-rust-menu-generation-test:{token}");
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        sqlx::raw_sql(AssertSqlSafe(format!(
            "REVOKE CONNECT ON DATABASE \"{name}\" FROM PUBLIC; COMMENT ON DATABASE \"{name}\" IS '{lease}'"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let config = DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
        let pool = connect_pool(
            &config,
            PoolLimits {
                max_connections: 2,
                acquire_timeout: Duration::from_secs(5),
            },
        )
        .await
        .unwrap();
        test(pool.clone()).await;
        pool.close().await;
        let ownership = sqlx::query(
            "SELECT pg_get_userbyid(datdba)::text owner,shobj_description(oid,'pg_database') lease FROM pg_database WHERE datname=$1",
        )
        .bind(&name)
        .fetch_one(&mut admin)
        .await
        .unwrap();
        assert_eq!(ownership.get::<String, _>("owner"), "erpx_test_admin");
        assert_eq!(ownership.get::<String, _>("lease"), lease);
        for attempt in 0..30 {
            match sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
                .execute(&mut admin)
                .await
            {
                Ok(_) => break,
                Err(error)
                    if error.as_database_error().and_then(|e| e.code()).as_deref()
                        == Some("55006")
                        && attempt < 29 =>
                {
                    std::thread::sleep(Duration::from_millis(100))
                }
                Err(error) => panic!(
                    "owned test database cleanup failed (SQLSTATE {:?})",
                    error.as_database_error().and_then(|e| e.code())
                ),
            }
        }
    });
}

#[test]
fn supplementary_menu_generation_draft_round_trip_with_provenance() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            assert!(load_draft(&pool, COMPANY).await.is_none());

            bootstrap(&pool).await;
            assert_eq!(published_version(&pool).await, Some(1));
            assert_eq!(assessment_count(&pool).await, 2);

            let first = record("Shift record draft", 2, MenuGenerationFunding::Byok);
            save_draft(&pool, first.clone()).await;
            let loaded = load_draft(&pool, COMPANY).await.unwrap();
            assert_eq!(loaded, first);
            assert_eq!(loaded.provenance.funding, MenuGenerationFunding::Byok);
            assert_eq!(loaded.provenance.feature, "menu-generation");
            assert_eq!(loaded.provenance.snapshot_id, "conn:conn-1:r3:s2");
            assert_eq!(loaded.provenance.provider, "api.example.com");
            assert_eq!(loaded.provenance.model, "byok-model");
            assert_eq!(loaded.provenance.source_version, 1);

            let row = sqlx::query(
                "SELECT draft_version,snapshot_id,funding,provider,model,feature \
                 FROM supplementary_menu_generation_drafts WHERE company_id=$1 AND menu_id=$2 ORDER BY id DESC LIMIT 1",
            )
            .bind(COMPANY)
            .bind(MENU)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(row.get::<i64, _>("draft_version"), 2);
            assert_eq!(row.get::<String, _>("snapshot_id"), "conn:conn-1:r3:s2");
            assert_eq!(row.get::<String, _>("funding"), "byok");
            assert_eq!(row.get::<String, _>("provider"), "api.example.com");
            assert_eq!(row.get::<String, _>("model"), "byok-model");
            assert_eq!(row.get::<String, _>("feature"), "menu-generation");

            let second = record("Shift record revised", 3, MenuGenerationFunding::Erpx);
            save_draft(&pool, second.clone()).await;
            let loaded = load_draft(&pool, COMPANY).await.unwrap();
            assert_eq!(loaded, second);
            assert_eq!(loaded.definition.version, 3);
            assert_eq!(loaded.provenance.funding, MenuGenerationFunding::Erpx);
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM supplementary_menu_generation_drafts WHERE company_id=$1 AND menu_id=$2",
            )
            .bind(COMPANY)
            .bind(MENU)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(count, 2);
            assert!(load_draft(&pool, "company-two").await.is_none());
            assert_eq!(published_version(&pool).await, Some(1));
            assert_eq!(assessment_count(&pool).await, 2);
            let pending: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM supplementary_menu_pending_review WHERE company_id=$1 AND menu_id=$2",
            )
            .bind(COMPANY)
            .bind(MENU)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(pending, 0);
        })
    });
}

#[test]
fn supplementary_menu_generation_refuses_unauthorized_schema_without_persisting() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            bootstrap(&pool).await;
            let valid = record("Shift record draft", 2, MenuGenerationFunding::Byok);
            save_draft(&pool, valid.clone()).await;

            let mut unapproved = draft_value("Synthetic unauthorized", 4);
            unapproved["fields"][0]["extensionField"] = json!("shift.salary");
            assert_eq!(
                parse_menu_definition(&unapproved, &approved_fields())
                    .unwrap_err()
                    .code,
                "MENU_DEFINITION_UNAPPROVED_FIELD"
            );

            let mut core_collection = draft_value("Synthetic core collection", 4);
            core_collection["storage"]["collection"] = json!("core_shift_records");
            assert_eq!(
                parse_menu_definition(&core_collection, &approved_fields())
                    .unwrap_err()
                    .code,
                "MENU_DEFINITION_CORE_BINDING"
            );

            let mut core_field = draft_value("Synthetic core field", 4);
            core_field["fields"][0]["extensionField"] = json!("core.shift.note");
            assert_eq!(
                parse_menu_definition(&core_field, &approved_fields())
                    .unwrap_err()
                    .code,
                "MENU_DEFINITION_CORE_BINDING"
            );

            let mut extra = draft_value("Synthetic executable", 4);
            extra["script"] = json!("alert(1)");
            assert_eq!(
                parse_menu_definition(&extra, &approved_fields())
                    .unwrap_err()
                    .code,
                "MENU_DEFINITION_INVALID"
            );

            assert_eq!(load_draft(&pool, COMPANY).await, Some(valid));
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM supplementary_menu_generation_drafts WHERE company_id=$1 AND menu_id=$2",
            )
            .bind(COMPANY)
            .bind(MENU)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(count, 1);
            assert_eq!(published_version(&pool).await, Some(1));
            assert_eq!(assessment_count(&pool).await, 2);
        })
    });
}

const SECRET: &str = "SYNTHETIC-DEFAULT-SECRET-918273";
const KEY: &str = "fake-provider-key-918273";

fn gen_field(name: &str, label: &str, kind: MenuFieldKind, extension: &str) -> MenuField {
    MenuField {
        name: name.to_owned(),
        label: label.to_owned(),
        kind,
        required: false,
        validation: None,
        default: None,
        audience: Vec::new(),
        read_audience: Vec::new(),
        export_audience: Vec::new(),
        extension_field: extension.to_owned(),
    }
}

fn generation_fields() -> MenuDefinition {
    let mut fields = vec![
        gen_field("note", "Note", MenuFieldKind::Text, "shift.note"),
        gen_field(
            "locked_note",
            "Locked Secret Label",
            MenuFieldKind::Text,
            "shift.locked",
        ),
        gen_field("amount", "Amount Label", MenuFieldKind::Money, "shift.amount"),
        gen_field("hours", "Hours", MenuFieldKind::Number, "shift.hours"),
    ];
    fields[0].default = Some(json!(SECRET));
    fields[0].audience = vec!["managers".to_owned()];
    fields[2].read_audience = vec!["managers".to_owned()];
    MenuDefinition {
        id: MENU.to_owned(),
        company_id: COMPANY.to_owned(),
        title: "Shift record".to_owned(),
        version: 1,
        state: MenuDefinitionState::Published,
        storage: MenuStorageBinding {
            collection: "ext_shift_records".to_owned(),
        },
        fields,
    }
}

fn generation_approved() -> BTreeSet<String> {
    [
        "shift.note".to_owned(),
        "shift.locked".to_owned(),
        "shift.amount".to_owned(),
        "shift.hours".to_owned(),
    ]
    .into_iter()
    .collect()
}

fn generation_access() -> BTreeMap<String, FieldAccess> {
    BTreeMap::from([
        (
            "note".to_owned(),
            FieldAccess {
                locked: false,
                readable: true,
            },
        ),
        (
            "locked_note".to_owned(),
            FieldAccess {
                locked: true,
                readable: true,
            },
        ),
        (
            "amount".to_owned(),
            FieldAccess {
                locked: false,
                readable: true,
            },
        ),
        (
            "hours".to_owned(),
            FieldAccess {
                locked: false,
                readable: false,
            },
        ),
    ])
}

fn generation_input(
    access: BTreeMap<String, FieldAccess>,
    approved: BTreeSet<String>,
    instruction: &str,
) -> MenuGenerationInput {
    MenuGenerationInput {
        holding_id: "holding-1".to_owned(),
        company_id: COMPANY.to_owned(),
        branch_id: None,
        request_id: "menu-gen-denial".to_owned(),
        source: generation_fields(),
        field_access: access,
        money_read: false,
        approved_extension_fields: approved,
        instruction: instruction.to_owned(),
        synthetic_row_count: 1,
    }
}

fn resolved_fake() -> MenuResolvedEndpoint {
    let mut endpoint = AiEndpoint::new("https://api.example.com/v1", "byok-model");
    endpoint.api_key = Some(KEY.to_owned());
    MenuResolvedEndpoint {
        snapshot: MenuProviderSnapshot {
            snapshot_id: "conn:conn-1:r3:s2".to_owned(),
            company_id: COMPANY.to_owned(),
            funding: MenuGenerationFunding::Byok,
            provider: "api.example.com".to_owned(),
            model: "byok-model".to_owned(),
            connection_id: Some("conn-1".to_owned()),
            revision: 3,
            settings_version: 2,
            deployment_digest: None,
        },
        endpoint,
    }
}

#[derive(Default)]
struct Seen {
    resolves: usize,
    calls: usize,
    messages: Vec<Vec<AiMessage>>,
}

#[derive(Clone)]
struct Fake {
    resolved: MenuResolvedEndpoint,
    seen: Arc<Mutex<Seen>>,
}

impl MenuGenerationPorts for Fake {
    async fn resolve(&mut self) -> Result<MenuResolvedEndpoint, BusinessError> {
        self.seen.lock().unwrap().resolves += 1;
        Ok(self.resolved.clone())
    }

    async fn snapshot_holds(
        &mut self,
        _snapshot: &MenuProviderSnapshot,
    ) -> Result<bool, BusinessError> {
        Ok(true)
    }

    async fn generate(
        &mut self,
        _endpoint: &AiEndpoint,
        messages: &[AiMessage],
    ) -> Result<GeneratedJson, BusinessError> {
        let mut seen = self.seen.lock().unwrap();
        seen.calls += 1;
        seen.messages.push(messages.to_vec());
        Ok(GeneratedJson {
            result: draft_value("Shift record draft", 2),
            input_tokens: 11,
            output_tokens: 7,
        })
    }
}

async fn generation_draft_count(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM supplementary_menu_generation_drafts WHERE company_id=$1 AND menu_id=$2",
    )
    .bind(COMPANY)
    .bind(MENU)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn generate(
    pool: &DatabasePool,
    input: MenuGenerationInput,
    fake: Fake,
) -> Result<MenuGenerationRecord, String> {
    let result = PgUnitOfWork::new(pool.clone())
        .run::<MenuGenerationRecord, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let input = input.clone();
                let mut fake = fake.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    let record = generate_menu_draft(&mut fake, &mut ports, &input).await?;
                    Ok(record)
                })
            },
        )
        .await;
    match result {
        Ok(record) => Ok(record),
        Err(PgTransactionError::Business(error)) => Err(error.code.to_string()),
        Err(PgTransactionError::Persistence(_)) => panic!("generation persistence failed"),
    }
}

fn sent_text(messages: &[AiMessage]) -> String {
    messages
        .iter()
        .map(|message| match &message.content {
            AiMessageContent::Text(text) => text.as_str(),
            AiMessageContent::Parts(_) => "",
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn supplementary_menu_generation_denies_unauthorized_defaults_and_model_input_leaks() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            bootstrap(&pool).await;
            let valid = record("Shift record draft", 2, MenuGenerationFunding::Byok);
            save_draft(&pool, valid.clone()).await;
            assert_eq!(generation_draft_count(&pool).await, 1);

            let source = generation_fields();
            let approved = ApprovedFields::new(generation_approved());
            let empty = project_schema(&source, &approved, &BTreeMap::new(), false).unwrap();
            assert!(empty.fields.is_empty());
            assert!(empty.field_types.is_empty());
            let defaults: BTreeMap<String, FieldAccess> = ["note", "locked_note", "amount", "hours"]
                .into_iter()
                .map(|name| (name.to_owned(), FieldAccess::default()))
                .collect();
            assert!(
                project_schema(&source, &approved, &defaults, false)
                    .unwrap()
                    .fields
                    .is_empty()
            );
            let projected =
                project_schema(&source, &approved, &generation_access(), false).unwrap();
            assert_eq!(projected.fields.len(), 1);
            assert_eq!(projected.fields[0].name, "note");
            assert!(projected.fields[0].default.is_none());
            assert!(projected.fields[0].audience.is_empty());
            assert!(projected.fields[0].read_audience.is_empty());
            let payload = serde_json::to_string(&projected).unwrap();
            for forbidden in [
                SECRET,
                KEY,
                "managers",
                "Locked Secret Label",
                "locked_note",
                "shift.locked",
                "Amount Label",
                "shift.amount",
                "Hours",
                "shift.hours",
                "\"default\"",
                "\"audience\"",
                "\"readAudience\"",
                "\"exportAudience\"",
            ] {
                assert!(!payload.contains(forbidden), "{forbidden} in {payload}");
            }
            let denied = project_schema(
                &source,
                &ApprovedFields::new(BTreeSet::<String>::new()),
                &generation_access(),
                false,
            )
            .unwrap_err();
            assert_eq!(denied.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
            assert!(!format!("{denied:?}").contains("shift.note"));

            let seen = Arc::new(Mutex::new(Seen::default()));
            let fake = Fake {
                resolved: resolved_fake(),
                seen: seen.clone(),
            };
            let input = generation_input(
                BTreeMap::new(),
                generation_approved(),
                "Draft a shift record menu",
            );
            assert_eq!(
                generate(&pool, input, fake).await.unwrap_err(),
                "MENU_GENERATION_NO_PERMITTED_FIELDS"
            );
            assert_eq!(seen.lock().unwrap().resolves, 0);
            assert_eq!(seen.lock().unwrap().calls, 0);
            assert_eq!(load_draft(&pool, COMPANY).await, Some(valid.clone()));
            assert_eq!(generation_draft_count(&pool).await, 1);

            let seen = Arc::new(Mutex::new(Seen::default()));
            let fake = Fake {
                resolved: resolved_fake(),
                seen: seen.clone(),
            };
            let input = generation_input(
                generation_access(),
                BTreeSet::new(),
                "Draft a shift record menu",
            );
            assert_eq!(
                generate(&pool, input, fake).await.unwrap_err(),
                "MENU_DEFINITION_UNAPPROVED_FIELD"
            );
            assert_eq!(seen.lock().unwrap().resolves, 0);
            assert_eq!(seen.lock().unwrap().calls, 0);
            assert_eq!(load_draft(&pool, COMPANY).await, Some(valid.clone()));
            assert_eq!(generation_draft_count(&pool).await, 1);

            for instruction in [
                format!("Use {SECRET} as the note text."),
                "Show Locked Secret Label in the menu.".to_owned(),
                "Bind shift.locked and locked_note here.".to_owned(),
                "Restrict the note to managers.".to_owned(),
            ] {
                let seen = Arc::new(Mutex::new(Seen::default()));
                let fake = Fake {
                    resolved: resolved_fake(),
                    seen: seen.clone(),
                };
                let input = generation_input(
                    generation_access(),
                    generation_approved(),
                    &instruction,
                );
                assert_eq!(
                    generate(&pool, input, fake).await.unwrap_err(),
                    "MENU_GENERATION_OUTBOUND_REJECTED",
                    "{instruction}"
                );
                assert_eq!(seen.lock().unwrap().calls, 0, "{instruction}");
                assert!(seen.lock().unwrap().messages.is_empty(), "{instruction}");
                assert_eq!(load_draft(&pool, COMPANY).await, Some(valid.clone()));
                assert_eq!(generation_draft_count(&pool).await, 1);
            }

            let seen = Arc::new(Mutex::new(Seen::default()));
            let fake = Fake {
                resolved: resolved_fake(),
                seen: seen.clone(),
            };
            let input = generation_input(
                generation_access(),
                generation_approved(),
                &format!("Draft a menu using {KEY}"),
            );
            assert_eq!(
                generate(&pool, input, fake).await.unwrap_err(),
                "MENU_GENERATION_CREDENTIAL_IN_PROMPT"
            );
            assert_eq!(seen.lock().unwrap().calls, 0);
            assert_eq!(load_draft(&pool, COMPANY).await, Some(valid.clone()));
            assert_eq!(generation_draft_count(&pool).await, 1);
            assert_eq!(published_version(&pool).await, Some(1));
            assert_eq!(assessment_count(&pool).await, 2);

            let seen = Arc::new(Mutex::new(Seen::default()));
            let fake = Fake {
                resolved: resolved_fake(),
                seen: seen.clone(),
            };
            let input = generation_input(
                generation_access(),
                generation_approved(),
                "Draft a shift record menu",
            );
            let made = generate(&pool, input, fake).await.unwrap();
            assert_eq!(made.draft.definition.version, 2);
            assert_eq!(made.draft.provenance.funding, MenuGenerationFunding::Byok);
            assert_eq!(made.draft.provenance.snapshot_id, "conn:conn-1:r3:s2");
            {
                let seen = seen.lock().unwrap();
                assert_eq!(seen.calls, 1);
                let sent = sent_text(&seen.messages[0]);
                assert!(sent.contains("shift.note"), "{sent}");
                assert!(sent.contains("synthetic-0001"), "{sent}");
                for forbidden in [
                    SECRET,
                    KEY,
                    "managers",
                    "Locked Secret Label",
                    "locked_note",
                    "shift.locked",
                    "Amount Label",
                    "shift.amount",
                    "shift.hours",
                    "\"default\"",
                    "\"audience\"",
                    "\"readAudience\"",
                    "\"exportAudience\"",
                ] {
                    assert!(!sent.contains(forbidden), "{forbidden} in {sent}");
                }
            }
            assert_eq!(load_draft(&pool, COMPANY).await, Some(made.draft));
            assert_eq!(generation_draft_count(&pool).await, 2);
            assert_eq!(published_version(&pool).await, Some(1));
            assert_eq!(assessment_count(&pool).await, 2);
        })
    });
}
