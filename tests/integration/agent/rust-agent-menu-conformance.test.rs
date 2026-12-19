#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_agent_server::public::quota::FundingSource;
use erpx_agent_server::public::supplementary_menu::{
    FieldAccess, MenuDefinition, MenuDefinitionState, MenuDraftRecord, MenuGenerationFunding,
    MenuGenerationInput, MenuGenerationPorts, MenuGenerationRecord, MenuHumanDecision,
    MenuImpactLevel, MenuProviderSnapshot, MenuPublishInput, MenuResolvedEndpoint,
    PgSupplementaryMenu, SupplementaryMenuError, SupplementaryMenuPorts, classify_menu_impact,
    generate_menu_draft, publish_initial_menu_definition,
};
use erpx_agent_server::public::transport::{AiEndpoint, AiGatewayScope, AiMessage, GeneratedJson};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Row};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};

const MENU: &str = "menu-shift-record";
const COMPANY: &str = "company";
const HOLDING: &str = "holding-1";

fn approved() -> BTreeSet<String> {
    ["shift.note".to_owned(), "shift.hours".to_owned()]
        .into_iter()
        .collect()
}

fn fields(denied: bool) -> Value {
    let mut fields = vec![
        json!({"name": "note", "label": "Note", "kind": "text", "required": true,
               "extensionField": "shift.note"}),
        json!({"name": "hours", "label": "Hours", "kind": "number", "required": false,
               "extensionField": "shift.hours"}),
    ];
    if denied {
        fields.push(json!({"name": "secret", "label": "Secret", "kind": "text",
                           "required": false, "extensionField": "shift.secret"}));
    }
    Value::Array(fields)
}

fn draft_value(title: &str, version: i64, denied: bool) -> Value {
    json!({
        "id": MENU,
        "companyId": COMPANY,
        "title": title,
        "version": version,
        "state": "draft",
        "storage": {"collection": "ext_shift_records"},
        "fields": fields(denied)
    })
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
    let value = MenuPublishInput {
        draft: draft_value("Shift record", 1, false),
        approved_extension_fields: approved(),
        decision: MenuHumanDecision::PublishApproved,
        actor_id: Some("editor-1".to_owned()),
        has_publish_permission: true,
        version_in_use: 0,
    };
    PgUnitOfWork::new(pool.clone())
        .run::<(), BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let value = value.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    publish_initial_menu_definition(&mut ports, &value).await?;
                    Ok(())
                })
            },
        )
        .await
        .unwrap();
}

async fn read_pub(pool: &DatabasePool) -> MenuDefinition {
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
        .unwrap()
}

async fn read_draft(pool: &DatabasePool) -> Option<MenuDraftRecord> {
    PgUnitOfWork::new(pool.clone())
        .run::<Option<MenuDraftRecord>, BusinessError, _>(
            TransactionOptions::default(),
            |connection| {
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    ports.load_draft(MENU, COMPANY).await
                })
            },
        )
        .await
        .unwrap()
}

async fn count(pool: &DatabasePool, table: &str) -> i64 {
    assert!(matches!(
        table,
        "supplementary_menu_published"
            | "supplementary_menu_pending_review"
            | "supplementary_menu_assessments"
            | "supplementary_menu_generation_drafts"
    ));
    sqlx::query_scalar::<_, i64>(AssertSqlSafe(format!(
        "SELECT count(*) FROM {table} WHERE company_id=$1 AND menu_id=$2"
    )))
    .bind(COMPANY)
    .bind(MENU)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn funding_count(pool: &DatabasePool, funding: &str) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM supplementary_menu_generation_drafts \
         WHERE company_id=$1 AND menu_id=$2 AND funding=$3",
    )
    .bind(COMPANY)
    .bind(MENU)
    .bind(funding)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

#[derive(Debug, PartialEq, Eq)]
struct Core {
    manifest: String,
    catalogue: String,
    counts: BTreeMap<String, i64>,
}

fn hash(text: &str) -> String {
    ring::digest::digest(&ring::digest::SHA256, text.as_bytes())
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn is_core(table: &str) -> bool {
    !table.starts_with("supplementary_menu") && table != "menu_form_submissions"
}

async fn core_snapshot(pool: &DatabasePool) -> Core {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name FROM information_schema.tables \
         WHERE table_schema='public' AND table_type='BASE TABLE' ORDER BY table_name",
    )
    .fetch_all(pool.raw())
    .await
    .unwrap();
    let core: Vec<String> = tables.into_iter().filter(|t| is_core(t)).collect();
    let core_set: BTreeSet<&str> = core.iter().map(String::as_str).collect();
    let columns = sqlx::query(
        "SELECT table_name, column_name, ordinal_position, data_type, is_nullable, column_default \
         FROM information_schema.columns WHERE table_schema='public' \
         ORDER BY table_name, ordinal_position",
    )
    .fetch_all(pool.raw())
    .await
    .unwrap();
    let mut manifest = String::new();
    for row in &columns {
        let table = row.get::<String, _>("table_name");
        if !core_set.contains(table.as_str()) {
            continue;
        }
        manifest.push_str(&table);
        manifest.push(':');
        manifest.push_str(&row.get::<String, _>("column_name"));
        manifest.push(':');
        manifest.push_str(&row.get::<i32, _>("ordinal_position").to_string());
        manifest.push(':');
        manifest.push_str(&row.get::<String, _>("data_type"));
        manifest.push(':');
        manifest.push_str(&row.get::<String, _>("is_nullable"));
        manifest.push(':');
        manifest.push_str(&row.get::<Option<String>, _>("column_default").unwrap_or_default());
        manifest.push('\n');
    }
    let mut counts = BTreeMap::new();
    for table in &core {
        assert!(table
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'));
        let n: i64 = sqlx::query_scalar::<_, i64>(AssertSqlSafe(format!(
            "SELECT count(*) FROM \"{table}\""
        )))
        .fetch_one(pool.raw())
        .await
        .unwrap();
        counts.insert(table.clone(), n);
    }
    Core {
        manifest: hash(&manifest),
        catalogue: hash(&core.join("\n")),
        counts,
    }
}

fn code(error: &SupplementaryMenuError) -> &'static str {
    match error {
        PgTransactionError::Business(error) => error.code,
        PgTransactionError::Persistence(error) => panic!("unexpected persistence failure: {error}"),
    }
}

#[derive(Clone, Default)]
struct Seen {
    calls: usize,
    scopes: Vec<AiGatewayScope>,
    messages: Vec<Vec<AiMessage>>,
}

#[derive(Clone)]
struct Double {
    resolved: MenuResolvedEndpoint,
    result: Result<Value, BusinessError>,
    seen: Arc<Mutex<Seen>>,
}

impl Double {
    fn new(resolved: MenuResolvedEndpoint, result: Result<Value, BusinessError>) -> Self {
        Self {
            resolved,
            result,
            seen: Arc::new(Mutex::new(Seen::default())),
        }
    }
}

impl MenuGenerationPorts for Double {
    async fn resolve(&mut self) -> Result<MenuResolvedEndpoint, BusinessError> {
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
        endpoint: &AiEndpoint,
        messages: &[AiMessage],
    ) -> Result<GeneratedJson, BusinessError> {
        {
            let mut seen = self.seen.lock().unwrap();
            seen.calls += 1;
            if let Some(scope) = &endpoint.gateway {
                seen.scopes.push(scope.clone());
            }
            seen.messages.push(messages.to_vec());
        }
        match &self.result {
            Ok(result) => Ok(GeneratedJson {
                result: result.clone(),
                input_tokens: 11,
                output_tokens: 7,
            }),
            Err(error) => Err(error.clone()),
        }
    }
}

fn resolved_byok() -> MenuResolvedEndpoint {
    MenuResolvedEndpoint {
        snapshot: MenuProviderSnapshot {
            snapshot_id: "conn:conn-byok:r3:s2".to_owned(),
            company_id: COMPANY.to_owned(),
            funding: MenuGenerationFunding::Byok,
            provider: "api.example.com".to_owned(),
            model: "byok-model".to_owned(),
            connection_id: Some("conn-byok".to_owned()),
            revision: 3,
            settings_version: 2,
            deployment_digest: None,
        },
        endpoint: AiEndpoint::new("https://api.example.com/v1", "byok-model"),
    }
}

fn resolved_local() -> MenuResolvedEndpoint {
    MenuResolvedEndpoint {
        snapshot: MenuProviderSnapshot {
            snapshot_id: "conn:conn-local:r1:s1".to_owned(),
            company_id: COMPANY.to_owned(),
            funding: MenuGenerationFunding::Local,
            provider: "127.0.0.1".to_owned(),
            model: "local-model".to_owned(),
            connection_id: Some("conn-local".to_owned()),
            revision: 1,
            settings_version: 1,
            deployment_digest: None,
        },
        endpoint: AiEndpoint::new("http://127.0.0.1:11434/v1", "local-model"),
    }
}

fn resolved_erpx() -> MenuResolvedEndpoint {
    MenuResolvedEndpoint {
        snapshot: MenuProviderSnapshot {
            snapshot_id: "deployment:abc123".to_owned(),
            company_id: COMPANY.to_owned(),
            funding: MenuGenerationFunding::Erpx,
            provider: "api.example.com".to_owned(),
            model: "deployment-model".to_owned(),
            connection_id: None,
            revision: 0,
            settings_version: 2,
            deployment_digest: Some("abc123".to_owned()),
        },
        endpoint: AiEndpoint::new("https://api.example.com/v1", "deployment-model"),
    }
}

fn input(source: MenuDefinition, request_id: &str) -> MenuGenerationInput {
    MenuGenerationInput {
        holding_id: HOLDING.to_owned(),
        company_id: COMPANY.to_owned(),
        branch_id: Some("branch-1".to_owned()),
        request_id: request_id.to_owned(),
        source,
        field_access: BTreeMap::from([
            (
                "note".to_owned(),
                FieldAccess {
                    locked: false,
                    readable: true,
                },
            ),
            (
                "hours".to_owned(),
                FieldAccess {
                    locked: false,
                    readable: true,
                },
            ),
        ]),
        money_read: false,
        approved_extension_fields: approved(),
        instruction: "Draft a shift record menu".to_owned(),
        synthetic_row_count: 2,
    }
}

async fn generate(
    pool: &DatabasePool,
    generation: Double,
    value: MenuGenerationInput,
) -> Result<MenuGenerationRecord, SupplementaryMenuError> {
    PgUnitOfWork::new(pool.clone())
        .run::<MenuGenerationRecord, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let mut generation = generation.clone();
                let value = value.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    generate_menu_draft(&mut generation, &mut ports, &value).await
                })
            },
        )
        .await
}

#[tokio::test]
async fn three_funding_conformance_leaves_core_unchanged_and_published_serving() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        let core_before = core_snapshot(&pool).await;
        assert!(read_draft(&pool).await.is_none());

        bootstrap(&pool).await;
        let published = read_pub(&pool).await;
        assert_eq!(published.version, 1);
        assert_eq!(published.state, MenuDefinitionState::Published);
        assert_eq!(published.content_hash().len(), 64);
        assert_eq!(count(&pool, "supplementary_menu_published").await, 1);
        assert_eq!(count(&pool, "supplementary_menu_assessments").await, 1);
        assert_eq!(count(&pool, "supplementary_menu_generation_drafts").await, 0);
        assert_eq!(count(&pool, "supplementary_menu_pending_review").await, 0);

        let cases: [(MenuGenerationFunding, FundingSource, fn() -> MenuResolvedEndpoint); 3] = [
            (MenuGenerationFunding::Byok, FundingSource::Byok, resolved_byok),
            (MenuGenerationFunding::Local, FundingSource::Local, resolved_local),
            (MenuGenerationFunding::Erpx, FundingSource::Erpx, resolved_erpx),
        ];

        let mut payloads: Vec<Vec<AiMessage>> = Vec::new();
        let mut last_draft: Option<MenuDraftRecord> = None;
        for (funding, scope_funding, resolved) in cases {
            let resolved = resolved();
            let snap = resolved.snapshot.clone();
            let double = Double::new(
                resolved,
                Ok(draft_value("Shift record notes", 2, false)),
            );
            let seen = double.seen.clone();
            let request_id = format!("menu-gen-{}", funding.as_str());
            let record = generate(
                &pool,
                double,
                input(published.clone(), &request_id),
            )
            .await
            .unwrap();
            assert_eq!(record.funding, funding);
            assert_eq!(record.provider, snap.provider);
            assert_eq!(record.model, snap.model);
            assert_eq!(record.input_tokens, 11);
            assert_eq!(record.output_tokens, 7);
            assert_eq!(record.draft.definition.version, 2);
            assert_eq!(record.draft.definition.state, MenuDefinitionState::Draft);
            assert_eq!(record.draft.definition.title, "Shift record notes");
            let provenance = &record.draft.provenance;
            assert_eq!(provenance.snapshot_id, snap.snapshot_id);
            assert_eq!(provenance.funding, funding);
            assert_eq!(provenance.provider, snap.provider);
            assert_eq!(provenance.model, snap.model);
            assert_eq!(provenance.feature, "menu-generation");
            assert_eq!(provenance.connection_id, snap.connection_id);
            assert_eq!(provenance.revision, snap.revision);
            assert_eq!(provenance.settings_version, snap.settings_version);
            assert_eq!(provenance.source_version, 1);
            let assessment = classify_menu_impact(&published, &record.draft.definition);
            assert_eq!(assessment.impact.level, MenuImpactLevel::Low);
            assert_eq!(assessment.published_version, 1);
            assert_eq!(assessment.draft_version, 2);
            assert_eq!(assessment.content_hash, record.draft.definition.content_hash());
            {
                let seen = seen.lock().unwrap();
                assert_eq!(seen.calls, 1);
                assert_eq!(seen.scopes.len(), 1);
                let scope = &seen.scopes[0];
                assert_eq!(scope.holding_id, HOLDING);
                assert_eq!(scope.company_id, COMPANY);
                assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
                assert_eq!(scope.connection_id, snap.connection_id);
                assert_eq!(scope.funding_source, scope_funding);
                assert_eq!(scope.feature, "menu-generation");
                assert_eq!(scope.request_id, request_id);
                let payload = seen.messages[0].clone();
                let text = format!("{payload:?}");
                assert!(text.contains("synthetic-0001"), "{text}");
                assert!(text.contains("shift.note"), "{text}");
                assert!(text.contains("shift.hours"), "{text}");
                payloads.push(payload);
            }
            assert_eq!(read_draft(&pool).await.as_ref(), Some(&record.draft));
            assert_eq!(read_pub(&pool).await, published);
            assert_eq!(count(&pool, "supplementary_menu_pending_review").await, 0);
            last_draft = Some(record.draft.clone());
        }
        assert_eq!(payloads.len(), 3);
        assert!(payloads.windows(2).all(|pair| pair[0] == pair[1]));
        for (funding, _, _) in cases {
            assert_eq!(funding_count(&pool, funding.as_str()).await, 1);
        }
        assert_eq!(count(&pool, "supplementary_menu_generation_drafts").await, 3);
        assert_eq!(count(&pool, "supplementary_menu_assessments").await, 1);

        for (funding, _, resolved) in cases {
            let double = Double::new(
                resolved(),
                Ok(draft_value("Shift record notes", 2, true)),
            );
            let seen = double.seen.clone();
            let request_id = format!("menu-gen-denied-{}", funding.as_str());
            let error = generate(&pool, double, input(published.clone(), &request_id))
                .await
                .unwrap_err();
            assert_eq!(code(&error), "MENU_DEFINITION_UNAPPROVED_FIELD");
            assert_eq!(seen.lock().unwrap().calls, 1);
            assert_eq!(read_draft(&pool).await, last_draft);
            assert_eq!(read_pub(&pool).await, published);
            assert_eq!(count(&pool, "supplementary_menu_generation_drafts").await, 3);
        }

        for (funding, _, resolved) in cases {
            let double = Double::new(
                resolved(),
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "AI_PROVIDER_UNAVAILABLE",
                    "Provider unavailable.",
                )),
            );
            let seen = double.seen.clone();
            let request_id = format!("menu-gen-failed-{}", funding.as_str());
            let error = generate(&pool, double, input(published.clone(), &request_id))
                .await
                .unwrap_err();
            assert_eq!(code(&error), "AI_PROVIDER_UNAVAILABLE");
            assert_eq!(seen.lock().unwrap().calls, 1);
            assert_eq!(read_draft(&pool).await, last_draft);
            assert_eq!(read_pub(&pool).await, published);
            assert_eq!(count(&pool, "supplementary_menu_generation_drafts").await, 3);
        }

        let served = read_pub(&pool).await;
        let validated = served
            .validate_submission_value(
                &approved(),
                &BTreeSet::new(),
                &json!({"note": "Morning shift", "hours": 8}),
            )
            .unwrap();
        assert_eq!(validated.version, 1);
        assert_eq!(validated.collection, "ext_shift_records");
        assert_eq!(
            validated.extension_values.get("shift.note").map(|v| v.as_json()),
            Some(json!("Morning shift"))
        );
        assert_eq!(
            validated.extension_values.get("shift.hours").map(|v| v.as_json()),
            Some(json!(8))
        );

        assert_eq!(count(&pool, "supplementary_menu_published").await, 1);
        assert_eq!(count(&pool, "supplementary_menu_pending_review").await, 0);
        assert_eq!(count(&pool, "supplementary_menu_assessments").await, 1);
        assert_eq!(count(&pool, "supplementary_menu_generation_drafts").await, 3);
        assert_eq!(core_snapshot(&pool).await, core_before);
    })
    .await;
}
