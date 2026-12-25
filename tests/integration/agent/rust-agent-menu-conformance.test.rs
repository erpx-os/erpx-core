#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_agent_server::public::quota::FundingSource;
use erpx_agent_server::public::supplementary_menu::{
    FieldAccess, MenuDefinition, MenuDefinitionState, MenuDraftRecord, MenuFieldKind,
    MenuGenerationFunding, MenuGenerationInput, MenuGenerationPorts, MenuGenerationRecord,
    MenuHumanDecision, MenuImpactLevel, MenuProviderSnapshot, MenuPublishInput,
    MenuPublishOutcome,
    MenuResolvedEndpoint, MenuSubmissionInput, MenuSubmissionReadInput, MenuSubmissionValue,
    PgSupplementaryMenu, SupplementaryMenuError, SupplementaryMenuPorts, ValidatedMenuSubmission,
    VisibleMenuSubmission, classify_menu_impact, generate_menu_draft,
    publish_initial_menu_definition, read_menu_submissions, submit_menu_submission,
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
    let draft = draft_value("Shift record", 1, false);
    let submitted = MenuPublishInput {
        draft: draft.clone(),
        approved_extension_fields: approved(),
        decision: MenuHumanDecision::Pending,
        actor_id: Some("author-1".to_owned()),
        has_publish_permission: true,
        version_in_use: 0,
        approver_roles: BTreeSet::new(),
        organization_approver: true,
        author_id: None,
    };
    let value = MenuPublishInput {
        draft,
        approved_extension_fields: approved(),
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
                let value = value.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    let submitted_gate =
                        publish_initial_menu_definition(&mut ports, &submitted).await?;
                    assert_eq!(
                        submitted_gate.outcome,
                        MenuPublishOutcome::RequiresReview
                    );
                    let gate =
                        publish_initial_menu_definition(&mut ports, &value).await?;
                    assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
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

fn submit_input(
    authorized: &[&str],
    submission: Value,
    expected_version: i64,
) -> MenuSubmissionInput {
    MenuSubmissionInput {
        menu_id: MENU.to_owned(),
        company_id: COMPANY.to_owned(),
        expected_version,
        approved_extension_fields: approved(),
        actor_roles: BTreeSet::new(),
        authorized_fields: authorized.iter().map(|field| field.to_string()).collect(),
        money_write: false,
        submission,
    }
}

async fn submit(
    pool: &DatabasePool,
    value: MenuSubmissionInput,
    actor: &str,
    key: &str,
) -> Result<ValidatedMenuSubmission, SupplementaryMenuError> {
    let actor = actor.to_owned();
    let key = key.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<ValidatedMenuSubmission, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let value = value.clone();
                let actor = actor.clone();
                let key = key.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    submit_menu_submission(&mut ports, &value, &actor, None, None, &key).await
                })
            },
        )
        .await
}

async fn read_visible(
    pool: &DatabasePool,
    authorized: &[&str],
    actor: Option<&str>,
) -> Result<Vec<VisibleMenuSubmission>, SupplementaryMenuError> {
    let value = MenuSubmissionReadInput {
        menu_id: MENU.to_owned(),
        company_id: COMPANY.to_owned(),
        expected_version: 1,
        approved_extension_fields: approved(),
        actor_roles: BTreeSet::new(),
        authorized_fields: authorized.iter().map(|field| field.to_string()).collect(),
        money_allowed: false,
        actor_id: actor.map(str::to_owned),
        read_all_records: false,
        branch_id: None,
        department_id: None,
    };
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<VisibleMenuSubmission>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let value = value.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    read_menu_submissions(&mut ports, &value).await
                })
            },
        )
        .await
}

async fn submission_rows(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM erpx_menu_form_submissions WHERE company_id=$1 AND menu_id=$2",
    )
    .bind(COMPANY)
    .bind(MENU)
    .fetch_one(pool.raw())
    .await
    .unwrap()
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
        assert_eq!(count(&pool, "supplementary_menu_assessments").await, 2);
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
        assert_eq!(count(&pool, "supplementary_menu_assessments").await, 2);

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
        assert_eq!(count(&pool, "supplementary_menu_assessments").await, 2);
        assert_eq!(count(&pool, "supplementary_menu_generation_drafts").await, 3);
        assert_eq!(core_snapshot(&pool).await, core_before);
    })
    .await;
}

#[tokio::test]
async fn published_form_projection_and_submitted_value_authorization_are_enforced() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        bootstrap(&pool).await;
        let served = read_pub(&pool).await;
        let staff: BTreeSet<String> = ["staff".to_owned()].into_iter().collect();
        let managers: BTreeSet<String> = ["managers".to_owned()].into_iter().collect();
        let all: BTreeSet<String> = ["note".to_owned(), "hours".to_owned()].into_iter().collect();

        let projected = served
            .form_fields(&approved(), &BTreeSet::new(), &all, false)
            .unwrap();
        let names: Vec<&str> = projected.iter().map(|field| field.name.as_str()).collect();
        assert_eq!(names, ["note", "hours"]);
        assert_eq!(projected[0].kind, MenuFieldKind::Text);
        assert_eq!(projected[1].kind, MenuFieldKind::Number);
        assert_eq!(projected[0].extension_field, "shift.note");
        assert_eq!(projected[1].extension_field, "shift.hours");
        assert!(projected[0].required);
        assert!(!projected[1].required);

        let hours_only: BTreeSet<String> = ["hours".to_owned()].into_iter().collect();
        let narrowed = served
            .form_fields(&approved(), &BTreeSet::new(), &hours_only, false)
            .unwrap();
        let names: Vec<&str> = narrowed.iter().map(|field| field.name.as_str()).collect();
        assert_eq!(names, ["hours"]);

        let stored: BTreeMap<String, Value> = [
            ("note".to_owned(), json!("Morning shift")),
            ("hours".to_owned(), json!(8)),
            ("bogus".to_owned(), json!(1)),
        ]
        .into_iter()
        .collect();
        let visible = served
            .visible_values(&approved(), &BTreeSet::new(), &all, false, false, &stored)
            .unwrap();
        assert_eq!(
            visible.get("note"),
            Some(&MenuSubmissionValue::Text("Morning shift".to_owned()))
        );
        assert_eq!(
            visible.get("hours"),
            Some(&MenuSubmissionValue::Number(8))
        );
        assert!(!visible.contains_key("bogus"));
        let visible_hours = served
            .visible_values(
                &approved(),
                &BTreeSet::new(),
                &hours_only,
                false,
                false,
                &stored,
            )
            .unwrap();
        assert_eq!(visible_hours.len(), 1);
        assert!(visible_hours.contains_key("hours"));

        let mut gated = served.clone();
        gated.fields[0].audience = vec!["managers".to_owned()];
        gated.fields[0].default = Some(json!("n/a"));
        gated.materialize_audiences();
        let staff_form = gated
            .form_fields(&approved(), &staff, &all, false)
            .unwrap();
        let names: Vec<&str> = staff_form.iter().map(|field| field.name.as_str()).collect();
        assert_eq!(names, ["hours"]);
        let manager_form = gated
            .form_fields(&approved(), &managers, &all, false)
            .unwrap();
        assert_eq!(manager_form[0].name, "note");
        assert_eq!(manager_form[0].default, Some(json!("n/a")));
        assert_eq!(
            gated
                .validate_submission_value(&approved(), &staff, &json!({"note": "x", "hours": 8}))
                .unwrap_err()
                .code,
            "MENU_SUBMISSION_FIELD_NOT_PERMITTED"
        );
        let staff_validated = gated
            .validate_submission_value(&approved(), &staff, &json!({"hours": 8}))
            .unwrap();
        assert!(!staff_validated.values.contains_key("note"));
        assert!(!staff_validated.extension_values.contains_key("shift.note"));
        assert_eq!(
            gated
                .validate_submission_value(&approved(), &managers, &json!({"hours": 8}))
                .unwrap_err()
                .code,
            "MENU_SUBMISSION_REQUIRED_MISSING"
        );

        assert_eq!(submission_rows(&pool).await, 0);
        let permitted = submit(
            &pool,
            submit_input(&["note", "hours"], json!({"note": "Morning shift", "hours": 8}), 1),
            "editor-1",
            "submission-key-001",
        )
        .await
        .unwrap();
        assert_eq!(permitted.version, 1);
        assert_eq!(permitted.collection, "ext_shift_records");
        assert_eq!(
            permitted.extension_values.get("shift.note").map(|v| v.as_json()),
            Some(json!("Morning shift"))
        );
        assert_eq!(
            permitted.extension_values.get("shift.hours").map(|v| v.as_json()),
            Some(json!(8))
        );
        assert_eq!(submission_rows(&pool).await, 1);
        let extensions: String = sqlx::query_scalar(
            "SELECT extension_values_json::text FROM erpx_menu_form_submissions \
             WHERE company_id=$1 AND menu_id=$2",
        )
        .bind(COMPANY)
        .bind(MENU)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert!(extensions.contains("shift.note"), "{extensions}");
        assert!(extensions.contains("shift.hours"), "{extensions}");

        let read = read_visible(&pool, &["note", "hours"], Some("editor-1"))
            .await
            .unwrap();
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].actor_id.as_deref(), Some("editor-1"));
        assert_eq!(
            read[0].values.get("hours"),
            Some(&MenuSubmissionValue::Number(8))
        );
        let read_hours = read_visible(&pool, &["hours"], Some("editor-1"))
            .await
            .unwrap();
        assert_eq!(read_hours.len(), 1);
        assert!(!read_hours[0].values.contains_key("note"));
        assert!(read_hours[0].values.contains_key("hours"));
        assert!(
            read_visible(&pool, &["note", "hours"], Some("someone-else"))
                .await
                .unwrap()
                .is_empty()
        );

        let denied: [(&[&str], Value, i64, &str, &str); 7] = [
            (
                &["hours"],
                json!({"note": "x"}),
                1,
                "submission-key-002",
                "MENU_SUBMISSION_FIELD_NOT_PERMITTED",
            ),
            (
                &["note", "hours", "bogus"],
                json!({"note": "x", "bogus": 1}),
                1,
                "submission-key-003",
                "MENU_SUBMISSION_UNKNOWN_FIELD",
            ),
            (
                &["note", "hours"],
                json!({"note": "x", "shift.note": "forged"}),
                1,
                "submission-key-004",
                "MENU_SUBMISSION_INVALID",
            ),
            (
                &["note", "hours"],
                json!({"note": "x", "hours": "8"}),
                1,
                "submission-key-005",
                "MENU_SUBMISSION_TYPE_MISMATCH",
            ),
            (
                &["note", "hours"],
                json!({"hours": 8}),
                1,
                "submission-key-006",
                "MENU_SUBMISSION_REQUIRED_MISSING",
            ),
            (
                &["note", "hours"],
                json!({"note": "x", "hours": 8}),
                2,
                "submission-key-007",
                "MENU_SUBMISSION_VERSION_MISMATCH",
            ),
            (
                &["note", "hours"],
                json!({"note": "x"}),
                1,
                "submission-key-008",
                "MENU_SUBMISSION_UNAUTHENTICATED",
            ),
        ];
        for (index, (authorized, submission, version, key, expected)) in denied.iter().enumerate()
        {
            let actor = if index == denied.len() - 1 { " " } else { "editor-1" };
            let error = submit(&pool, submit_input(authorized, submission.clone(), *version), actor, key)
                .await
                .unwrap_err();
            assert_eq!(code(&error), *expected, "{submission}");
            assert_eq!(submission_rows(&pool).await, 1, "{submission}");
        }
        assert_eq!(
            read_visible(&pool, &["note", "hours"], Some("editor-1"))
                .await
                .unwrap()
                .len(),
            1
        );
    })
    .await;
}
