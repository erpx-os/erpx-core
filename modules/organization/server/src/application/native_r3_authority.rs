//! Application dispatch of the authority catch-all.
//!
//! Successor of the retained TS route guards + dispatch and of
//! `application/department-decisions.ts` (`decide`/`detail`): POST checks
//! the application origin, then the Idempotency-Key, then resolves the
//! operation (unknown paths are `404 NOT_FOUND`); GET serves the overview
//! with `Cache-Control: private, no-store`. Every success is the exact
//! `{"data": ...}` envelope. Cross-owner branch execution (expense, leave,
//! overtime and Records request writers) arrives through
//! [`DepartmentOverridePorts`]; composition binds the owning writers.

use crate::domain::native_r3_authority::{
    CatchAllOperation, DepartmentOverrideInput, cache_control, classify_catch_all,
    idempotency_key_required, operation_not_found, origin_forbidden, overtime_override_action,
    parse_department_override,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::future::Future;
use std::pin::Pin;

pub type CatchAllFuture<'a> = Pin<Box<dyn Future<Output = Result<Value, BusinessError>> + Send + 'a>>;

/// Ports behind the catch-all dispatch. Each method returns the raw
/// (unenveloped) handler result; the dispatch wraps the envelope exactly
/// as the retained route does. The actor/company binding is composition's
/// verified work context, captured by the implementation.
pub trait AuthorityCatchAllPorts: Send + Sync {
    fn overview<'a>(&'a self) -> CatchAllFuture<'a>;
    fn change_appointment<'a>(&'a self, raw: &'a Value, key: &'a str) -> CatchAllFuture<'a>;
    fn publish_flow<'a>(&'a self, raw: &'a Value, key: &'a str) -> CatchAllFuture<'a>;
    fn decide_override<'a>(
        &'a self,
        raw: &'a Value,
        key: &'a str,
        cookie: Option<&'a str>,
    ) -> CatchAllFuture<'a>;
}

/// One dispatched response: the cache header to set (overview only) and
/// the already-enveloped body.
#[derive(Clone, Debug)]
pub struct CatchAllResponse {
    pub cache_control: Option<&'static str>,
    pub body: Value,
}

fn envelope(data: Value) -> Value {
    json!({"data": data})
}

#[derive(Clone, Copy)]
pub struct CatchAllRequest<'a> {
    pub method: &'a str,
    pub segments: &'a [&'a str],
    pub origin: Option<&'a str>,
    pub expected_origin: Option<&'a str>,
    pub idempotency_key: Option<&'a str>,
    pub cookie: Option<&'a str>,
    pub raw: &'a Value,
}

/// Mirrors the retained route: GET needs no origin or key guard and
/// ignores the path; POST refuses a foreign origin (`403`), then a
/// missing Idempotency-Key (`422`), then serves the three operations or
/// `404 NOT_FOUND`. The auth context itself is resolved by composition
/// before dispatch, as `requireWorkContext` precedes the operation call.
pub async fn handle_catch_all<P: AuthorityCatchAllPorts + ?Sized>(
    ports: &P,
    request: &CatchAllRequest<'_>,
) -> Result<CatchAllResponse, BusinessError> {
    let CatchAllRequest {
        method,
        segments,
        origin,
        expected_origin,
        idempotency_key,
        cookie,
        raw,
    } = *request;
    if method == "POST"
        && origin.is_some()
        && origin != expected_origin
    {
        return Err(origin_forbidden());
    }
    if method == "POST" && idempotency_key.is_none() {
        return Err(idempotency_key_required());
    }
    let operation = classify_catch_all(method, segments).ok_or_else(operation_not_found)?;
    let data = match operation {
        CatchAllOperation::Overview => ports.overview().await?,
        CatchAllOperation::Appointments => {
            ports
                .change_appointment(raw, idempotency_key.unwrap_or_default())
                .await?
        }
        CatchAllOperation::Flows => {
            ports
                .publish_flow(raw, idempotency_key.unwrap_or_default())
                .await?
        }
        CatchAllOperation::Decisions => {
            ports
                .decide_override(raw, idempotency_key.unwrap_or_default(), cookie)
                .await?
        }
    };
    Ok(CatchAllResponse {
        cache_control: cache_control(operation),
        body: envelope(data),
    })
}

// -- department override decisions -------------------------------------------

pub type OverrideFuture<'a> = Pin<Box<dyn Future<Output = Result<Value, BusinessError>> + Send + 'a>>;

/// Caller context of the retained `decide(raw, key, context)`: the route
/// always supplies it; internal callers may omit it, which the retained
/// application answers with the two `503` codes below.
#[derive(Clone, Copy, Debug, Default)]
pub struct OverrideCallContext<'a> {
    pub cookie: Option<&'a str>,
}

/// Cross-owner ports of the retained override application. Composition
/// binds the Workflow approval read, the Records request read/act, the
/// People Payroll record-version/overtime-state reads and the
/// expense/leave/overtime writers; [`crate::adapters::native_r3_authority`]
/// supplies the two Organization-executable reads (receipt operation,
/// overtime state).
pub trait DepartmentOverridePorts: Send + Sync {
    fn receipt_operation<'a>(&'a self, key: &'a str) -> Pin<Box<dyn Future<Output = Result<Option<String>, BusinessError>> + Send + 'a>>;
    fn overtime_state<'a>(&'a self, id: &'a str) -> Pin<Box<dyn Future<Output = Result<Option<String>, BusinessError>> + Send + 'a>>;
    /// The retained `detail()` existence/visibility gate: on a fresh key
    /// the decision proceeds only when a detail is available to this
    /// actor; the detail payload itself is discarded by `decide`.
    fn detail_gate<'a>(&'a self, kind: &'a str, id: &'a str) -> Pin<Box<dyn Future<Output = Result<(), BusinessError>> + Send + 'a>>;
    fn request_act<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        note: &'a str,
        key: &'a str,
        cookie: Option<&'a str>,
    ) -> OverrideFuture<'a>;
    fn decide_expense<'a>(&'a self, input: &'a DepartmentOverrideInput, key: &'a str) -> OverrideFuture<'a>;
    fn decide_leave<'a>(
        &'a self,
        input: &'a DepartmentOverrideInput,
        key: &'a str,
        cookie: Option<&'a str>,
    ) -> OverrideFuture<'a>;
    fn decide_overtime<'a>(
        &'a self,
        input: &'a DepartmentOverrideInput,
        action: &'a str,
        key: &'a str,
    ) -> OverrideFuture<'a>;
}

/// Field-for-field successor of the retained `decide()`: validate, read
/// the receipt operation, gate on the detail only for a fresh key, then
/// branch by kind. The overtime action resolves through the retained
/// pure core over the current overtime state and receipt operation.
pub async fn decide_department_override<P: DepartmentOverridePorts + ?Sized>(
    ports: &P,
    raw: &Value,
    key: &str,
    context: Option<OverrideCallContext<'_>>,
) -> Result<Value, BusinessError> {
    let input = parse_department_override(raw)?;
    let receipt = ports.receipt_operation(key).await?;
    if receipt.is_none() {
        ports.detail_gate(&input.kind, &input.id).await?;
    }
    match input.kind.as_str() {
        "request" => {
            let context = context.ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "RECORDS_NATIVE_REQUEST_UNAVAILABLE",
                    "The native Records action is unavailable.",
                )
            })?;
            let action = if input.outcome == "approve" { "approve" } else { "reject" };
            ports
                .request_act(
                    &input.id,
                    action,
                    input.expected_version,
                    &input.reason,
                    key,
                    context.cookie,
                )
                .await
        }
        "expense" => ports.decide_expense(&input, key).await,
        "leave" => {
            let context = context.ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "PEOPLE_PAYROLL_LEAVE_DECISION_UNAVAILABLE",
                    "The native Leave decision service is unavailable.",
                )
            })?;
            ports.decide_leave(&input, key, context.cookie).await
        }
        _ => {
            let state = ports.overtime_state(&input.id).await?;
            let action = overtime_override_action(
                &input.outcome,
                state.as_deref(),
                receipt.as_deref(),
            );
            ports.decide_overtime(&input, &action, key).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct Ports {
        gated: AtomicBool,
    }

    impl AuthorityCatchAllPorts for Ports {
        fn overview<'a>(&'a self) -> CatchAllFuture<'a> {
            Box::pin(async { Ok(json!({"seats": []})) })
        }
        fn change_appointment<'a>(&'a self, _: &'a Value, _: &'a str) -> CatchAllFuture<'a> {
            Box::pin(async { Ok(json!({"kind": "ceo"})) })
        }
        fn publish_flow<'a>(&'a self, _: &'a Value, _: &'a str) -> CatchAllFuture<'a> {
            Box::pin(async { Ok(json!({"version": 2})) })
        }
        fn decide_override<'a>(&'a self, _: &'a Value, _: &'a str, _: Option<&'a str>) -> CatchAllFuture<'a> {
            Box::pin(async { Ok(json!({"done": true})) })
        }
    }

    #[tokio::test]
    async fn get_overview_envelopes_and_sets_cache_header() {
        let ports = Ports { gated: AtomicBool::new(false) };
        let response = handle_catch_all(
            &ports,
            &CatchAllRequest {
                method: "GET",
                segments: &["anything"],
                origin: None,
                expected_origin: None,
                idempotency_key: None,
                cookie: None,
                raw: &Value::Null,
            },
        )
            .await
            .unwrap();
        assert_eq!(response.cache_control, Some("private, no-store"));
        assert_eq!(response.body, json!({"data": {"seats": []}}));
    }

    #[tokio::test]
    async fn post_guards_fire_before_the_not_found_branch() {
        let ports = Ports { gated: AtomicBool::new(false) };
        let foreign = handle_catch_all(
            &ports,
            &CatchAllRequest {
                method: "POST",
                segments: &["unknown"],
                origin: Some("https://evil.example"),
                expected_origin: Some("https://app.example"),
                idempotency_key: Some("key-123456"),
                cookie: None,
                raw: &Value::Null,
            },
        )
        .await
        .unwrap_err();
        assert_eq!((foreign.kind, foreign.code), (FailureKind::Forbidden, "ORIGIN_FORBIDDEN"));
        let keyless = handle_catch_all(
            &ports,
            &CatchAllRequest {
                method: "POST",
                segments: &["unknown"],
                origin: None,
                expected_origin: None,
                idempotency_key: None,
                cookie: None,
                raw: &Value::Null,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(keyless.code, "IDEMPOTENCY_KEY_REQUIRED");
        let unknown = handle_catch_all(
            &ports,
            &CatchAllRequest {
                method: "POST",
                segments: &["flows", "preview"],
                origin: None,
                expected_origin: None,
                idempotency_key: Some("key-123456"),
                cookie: None,
                raw: &Value::Null,
            },
        )
        .await
        .unwrap_err();
        assert_eq!((unknown.kind, unknown.code), (FailureKind::NotFound, "NOT_FOUND"));
    }
}
