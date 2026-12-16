//! Native Records request-AI queue/status parity on the disposable Holding
//! database with current Account/IAM authority and the deterministic AI double.
//!
//! The lead must register this file as a `[[test]]` target in
//! `platform/composition/Cargo.toml` (registration is deliberately outside
//! this worker's edit scope).
#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;

use erpx_platform_composition::records_request_ai::{
    QueueRequestAiInput, RequestAiConfiguration, RequestAiService, drain_due_request_ai_with_config,
};
use erpx_platform_composition::records_request_ai_provider::RequestAiProviderConfig;
use erpx_platform_composition::records_requests_http::{
    RecordsRequestsBackend, RecordsRequestsFuture, RecordsRequestsTarget, records_requests_router,
};
use erpx_platform_runtime_server::public::http_support::{Body, Request, body::to_bytes};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
};
use erpx_records_server::public::request_ai_drain::{
    ClaimedProposal, ProviderFuture, RequestAiProvider, RequestSnapshot, run_drain_job,
};
use serde_json::json;
use std::sync::Arc;
use tower::ServiceExt;

fn business(
    error: PgTransactionError<erpx_platform_shared_server::public::BusinessError>,
) -> erpx_platform_shared_server::public::BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        other => panic!("expected an owner business failure, got {other:?}"),
    }
}

fn simulation_config() -> RequestAiProviderConfig {
    RequestAiProviderConfig {
        mode: erpx_platform_composition::records_request_ai_provider::RequestAiProviderMode::Simulation,
    }
}

#[tokio::test]
async fn queues_and_reads_request_ai_status_with_the_retained_wire_shape() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        sqlx::query("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','custom_records_writer','Synthetic Records writer',false,1,'active') ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_records_writer',1,'[\"records.read\"]','[]','[\"holding\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        sqlx::query("UPDATE assignments SET role='custom_records_writer',modules_json='[\"support\"]',valid_from=0,valid_until=4102444800000,revoked_at=NULL WHERE user_id='fixture-a' AND company_id='company'").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO employee_requests(id,company_id,kind,category,title,description,location,impact,items_json,currency,state,requester_user_id,created_by,version,evidence_version,created_at,updated_at) VALUES('request-ai-parity','company','service','it','Shared drive','Need access to the shared drive','Office','normal','[]','','draft','fixture-a','fixture-a',1,1,0,0)").execute(pool.raw()).await.unwrap();

        let simulation = simulation_config();
        let service = RequestAiService::new(
            p.authorizer.clone(),
            RequestAiConfiguration::new(
                HoldingId::new("h001").unwrap(),
                CompanyId::new("company").unwrap(),
                "riverside-lantern".into(),
            ),
            p.system.scenario.clock.clone(),
        )
        .with_provider_config(simulation.clone());
        let provider_json = simulation.snapshot_json("company").unwrap();

        let (data, context, view) = service
            .queue_request_ai_with_context(
                "acme.example.test",
                p.maker.clone(),
                {
                    let selection = p.maker_selection.clone();
                    move || Ok(selection)
                },
                "request-ai-parity".into(),
                QueueRequestAiInput {
                    expected_version: 1,
                    retry: false,
                },
                CommandKey::new("ai:queue-1").unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            data,
            json!({"id": "request-ai-parity", "proposalId": "request-ai-ai:queue-1", "state": "queued"})
        );
        assert_eq!(data, view);
        assert_eq!(context["userId"], "fixture-a");

        let row: (String, String, i64, String, String) = sqlx::query_as(
            "SELECT id,state,source_version,provider_json,actor_json FROM request_ai_proposals WHERE id=$1",
        )
        .bind("request-ai-ai:queue-1")
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(row.0, "request-ai-ai:queue-1");
        assert_eq!(row.1, "queued");
        assert_eq!(row.2, 1);
        assert_eq!(row.3, provider_json);
        let actor: serde_json::Value = serde_json::from_str(&row.4).unwrap();
        assert_eq!(actor["userId"], "fixture-a");
        assert_eq!(actor["assignmentId"], "finance-fixture-a");

        let (status, _) = service
            .request_ai_status_with_context(
                "acme.example.test",
                p.maker.clone(),
                {
                    let selection = p.maker_selection.clone();
                    move || Ok(selection)
                },
                "request-ai-parity".into(),
            )
            .await
            .unwrap();
        assert_eq!(
            status,
            json!({
                "allowed": true,
                "unavailable": null,
                "state": "queued",
                "proposalId": "request-ai-ai:queue-1",
                "sourceVersion": 1,
                "error": null,
                "result": null,
            })
        );

        // Exact replay returns the receipt result without a second proposal.
        let replay = service
            .queue_request_ai_with_context(
                "acme.example.test",
                p.maker.clone(),
                {
                    let selection = p.maker_selection.clone();
                    move || Ok(selection)
                },
                "request-ai-parity".into(),
                QueueRequestAiInput {
                    expected_version: 1,
                    retry: false,
                },
                CommandKey::new("ai:queue-1").unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(replay.0, data);
        let proposals: i64 =
            sqlx::query_scalar("SELECT count(*) FROM request_ai_proposals WHERE request_id='request-ai-parity'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(proposals, 1);
        let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id='ai:queue-1'")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(receipts, 1);

        // A ready proposal with a valid result is projected back to the UI.
        let result = json!({
            "title": "Review draft: Shared drive",
            "description": "Need access to the shared drive",
            "category": null,
            "summary": "Simulation-only draft based on the saved request. A person must review and confirm it.",
            "sources": ["request"],
        })
        .to_string();
        sqlx::query("UPDATE request_ai_proposals SET state='ready',result_json=$1 WHERE id=$2")
            .bind(result)
            .bind("request-ai-ai:queue-1")
            .execute(pool.raw())
            .await
            .unwrap();
        let (ready, _) = service
            .request_ai_status_with_context(
                "acme.example.test",
                p.maker.clone(),
                {
                    let selection = p.maker_selection.clone();
                    move || Ok(selection)
                },
                "request-ai-parity".into(),
            )
            .await
            .unwrap();
        assert_eq!(ready["state"], "ready");
        assert_eq!(ready["result"], json!({
            "title": "Review draft: Shared drive",
            "description": "Need access to the shared drive",
            "category": null,
            "summary": "Simulation-only draft based on the saved request. A person must review and confirm it.",
            "sources": ["request"],
        }));
    })
    .await;
}

#[tokio::test]
async fn a_stale_version_and_a_short_description_are_business_errors() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        sqlx::query("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','custom_records_writer','Synthetic Records writer',false,1,'active') ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_records_writer',1,'[\"records.read\"]','[]','[\"holding\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        sqlx::query("UPDATE assignments SET role='custom_records_writer',modules_json='[\"support\"]',valid_from=0,valid_until=4102444800000,revoked_at=NULL WHERE user_id='fixture-a' AND company_id='company'").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO employee_requests(id,company_id,kind,category,title,description,location,impact,items_json,currency,state,requester_user_id,created_by,version,evidence_version,created_at,updated_at) VALUES('request-ai-short','company','service','it','Short','no','Office','normal','[]','','draft','fixture-a','fixture-a',1,1,0,0)").execute(pool.raw()).await.unwrap();
        let service = RequestAiService::new(
            p.authorizer.clone(),
            RequestAiConfiguration::new(
                HoldingId::new("h001").unwrap(),
                CompanyId::new("company").unwrap(),
                "riverside-lantern".into(),
            ),
            p.system.scenario.clock.clone(),
        )
        .with_provider_config(simulation_config());
        let queue = |version: i64, key: &str| {
            service.queue_request_ai_with_context(
                "acme.example.test",
                p.maker.clone(),
                {
                    let selection = p.maker_selection.clone();
                    move || Ok(selection)
                },
                "request-ai-short".into(),
                QueueRequestAiInput {
                    expected_version: version,
                    retry: false,
                },
                CommandKey::new(key).unwrap(),
            )
        };
        assert_eq!(
            business(queue(1, "ai:short").await.unwrap_err()).code,
            "REQUEST_TEXT_REQUIRED"
        );
        assert_eq!(
            business(queue(2, "ai:stale").await.unwrap_err()).code,
            "VERSION_CONFLICT"
        );
    })
    .await;
}

#[tokio::test]
async fn simulation_drain_prepares_a_ready_result_for_a_queued_proposal() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        sqlx::query("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','custom_records_writer','Synthetic Records writer',false,1,'active') ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_records_writer',1,'[\"records.read\"]','[]','[\"holding\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        sqlx::query("UPDATE assignments SET role='custom_records_writer',modules_json='[\"support\"]',valid_from=0,valid_until=4102444800000,revoked_at=NULL WHERE user_id='fixture-a' AND company_id='company'").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO employee_requests(id,company_id,kind,category,title,description,location,impact,items_json,currency,state,requester_user_id,created_by,version,evidence_version,created_at,updated_at) VALUES('request-ai-drain','company','service','it','Shared drive','Need access to the shared drive','Office','normal','[]','','draft','fixture-a','fixture-a',1,1,0,0)").execute(pool.raw()).await.unwrap();
        let service = RequestAiService::new(
            p.authorizer.clone(),
            RequestAiConfiguration::new(
                HoldingId::new("h001").unwrap(),
                CompanyId::new("company").unwrap(),
                "riverside-lantern".into(),
            ),
            p.system.scenario.clock.clone(),
        )
        .with_provider_config(simulation_config())
        .with_holding_pool(pool.clone());
        service
            .queue_request_ai_with_context(
                "acme.example.test",
                p.maker.clone(),
                {
                    let selection = p.maker_selection.clone();
                    move || Ok(selection)
                },
                "request-ai-drain".into(),
                QueueRequestAiInput {
                    expected_version: 1,
                    retry: false,
                },
                CommandKey::new("ai:drain-1").unwrap(),
            )
            .await
            .unwrap();
        let outcome = service.drain_request_ai_for("request-ai-drain").await.unwrap();
        assert_eq!(outcome.processed, 1);
        assert_eq!(outcome.succeeded, 1);
        let (status, _) = service
            .request_ai_status_with_context(
                "acme.example.test",
                p.maker.clone(),
                {
                    let selection = p.maker_selection.clone();
                    move || Ok(selection)
                },
                "request-ai-drain".into(),
            )
            .await
            .unwrap();
        assert_eq!(status["state"], "ready");
        assert_eq!(status["result"]["sources"], json!(["request"]));
        assert!(status["result"]["summary"].as_str().unwrap().contains("Simulation-only"));
    })
    .await;
}

/// Provider double used only to exercise the owner's failed/retry path. Its
/// code is deliberately outside the stale set so the drain records `failed`.
struct FailingProvider;

impl RequestAiProvider for FailingProvider {
    fn generate<'a>(
        &'a self,
        _: &'a ClaimedProposal,
        _: &'a RequestSnapshot,
    ) -> ProviderFuture<'a> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "AI_TEST_FAILURE",
                "test provider failure",
            ))
        })
    }
}

#[tokio::test]
async fn drain_worker_records_failure_retries_to_ready_and_never_crosses_companies() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        sqlx::query("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','custom_records_writer','Synthetic Records writer',false,1,'active') ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_records_writer',1,'[\"records.read\"]','[]','[\"holding\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        sqlx::query("UPDATE assignments SET role='custom_records_writer',modules_json='[\"support\"]',valid_from=0,valid_until=4102444800000,revoked_at=NULL WHERE user_id='fixture-a' AND company_id='company'").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO employee_requests(id,company_id,kind,category,title,description,location,impact,items_json,currency,state,requester_user_id,created_by,version,evidence_version,created_at,updated_at) VALUES('request-ai-retry','company','service','it','Shared drive','Need access to the shared drive','Office','normal','[]','','draft','fixture-a','fixture-a',1,1,0,0)").execute(pool.raw()).await.unwrap();

        let simulation = simulation_config();
        let service = RequestAiService::new(
            p.authorizer.clone(),
            RequestAiConfiguration::new(
                HoldingId::new("h001").unwrap(),
                CompanyId::new("company").unwrap(),
                "riverside-lantern".into(),
            ),
            p.system.scenario.clock.clone(),
        )
        .with_provider_config(simulation.clone())
        .with_holding_pool(pool.clone());
        let clock = p.system.scenario.clock.clone();

        // A foreign-company proposal with a different request id is planted in
        // the same table. A request-scoped drain must never process it.
        sqlx::query("INSERT INTO employee_requests(id,company_id,kind,category,title,description,location,impact,items_json,currency,state,requester_user_id,created_by,version,evidence_version,created_at,updated_at) VALUES('foreign-request','company-2','service','it','Foreign','Foreign request not ours','Office','normal','[]','','draft','foreign-user','foreign-user',1,1,0,0)").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO request_ai_proposals(id,company_id,request_id,source_version,provider_json,actor_json,state,created_at,updated_at) VALUES('foreign-proposal','company-2','foreign-request',1,'{}','{}','queued',0,0)")
            .execute(pool.raw()).await.unwrap();

        service.queue_request_ai_with_context(
            "acme.example.test",
            p.maker.clone(),
            {
                let selection = p.maker_selection.clone();
                move || Ok(selection)
            },
            "request-ai-retry".into(),
            QueueRequestAiInput { expected_version: 1, retry: false },
            CommandKey::new("ai:retry-queue").unwrap(),
        ).await.unwrap();

        // A failing provider records `failed` on the proposal; the owner owns
        // the lease, the serializable unit and the terminal write.
        let mut connection = pool.raw().acquire().await.unwrap();
        let failed = run_drain_job(&mut connection, clock.now().get(), Some("request-ai-retry"), &FailingProvider).await.unwrap();
        drop(connection);
        assert_eq!(failed.failed, 1);
        let (status, _) = service.request_ai_status_with_context(
            "acme.example.test",
            p.maker.clone(),
            {
                let selection = p.maker_selection.clone();
                move || Ok(selection)
            },
            "request-ai-retry".into(),
        ).await.unwrap();
        assert_eq!(status["state"], "failed");

        // Retry re-queues the same proposal (new idempotency key, retry=true).
        service.queue_request_ai_with_context(
            "acme.example.test",
            p.maker.clone(),
            {
                let selection = p.maker_selection.clone();
                move || Ok(selection)
            },
            "request-ai-retry".into(),
            QueueRequestAiInput { expected_version: 1, retry: true },
            CommandKey::new("ai:retry-again").unwrap(),
        ).await.unwrap();

        // The composition drain path now claims the retried row to `ready`.
        let outcome = drain_due_request_ai_with_config(simulation, pool, clock.as_ref(), Some("request-ai-retry")).await.unwrap();
        assert_eq!(outcome.processed, 1);
        assert_eq!(outcome.succeeded, 1);
        let (ready, _) = service.request_ai_status_with_context(
            "acme.example.test",
            p.maker.clone(),
            {
                let selection = p.maker_selection.clone();
                move || Ok(selection)
            },
            "request-ai-retry".into(),
        ).await.unwrap();
        assert_eq!(ready["state"], "ready");

        // The foreign company proposal was never claimed or written.
        let foreign: (String, Option<String>) = sqlx::query_as("SELECT state,result_json FROM request_ai_proposals WHERE id='foreign-proposal'")
            .fetch_one(pool.raw()).await.unwrap();
        assert_eq!(foreign.0, "queued");
        assert_eq!(foreign.1, None);
    })
    .await;
}

/// Transport-level double: only the AI envelope is exercised here, while the
/// owner use cases are covered by the PostgreSQL tests above.
struct RouteBackend;

impl RouteBackend {
    fn deny(
        &self,
        headers: &erpx_platform_runtime_server::public::http_support::HeaderMap,
    ) -> Result<(), BusinessError> {
        if headers.contains_key("x-test-deny") {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "AI_STAGE_FORBIDDEN",
                "Only a person preparing or handling this step can request AI suggestions.",
            ));
        }
        Ok(())
    }
}

impl RecordsRequestsBackend for RouteBackend {
    fn save<'a>(
        &'a self,
        _: &'a str,
        _: &'a erpx_platform_runtime_server::public::http_support::HeaderMap,
        _: Option<String>,
        _: erpx_records_server::public::employee_request_save::SaveEmployeeRequestInput,
    ) -> RecordsRequestsFuture<'a> {
        Box::pin(async { Err(BusinessError::invalid("REQUEST_INVALID", "not used")) })
    }

    fn detail<'a>(
        &'a self,
        _: &'a str,
        _: &'a erpx_platform_runtime_server::public::http_support::HeaderMap,
        _: String,
    ) -> RecordsRequestsFuture<'a> {
        Box::pin(async { Err(BusinessError::invalid("REQUEST_INVALID", "not used")) })
    }

    fn list<'a>(
        &'a self,
        _: &'a str,
        _: &'a erpx_platform_runtime_server::public::http_support::HeaderMap,
    ) -> RecordsRequestsFuture<'a> {
        Box::pin(async { Err(BusinessError::invalid("REQUEST_INVALID", "not used")) })
    }

    fn act<'a>(
        &'a self,
        _: &'a str,
        _: &'a erpx_platform_runtime_server::public::http_support::HeaderMap,
        _: String,
        _: erpx_platform_composition::records_command::ActEmployeeRequestInput,
    ) -> RecordsRequestsFuture<'a> {
        Box::pin(async { Err(BusinessError::invalid("REQUEST_INVALID", "not used")) })
    }

    // This suite exercises the retained request-AI queue projection, not the
    // employee-request preview route, so preview stays an unused stub that fails
    // loudly rather than a second implementation of behaviour it does not claim.
    fn preview<'a>(
        &'a self,
        _: &'a str,
        _: &'a erpx_platform_runtime_server::public::http_support::HeaderMap,
        _: Option<String>,
        _: erpx_records_server::public::employee_request_save::SaveEmployeeRequestInput,
    ) -> RecordsRequestsFuture<'a> {
        Box::pin(async { Err(BusinessError::invalid("REQUEST_INVALID", "not used")) })
    }

    fn ai_status<'a>(
        &'a self,
        host: &'a str,
        headers: &'a erpx_platform_runtime_server::public::http_support::HeaderMap,
        _request_id: String,
    ) -> RecordsRequestsFuture<'a> {
        Box::pin(async move {
            self.deny(headers)?;
            if host != "acme.example.test" {
                return Err(BusinessError::invalid("REQUEST_INVALID", "wrong host"));
            }
            Ok((
                json!({
                    "allowed": true,
                    "unavailable": null,
                    "state": "queued",
                    "proposalId": "request-ai-ai:route-1",
                    "sourceVersion": 1,
                    "error": null,
                    "result": null,
                }),
                json!({"userId": "fixture-a"}),
            ))
        })
    }

    fn ai_queue<'a>(
        &'a self,
        host: &'a str,
        headers: &'a erpx_platform_runtime_server::public::http_support::HeaderMap,
        request_id: String,
        input: QueueRequestAiInput,
        key: String,
    ) -> RecordsRequestsFuture<'a> {
        Box::pin(async move {
            self.deny(headers)?;
            if host != "acme.example.test"
                || input.expected_version != 1
                || input.retry
                || key != "ai:route-1"
            {
                return Err(BusinessError::invalid("REQUEST_INVALID", "bad queue input"));
            }
            Ok((
                json!({"id": request_id, "proposalId": format!("request-ai-{key}"), "state": "queued"}),
                json!({"userId": "fixture-a"}),
            ))
        })
    }
}

fn ai_router() -> axum::Router {
    records_requests_router(vec![RecordsRequestsTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.jesadakorn.com".into(),
        backend: Arc::new(RouteBackend),
    }])
    .unwrap()
}

fn ai_request(method: &str, extra: &[(&str, &str)], body: &'static str) -> Request {
    let mut builder = Request::builder()
        .method(method)
        .uri("/api/v1/holdings/acme/requests/request-ai-parity/ai")
        .header("host", "acme.example.test");
    if !extra.iter().any(|(name, _)| *name == "origin") {
        builder = builder.header("origin", "https://acme.jesadakorn.com");
    }
    for (name, value) in extra {
        builder = builder.header(*name, *value);
    }
    builder.body(Body::from(body)).unwrap()
}

async fn json_body(response: axum::response::Response) -> (u16, serde_json::Value) {
    let status = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn native_ai_route_returns_the_retained_envelopes() {
    let router = ai_router();
    let (status, body) = json_body(
        router
            .clone()
            .oneshot(ai_request("GET", &[], ""))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["context"]["userId"], "fixture-a");
    assert_eq!(
        body["data"],
        json!({
            "allowed": true,
            "unavailable": null,
            "state": "queued",
            "proposalId": "request-ai-ai:route-1",
            "sourceVersion": 1,
            "error": null,
            "result": null,
        })
    );

    let (status, body) = json_body(
        router
            .oneshot(ai_request(
                "POST",
                &[
                    ("content-type", "application/json"),
                    ("idempotency-key", "ai:route-1"),
                ],
                r#"{"expectedVersion":1,"retry":false}"#,
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["context"]["userId"], "fixture-a");
    assert_eq!(
        body["data"],
        json!({"id": "request-ai-parity", "proposalId": "request-ai-ai:route-1", "state": "queued"})
    );
}

#[tokio::test]
async fn native_ai_route_fails_closed_on_transport_and_authorization() {
    let router = ai_router();
    // Wrong application origin: rejected before the backend is consulted.
    let (status, body) = json_body(
        router
            .clone()
            .oneshot(ai_request("GET", &[("origin", "https://evil.test")], ""))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");

    // Unregistered host: no target, so no fallback reader is reachable.
    let mut request = ai_request("GET", &[], "");
    request.headers_mut().insert(
        "host",
        erpx_platform_runtime_server::public::http_support::HeaderValue::from_static("evil.test"),
    );
    let (status, body) = json_body(router.clone().oneshot(request).await.unwrap()).await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");

    // POST without an Idempotency-Key is refused before any queue write.
    let (status, body) = json_body(
        router
            .clone()
            .oneshot(ai_request(
                "POST",
                &[("content-type", "application/json")],
                r#"{"expectedVersion":1}"#,
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");

    // A backend authorization denial is surfaced as a typed error, not a
    // synthetic success status.
    let (status, body) = json_body(
        router
            .oneshot(ai_request("GET", &[("x-test-deny", "1")], ""))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "AI_STAGE_FORBIDDEN");
}
