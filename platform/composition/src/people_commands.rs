//! Composition backend for the Company-keyed native people-payroll command
//! route used by system workers. The owner crate owns the allow-list, SQL and
//! adapter; this module only opens the caller Company's serializable unit.
use erpx_people_payroll_server::public::native_command::{
    NativeCommand, PgNativeCommandRepository, execute_native_command, guard_statement, lock_statement,
};
use erpx_people_payroll_server::public::native_command_http::{
    NativeCommandHttpBackend, NativeCommandHttpFuture, NativeCommandHttpRequest,
    NativeCommandHttpResponse,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::json;
use std::collections::BTreeMap;

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            erpx_platform_shared_server::public::FailureKind::Unavailable,
            "NATIVE_PEOPLE_PAYROLL_UNAVAILABLE",
            "The native people-payroll service is unavailable.",
        ),
    }
}

pub struct PeopleCommandBackend {
    companies: BTreeMap<String, DatabasePool>,
    default_pool: Option<DatabasePool>,
}

impl PeopleCommandBackend {
    pub fn new(companies: BTreeMap<String, DatabasePool>) -> Self {
        Self { companies, default_pool: None }
    }

    /// Test-profile fallback pool for unregistered fixture companies; the
    /// caller unit still carries the real CompanyId in its binds.
    pub fn with_default_pool(mut self, pool: DatabasePool) -> Self {
        self.default_pool = Some(pool);
        self
    }
}

impl NativeCommandHttpBackend for PeopleCommandBackend {
    fn plan_lock<'a>(
        &'a self,
        request: NativeCommandHttpRequest<'a>,
    ) -> NativeCommandHttpFuture<'a> {
        Box::pin(async move {
            let command = request.command;
            let lock = lock_statement(&command.kind).ok_or_else(|| {
                BusinessError::invalid(
                    "PEOPLE_PAYROLL_NATIVE_LOCK_PLAN_INVALID",
                    "Use one registered lock plan.",
                )
            })?;
            if command.values.len() != lock.bind_count {
                return Err(BusinessError::invalid(
                    "PEOPLE_PAYROLL_NATIVE_LOCK_PLAN_INVALID",
                    "Use one registered lock plan.",
                ));
            }
            Ok(NativeCommandHttpResponse {
                data: json!({"sql": lock.sql, "values": command.values}),
                context: json!({}),
            })
        })
    }

    fn plan_guard<'a>(
        &'a self,
        request: NativeCommandHttpRequest<'a>,
    ) -> NativeCommandHttpFuture<'a> {
        Box::pin(async move {
            let company = request
                .headers
                .get("x-erpx-context-company")
                .and_then(|value| value.to_str().ok())
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "NATIVE_PEOPLE_PAYROLL_CONTEXT_REQUIRED",
                        "Use one bounded native people-payroll command.",
                    )
                })?
                .to_owned();
            let command = request.command;
            let guard = guard_statement(&command.kind).ok_or_else(|| {
                BusinessError::invalid(
                    "PEOPLE_PAYROLL_NATIVE_GUARD_PLAN_INVALID",
                    "Use one registered guard plan.",
                )
            })?;
            let step = command.operation.as_deref().ok_or_else(|| {
                BusinessError::invalid(
                    "PEOPLE_PAYROLL_NATIVE_GUARD_PLAN_INVALID",
                    "Use one registered guard plan.",
                )
            })?;
            if command.values.len() != guard.bind_count {
                return Err(BusinessError::invalid(
                    "PEOPLE_PAYROLL_NATIVE_GUARD_PLAN_INVALID",
                    "Use one registered guard plan.",
                ));
            }
            let sql = format!(
                "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({}) THEN 1 ELSE 0 END)",
                guard.condition
            );
            let mut values = vec![json!(request.key), json!(step)];
            values.extend(command.values.iter().cloned());
            Ok(NativeCommandHttpResponse {
                data: json!({"sql": sql, "values": values}),
                context: json!({"companyId": company}),
            })
        })
    }

    fn plan_ledger<'a>(
        &'a self,
        request: NativeCommandHttpRequest<'a>,
    ) -> NativeCommandHttpFuture<'a> {
        Box::pin(async move {
            let company = request
                .headers
                .get("x-erpx-context-company")
                .and_then(|value| value.to_str().ok())
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "NATIVE_PEOPLE_PAYROLL_CONTEXT_REQUIRED",
                        "Use one bounded native people-payroll command.",
                    )
                })?
                .to_owned();
            let command = request.command;
            if command.kind != "pp_command_receipt" {
                return Err(BusinessError::invalid(
                    "PEOPLE_PAYROLL_NATIVE_LEDGER_PLAN_INVALID",
                    "Use one receipt ledger plan.",
                ));
            }
            let key = request.key.as_str();
            let now = if command.now > 0 {
                command.now
            } else {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|value| value.as_millis() as i64)
                    .unwrap_or(0)
            };
            let operation = command
                .operation
                .clone()
                .unwrap_or_else(|| command.kind.clone());
            let record_id = command
                .record_id
                .clone()
                .unwrap_or_else(|| command.kind.clone());
            let request_hash = command
                .request_hash
                .clone()
                .unwrap_or_else(|| key.to_owned());
            let result = command
                .result
                .clone()
                .unwrap_or_else(|| json!({"kind": command.kind, "rows": 0}));
            let authority = command
                .authority
                .clone()
                .unwrap_or_else(|| json!({"companyId": company}));
            let version = result
                .get("version")
                .and_then(serde_json::Value::as_i64)
                .filter(|value| *value >= 1)
                .unwrap_or(1);
            let record_type = operation
                .split('.')
                .next()
                .unwrap_or(operation.as_str())
                .to_owned();
            let statements = vec![
                json!({
                    "sql": "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES(?,?,?,?,?,?,?,?) ON CONFLICT(command_id) DO NOTHING",
                    "values": [key, operation, "system", request_hash, record_id, result.to_string(), now, authority.to_string()],
                }),
                json!({
                    "sql": "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES(?,?,?,?,?,?,?,?,?,?,(SELECT authority_json FROM command_receipts WHERE command_id=?))",
                    "values": [format!("pp-native-audit-{key}"), key, "system", "system", operation, record_type, record_id, version, operation, now, key],
                }),
                json!({
                    "sql": "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES(?,?,?,?,?,?,?,?)",
                    "values": [format!("pp-native-outbox-{key}"), key, operation, record_type, record_id, version, result.to_string(), now],
                }),
            ];
            Ok(NativeCommandHttpResponse {
                data: json!({"statements": statements}),
                context: json!({"companyId": company}),
            })
        })
    }

    fn execute<'a>(&'a self, request: NativeCommandHttpRequest<'a>) -> NativeCommandHttpFuture<'a> {
        Box::pin(async move {
            let company = request
                .headers
                .get("x-erpx-context-company")
                .and_then(|value| value.to_str().ok())
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "NATIVE_PEOPLE_PAYROLL_CONTEXT_REQUIRED",
                        "Use one bounded native people-payroll command.",
                    )
                })?
                .to_owned();
            let pool = self.companies.get(&company).cloned().or_else(|| self.default_pool.clone()).ok_or_else(|| {
                BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::NotFound,
                    "NOT_FOUND",
                    "Not found.",
                )
            })?;
            let command = request.command.clone();
            let key = request.key.as_str().to_owned();
            let label = company.clone();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let command = command.clone();
                    let key = key.clone();
                    let label = label.clone();
                    Box::pin(async move {
                        let mut repository = PgNativeCommandRepository::new(connection);
                        let outcome =
                            execute_native_command(&command, &key, &mut repository).await?;
                        Ok(NativeCommandHttpResponse {
                            data: json!({"kind": outcome.kind, "rows": outcome.rows}),
                            context: json!({"companyId": label}),
                        })
                    })
                })
                .await
                .map_err(business)
        })
    }
}
