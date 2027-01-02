//! Owner-local command-plan ingress for the Ecommerce listing-evidence reads.
//!
//! The TypeScript plan client POSTs one closed owner `kind` with positional
//! values; this router resolves the kind to the exact frozen statement in
//! the native read-tail registries (`ecommerce_read_tail_r16::plan` for the
//! witness/image/channel reads and the listing version guard,
//! `ecommerce_read_tail_r32::attachment_version_step` for the version step,
//! `ecommerce_read_tail_r33::plan` for the purchase-boundary reads and
//! guards, whose templates the caller post-fills and revalidates)
//! and returns it for the caller to prepare on its own open unit. No SQL is
//! accepted from the wire and nothing executes here. Admission mirrors the
//! Finance command-plan route: exact registered Holding host/slug plus the
//! exact registered origin; the router never resolves a session or mints
//! authority.
use crate::http::adapters::ecommerce_http::{bounded, error_response, unique_header, valid_origin};
use crate::plan::adapters::ecommerce_plan_execute::{
    EcommercePlanExecuteRequest, EcommercePlanExecutor, MAX_ROWS, command_plan_executes,
};
use crate::read_tail::adapters::ecommerce_read_tail_r16;
use crate::read_tail::adapters::ecommerce_read_tail_r32;
use crate::read_tail::adapters::ecommerce_read_tail_r33;
use crate::shared::domain::command::request_invalid;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, Path, Request, Response, Router, State, body::to_bytes, post,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc};

const BODY_LIMIT: usize = 512 * 1024;

/// Version-step kind. The statement is the closed `ecommerce_listing`
/// target of the r32 registry; no other target plans.
pub const ATTACHMENT_VERSION_STEP: &str = "ecommerce_attachment_version_step";

/// One command-plan request. `kind` is a closed owner discriminator and
/// `values` are positional binds, never SQL text.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EcommerceCommandPlanCommand {
    pub kind: String,
    pub values: Vec<Value>,
    #[serde(default)]
    pub now: i64,
}

/// One registered Holding target for the command-plan route.
#[derive(Clone, Debug)]
pub struct EcommerceCommandPlanTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
}

pub struct EcommerceCommandPlanHttpState {
    targets: BTreeMap<(String, String), EcommerceCommandPlanTarget>,
    executor: Option<Arc<dyn EcommercePlanExecutor>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn plan_source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ECOMMERCE_PLAN_SOURCE_INVALID",
        "The Ecommerce plan execution returned an invalid row set.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ECOMMERCE_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

impl EcommerceCommandPlanHttpState {
    pub fn new(targets: Vec<EcommerceCommandPlanTarget>) -> Result<Self, BusinessError> {
        Self::new_with_executor(targets, None)
    }

    pub fn new_with_executor(
        targets: Vec<EcommerceCommandPlanTarget>,
        executor: Option<Arc<dyn EcommercePlanExecutor>>,
    ) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            let host = target.host.split(':').next().unwrap_or_default().to_owned();
            if host.is_empty()
                || target.holding_slug.is_empty()
                || target.holding_slug.chars().count() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || !valid_origin(&target.origin)
                || configured
                    .insert((host, target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(configuration_invalid());
            }
        }
        Ok(Self {
            targets: configured,
            executor,
        })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        slug: &str,
    ) -> Result<&'a EcommerceCommandPlanTarget, BusinessError> {
        let host = unique_header(headers, "host")?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?
            .split(':')
            .next()
            .unwrap_or_default()
            .to_owned();
        let target = self
            .targets
            .get(&(host, slug.to_owned()))
            .ok_or_else(missing)?;
        match unique_header(headers, "origin")? {
            Some(origin) if origin == target.origin => Ok(target),
            _ => Err(origin_forbidden()),
        }
    }
}

/// Resolve one closed kind to its frozen statement and bind count.
fn resolve(kind: &str) -> Option<(&'static str, usize)> {
    if let Some(statement) = ecommerce_read_tail_r16::plan(kind) {
        return Some((statement.sql, statement.bind_count));
    }
    if let Some(statement) = ecommerce_read_tail_r33::plan(kind) {
        return Some((statement.sql, statement.bind_count));
    }
    if kind == ATTACHMENT_VERSION_STEP {
        let sql = ecommerce_read_tail_r32::attachment_version_step("ecommerce_listing")?;
        return Some((sql, sql.matches('?').count()));
    }
    None
}

/// Plan one owner-owned caller-unit statement. The allow-listed kind
/// resolves to the exact registry statement, which the TS caller prepares
/// and executes on its own open unit; bind arity must match exactly.
async fn plan(
    State(state): State<Arc<EcommerceCommandPlanHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = state.target(&headers, &slug)?;
        let host = target.host.clone();
        let holding_slug = target.holding_slug.clone();
        if request.uri().query().is_some() {
            return Err(request_invalid());
        }
        if unique_header(request.headers(), "content-type")? != Some("application/json") {
            return Err(request_invalid());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT + 1)
            .await
            .map_err(|_| request_invalid())?;
        if bytes.is_empty() || bytes.len() > BODY_LIMIT {
            return Err(request_invalid());
        }
        let command: EcommerceCommandPlanCommand =
            serde_json::from_slice(&bytes).map_err(|_| request_invalid())?;
        let (sql, bind_count) = resolve(&command.kind).ok_or_else(request_invalid)?;
        if command.values.len() != bind_count {
            return Err(request_invalid());
        }
        let mut data = serde_json::json!({
            "statements": [{ "sql": sql, "values": command.values }]
        });
        if command_plan_executes(&command.kind, &command.values)
            && let Some(executor) = &state.executor
        {
            let rows = executor
                .execute_read(EcommercePlanExecuteRequest {
                    host: &host,
                    holding_slug: &holding_slug,
                    headers: &headers,
                    kind: &command.kind,
                    values: &command.values,
                })
                .await?;
            if let Some(rows) = rows {
                let valid = rows.as_array().is_some_and(|items| {
                    items.len() <= MAX_ROWS && items.iter().all(Value::is_object)
                });
                if !valid {
                    return Err(plan_source_invalid());
                }
                if let Some(object) = data.as_object_mut() {
                    object.insert("rows".to_owned(), rows);
                }
            }
        }
        Ok(serde_json::json!({ "data": data }))
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

/// Read-only command-plan router keyed by exact registered Holding
/// host/slug/origin. It exposes only the listing-evidence and r33 planners; the
/// caller executes the returned statement on its own unit.
pub fn ecommerce_command_plan_router(
    targets: Vec<EcommerceCommandPlanTarget>,
) -> Result<Router, BusinessError> {
    ecommerce_command_plan_router_with_executor(targets, None)
}

pub fn ecommerce_command_plan_router_with_executor(
    targets: Vec<EcommerceCommandPlanTarget>,
    executor: Option<Arc<dyn EcommercePlanExecutor>>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/ecommerce/command-plan",
            post(plan),
        )
        .with_state(Arc::new(EcommerceCommandPlanHttpState::new_with_executor(
            targets, executor,
        )?)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::Body;

    fn target() -> EcommerceCommandPlanTarget {
        EcommerceCommandPlanTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
        }
    }

    fn state() -> Arc<EcommerceCommandPlanHttpState> {
        Arc::new(EcommerceCommandPlanHttpState::new(vec![target()]).expect("valid target"))
    }

    fn post(host: &str, origin: Option<&str>, body: &str) -> Request {
        let mut builder = Request::builder()
            .method("POST")
            .header("host", host)
            .header("content-type", "application/json");
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    fn good(body: &str) -> Request {
        post("acme.example.test", Some("https://acme.example.test"), body)
    }

    async fn planned(slug: &str, request: Request) -> (u16, Value) {
        let response = plan(State(state()), Path(slug.to_owned()), request).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[test]
    fn configuration_rejects_invalid_or_duplicate_targets() {
        assert!(EcommerceCommandPlanHttpState::new(vec![target()]).is_ok());
        assert!(EcommerceCommandPlanHttpState::new(vec![target(), target()]).is_err());
        let mut bad = target();
        bad.origin = "http://acme.example.test".into();
        assert!(EcommerceCommandPlanHttpState::new(vec![bad]).is_err());
        let mut bad = target();
        bad.holding_slug = "Acme".into();
        assert!(EcommerceCommandPlanHttpState::new(vec![bad]).is_err());
        let mut bad = target();
        bad.host = String::new();
        assert!(EcommerceCommandPlanHttpState::new(vec![bad]).is_err());
        assert!(ecommerce_command_plan_router(vec![target()]).is_ok());
    }

    #[tokio::test]
    async fn host_slug_and_origin_must_match_exactly() {
        let body =
            r#"{"kind":"ecommerce_rd_listing_witness","values":["listing-1","company-1"],"now":1}"#;
        let (status, _) = planned(
            "acme",
            post(
                "other.example.test",
                Some("https://acme.example.test"),
                body,
            ),
        )
        .await;
        assert_eq!(status, 404);
        let (status, _) = planned("northstar", good(body)).await;
        assert_eq!(status, 404);
        let (status, payload) = planned(
            "acme",
            post("acme.example.test", Some("https://evil.test"), body),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(payload["error"]["code"], "ORIGIN_FORBIDDEN");
        let (status, _) = planned("acme", post("acme.example.test", None, body)).await;
        assert_eq!(status, 403);
        let (status, _) = planned(
            "acme",
            post(
                "acme.example.test:443",
                Some("https://acme.example.test"),
                body,
            ),
        )
        .await;
        assert_eq!(status, 200);
    }

    #[tokio::test]
    async fn unknown_kinds_are_refused() {
        for kind in [
            "ecommerce_unknown_kind",
            "ecommerce_rd_listing",
            "SELECT * FROM ecommerce_listings",
            "",
        ] {
            let body = format!(r#"{{"kind":"{kind}","values":[]}}"#);
            let (status, _) = planned("acme", good(&body)).await;
            assert_eq!(status, 422, "{kind}");
        }
    }

    #[tokio::test]
    async fn bind_arity_must_match_exactly() {
        for body in [
            r#"{"kind":"ecommerce_rd_listing_witness","values":["listing-1"]}"#,
            r#"{"kind":"ecommerce_rd_listing_image","values":["a","b","c"]}"#,
            r#"{"kind":"ecommerce_guard_listing_version","values":["a","b"]}"#,
            r#"{"kind":"ecommerce_attachment_version_step","values":[1,2]}"#,
        ] {
            let (status, _) = planned("acme", good(body)).await;
            assert_eq!(status, 422, "{body}");
        }
    }

    #[tokio::test]
    async fn every_closed_kind_plans_its_exact_statement() {
        let cases: [(&str, &str, &str, usize); 5] = [
            (
                "ecommerce_rd_listing_witness",
                r#"["listing-1","company-1"]"#,
                ecommerce_read_tail_r16::LISTING_WITNESS_READ,
                2,
            ),
            (
                "ecommerce_rd_listing_image",
                r#"["listing-1","company-1"]"#,
                ecommerce_read_tail_r16::LISTING_IMAGE_READ,
                2,
            ),
            (
                "ecommerce_rd_listing_channel_row",
                r#"["listing-1","company-1"]"#,
                ecommerce_read_tail_r16::LISTING_CHANNEL_ROW_READ,
                2,
            ),
            (
                "ecommerce_guard_listing_version",
                r#"["listing-1","company-1",7]"#,
                ecommerce_read_tail_r16::LISTING_VERSION_GUARD,
                3,
            ),
            (
                ATTACHMENT_VERSION_STEP,
                r#"[7,"listing-1",3]"#,
                ecommerce_read_tail_r32::LISTING_VERSION_STEP,
                3,
            ),
        ];
        for (kind, values, sql, binds) in cases {
            let body = format!(r#"{{"kind":"{kind}","values":{values},"now":1}}"#);
            let (status, payload) = planned("acme", good(&body)).await;
            assert_eq!(status, 200, "{kind}");
            let statements = payload["data"]["statements"]
                .as_array()
                .expect("statements");
            assert_eq!(statements.len(), 1, "{kind}");
            assert_eq!(statements[0]["sql"], sql, "{kind}");
            let echoed = statements[0]["values"].as_array().expect("values");
            assert_eq!(echoed.len(), binds, "{kind}");
            let sent: Value = serde_json::from_str(values).unwrap();
            assert_eq!(statements[0]["values"], sent, "{kind}");
        }
    }

    #[tokio::test]
    async fn r33_kinds_plan_templates_with_post_fill_arity() {
        for (kind, values) in [
            ("ecommerce_rd_file_allowed", r#"["a","c","c"]"#),
            (
                "ecommerce_rd_file_reviewer",
                r#"["a","u","r","a","u","r","c","b","d"]"#,
            ),
            ("ecommerce_rd_purchase_release", r#"["c"]"#),
            ("ecommerce_rd_purchase_module_assignment", r#"["a","c"]"#),
            ("ecommerce_rd_purchase_receipt", r#"["k","op","r","u","c"]"#),
            ("ecommerce_rd_package_obligations", r#"["c"]"#),
            (
                "ecommerce_guard_file_authority",
                r#"["a","u","r","c","b","d"]"#,
            ),
            (
                "ecommerce_guard_file_review",
                r#"["a","u","r","a","u","r","c","b","d"]"#,
            ),
            ("ecommerce_guard_file_module", r#"["a","c","c"]"#),
        ] {
            let body = format!(r#"{{"kind":"{kind}","values":{values},"now":1}}"#);
            let (status, payload) = planned("acme", good(&body)).await;
            assert_eq!(status, 200, "{kind}");
            let statement = ecommerce_read_tail_r33::plan(kind).expect("r33 kind");
            assert_eq!(
                payload["data"]["statements"][0]["sql"], statement.sql,
                "{kind}"
            );
            assert_eq!(
                payload["data"]["statements"][0]["values"]
                    .as_array()
                    .expect("values")
                    .len(),
                statement.bind_count,
                "{kind}"
            );
        }
        for body in [
            r#"{"kind":"ecommerce_rd_file_reviewer","values":["a","c","b"]}"#,
            r#"{"kind":"ecommerce_guard_file_authority","values":["a","u","r"]}"#,
            r#"{"kind":"ecommerce_rd_package_obligations","values":[]}"#,
        ] {
            let (status, _) = planned("acme", good(body)).await;
            assert_eq!(status, 422, "{body}");
        }
    }

    #[tokio::test]
    async fn malformed_requests_are_refused() {
        let (status, _) = planned(
            "acme",
            Request::builder()
                .method("POST")
                .uri("/api/v1/holdings/acme/ecommerce/command-plan?x=1")
                .header("host", "acme.example.test")
                .header("origin", "https://acme.example.test")
                .header("content-type", "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await;
        assert_eq!(status, 422);
        let (status, _) = planned(
            "acme",
            Request::builder()
                .method("POST")
                .header("host", "acme.example.test")
                .header("origin", "https://acme.example.test")
                .header("content-type", "text/plain")
                .body(Body::from(
                    r#"{"kind":"ecommerce_rd_listing_witness","values":["a","b"]}"#,
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(status, 422);
        let (status, _) = planned(
            "acme",
            good(r#"{"kind":"ecommerce_rd_listing_witness","values":["a","b"],"sql":"DELETE"}"#),
        )
        .await;
        assert_eq!(status, 422);
        let (status, _) = planned("acme", good("not-json")).await;
        assert_eq!(status, 422);
    }

    struct PlanProbe {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
        rows: Option<Value>,
        deny: bool,
    }

    impl EcommercePlanExecutor for PlanProbe {
        fn execute_read<'a>(
            &'a self,
            request: EcommercePlanExecuteRequest<'a>,
        ) -> crate::plan::adapters::ecommerce_plan_execute::EcommercePlanExecuteFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}:{}:{}:{}",
                    request.host,
                    request.holding_slug,
                    request.kind,
                    serde_json::to_string(request.values).unwrap()
                ));
                if self.deny {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PLAN_DENIED",
                        "Denied.",
                    ));
                }
                Ok(self.rows.clone())
            })
        }
    }

    fn state_with(probe: Arc<PlanProbe>) -> Arc<EcommerceCommandPlanHttpState> {
        Arc::new(
            EcommerceCommandPlanHttpState::new_with_executor(vec![target()], Some(probe)).unwrap(),
        )
    }

    async fn planned_with(
        state: Arc<EcommerceCommandPlanHttpState>,
        slug: &str,
        request: Request,
    ) -> (u16, Value) {
        let response = plan(State(state), Path(slug.to_owned()), request).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    fn make_probe(
        rows: Option<Value>,
        deny: bool,
    ) -> (Arc<PlanProbe>, Arc<std::sync::Mutex<Vec<String>>>) {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        (
            Arc::new(PlanProbe {
                seen: seen.clone(),
                rows,
                deny,
            }),
            seen,
        )
    }

    #[tokio::test]
    async fn executed_read_returns_rows_with_full_payload() {
        let rows = serde_json::json!([
            {"witness": "[{\"id\":\"listing-1\"}]", "company_id": "company-1", "version": 3}
        ]);
        let (probe, seen) = make_probe(Some(rows.clone()), false);
        let body =
            r#"{"kind":"ecommerce_rd_listing_witness","values":["listing-1","company-1"],"now":1}"#;
        let (status, payload) = planned_with(state_with(probe), "acme", good(body)).await;
        assert_eq!(status, 200);
        assert_eq!(payload["data"]["rows"], rows);
        assert_eq!(
            payload["data"]["statements"][0]["sql"],
            ecommerce_read_tail_r16::LISTING_WITNESS_READ
        );
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            serde_json::json!(["listing-1", "company-1"])
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["acme.example.test:acme:ecommerce_rd_listing_witness:[\"listing-1\",\"company-1\"]"]
        );
        assert!(
            ecommerce_command_plan_router_with_executor(vec![target()], Some(probe_with_rows()))
                .is_ok()
        );
    }

    fn probe_with_rows() -> Arc<PlanProbe> {
        Arc::new(PlanProbe {
            seen: Arc::new(std::sync::Mutex::new(Vec::new())),
            rows: None,
            deny: false,
        })
    }

    #[tokio::test]
    async fn token_kinds_stay_planned_without_execution() {
        for body in [
            r#"{"kind":"ecommerce_rd_file_allowed","values":["a","c","c"]}"#,
            r#"{"kind":"ecommerce_rd_purchase_release","values":["company-1"]}"#,
            r#"{"kind":"ecommerce_guard_file_module","values":["a","c","c"]}"#,
            r#"{"kind":"ecommerce_rd_package_obligations","values":["company-1"]}"#,
        ] {
            let (status, payload) = planned("acme", good(body)).await;
            assert_eq!(status, 200, "{body}");
            assert!(
                payload["data"]["statements"][0]["sql"].is_string(),
                "{body}"
            );
            assert!(payload["data"].get("rows").is_none(), "{body}");
        }
    }

    #[tokio::test]
    async fn assignment_kinds_execute_with_full_payload() {
        let rows = serde_json::json!([{ "allowed": true }]);
        let (probe, seen) = make_probe(Some(rows.clone()), false);
        let state = state_with(probe);
        for body in [
            r#"{"kind":"ecommerce_rd_file_reviewer","values":["a","u","r","a","u","r","c","b","d"]}"#,
            r#"{"kind":"ecommerce_guard_file_authority","values":["a","u","r","c","b","d"]}"#,
            r#"{"kind":"ecommerce_guard_file_review","values":["a","u","r","a","u","r","c","b","d"]}"#,
            r#"{"kind":"ecommerce_rd_file_allowed","values":["a","c","c"]}"#,
        ] {
            let (status, payload) = planned_with(state.clone(), "acme", good(body)).await;
            assert_eq!(status, 200, "{body}");
            assert_eq!(payload["data"]["rows"], rows, "{body}");
            assert!(
                payload["data"]["statements"][0]["sql"].is_string(),
                "{body}"
            );
        }
        assert_eq!(seen.lock().unwrap().len(), 4);
        let (probe, denied_seen) = make_probe(Some(rows), false);
        let (status, _) = planned_with(
            state_with(probe),
            "acme",
            post(
                "acme.example.test",
                Some("https://evil.test"),
                r#"{"kind":"ecommerce_rd_file_reviewer","values":["a","u","r","a","u","r","c","b","d"]}"#,
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert!(denied_seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn guard_and_step_execute_with_full_payload() {
        let rows = serde_json::json!([{ "allowed": true }]);
        let (probe, seen) = make_probe(Some(rows.clone()), false);
        let state = state_with(probe);
        let body =
            r#"{"kind":"ecommerce_guard_listing_version","values":["listing-1","company-1",3]}"#;
        let (status, payload) = planned_with(state.clone(), "acme", good(body)).await;
        assert_eq!(status, 200);
        assert_eq!(payload["data"]["rows"], rows);
        assert_eq!(
            payload["data"]["statements"][0]["sql"],
            ecommerce_read_tail_r16::LISTING_VERSION_GUARD
        );
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            serde_json::json!(["listing-1", "company-1", 3])
        );
        let affected = serde_json::json!([{ "affected": 1 }]);
        let (probe, seen_step) = make_probe(Some(affected.clone()), false);
        let body = r#"{"kind":"ecommerce_attachment_version_step","values":[200,"listing-1",3]}"#;
        let (status, payload) =
            planned_with(state_with(probe), "acme", good(body)).await;
        assert_eq!(status, 200);
        assert_eq!(payload["data"]["rows"], affected);
        assert_eq!(
            payload["data"]["statements"][0]["sql"],
            ecommerce_read_tail_r32::LISTING_VERSION_STEP
        );
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            serde_json::json!([200, "listing-1", 3])
        );
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert_eq!(seen_step.lock().unwrap().len(), 1);
        let (probe, denied_seen) = make_probe(Some(affected), false);
        let (status, _) = planned_with(
            state_with(probe),
            "acme",
            post("acme.example.test", Some("https://evil.test"), body),
        )
        .await;
        assert_eq!(status, 403);
        assert!(denied_seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn executor_deferral_keeps_statement_only() {
        let (probe, seen) = make_probe(None, false);
        let body = r#"{"kind":"ecommerce_rd_purchase_receipt","values":["k","op","r","u","c"]}"#;
        let (status, payload) = planned_with(state_with(probe), "acme", good(body)).await;
        assert_eq!(status, 200);
        assert!(payload["data"].get("rows").is_none());
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn authorization_gates_precede_execution() {
        let (probe, seen) = make_probe(Some(serde_json::json!([{"id": "x"}])), false);
        let state = state_with(probe);
        let body = r#"{"kind":"ecommerce_rd_listing_witness","values":["listing-1","company-1"]}"#;
        let (status, _) = planned_with(
            state.clone(),
            "acme",
            post(
                "other.example.test",
                Some("https://acme.example.test"),
                body,
            ),
        )
        .await;
        assert_eq!(status, 404);
        let (status, _) = planned_with(state.clone(), "northstar", good(body)).await;
        assert_eq!(status, 404);
        let (status, payload) = planned_with(
            state.clone(),
            "acme",
            post("acme.example.test", Some("https://evil.test"), body),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(payload["error"]["code"], "ORIGIN_FORBIDDEN");
        let (status, _) = planned_with(
            state,
            "acme",
            good(r#"{"kind":"ecommerce_unknown_kind","values":[]}"#),
        )
        .await;
        assert_eq!(status, 422);
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn executor_denial_and_invalid_rows_fail_closed() {
        let body = r#"{"kind":"ecommerce_rd_listing_witness","values":["listing-1","company-1"]}"#;
        let (probe, _) = make_probe(None, true);
        let (status, payload) = planned_with(state_with(probe), "acme", good(body)).await;
        assert_eq!(status, 403);
        assert_eq!(payload["error"]["code"], "PLAN_DENIED");
        assert!(payload["data"].get("rows").is_none());
        let (probe, _) = make_probe(Some(serde_json::json!([1, 2])), false);
        let (status, payload) = planned_with(state_with(probe), "acme", good(body)).await;
        assert_eq!(status, 503);
        assert_eq!(payload["error"]["code"], "ECOMMERCE_PLAN_SOURCE_INVALID");
        let oversized = Value::Array(vec![serde_json::json!({"id": 1}); MAX_ROWS + 1]);
        let (probe, _) = make_probe(Some(oversized), false);
        let (status, payload) = planned_with(state_with(probe), "acme", good(body)).await;
        assert_eq!(status, 503);
        assert_eq!(payload["error"]["code"], "ECOMMERCE_PLAN_SOURCE_INVALID");
    }
}
