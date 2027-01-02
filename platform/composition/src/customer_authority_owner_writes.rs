//! Composition backend for the wf3a13 native Customer Authority write routes.
//! Self-contained: the lead mounts the returned routers next to the other
//! Customer Authority routes. The owner crate owns the SQL; this module only
//! resolves the validated Company/Holding scope and delegates to a composition
//! executor that opens the caller's serializable unit.
use erpx_customer_authority_server::public::customer_authority_wave3::{
    CustomerAuthorityWave3Backend, CustomerAuthorityWave3Command, CustomerAuthorityWave3ExecuteFuture,
    CustomerAuthorityWave3Future, CustomerAuthorityWave3Request, CustomerAuthorityWave3Target,
    EVIDENCE_BINDING_VERSION, plan_customer_authority_wave3, customer_authority_wave3_browser_router,
    customer_authority_wave3_company_router,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, Router, header};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::sync::Arc;

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "CUSTOMER_AUTHORITY_WAVE3_REQUEST_INVALID",
        "Review the Customer Authority owner write request.",
    )
}

fn unique_header(
    headers: &HeaderMap,
    name: header::HeaderName,
) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map(|s| s.to_owned()).map_err(|_| invalid()))
        .transpose()
}

fn resolve_scope(
    request: &CustomerAuthorityWave3Request,
    expected: Option<&str>,
) -> Result<(String, Option<String>), BusinessError> {
    let holding = unique_header(
        request.headers,
        header::HeaderName::from_static("x-erpx-context-holding"),
    )?;
    let company = unique_header(
        request.headers,
        header::HeaderName::from_static("x-erpx-context-company"),
    )?;
    if expected.is_some_and(|expected| company.as_deref() != Some(expected)) {
        return Err(invalid());
    }
    let scope = if !request.holding_slug.is_empty() {
        request.holding_slug.to_owned()
    } else {
        match &company {
            Some(company) => company.clone(),
            None => holding.ok_or_else(invalid)?,
        }
    };
    if scope.is_empty() || scope.chars().count() > 200 || scope.contains('\0') {
        return Err(invalid());
    }
    Ok((scope, company))
}

fn validate_bind(
    kind: &str,
    values: &[Value],
    company: &Option<String>,
) -> Result<(), BusinessError> {
    if kind == EVIDENCE_BINDING_VERSION {
        match company {
            Some(company) => {
                if values.get(2).and_then(Value::as_str) != Some(company.as_str()) {
                    return Err(invalid());
                }
            }
            None => return Err(invalid()),
        }
    }
    Ok(())
}

pub trait CustomerAuthorityWave3Executor: Send + Sync {
    fn execute<'a>(
        &'a self,
        scope: &'a str,
        kind: &'a str,
        values: &'a [Value],
        now: i64,
        key: &'a str,
    ) -> CustomerAuthorityWave3Future<'a>;

    fn execute_plan<'a>(
        &'a self,
        _scope: &'a str,
        _kind: &'a str,
        _values: &'a [Value],
        _now: i64,
        _key: &'a str,
    ) -> CustomerAuthorityWave3ExecuteFuture<'a> {
        Box::pin(async { Ok(None) })
    }
}

/// Plan-only executor: the owner crate resolves the fixed statement and the
/// caller executes it inside its own serializable unit. No SQL is accepted from
/// the wire and this executor never opens a transaction of its own.
#[derive(Debug, Default)]
pub struct CustomerAuthorityWave3Planner;

impl CustomerAuthorityWave3Executor for CustomerAuthorityWave3Planner {
    fn execute<'a>(
        &'a self,
        _scope: &'a str,
        kind: &'a str,
        values: &'a [Value],
        now: i64,
        _key: &'a str,
    ) -> CustomerAuthorityWave3Future<'a> {
        Box::pin(async move {
            plan_customer_authority_wave3(&CustomerAuthorityWave3Command {
                kind: kind.to_owned(),
                values: values.to_vec(),
                now,
            })
        })
    }
}

pub struct CustomerAuthorityWave3BackendAdapter {
    executor: Arc<dyn CustomerAuthorityWave3Executor>,
    expected: Option<String>,
}

impl CustomerAuthorityWave3BackendAdapter {
    pub fn new(executor: Arc<dyn CustomerAuthorityWave3Executor>) -> Self {
        Self {
            executor,
            expected: None,
        }
    }

    fn for_company(executor: Arc<dyn CustomerAuthorityWave3Executor>, company: String) -> Self {
        Self {
            executor,
            expected: Some(company),
        }
    }
}

impl CustomerAuthorityWave3Backend for CustomerAuthorityWave3BackendAdapter {
    fn statement<'a>(
        &'a self,
        request: CustomerAuthorityWave3Request<'a>,
    ) -> CustomerAuthorityWave3Future<'a> {
        Box::pin(async move {
            let (scope, company) = resolve_scope(&request, self.expected.as_deref())?;
            validate_bind(request.kind, request.values, &company)?;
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

    fn execute_plan<'a>(
        &'a self,
        request: CustomerAuthorityWave3Request<'a>,
    ) -> CustomerAuthorityWave3ExecuteFuture<'a> {
        Box::pin(async move {
            let (scope, company) = resolve_scope(&request, self.expected.as_deref())?;
            validate_bind(request.kind, request.values, &company)?;
            self.executor
                .execute_plan(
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

pub fn customer_authority_wave3_browser(
    executor: Arc<dyn CustomerAuthorityWave3Executor>,
    targets: Vec<(String, String, String)>,
) -> Result<Router, BusinessError> {
    let backend: Arc<dyn CustomerAuthorityWave3Backend> =
        Arc::new(CustomerAuthorityWave3BackendAdapter::new(executor));
    customer_authority_wave3_browser_router(
        targets
            .into_iter()
            .map(
                |(host, holding_slug, origin)| CustomerAuthorityWave3Target {
                    host,
                    holding_slug,
                    origin,
                    backend: backend.clone(),
                },
            )
            .collect(),
    )
}

pub fn customer_authority_wave3_company(
    executor: Arc<dyn CustomerAuthorityWave3Executor>,
    companies: Vec<String>,
) -> Result<Router, BusinessError> {
    customer_authority_wave3_company_router(
        companies
            .into_iter()
            .map(|company| {
                let backend: Arc<dyn CustomerAuthorityWave3Backend> = Arc::new(
                    CustomerAuthorityWave3BackendAdapter::for_company(
                        executor.clone(),
                        company.clone(),
                    ),
                );
                (company, backend)
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Recording {
        scopes: Arc<Mutex<Vec<String>>>,
    }

    impl CustomerAuthorityWave3Executor for Recording {
        fn execute<'a>(
            &'a self,
            scope: &'a str,
            kind: &'a str,
            values: &'a [Value],
            now: i64,
            _key: &'a str,
        ) -> CustomerAuthorityWave3Future<'a> {
            let scopes = self.scopes.clone();
            Box::pin(async move {
                scopes.lock().unwrap().push(scope.to_owned());
                plan_customer_authority_wave3(&CustomerAuthorityWave3Command {
                    kind: kind.to_owned(),
                    values: values.to_vec(),
                    now,
                })
            })
        }

        fn execute_plan<'a>(
            &'a self,
            scope: &'a str,
            _kind: &'a str,
            _values: &'a [Value],
            _now: i64,
            _key: &'a str,
        ) -> CustomerAuthorityWave3ExecuteFuture<'a> {
            let scopes = self.scopes.clone();
            Box::pin(async move {
                scopes.lock().unwrap().push(scope.to_owned());
                Ok(Some(serde_json::json!({"rowsAffected": 1})))
            })
        }
    }

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append(
                header::HeaderName::from_static(name),
                header::HeaderValue::from_static(value),
            );
        }
        map
    }

    async fn statement(
        adapter: &CustomerAuthorityWave3BackendAdapter,
        headers: &HeaderMap,
        holding_slug: &str,
    ) -> Result<
        erpx_customer_authority_server::public::customer_authority_wave3::CustomerAuthorityWave3Statement,
        BusinessError,
    > {
        let values = vec![
            serde_json::json!("event-1"),
            serde_json::json!("binding-1"),
            serde_json::json!(1),
            serde_json::json!("actor-1"),
            serde_json::json!("bound"),
            serde_json::json!(2),
        ];
        statement_with(adapter, headers, holding_slug, "portal_evidence_event", &values).await
    }

    async fn statement_with(
        adapter: &CustomerAuthorityWave3BackendAdapter,
        headers: &HeaderMap,
        holding_slug: &str,
        kind: &str,
        values: &[Value],
    ) -> Result<
        erpx_customer_authority_server::public::customer_authority_wave3::CustomerAuthorityWave3Statement,
        BusinessError,
    > {
        CustomerAuthorityWave3Backend::statement(
            adapter,
            CustomerAuthorityWave3Request {
                host: "acme.example.test",
                holding_slug,
                headers,
                kind,
                values,
                now: 7,
                key: "key-1",
            },
        )
        .await
    }

    #[tokio::test]
    async fn browser_route_slug_governs_over_holding_id_header() {
        let recording = Recording::default();
        let adapter = CustomerAuthorityWave3BackendAdapter::new(Arc::new(Recording {
            scopes: recording.scopes.clone(),
        }));
        let stamped = headers(&[
            ("x-erpx-context-holding", "h001"),
            ("x-erpx-context-company", "company-1"),
        ]);
        assert!(statement(&adapter, &stamped, "acme").await.is_ok());
        assert_eq!(*recording.scopes.lock().unwrap(), vec!["acme".to_owned()]);
    }

    #[tokio::test]
    async fn mixed_headers_follow_owner_precedence() {
        let recording = Recording::default();
        let scopes = recording.scopes.clone();
        let adapter =
            CustomerAuthorityWave3BackendAdapter::new(Arc::new(Recording { scopes }));
        let browser_mixed = headers(&[
            ("x-erpx-context-holding", "h001"),
            ("x-erpx-context-company", "company-1"),
        ]);
        assert!(statement(&adapter, &browser_mixed, "acme").await.is_ok());
        let company_mixed = headers(&[
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-holding", "h001"),
        ]);
        assert!(statement(&adapter, &company_mixed, "").await.is_ok());
        let holding_only = headers(&[("x-erpx-context-holding", "h001")]);
        assert!(statement(&adapter, &holding_only, "").await.is_ok());
        assert!(statement(&adapter, &HeaderMap::new(), "").await.is_err());
        assert_eq!(
            *recording.scopes.lock().unwrap(),
            vec![
                "acme".to_owned(),
                "company-1".to_owned(),
                "h001".to_owned()
            ]
        );
    }

    #[tokio::test]
    async fn duplicate_selector_header_is_rejected() {
        let recording = Recording::default();
        let scopes = recording.scopes.clone();
        let adapter =
            CustomerAuthorityWave3BackendAdapter::new(Arc::new(Recording { scopes }));
        let duplicate = headers(&[
            ("x-erpx-context-holding", "acme"),
            ("x-erpx-context-holding", "acme"),
        ]);
        assert!(statement(&adapter, &duplicate, "acme").await.is_err());
        assert!(recording.scopes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn company_route_uses_company_header_scope() {
        let recording = Recording::default();
        let scopes = recording.scopes.clone();
        let adapter =
            CustomerAuthorityWave3BackendAdapter::new(Arc::new(Recording { scopes }));
        let company = headers(&[("x-erpx-context-company", "company-1")]);
        assert!(statement(&adapter, &company, "").await.is_ok());
        assert_eq!(
            *recording.scopes.lock().unwrap(),
            vec!["company-1".to_owned()]
        );
    }

    #[tokio::test]
    async fn company_adapter_rejects_foreign_company_header() {
        let recording = Recording::default();
        let scopes = recording.scopes.clone();
        let adapter = CustomerAuthorityWave3BackendAdapter::for_company(
            Arc::new(Recording { scopes }),
            "company-1".to_owned(),
        );
        let foreign = headers(&[("x-erpx-context-company", "company-2")]);
        let error = statement(&adapter, &foreign, "").await.unwrap_err();
        assert_eq!(error.code, "CUSTOMER_AUTHORITY_WAVE3_REQUEST_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let holding_only = headers(&[("x-erpx-context-holding", "h001")]);
        assert!(statement(&adapter, &holding_only, "").await.is_err());
        let matching = headers(&[("x-erpx-context-company", "company-1")]);
        assert!(statement(&adapter, &matching, "").await.is_ok());
        assert_eq!(
            *recording.scopes.lock().unwrap(),
            vec!["company-1".to_owned()]
        );
    }

    #[tokio::test]
    async fn company_adapter_with_slug_rejects_foreign_or_missing_company_header() {
        let recording = Recording::default();
        let scopes = recording.scopes.clone();
        let adapter = CustomerAuthorityWave3BackendAdapter::for_company(
            Arc::new(Recording { scopes }),
            "company-1".to_owned(),
        );
        let foreign = headers(&[
            ("x-erpx-context-company", "company-2"),
            ("x-erpx-context-holding", "h001"),
        ]);
        let error = statement(&adapter, &foreign, "acme").await.unwrap_err();
        assert_eq!(error.code, "CUSTOMER_AUTHORITY_WAVE3_REQUEST_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let values = vec![
            serde_json::json!("event-1"),
            serde_json::json!("binding-1"),
            serde_json::json!(1),
            serde_json::json!("actor-1"),
            serde_json::json!("bound"),
            serde_json::json!(2),
        ];
        let error = CustomerAuthorityWave3Backend::execute_plan(
            &adapter,
            CustomerAuthorityWave3Request {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &foreign,
                kind: "portal_evidence_event",
                values: &values,
                now: 7,
                key: "key-1",
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "CUSTOMER_AUTHORITY_WAVE3_REQUEST_INVALID");
        let missing = headers(&[("x-erpx-context-holding", "h001")]);
        assert!(statement(&adapter, &missing, "acme").await.is_err());
        assert!(recording.scopes.lock().unwrap().is_empty());
        let matching = headers(&[("x-erpx-context-company", "company-1")]);
        assert!(statement(&adapter, &matching, "acme").await.is_ok());
        assert_eq!(
            *recording.scopes.lock().unwrap(),
            vec!["acme".to_owned()]
        );
    }

    #[tokio::test]
    async fn binding_version_bind_must_match_company_header() {
        let recording = Recording::default();
        let scopes = recording.scopes.clone();
        let adapter =
            CustomerAuthorityWave3BackendAdapter::new(Arc::new(Recording { scopes }));
        let values = vec![
            serde_json::json!(1),
            serde_json::json!("binding-1"),
            serde_json::json!("company-1"),
            serde_json::json!(2),
        ];
        let matching = headers(&[("x-erpx-context-company", "company-1")]);
        assert!(
            statement_with(
                &adapter,
                &matching,
                "",
                EVIDENCE_BINDING_VERSION,
                &values
            )
            .await
            .is_ok()
        );
        let foreign = headers(&[("x-erpx-context-company", "company-2")]);
        let error = statement_with(
            &adapter,
            &foreign,
            "",
            EVIDENCE_BINDING_VERSION,
            &values,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "CUSTOMER_AUTHORITY_WAVE3_REQUEST_INVALID");
        assert_eq!(recording.scopes.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn binding_version_without_company_header_is_rejected() {
        let recording = Recording::default();
        let scopes = recording.scopes.clone();
        let adapter =
            CustomerAuthorityWave3BackendAdapter::new(Arc::new(Recording { scopes }));
        let values = vec![
            serde_json::json!(1),
            serde_json::json!("binding-1"),
            serde_json::json!("company-1"),
            serde_json::json!(2),
        ];
        let error = statement_with(
            &adapter,
            &HeaderMap::new(),
            "acme",
            EVIDENCE_BINDING_VERSION,
            &values,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "CUSTOMER_AUTHORITY_WAVE3_REQUEST_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let holding_only = headers(&[("x-erpx-context-holding", "h001")]);
        assert!(
            statement_with(
                &adapter,
                &holding_only,
                "",
                EVIDENCE_BINDING_VERSION,
                &values,
            )
            .await
            .is_err()
        );
        let error = CustomerAuthorityWave3Backend::execute_plan(
            &adapter,
            CustomerAuthorityWave3Request {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &HeaderMap::new(),
                kind: EVIDENCE_BINDING_VERSION,
                values: &values,
                now: 7,
                key: "key-1",
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "CUSTOMER_AUTHORITY_WAVE3_REQUEST_INVALID");
        assert!(recording.scopes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn execute_plan_returns_executor_receipt_or_plan_only_none() {
        let recording = Recording::default();
        let scopes = recording.scopes.clone();
        let adapter =
            CustomerAuthorityWave3BackendAdapter::new(Arc::new(Recording { scopes }));
        let company = headers(&[("x-erpx-context-company", "company-1")]);
        let values = vec![
            serde_json::json!("event-1"),
            serde_json::json!("binding-1"),
            serde_json::json!(1),
            serde_json::json!("actor-1"),
            serde_json::json!("bound"),
            serde_json::json!(2),
        ];
        let value = CustomerAuthorityWave3Backend::execute_plan(
            &adapter,
            CustomerAuthorityWave3Request {
                host: "",
                holding_slug: "",
                headers: &company,
                kind: "portal_evidence_event",
                values: &values,
                now: 7,
                key: "key-1",
            },
        )
        .await
        .unwrap();
        assert_eq!(value, Some(serde_json::json!({"rowsAffected": 1})));
        assert_eq!(
            *recording.scopes.lock().unwrap(),
            vec!["company-1".to_owned()]
        );
        let planner =
            CustomerAuthorityWave3BackendAdapter::new(Arc::new(CustomerAuthorityWave3Planner));
        let value = CustomerAuthorityWave3Backend::execute_plan(
            &planner,
            CustomerAuthorityWave3Request {
                host: "",
                holding_slug: "",
                headers: &company,
                kind: "portal_evidence_event",
                values: &values,
                now: 7,
                key: "key-1",
            },
        )
        .await
        .unwrap();
        assert_eq!(value, None);
    }
}
