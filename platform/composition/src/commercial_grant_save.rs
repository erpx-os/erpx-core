//! Composition for the native Commercial wave2 grant-save command HTTP route.
//!
//! This module is intentionally standalone: the lead mounts the router built by
//! [`commercial_grant_save_router`] into the private gateway and injects the
//! backend built by [`GrantSaveBackend::new`]. It opens one serializable Holding
//! transaction per command and injects the owner adapter. No SQL and no
//! business rules live here; the ledger Company scope is the selected Company
//! carried by the gateway session context, never the request body.
use erpx_commercial_server::public::wave2::{GrantSaveInput, PgGrantSave, save_grant};
use erpx_commercial_server::public::wave2_http::{
    GrantSaveHttpBackend, GrantSaveHttpFuture, GrantSaveHttpRequest, GrantSaveHttpResponse,
    GrantSaveHttpTarget, commercial_grant_save_router,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, Router};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, CommandKey, FailureKind};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCIAL_WAVE2_UNAVAILABLE",
        "The native Commercial service is unavailable.",
    )
}

fn scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMMERCIAL_WAVE2_SCOPE_REQUIRED",
        "Use a current Company package assignment.",
    )
}

fn resolve_scope(headers: &HeaderMap, company: Option<&str>) -> Result<String, BusinessError> {
    let mut values = headers.get_all(CONTEXT_COMPANY).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(BusinessError::invalid(
            "COMMERCIAL_WAVE2_REQUEST_INVALID",
            "Use one bounded Commercial grant command.",
        ));
    }
    let scope = first
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty() && value.len() <= 200)
        .ok_or_else(scope_required)?;
    if company != Some(scope) {
        return Err(BusinessError::invalid(
            "COMMERCIAL_WAVE2_REQUEST_INVALID",
            "Use one bounded Commercial grant command.",
        ));
    }
    Ok(scope.to_owned())
}

fn caller(headers: &HeaderMap) -> Result<String, BusinessError> {
    let mut values = headers.get_all(CONTEXT_USER).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(BusinessError::invalid(
            "COMMERCIAL_WAVE2_REQUEST_INVALID",
            "Use one bounded Commercial grant command.",
        ));
    }
    first
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty() && value.len() <= 200)
        .map(str::to_owned)
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::Unauthenticated,
                "SIGN_IN_REQUIRED",
                "Sign in to change Company packages.",
            )
        })
}

fn plan_reply(
    headers: &HeaderMap,
    body: &serde_json::Value,
    key: Option<&CommandKey>,
) -> Result<GrantSaveHttpResponse, BusinessError> {
    let input = GrantSaveInput::parse(body)?;
    let actor = caller(headers)?;
    resolve_scope(headers, Some(&input.company_id))?;
    let key = key.ok_or_else(|| {
        BusinessError::invalid(
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        )
    })?;
    if actor != input.actor_id || key.as_str() != input.idempotency_key {
        return Err(BusinessError::invalid(
            "COMMERCIAL_GRANT_SAVE_INVALID",
            "Review the Company package grant write.",
        ));
    }
    let plan = input.plan()?;
    Ok(GrantSaveHttpResponse {
        data: serde_json::json!({
            "companyId": input.company_id,
            "packageId": input.package_id,
            "expectedVersion": plan.expected_version,
            "nextVersion": plan.next_version,
        }),
    })
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Composition-owned backend. `holding` is the Holding Postgres pool that owns
/// the Company package grant tables; `clock` supplies the committed timestamp.
pub struct GrantSaveBackend<C> {
    holding: DatabasePool,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> GrantSaveBackend<C> {
    pub fn new(holding: DatabasePool, clock: Arc<C>) -> Self {
        Self { holding, clock }
    }
}

impl<C: Clock + Send + Sync + 'static> GrantSaveHttpBackend for GrantSaveBackend<C> {
    fn save<'a>(
        &'a self,
        request: GrantSaveHttpRequest<'a>,
    ) -> GrantSaveHttpFuture<'a, GrantSaveHttpResponse> {
        Box::pin(async move {
            let actor = caller(request.headers)?;
            let body = request.body.clone();
            let key = request.key.cloned();
            let holding = self.holding.clone();
            let clock = self.clock.clone();
            let scope = resolve_scope(
                request.headers,
                body.get("companyId").and_then(|value| value.as_str()),
            )?;
            let data = PgUnitOfWork::new(holding)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let body = body.clone();
                    let key = key.clone();
                    let scope = scope.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        let mut repository = PgGrantSave::new(&mut *connection, &scope);
                        let receipt =
                            save_grant(&actor, &body, key.as_ref(), &mut repository, clock.now())
                                .await?;
                        drop(repository);
                        Ok(receipt)
                    })
                })
                .await
                .map_err(business)?;
            Ok(GrantSaveHttpResponse { data })
        })
    }

    fn plan<'a>(
        &'a self,
        request: GrantSaveHttpRequest<'a>,
    ) -> GrantSaveHttpFuture<'a, GrantSaveHttpResponse> {
        Box::pin(async move { plan_reply(request.headers, request.body, request.key) })
    }
}

/// Build the owner router bound to a backend. Lead mounts the returned Router.
pub fn commercial_grant_save_wave2_router(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    origin: impl Into<String>,
    backend: Arc<dyn GrantSaveHttpBackend>,
) -> Result<Router, BusinessError> {
    commercial_grant_save_router(vec![GrantSaveHttpTarget {
        host: host.into(),
        holding_slug: holding_slug.into(),
        origin: origin.into(),
        backend,
    }])
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderValue;

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(
                HeaderName::from_bytes(name.as_bytes()).unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        map
    }

    #[test]
    fn scope_is_session_company_matching_the_body() {
        let map = headers(&[("x-erpx-context-company", "company-1")]);
        assert_eq!(
            resolve_scope(&map, Some("company-1")).unwrap(),
            "company-1".to_owned()
        );
    }

    #[test]
    fn scope_rejects_body_company_outside_the_session_company() {
        let map = headers(&[("x-erpx-context-company", "company-1")]);
        let error = resolve_scope(&map, Some("company-2")).unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "COMMERCIAL_WAVE2_REQUEST_INVALID");
        let error = resolve_scope(&map, None).unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }

    #[test]
    fn scope_requires_one_session_company() {
        let error = resolve_scope(&HeaderMap::new(), Some("company-1")).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "COMMERCIAL_WAVE2_SCOPE_REQUIRED");
        let mut map = headers(&[("x-erpx-context-company", "company-1")]);
        map.append(
            CONTEXT_COMPANY,
            HeaderValue::from_str("company-2").unwrap(),
        );
        let error = resolve_scope(&map, Some("company-1")).unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "COMMERCIAL_WAVE2_REQUEST_INVALID");
    }

    fn plan_body() -> serde_json::Value {
        serde_json::json!({
            "companyId": "company-1",
            "packageId": "supply.receiving",
            "packageVersion": 1,
            "state": "active",
            "startsAt": 1000,
            "endsAt": null,
            "version": 2,
            "reason": "grant",
            "evidence": "reviewed",
            "updatedAt": 1001,
            "actorId": "user-1",
            "idempotencyKey": "grant-save-key-0123456789",
            "requestHash": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "beforeJson": null,
            "afterJson": "{\"state\":\"active\"}"
        })
    }

    fn plan_headers() -> HeaderMap {
        headers(&[
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-company", "company-1"),
        ])
    }

    #[test]
    fn plan_replies_for_the_bound_session_actor_and_key() {
        let key = CommandKey::new("grant-save-key-0123456789").unwrap();
        let reply = plan_reply(&plan_headers(), &plan_body(), Some(&key)).unwrap();
        assert_eq!(reply.data["companyId"], "company-1");
        assert_eq!(reply.data["packageId"], "supply.receiving");
        assert_eq!(reply.data["expectedVersion"], 1);
        assert_eq!(reply.data["nextVersion"], 2);
    }

    #[test]
    fn plan_requires_the_session_company_matching_the_body() {
        let key = CommandKey::new("grant-save-key-0123456789").unwrap();
        let missing = headers(&[("x-erpx-context-user", "user-1")]);
        let error = plan_reply(&missing, &plan_body(), Some(&key)).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "COMMERCIAL_WAVE2_SCOPE_REQUIRED");
        let foreign = headers(&[
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-company", "company-2"),
        ]);
        let error = plan_reply(&foreign, &plan_body(), Some(&key)).unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "COMMERCIAL_WAVE2_REQUEST_INVALID");
        let mut duplicate = plan_headers();
        duplicate.append(
            CONTEXT_COMPANY,
            HeaderValue::from_str("company-2").unwrap(),
        );
        let error = plan_reply(&duplicate, &plan_body(), Some(&key)).unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "COMMERCIAL_WAVE2_REQUEST_INVALID");
    }

    #[test]
    fn plan_rejects_actor_and_key_outside_the_bound_command() {
        let key = CommandKey::new("grant-save-key-0123456789").unwrap();
        let foreign_actor = headers(&[
            ("x-erpx-context-user", "user-2"),
            ("x-erpx-context-company", "company-1"),
        ]);
        let error = plan_reply(&foreign_actor, &plan_body(), Some(&key)).unwrap_err();
        assert_eq!(error.code, "COMMERCIAL_GRANT_SAVE_INVALID");
        let foreign_key = CommandKey::new("grant-key-9").unwrap();
        let error = plan_reply(&plan_headers(), &plan_body(), Some(&foreign_key)).unwrap_err();
        assert_eq!(error.code, "COMMERCIAL_GRANT_SAVE_INVALID");
        let error = plan_reply(&plan_headers(), &plan_body(), None).unwrap_err();
        assert_eq!(error.code, "COMMAND_KEY_REQUIRED");
    }
}
