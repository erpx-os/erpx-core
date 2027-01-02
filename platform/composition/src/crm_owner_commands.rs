use erpx_crm_server::public::crm_plan_execute::PgCrmPlanExecutor;
use erpx_crm_server::public::native_command::{
    PgNativeCommandRepository, admit, execute_native_command,
};
use erpx_crm_server::public::native_command_http::{
    CrmPlanExecuteFuture, CrmPlanExecutePort, CrmPlanExecuteRequest, NativeCommandHttpBackend,
    NativeCommandHttpFuture, NativeCommandHttpRequest, NativeCommandHttpTarget,
    native_command_router, native_command_router_with_plan_executor, native_company_command_router,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, Router};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use serde_json::json;
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_REVISION: HeaderName = HeaderName::from_static("x-erpx-context-revision");
const CONTEXT_ASSIGNMENT_VERSION: HeaderName =
    HeaderName::from_static("x-erpx-context-assignment-version");

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CRM_NATIVE_COMMAND_UNAVAILABLE",
        "The native crm service is unavailable.",
    )
}
fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn business(e: Error) -> BusinessError {
    match e {
        PgTransactionError::Business(e) => e,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Debug)]
struct Caller {
    user_id: String,
    company_id: String,
    assignment_id: String,
    revision: i64,
    assignment_version: i64,
}

fn header(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(BusinessError::invalid(
            "CRM_NATIVE_COMMAND_REQUEST_INVALID",
            "Use one bounded native command.",
        ));
    }
    first
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.is_empty() && v.len() <= 200)
        .map(str::to_owned)
        .ok_or_else(unavailable)
}
fn caller(headers: &HeaderMap) -> Result<Caller, BusinessError> {
    Ok(Caller {
        user_id: header(headers, CONTEXT_USER).unwrap_or_default(),
        company_id: header(headers, CONTEXT_COMPANY)?,
        assignment_id: header(headers, CONTEXT_ASSIGNMENT).unwrap_or_else(|_| "system".to_owned()),
        revision: header(headers, CONTEXT_REVISION)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0),
        assignment_version: header(headers, CONTEXT_ASSIGNMENT_VERSION)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1),
    })
}

async fn ledger(
    connection: &mut PgConnection,
    caller: &Caller,
    kind: &str,
    key: &str,
    now: i64,
    rows: u64,
) -> Result<(), Error> {
    let authority = json!({"companyId": caller.company_id, "assignmentId": caller.assignment_id, "revision": caller.revision, "assignmentVersion": caller.assignment_version}).to_string();
    let result = json!({"kind": kind, "rows": rows}).to_string();
    let stored = sqlx::query_scalar::<_, String>(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO UPDATE SET command_id=excluded.command_id RETURNING request_hash",
    )
    .bind(key).bind(kind).bind(&caller.user_id).bind(key).bind(kind).bind(&result).bind(now).bind(&authority)
    .fetch_one(&mut *connection).await?;
    if stored != key {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        )
        .into());
    }
    let record_type = kind.split('_').next().unwrap_or(kind).to_owned();
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$9,$5,$6,$7,$9,$8,(SELECT authority_json FROM command_receipts WHERE command_id=$2)) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("crm-native-audit-{key}")).bind(key).bind(&caller.user_id).bind(&caller.assignment_id)
    .bind(&record_type).bind(kind).bind(1_i64).bind(now).bind(kind)
    .execute(&mut *connection).await?;
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("crm-native-outbox-{key}")).bind(key).bind(kind).bind(&record_type).bind(kind).bind(1_i64).bind(&result).bind(now)
    .execute(&mut *connection).await?;
    Ok(())
}

pub struct CrmNativeBackend<C> {
    holding: DatabasePool,
    control: DatabasePool,
    companies: std::collections::BTreeMap<String, DatabasePool>,
    clock: Arc<C>,
}
impl<C: Clock + Send + Sync + 'static> CrmNativeBackend<C> {
    pub fn new(holding: DatabasePool, control: DatabasePool, clock: Arc<C>) -> Self {
        Self {
            holding,
            control,
            companies: std::collections::BTreeMap::new(),
            clock,
        }
    }

    pub fn with_companies(
        mut self,
        companies: std::collections::BTreeMap<String, DatabasePool>,
    ) -> Self {
        self.companies = companies;
        self
    }
}

impl<C: Clock + Send + Sync + 'static> NativeCommandHttpBackend for CrmNativeBackend<C> {
    fn execute<'a>(&'a self, request: NativeCommandHttpRequest<'a>) -> NativeCommandHttpFuture<'a> {
        Box::pin(async move {
            let caller = caller(request.headers)?;
            let command = erpx_crm_server::public::native_command::NativeCommand {
                kind: request.command.kind.clone(),
                values: request.command.values.clone(),
                now: request.command.now,
            };
            let key = request.key.to_owned();
            let kind = command.kind.clone();
            let now = if command.now > 0 {
                command.now
            } else {
                self.clock.now().get()
            };
            let scope = admit(&command)?.scope.to_owned();
            let pool = if scope == "control" {
                self.control.clone()
            } else {
                self.companies
                    .get(&caller.company_id)
                    .cloned()
                    .unwrap_or_else(|| self.holding.clone())
            };
            let company_label = caller.company_id.clone();
            let write_command = command.clone();
            let write_key = key.clone();
            let (rows, result) = PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let write_command = write_command.clone();
                    let write_key = write_key.clone();
                    let caller = caller.clone();
                    let kind = kind.clone();
                    Box::pin(async move {
                        let outcome = {
                            let mut repository = PgNativeCommandRepository::new(connection);
                            execute_native_command(&write_command, &write_key, &mut repository)
                                .await
                                .map_err(PgTransactionError::Business)?
                        };
                        ledger(connection, &caller, &kind, &write_key, now, outcome.rows).await?;
                        Ok((outcome.rows, json!({"kind": kind, "rows": outcome.rows})))
                    })
                })
                .await
                .map_err(business)?;
            let _ = rows;
            Ok(json!({"data": result, "context": {"companyId": company_label}}))
        })
    }
}

pub fn crm_native_router(
    host: impl Into<String>,
    slug: impl Into<String>,
    origin: impl Into<String>,
    backend: Arc<dyn NativeCommandHttpBackend>,
) -> Result<Router, BusinessError> {
    native_command_router(vec![NativeCommandHttpTarget {
        host: host.into(),
        holding_slug: slug.into(),
        origin: origin.into(),
        backend,
    }])
}
pub fn crm_native_company_router(
    companies: Vec<String>,
    backend: Arc<dyn NativeCommandHttpBackend>,
) -> Result<Router, BusinessError> {
    native_company_command_router(companies, backend)
}

struct CrmPlanExecutors {
    holdings: BTreeMap<(String, String), Arc<dyn CrmPlanExecutePort>>,
    companies: BTreeMap<(String, String, String), Arc<dyn CrmPlanExecutePort>>,
}

impl CrmPlanExecutors {
    fn select(
        &self,
        request: &CrmPlanExecuteRequest<'_>,
    ) -> Result<Arc<dyn CrmPlanExecutePort>, BusinessError> {
        let holding = self
            .holdings
            .get(&(request.host.to_owned(), request.holding_slug.to_owned()))
            .cloned()
            .ok_or_else(missing)?;
        let company = if request.headers.get_all(CONTEXT_COMPANY).iter().count() == 0 {
            None
        } else {
            Some(header(request.headers, CONTEXT_COMPANY)?)
        };
        if let Some(company) = company {
            let scoped = (
                request.host.to_owned(),
                request.holding_slug.to_owned(),
                company,
            );
            if let Some(executor) = self.companies.get(&scoped) {
                return Ok(executor.clone());
            }
        }
        Ok(holding)
    }
}

impl CrmPlanExecutePort for CrmPlanExecutors {
    fn execute_plan<'a>(
        &'a self,
        request: CrmPlanExecuteRequest<'a>,
    ) -> CrmPlanExecuteFuture<'a> {
        let executor = self.select(&request);
        Box::pin(async move {
            let executor = executor?;
            executor.execute_plan(request).await
        })
    }

    fn validate_plan<'a>(
        &'a self,
        request: CrmPlanExecuteRequest<'a>,
    ) -> CrmPlanExecuteFuture<'a> {
        let selected = self.select(&request);
        Box::pin(async move {
            let _executor = selected?;
            Ok(json!({}))
        })
    }
}

fn composed(
    targets: Vec<NativeCommandHttpTarget>,
    holdings: BTreeMap<(String, String), Arc<dyn CrmPlanExecutePort>>,
    companies: BTreeMap<(String, String, String), Arc<dyn CrmPlanExecutePort>>,
) -> Result<Router, BusinessError> {
    let plan_executor: Option<Arc<dyn CrmPlanExecutePort>> =
        if holdings.is_empty() && companies.is_empty() {
            None
        } else {
            Some(Arc::new(CrmPlanExecutors { holdings, companies }))
        };
    native_command_router_with_plan_executor(targets, plan_executor)
}

pub fn crm_native_execute_router(
    targets: Vec<NativeCommandHttpTarget>,
    holdings: BTreeMap<(String, String), DatabasePool>,
    companies: BTreeMap<(String, String, String), DatabasePool>,
) -> Result<Router, BusinessError> {
    let holding_executors: BTreeMap<(String, String), Arc<dyn CrmPlanExecutePort>> = holdings
        .into_iter()
        .map(|(key, pool)| (key, Arc::new(PgCrmPlanExecutor::new(pool)) as _))
        .collect();
    let company_executors: BTreeMap<(String, String, String), Arc<dyn CrmPlanExecutePort>> =
        companies
            .into_iter()
            .map(|(key, pool)| (key, Arc::new(PgCrmPlanExecutor::new(pool)) as _))
            .collect();
    composed(targets, holding_executors, company_executors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{
        Body, Request, StatusCode, body::to_bytes,
    };
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };
    use serde_json::Value;
    use std::sync::Mutex;
    use tower::ServiceExt;

    fn pool() -> DatabasePool {
        connect_pool_lazy(
            &DatabaseConfig::from_url("postgres://erpx_test_admin@127.0.0.1:5432/postgres")
                .unwrap(),
            PoolLimits::default(),
        )
        .unwrap()
    }

    struct StubBackend;

    impl NativeCommandHttpBackend for StubBackend {
        fn execute<'a>(
            &'a self,
            _request: NativeCommandHttpRequest<'a>,
        ) -> NativeCommandHttpFuture<'a> {
            Box::pin(async move { Err(unavailable()) })
        }
    }

    struct Stub {
        seen: Arc<Mutex<Vec<String>>>,
        result: Value,
        deny: bool,
    }

    impl CrmPlanExecutePort for Stub {
        fn execute_plan<'a>(
            &'a self,
            request: CrmPlanExecuteRequest<'a>,
        ) -> CrmPlanExecuteFuture<'a> {
            Box::pin(async move {
                let company = request
                    .headers
                    .get(CONTEXT_COMPANY)
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or("");
                self.seen.lock().unwrap().push(format!(
                    "{}|{}|{}|{}",
                    request.host, request.holding_slug, company, request.kind
                ));
                if self.deny {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PLAN_DENIED",
                        "Denied.",
                    ));
                }
                Ok(self.result.clone())
            })
        }

        fn validate_plan<'a>(
            &'a self,
            request: CrmPlanExecuteRequest<'a>,
        ) -> CrmPlanExecuteFuture<'a> {
            Box::pin(async move {
                let company = request
                    .headers
                    .get(CONTEXT_COMPANY)
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or("");
                self.seen.lock().unwrap().push(format!(
                    "validate|{}|{}|{}|{}",
                    request.host, request.holding_slug, company, request.kind
                ));
                if self.deny {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PLAN_DENIED",
                        "Denied.",
                    ));
                }
                Ok(serde_json::json!({}))
            })
        }
    }

    fn stub_router(
        deny: bool,
    ) -> (
        Router,
        Arc<Mutex<Vec<String>>>,
        Arc<Mutex<Vec<String>>>,
        Arc<Mutex<Vec<String>>>,
    ) {
        let acme_seen = Arc::new(Mutex::new(Vec::new()));
        let north_seen = Arc::new(Mutex::new(Vec::new()));
        let company_seen = Arc::new(Mutex::new(Vec::new()));
        let mut holdings: BTreeMap<(String, String), Arc<dyn CrmPlanExecutePort>> =
            BTreeMap::new();
        holdings.insert(
            ("acme.example.test".to_owned(), "acme".to_owned()),
            Arc::new(Stub {
                seen: acme_seen.clone(),
                result: serde_json::json!({"rows": [{"id": "acme-1"}], "affected": 1}),
                deny,
            }),
        );
        holdings.insert(
            ("north.example.test".to_owned(), "north".to_owned()),
            Arc::new(Stub {
                seen: north_seen.clone(),
                result: serde_json::json!({"rows": [{"id": "north-1"}], "affected": 1}),
                deny,
            }),
        );
        let mut companies: BTreeMap<(String, String, String), Arc<dyn CrmPlanExecutePort>> =
            BTreeMap::new();
        companies.insert(
            (
                "acme.example.test".to_owned(),
                "acme".to_owned(),
                "company-1".to_owned(),
            ),
            Arc::new(Stub {
                seen: company_seen.clone(),
                result: serde_json::json!({"rows": [{"id": "company-1-row"}], "affected": 1}),
                deny,
            }),
        );
        let targets = vec![
            NativeCommandHttpTarget {
                host: "acme.example.test".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.example.test".to_owned(),
                backend: Arc::new(StubBackend),
            },
            NativeCommandHttpTarget {
                host: "north.example.test".to_owned(),
                holding_slug: "north".to_owned(),
                origin: "https://north.example.test".to_owned(),
                backend: Arc::new(StubBackend),
            },
        ];
        (
            composed(targets, holdings, companies).unwrap(),
            acme_seen,
            north_seen,
            company_seen,
        )
    }

    async fn post(
        router: &Router,
        path: &str,
        host: &str,
        origin: &str,
        company: Option<&str>,
        body: &str,
    ) -> (StatusCode, Value) {
        let mut builder = Request::builder()
            .method("POST")
            .uri(path)
            .header("host", host)
            .header("origin", origin)
            .header("content-type", "application/json");
        if let Some(company) = company {
            builder = builder.header("x-erpx-context-company", company);
        }
        let request = builder.body(Body::from(body.to_owned())).unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 16384).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    #[test]
    fn crm_executor_resolves_registered_plan_kinds_only() {
        for kind in [
            "crm_rd_collab_notification_lead",
            "crm_guard_workflow_context",
            "crm_write_command_assertion_clear",
            "crm_lock_purchase_sources",
            "crm_lock_workflow_active_context",
        ] {
            assert!(PgCrmPlanExecutor::resolves(kind), "{kind}");
        }
        for kind in [
            "crm_rd_source_scope_records",
            "crm_rd_select_body_head",
            "crm_rd_not_registered",
            "bogus",
        ] {
            assert!(!PgCrmPlanExecutor::resolves(kind), "{kind}");
        }
    }

    #[tokio::test]
    async fn crm_execute_router_rejects_empty_and_duplicate_targets() {
        assert_eq!(
            crm_native_execute_router(vec![], BTreeMap::new(), BTreeMap::new())
                .unwrap_err()
                .code,
            "CRM_NATIVE_COMMAND_CONFIGURATION_INVALID"
        );
        let target = NativeCommandHttpTarget {
            host: "acme.example.test".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example.test".to_owned(),
            backend: Arc::new(StubBackend),
        };
        let mut holdings: BTreeMap<(String, String), DatabasePool> = BTreeMap::new();
        holdings.insert(
            ("acme.example.test".to_owned(), "acme".to_owned()),
            pool(),
        );
        assert_eq!(
            crm_native_execute_router(
                vec![
                    NativeCommandHttpTarget {
                        host: target.host.clone(),
                        holding_slug: target.holding_slug.clone(),
                        origin: target.origin.clone(),
                        backend: target.backend.clone(),
                    },
                    target,
                ],
                holdings.clone(),
                BTreeMap::new(),
            )
            .unwrap_err()
            .code,
            "CRM_NATIVE_COMMAND_CONFIGURATION_INVALID"
        );
        assert!(
            crm_native_execute_router(
                vec![NativeCommandHttpTarget {
                    host: "acme.example.test".to_owned(),
                    holding_slug: "acme".to_owned(),
                    origin: "https://acme.example.test".to_owned(),
                    backend: Arc::new(StubBackend),
                }],
                holdings,
                BTreeMap::new(),
            )
            .is_ok()
        );
    }

    #[tokio::test]
    async fn crm_execute_router_executes_reads_per_holding_and_company() {
        let (router, acme_seen, north_seen, company_seen) = stub_router(false);
        let read_body = r#"{"kind":"crm_rd_collab_notification_lead","values":["activity-1","company-1"]}"#;
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/crm/command-plan",
            "acme.example.test",
            "https://acme.example.test",
            Some("company-1"),
            read_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["id"], "company-1-row");
        assert_eq!(
            payload["data"]["statements"][0]["sql"],
            "SELECT lead_id FROM crm_lead_activities WHERE id=? AND company_id=?"
        );
        assert_eq!(
            company_seen.lock().unwrap().as_slice(),
            &["acme.example.test|acme|company-1|crm_rd_collab_notification_lead".to_owned()]
        );
        assert!(acme_seen.lock().unwrap().is_empty());
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/crm/command-plan",
            "acme.example.test",
            "https://acme.example.test",
            Some("company-9"),
            read_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["id"], "acme-1");
        assert_eq!(acme_seen.lock().unwrap().len(), 1);
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/north/crm/command-plan",
            "north.example.test",
            "https://north.example.test",
            Some("company-1"),
            read_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["id"], "north-1");
        assert_eq!(north_seen.lock().unwrap().len(), 1);
        assert_eq!(company_seen.lock().unwrap().len(), 1);
        let guard_body = r#"{"kind":"crm_guard_workflow_context","values":["s","c","u","a",1,1]}"#;
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/crm/command-plan",
            "acme.example.test",
            "https://acme.example.test",
            None,
            guard_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["id"], "acme-1");
        assert_eq!(acme_seen.lock().unwrap().len(), 2);
        let lock_body = r#"{"kind":"crm_lock_purchase_sources","values":[]}"#;
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/crm/lock-plan",
            "acme.example.test",
            "https://acme.example.test",
            Some("company-1"),
            lock_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(
            payload["data"]["statements"][0]["sql"],
            "LOCK TABLE crm_accounts,crm_contacts,crm_guest_links,crm_guest_sharing_events,crm_leads,crm_opportunities,crm_case_events,crm_lead_activities,crm_lead_activity_events IN SHARE ROW EXCLUSIVE MODE"
        );
        assert_eq!(payload["data"]["statements"][0]["values"], serde_json::json!([]));
        assert!(payload["data"].get("affected").is_none(), "{payload}");
        assert!(payload["data"].get("rows").is_none(), "{payload}");
        assert_eq!(company_seen.lock().unwrap().len(), 1);
        assert_eq!(acme_seen.lock().unwrap().len(), 2);
        assert_eq!(north_seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn crm_execute_router_gates_precede_and_denial_fails_closed() {
        let (router, acme_seen, north_seen, company_seen) = stub_router(false);
        let read_body = r#"{"kind":"crm_rd_collab_notification_lead","values":["a","c"]}"#;
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/unknown/crm/command-plan",
            "acme.example.test",
            "https://acme.example.test",
            Some("company-1"),
            read_body,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{payload}");
        assert_eq!(payload["error"]["code"], "NOT_FOUND");
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/crm/command-plan",
            "other.example.test",
            "https://acme.example.test",
            Some("company-1"),
            read_body,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{payload}");
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/crm/command-plan",
            "acme.example.test",
            "https://evil.example.test",
            Some("company-1"),
            read_body,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{payload}");
        assert_eq!(payload["error"]["code"], "ORIGIN_FORBIDDEN");
        let (status, _) = post(
            &router,
            "/api/v1/holdings/acme/crm/command-plan",
            "acme.example.test",
            "https://acme.example.test",
            Some("company-1"),
            r#"{"kind":"crm_rd_not_registered","values":["x"]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/crm/command-plan",
            "acme.example.test",
            "https://acme.example.test",
            Some("company-1"),
            r#"{"kind":"crm_rd_source_scope_records","values":[]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{payload}");
        assert!(acme_seen.lock().unwrap().is_empty());
        assert!(north_seen.lock().unwrap().is_empty());
        assert!(company_seen.lock().unwrap().is_empty());
        let duplicate = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/crm/command-plan")
            .header("host", "acme.example.test")
            .header("origin", "https://acme.example.test")
            .header("content-type", "application/json")
            .header("x-erpx-context-company", "company-1")
            .header("x-erpx-context-company", "company-2")
            .body(Body::from(read_body.to_owned()))
            .unwrap();
        let response = router.clone().oneshot(duplicate).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(company_seen.lock().unwrap().is_empty());
        let duplicate_lock = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/crm/lock-plan")
            .header("host", "acme.example.test")
            .header("origin", "https://acme.example.test")
            .header("content-type", "application/json")
            .header("x-erpx-context-company", "company-1")
            .header("x-erpx-context-company", "company-2")
            .body(Body::from(r#"{"kind":"crm_lock_purchase_sources","values":[]}"#.to_owned()))
            .unwrap();
        let response = router.clone().oneshot(duplicate_lock).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(acme_seen.lock().unwrap().is_empty());
        assert!(north_seen.lock().unwrap().is_empty());
        assert!(company_seen.lock().unwrap().is_empty());
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/crm/lock-plan",
            "acme.example.test",
            "https://acme.example.test",
            None,
            r#"{"kind":"crm_lock_purchase_sources","values":[]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert!(payload["data"]["statements"][0]["sql"].as_str().is_some());
        assert!(acme_seen.lock().unwrap().is_empty());
        assert!(north_seen.lock().unwrap().is_empty());
        assert!(company_seen.lock().unwrap().is_empty());
        let (deny_router, acme_seen, _, _) = stub_router(true);
        let (status, payload) = post(
            &deny_router,
            "/api/v1/holdings/acme/crm/command-plan",
            "acme.example.test",
            "https://acme.example.test",
            Some("company-9"),
            read_body,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{payload}");
        assert_eq!(payload["error"]["code"], "PLAN_DENIED");
        assert!(payload.get("data").is_none(), "{payload}");
        assert_eq!(acme_seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn crm_lock_plan_missing_deployment_fails_closed_without_executing() {
        let make_target = || NativeCommandHttpTarget {
            host: "acme.example.test".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example.test".to_owned(),
            backend: Arc::new(StubBackend),
        };
        let lock_body = r#"{"kind":"crm_lock_purchase_sources","values":[]}"#;
        let router = composed(vec![make_target()], BTreeMap::new(), BTreeMap::new()).unwrap();
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/crm/lock-plan",
            "acme.example.test",
            "https://acme.example.test",
            Some("company-1"),
            lock_body,
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{payload}");
        assert_eq!(payload["error"]["code"], "CRM_PLAN_EXECUTE_UNAVAILABLE");
        let company_seen = Arc::new(Mutex::new(Vec::new()));
        let mut companies: BTreeMap<(String, String, String), Arc<dyn CrmPlanExecutePort>> =
            BTreeMap::new();
        companies.insert(
            (
                "acme.example.test".to_owned(),
                "acme".to_owned(),
                "company-1".to_owned(),
            ),
            Arc::new(Stub {
                seen: company_seen.clone(),
                result: serde_json::json!({"affected": 1}),
                deny: false,
            }),
        );
        let router = composed(vec![make_target()], BTreeMap::new(), companies).unwrap();
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/crm/lock-plan",
            "acme.example.test",
            "https://acme.example.test",
            Some("company-1"),
            lock_body,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{payload}");
        assert_eq!(payload["error"]["code"], "NOT_FOUND");
        assert!(company_seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn crm_version_step_write_plan_validates_without_executing() {
        let (router, acme_seen, north_seen, company_seen) = stub_router(false);
        for (body, sql) in [
            (
                r#"{"kind":"crm_write_attachment_account_version_step","values":[111,"target-1",3]}"#,
                "UPDATE crm_accounts SET version=version+1,updated_at=? WHERE id=? AND version=?",
            ),
            (
                r#"{"kind":"crm_write_attachment_opportunity_version_step","values":[111,"target-1",3]}"#,
                "UPDATE crm_opportunities SET version=version+1,updated_at=? WHERE id=? AND version=?",
            ),
        ] {
            let (status, payload) = post(
                &router,
                "/api/v1/holdings/acme/crm/command-plan",
                "acme.example.test",
                "https://acme.example.test",
                Some("company-1"),
                body,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{payload}");
            assert_eq!(payload["data"]["statements"][0]["sql"], sql);
            assert_eq!(
                payload["data"]["statements"][0]["values"],
                serde_json::json!([111, "target-1", 3])
            );
            assert!(payload["data"].get("affected").is_none(), "{payload}");
            assert!(payload["data"].get("rows").is_none(), "{payload}");
            assert!(acme_seen.lock().unwrap().is_empty());
            assert!(north_seen.lock().unwrap().is_empty());
            assert!(company_seen.lock().unwrap().is_empty());
        }
        let duplicate_step = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/crm/command-plan")
            .header("host", "acme.example.test")
            .header("origin", "https://acme.example.test")
            .header("content-type", "application/json")
            .header("x-erpx-context-company", "company-1")
            .header("x-erpx-context-company", "company-2")
            .body(Body::from(
                r#"{"kind":"crm_write_attachment_account_version_step","values":[111,"target-1",3]}"#
                    .to_owned(),
            ))
            .unwrap();
        let response = router.clone().oneshot(duplicate_step).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(acme_seen.lock().unwrap().is_empty());
        assert!(north_seen.lock().unwrap().is_empty());
        assert!(company_seen.lock().unwrap().is_empty());
    }
}
