//! Native guided-intake owner store over a real migrated PostgreSQL unit.
//!
//! Deterministic AI is injected behind the owner's `GuidedIntakeAi` port; the
//! production reqwest transport is never used here. The test proves that one
//! serializable unit reserves, completes and records a turn, that an exact
//! replay returns the stored receipt, that a conflicting key is refused and
//! that every path passes the authority gate exactly once per call.

#![allow(dead_code)]
#[path = "../../support/operations/rust-operations-database.rs"]
mod fixture;

use erpx_agent_server::public::guided_intake_ports::{
    AiUsageStatement, AiUsageStatus, AssistantInvocationOutcome, AssistantInvocationTurn,
    GuidedIntakeActor,
    ai_usage_statement, record_assistant_invocation,
};
use erpx_operations_server::public::guided_intake::{
    CompleteGuidedIntake, GuidedIntakeAction, GuidedIntakeAi, GuidedIntakeAiFuture,
    GuidedIntakeAiRequest,
    GuidedIntakeAiResponse, GuidedIntakeRequest, GuidedIntakeResult, GuidedIntakeRuntime,
    IntakeGovernance, IntakeIntent, IntakeProvider, IntakeSource, InvocationOutcome,
    PrepareInput, PreviousIntake, fail_turn, guided_intake_options,
    prepare_guided_intake, read_previous, read_sources, ready_turn, reserve_turn, sha256_hex,
};
use erpx_platform_runtime_server::public::http_support::{Body, Request, StatusCode};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_operations_server::public::guided_intake::{
    router_with_backends, GuidedIntakeBackend, GuidedIntakeHttpRequest,
    GuidedIntakeOptions,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tower::ServiceExt;
use serde_json::json;
use sqlx::PgConnection;
use tokio::sync::Mutex;

async fn migrate(pool: &DatabasePool) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(&root, MigrationTrack::HoldingWrite).await.unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations).await.unwrap();
}

#[derive(Clone, Copy)]
struct DeterministicAi;

impl GuidedIntakeAi for DeterministicAi {
    fn generate(&self, _: GuidedIntakeAiRequest) -> GuidedIntakeAiFuture<'_> {
        Box::pin(async {
            Ok(GuidedIntakeAiResponse {
                content: r#"{"intent":"task","summary":"Prepare a task","draft":{"title":"Follow up"},"sourceIds":["page:home"]}"#.into(),
                input_tokens: 7,
                output_tokens: 3,
            })
        })
    }
}

struct Runtime<'c> {
    connection: Mutex<&'c mut PgConnection>,
    events: Mutex<Vec<&'static str>>,
    actor: GuidedIntakeActor,
    request: GuidedIntakeRequest,
    governance: IntakeGovernance,
    provider: IntakeProvider,
}

impl GuidedIntakeRuntime for Runtime<'_> {
    fn now(&self) -> i64 { 1_800_000_000_000 }

    async fn check_authority(&self) -> Result<(), BusinessError> {
        self.events.lock().await.push("authority");
        Ok(())
    }

    fn actions(&self, suggested: IntakeIntent) -> Vec<GuidedIntakeAction> {
        vec![GuidedIntakeAction {
            id: IntakeIntent::Task,
            label: "Create a task".into(),
            href: "/holdings/acme/projects-routines/tasks/new".into(),
            suggested: suggested == IntakeIntent::Task,
        }]
    }

    fn canonical_page(&self, path: &str) -> Result<String, BusinessError> {
        if path == "/home" { Ok("/home".into()) } else {
            Err(BusinessError::invalid("AI_CONTEXT_UNSUPPORTED", "Unsupported page."))
        }
    }

    fn source_allowed(&self, _: &str, allowed: &[String]) -> bool {
        allowed.iter().any(|value| value == "/" || value == "/home")
    }

    fn provider(&self) -> Result<IntakeProvider, BusinessError> { Ok(self.provider.clone()) }

    async fn governance(&self, _: &str, _: &str, _: &str) -> Result<IntakeGovernance, BusinessError> {
        Ok(self.governance.clone())
    }

    async fn validate_governance(&self, _: &str, _: &IntakeGovernance) -> Result<(), BusinessError> {
        self.events.lock().await.push("validate");
        Ok(())
    }

    async fn sources(&self, path: &str) -> Result<Vec<IntakeSource>, BusinessError> {
        let mut connection = self.connection.lock().await;
        read_sources(
            &mut connection,
            &self.request.company_id,
            &self.request.user_id,
            &self.request.assignment_id,
            &self.request.scope_key,
            path,
        )
        .await
    }

    async fn previous(&self, id: &str) -> Result<Option<PreviousIntake>, BusinessError> {
        let mut connection = self.connection.lock().await;
        read_previous(&mut connection, id).await
    }

    async fn reserve(&self, request: &GuidedIntakeRequest, path: &str, governance: &IntakeGovernance) -> Result<(), BusinessError> {
        self.events.lock().await.push("reserve");
        let mut connection = self.connection.lock().await;
        reserve_turn(&mut connection, request, path, governance, self.now()).await
    }

    async fn complete(
        &self,
        completion: CompleteGuidedIntake<'_>,
    ) -> Result<(), BusinessError> {
        let CompleteGuidedIntake {
            request,
            provider,
            result,
            sources_json,
            input_tokens,
            output_tokens,
            ..
        } = completion;
        self.events.lock().await.push("complete");
        let mut connection = self.connection.lock().await;
        let snapshot: erpx_agent_server::public::guided_intake_ports::AiProviderSnapshot =
            serde_json::from_value(provider.snapshot.clone()).map_err(|_| unavailable())?;
        ready_turn(&mut connection, request, result, sources_json, self.now()).await?;
        ai_usage_statement(
            &mut connection,
            AiUsageStatement {
                id: &request.key,
                snapshot: &snapshot,
                feature: "guided-intake",
                status: AiUsageStatus::Succeeded,
                input_tokens,
                output_tokens,
                branch_id: request.branch_id.as_deref(),
                now: self.now(),
            },
        )
        .await
        .map(|_| ())
        .map_err(into_business)
    }

    async fn failed(&self, request: &GuidedIntakeRequest, message: &str, _: &IntakeProvider) -> Result<(), BusinessError> {
        self.events.lock().await.push("failed");
        let mut connection = self.connection.lock().await;
        fail_turn(&mut connection, request, message, self.now()).await
    }

    async fn record_invocation(
        &self,
        governance: &IntakeGovernance,
        request: &GuidedIntakeRequest,
        provider: &IntakeProvider,
        outcome: InvocationOutcome,
    ) -> Result<(), BusinessError> {
        self.events.lock().await.push("invocation");
        let policy = erpx_agent_server::public::governance::AssistantPolicy {
            assignment_id: governance.assignment_id.clone(),
            assignment_version: governance.assignment_version,
            agent_version_id: governance.agent_version_id.clone(),
            agent_version_revision: governance.agent_version_revision,
            catalog_version: governance.catalog_version,
            pool_id: governance.pool_id.clone(),
            pool_version: governance.pool_version,
            prompt: governance.prompt.clone(),
            allowed_sources: governance.allowed_sources.clone(),
        };
        let turn = AssistantInvocationTurn {
            governance: erpx_agent_server::public::governance::AssistantGovernance {
                session_id: governance.session_id.clone(),
                policy,
            },
            turn_id: request.key.clone(),
            question: request.message.clone(),
            sources: json!([]),
            provider: provider.snapshot.clone(),
            outcome: match outcome {
                InvocationOutcome::Succeeded { input_tokens, output_tokens } =>
                    AssistantInvocationOutcome::Succeeded { input_tokens, output_tokens },
                InvocationOutcome::Failed { error } => AssistantInvocationOutcome::Failed { error },
            },
        };
        let mut connection = self.connection.lock().await;
        record_assistant_invocation(&mut connection, &self.actor, &turn, self.now())
            .await
            .map(|_| ())
            .map_err(into_business)
    }

    async fn hash(&self, value: &str) -> Result<String, BusinessError> {
        let mut connection = self.connection.lock().await;
        sha256_hex(&mut connection, value).await
    }

    fn ai(&self) -> &dyn GuidedIntakeAi { &DeterministicAi }
}

fn unavailable() -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, "AI_TEST_STORE_UNAVAILABLE", "Unavailable.")
}

fn into_business(error: erpx_platform_runtime_server::public::postgres::PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(error) => error,
        erpx_platform_runtime_server::public::postgres::PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn governance() -> IntakeGovernance {
    IntakeGovernance {
        session_id: "ai-session-guided-intake".into(),
        assignment_id: None,
        assignment_version: None,
        agent_version_id: None,
        agent_version_revision: None,
        catalog_version: None,
        pool_id: None,
        pool_version: None,
        prompt: None,
        allowed_sources: vec!["/".into()],
    }
}

fn request(key: &str, message: &str) -> GuidedIntakeRequest {
    GuidedIntakeRequest {
        user_id: "intake-user".into(),
        company_id: "co-guided".into(),
        assignment_id: "assignment-guided".into(),
        scope_key: "scope-guided".into(),
        holding_slug: "acme".into(),
        branch_id: None,
        context_path: "/home".into(),
        message: message.into(),
        key: key.into(),
    }
}

fn input() -> PrepareInput {
    PrepareInput { message: "Follow up".into(), context_path: "/home".into() }
}

async fn seed(connection: &mut PgConnection) {
    let now = 1_800_000_000_000_i64;
    sqlx::query(
        "INSERT INTO ai_private_sessions(id,company_id,user_id,assignment_id,scope_key,conversation_key,created_at,last_used_at,generation) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,1) ON CONFLICT DO NOTHING",
    )
    .bind(governance().session_id)
    .bind("co-guided")
    .bind("intake-user")
    .bind("assignment-guided")
    .bind("scope-guided")
    .bind("intake:/home")
    .bind(now)
    .bind(now)
    .execute(&mut *connection)
    .await
    .unwrap();
}

#[tokio::test]
async fn prepare_is_idempotent_and_authority_guarded() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let mut connection: PgConnection = pool.raw().acquire().await.unwrap().detach();
        seed(&mut connection).await;
        let mut tx = sqlx::Connection::begin(&mut connection).await.unwrap();
        let actor = GuidedIntakeActor::new("co-guided", "intake-user", "assignment-guided");
        let runtime = Runtime {
            connection: Mutex::new(&mut *tx),
            events: Mutex::new(Vec::new()),
            actor,
            request: request("key-12345678", "Follow up"),
            governance: governance(),
            provider: IntakeProvider {
                snapshot: json!({
                    "companyId":"co-guided","connectionId":null,"revision":0,
                    "settingsVersion":0,"model":"guided-test","kind":"text",
                    "deploymentDigest":"test-digest"
                }),
            },
        };
        let first = prepare_guided_intake(&runtime, &runtime.request, &input()).await.unwrap();
        assert_eq!(first.intent, IntakeIntent::Task);
        assert_eq!(first.draft.get("title").map(String::as_str), Some("Follow up"));
        let events = runtime.events.lock().await.clone();
        assert_eq!(events.iter().filter(|value| **value == "authority").count(), 2);
        assert!(events.contains(&"reserve"));
        assert!(events.contains(&"complete"));
        assert!(events.contains(&"invocation"));
        let replay = prepare_guided_intake(&runtime, &runtime.request, &input()).await.unwrap();
        assert_eq!(replay, first);
        let conflicting = prepare_guided_intake(
            &runtime,
            &request("key-12345678", "Different message"),
            &PrepareInput { message: "Different message".into(), context_path: "/home".into() },
        )
        .await
        .unwrap_err();
        assert_eq!(conflicting.code, "IDEMPOTENCY_CONFLICT");
        let options = guided_intake_options(&runtime).await.unwrap();
        assert!(options.unavailable.is_none());
        assert!(options.actions.iter().any(|action| action.id == IntakeIntent::Task));
        drop(runtime);
        tx.rollback().await.unwrap();
    })
    .await;
}

/// Owner ingress accepts only the exact registered Host and Origin, a bounded
/// JSON body and a valid Idempotency-Key; every success is a `{data}` envelope.
#[derive(Clone, Copy)]
struct StubBackend;

impl GuidedIntakeBackend for StubBackend {
    fn options<'a>(
        &'a self,
        _: GuidedIntakeHttpRequest<'a>,
    ) -> Pin<Box<dyn Future<Output = Result<GuidedIntakeOptions, BusinessError>> + Send + 'a>> {
        Box::pin(async {
            Ok(GuidedIntakeOptions {
                actions: vec![GuidedIntakeAction {
                    id: IntakeIntent::Task,
                    label: "Create a task".into(),
                    href: "/holdings/acme/projects-routines/tasks/new".into(),
                    suggested: false,
                }],
                unavailable: None,
            })
        })
    }

    fn prepare<'a>(
        &'a self,
        request: GuidedIntakeHttpRequest<'a>,
        input: PrepareInput,
    ) -> Pin<Box<dyn Future<Output = Result<GuidedIntakeResult, BusinessError>> + Send + 'a>> {
        Box::pin(async move {
            if request.headers.contains_key("x-erpx-api-transport") {
                assert_eq!(request.key, Some("public-idempotency-key"));
                assert_eq!(input.message, "Follow up");
                assert_eq!(input.context_path, "/home");
            }
            Ok(GuidedIntakeResult {
                intent: IntakeIntent::Task,
                summary: "Prepare a task".into(),
                draft: Default::default(),
                missing: Vec::new(),
                sources: Vec::new(),
                actions: Vec::new(),
            })
        })
    }
}

#[tokio::test]
async fn router_enforces_exact_ingress_and_wraps_data() {
    let app = router_with_backends([(
        erpx_operations_server::public::guided_intake::GuidedIntakeTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.jesadakorn.com".into(),
        },
        Arc::new(StubBackend) as Arc<dyn GuidedIntakeBackend>,
    )])
    .unwrap();

    let get = Request::builder()
        .method("GET")
        .uri("/api/v1/holdings/acme/assistant/intake")
        .header("host", "acme.jesadakorn.com")
        .header("origin", "https://acme.jesadakorn.com")
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(get).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = erpx_platform_runtime_server::public::http_support::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert!(value.get("data").is_some() && value.as_object().is_some_and(|map| map.len() == 1));

    let denied = Request::builder()
        .method("GET")
        .uri("/api/v1/holdings/acme/assistant/intake")
        .header("host", "acme.jesadakorn.com")
        .header("origin", "https://other.example.test")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(denied).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );

    let missing_key = Request::builder()
        .method("POST")
        .uri("/api/v1/holdings/acme/assistant/intake")
        .header("host", "acme.jesadakorn.com")
        .header("origin", "https://acme.jesadakorn.com")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"message":"Follow up"}"#))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(missing_key).await.unwrap().status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let prepared = Request::builder()
        .method("POST")
        .uri("/api/v1/holdings/acme/assistant/intake")
        .header("host", "acme.jesadakorn.com")
        .header("origin", "https://acme.jesadakorn.com")
        .header("content-type", "application/json")
        .header("idempotency-key", "key-12345678")
        .body(Body::from(r#"{"message":"Follow up"}"#))
        .unwrap();
    let response = app.oneshot(prepared).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = erpx_platform_runtime_server::public::http_support::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        value.get("data").and_then(|data| data.get("intent")).and_then(serde_json::Value::as_str),
        Some("task")
    );
}

#[tokio::test]
async fn public_guided_intake_preserves_next_wire_and_private_transport() {
    let app = router_with_backends([(
        erpx_operations_server::public::guided_intake::GuidedIntakeTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.jesadakorn.com".into(),
        },
        Arc::new(StubBackend) as Arc<dyn GuidedIntakeBackend>,
    )]).unwrap();
    let request = |method: &str, query: &str, body: &'static str, public: bool| {
        let mut builder = Request::builder()
            .method(method)
            .uri(format!("/api/v1/holdings/acme/assistant/intake{query}"))
            .header("host", "acme.jesadakorn.com")
            .header("origin", "https://acme.jesadakorn.com")
            .header("idempotency-key", "public-idempotency-key");
        if public {
            builder = builder.header("x-erpx-api-transport", "public");
        }
        builder.body(Body::from(body)).unwrap()
    };
    let send = |request: Request| {
        let app = app.clone();
        async move {
            let response = app.oneshot(request).await.unwrap();
            let (parts, bytes) = response.into_parts();
            let body = erpx_platform_runtime_server::public::http_support::body::to_bytes(bytes, 64 * 1024).await.unwrap();
            (parts, serde_json::from_slice::<serde_json::Value>(&body).unwrap())
        }
    };
    let (parts, body) = send(request("GET", "?unrelated=ignored", "", true)).await;
    assert_eq!(parts.status, StatusCode::OK);
    assert_eq!(parts.headers["cache-control"], "private, no-store");
    assert_eq!(body["data"]["actions"][0]["href"], "/holdings/acme/projects-routines/tasks/new");
    let (parts, body) = send(request("POST", "?unrelated=ignored",
        r#"{"message":" Follow up ","extra":"removed"}"#, true)).await;
    assert_eq!(parts.status, StatusCode::OK);
    assert_eq!(body.as_object().unwrap().len(), 1);
    assert_eq!(body["data"]["intent"], "task");

    let (parts, body) = send(request("POST", "", "{", true)).await;
    assert_eq!(parts.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(body["error"]["code"], "INTERNAL_ERROR");
    let (parts, body) = send(request("POST", "", r#"{"message":"Follow up","contextPath":null}"#, true)).await;
    assert_eq!(parts.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body, json!({"error":{"code":"VALIDATION_FAILED","message":"Invalid input: expected string, received null"}}));

    let (parts, _) = send(request("GET", "?unrelated=ignored", "", false)).await;
    assert_eq!(parts.status, StatusCode::UNPROCESSABLE_ENTITY);
    let (parts, _) = send(request("POST", "", r#"{"message":"Follow up"}"#, false)).await;
    assert_eq!(parts.status, StatusCode::UNPROCESSABLE_ENTITY);
}
