//! Composition backend for the wf3a13 native Legal write routes.
//!
//! This module is self-contained: it never edits the shared composition files.
//! The lead mounts `legal_wave3_browser` and `legal_wave3_system` alongside the
//! other Legal routes, supplying the current-actor executor and exact
//! registered Holding targets. The owner crate owns the SQL
//! (`erpx_legal_server::public::legal_wave3`); this module resolves the current
//! Company/Holding and delegates to a composition executor that opens the
//! caller's serializable unit. Receipt/audit/outbox effects stay in that unit.
#[cfg(feature = "private-field-api")]
use erpx_legal_server::public::legal_wave3::{
    LegalWave3Backend, LegalWave3Future, LegalWave3Request, LegalWave3Statement, LegalWave3Target,
    legal_wave3_browser_router, legal_wave3_company_router, legal_wave3_holding_router,
};
#[cfg(feature = "private-field-api")]
use erpx_platform_runtime_server::public::http_support::{HeaderMap, Router, header};
#[cfg(feature = "private-field-api")]
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
#[cfg(feature = "private-field-api")]
use serde_json::Value;
#[cfg(feature = "private-field-api")]
use std::sync::Arc;

#[cfg(feature = "private-field-api")]
fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "LEGAL_WAVE3_REQUEST_INVALID",
        "Review the Legal owner write request.",
    )
}

#[cfg(feature = "private-field-api")]
fn unique_header(headers: &HeaderMap, name: header::HeaderName) -> Result<String, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values
        .next()
        .and_then(|value| value.to_str().ok())
        .ok_or_else(invalid)?
        .to_owned();
    if values.next().is_some() {
        return Err(invalid());
    }
    Ok(first)
}

/// Composition-owned executor. It resolves the validated scope, opens the
/// already-authorized serializable unit and builds the pure owner statement.
#[cfg(feature = "private-field-api")]
pub trait LegalWave3Executor: Send + Sync {
    fn execute<'a>(
        &'a self,
        scope: &'a str,
        kind: &'a str,
        values: &'a [Value],
        now: i64,
        key: &'a str,
    ) -> LegalWave3Future<'a>;
}

/// Pure planner executor: the Legal owner plans the exact statement and the
/// caller executes it in its own serializable unit. No authority is minted here.
#[cfg(feature = "private-field-api")]
pub struct LegalWave3Planner;

#[cfg(feature = "private-field-api")]
impl LegalWave3Executor for LegalWave3Planner {
    fn execute<'a>(
        &'a self,
        _scope: &'a str,
        kind: &'a str,
        values: &'a [Value],
        now: i64,
        _key: &'a str,
    ) -> LegalWave3Future<'a> {
        Box::pin(async move {
            erpx_legal_server::public::legal_wave3::plan_legal_wave3(
                &erpx_legal_server::public::legal_wave3::LegalWave3Command {
                    kind: kind.to_owned(),
                    values: values.to_vec(),
                    now,
                },
            )
        })
    }
}

/// Adapter binding the HTTP ingress to a composition executor. Scope is read
/// only from validated private-gateway context headers, never from the body.
#[cfg(feature = "private-field-api")]
pub struct LegalWave3BackendAdapter {
    executor: Arc<dyn LegalWave3Executor>,
}

#[cfg(feature = "private-field-api")]
impl LegalWave3BackendAdapter {
    pub fn new(executor: Arc<dyn LegalWave3Executor>) -> Self {
        Self { executor }
    }
}

#[cfg(feature = "private-field-api")]
impl LegalWave3Backend for LegalWave3BackendAdapter {
    fn statement<'a>(&'a self, request: LegalWave3Request<'a>) -> LegalWave3Future<'a> {
        Box::pin(async move {
            let scope = if !request.holding_slug.is_empty() {
                unique_header(
                    request.headers,
                    header::HeaderName::from_static("x-erpx-context-holding"),
                )?
            } else {
                let holding = unique_header(
                    request.headers,
                    header::HeaderName::from_static("x-erpx-context-holding"),
                )
                .unwrap_or_default();
                if !holding.is_empty() {
                    holding
                } else {
                    unique_header(
                        request.headers,
                        header::HeaderName::from_static("x-erpx-context-company"),
                    )?
                }
            };
            if scope.is_empty() || scope.len() > 200 {
                return Err(invalid());
            }
            self.executor
                .execute(
                    &scope,
                    request.kind,
                    request.values,
                    request.now,
                    request.key,
                )
                .await
        })
    }
}

/// Build the browser-facing router with exact registered Holding targets.
#[cfg(feature = "private-field-api")]
pub fn legal_wave3_browser(
    executor: Arc<dyn LegalWave3Executor>,
    targets: Vec<(String, String, String)>,
) -> Result<Router, BusinessError> {
    let backend: Arc<dyn LegalWave3Backend> = Arc::new(LegalWave3BackendAdapter::new(executor));
    legal_wave3_browser_router(
        targets
            .into_iter()
            .map(|(host, holding_slug, origin)| LegalWave3Target {
                host,
                holding_slug,
                origin,
                backend: backend.clone(),
            })
            .collect(),
    )
}

/// Build the private-API system routers keyed by exact Holding or Company id.
#[cfg(feature = "private-field-api")]
pub fn legal_wave3_system(
    executor: Arc<dyn LegalWave3Executor>,
    holdings: Vec<String>,
    companies: Vec<String>,
) -> Result<Router, BusinessError> {
    let backend: Arc<dyn LegalWave3Backend> = Arc::new(LegalWave3BackendAdapter::new(executor));
    let holding_router = legal_wave3_holding_router(
        holdings
            .into_iter()
            .map(|holding| (holding, backend.clone()))
            .collect(),
    )?;
    let company_router = legal_wave3_company_router(
        companies
            .into_iter()
            .map(|company| (company, backend.clone()))
            .collect(),
    )?;
    Ok(Router::new().merge(holding_router).merge(company_router))
}

/// Re-export the owner statement type for concrete executors.
#[cfg(feature = "private-field-api")]
pub type OwnerStatement = LegalWave3Statement;
