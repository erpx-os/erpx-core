use crate::{
    adapters::customer_authority_wave3_http::{
        CustomerAuthorityWave3Backend, CustomerAuthorityWave3ExecuteFuture,
        CustomerAuthorityWave3Future, CustomerAuthorityWave3Request,
    },
    adapters::read_execute::{MAX_ROWS, bind_values, positional_sql, row_to_json},
    application::customer_authority_wave3::{
        CustomerAuthorityWave3Command, CustomerAuthorityWave3Port, plan_customer_authority_wave3,
    },
    domain::customer_authority_wave3::{
        CustomerAuthorityWave3Statement, EVIDENCE_BINDING_VERSION, PORTAL_ACCESS_AUDIT,
    },
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, header};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection};
use std::collections::BTreeMap;

fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_AUTHORITY_WAVE3_TRANSACTION_REQUIRED",
        "The Customer Authority write requires the caller's transaction.",
    )
}

fn stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "CUSTOMER_AUTHORITY_WAVE3_STALE",
        "The Customer Authority binding changed. Review it and try again.",
    )
}

fn business(error: BusinessError) -> PgTransactionError<BusinessError> {
    PgTransactionError::Business(error)
}

fn wave3_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "CUSTOMER_AUTHORITY_WAVE3_REQUEST_INVALID",
        "Use one bounded Customer Authority write request.",
    )
}

fn wave3_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_AUTHORITY_WAVE3_UNAVAILABLE",
        "The Customer Authority write is unavailable.",
    )
}

fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => wave3_unavailable(),
    }
}

fn unique_header<'a>(
    headers: &'a HeaderMap,
    name: header::HeaderName,
) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(wave3_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| wave3_invalid()))
        .transpose()
}

fn scope_of(holding_slug: &str, headers: &HeaderMap) -> Result<String, BusinessError> {
    let scope = if !holding_slug.is_empty() {
        holding_slug.to_owned()
    } else {
        match unique_header(
            headers,
            header::HeaderName::from_static("x-erpx-context-company"),
        )? {
            Some(company) => company.to_owned(),
            None => unique_header(
                headers,
                header::HeaderName::from_static("x-erpx-context-holding"),
            )?
            .map(str::to_owned)
            .ok_or_else(wave3_invalid)?,
        }
    };
    if scope.is_empty() || scope.chars().count() > 200 || scope.contains('\0') {
        return Err(wave3_invalid());
    }
    Ok(scope)
}

pub struct PgCustomerAuthorityWave3 {
    pools: BTreeMap<String, DatabasePool>,
}

impl PgCustomerAuthorityWave3 {
    pub fn new(pools: BTreeMap<String, DatabasePool>) -> Self {
        Self { pools }
    }

    fn pool(&self, scope: &str) -> Result<DatabasePool, BusinessError> {
        self.pools.get(scope).cloned().ok_or_else(wave3_unavailable)
    }
}

impl CustomerAuthorityWave3Port for PgCustomerAuthorityWave3 {
    fn statement<'a>(
        &'a self,
        command: &'a CustomerAuthorityWave3Command,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<CustomerAuthorityWave3Statement, BusinessError>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async move { plan_customer_authority_wave3(command) })
    }
}

impl CustomerAuthorityWave3Backend for PgCustomerAuthorityWave3 {
    fn statement<'a>(
        &'a self,
        request: CustomerAuthorityWave3Request<'a>,
    ) -> CustomerAuthorityWave3Future<'a> {
        Box::pin(async move {
            plan_customer_authority_wave3(&CustomerAuthorityWave3Command {
                kind: request.kind.to_owned(),
                values: request.values.to_vec(),
                now: request.now,
            })
        })
    }

    fn execute_plan<'a>(
        &'a self,
        request: CustomerAuthorityWave3Request<'a>,
    ) -> CustomerAuthorityWave3ExecuteFuture<'a> {
        Box::pin(async move {
            let command = CustomerAuthorityWave3Command {
                kind: request.kind.to_owned(),
                values: request.values.to_vec(),
                now: request.now,
            };
            plan_customer_authority_wave3(&command)?;
            let pool = self.pool(&scope_of(request.holding_slug, request.headers)?)?;
            let value = PgUnitOfWork::new(pool)
                .run_once(TransactionOptions::default(), move |connection| {
                    let command = command.clone();
                    Box::pin(
                        async move { execute_customer_authority_wave3(connection, &command).await },
                    )
                })
                .await
                .map_err(persistence)?;
            Ok(Some(value))
        })
    }
}

pub async fn execute_customer_authority_wave3(
    connection: &mut PgConnection,
    command: &CustomerAuthorityWave3Command,
) -> Result<Value, PgTransactionError<BusinessError>> {
    if !connection.is_in_transaction() {
        return Err(business(transaction_required()));
    }
    let statement = plan_customer_authority_wave3(command).map_err(business)?;
    let sql = positional_sql(&statement.sql, statement.values.len()).map_err(business)?;
    let arguments = bind_values(&statement.values).map_err(business)?;
    if command.kind == PORTAL_ACCESS_AUDIT {
        let rows = sqlx::query_with(sqlx::AssertSqlSafe(sql), arguments)
            .fetch_all(&mut *connection)
            .await
            .map_err(|error| PgTransactionError::Persistence(PersistenceError::from(error)))?;
        if rows.len() > MAX_ROWS {
            return Err(business(crate::adapters::read_execute::unavailable()));
        }
        let rows = rows
            .iter()
            .map(row_to_json)
            .collect::<Result<Vec<_>, _>>()
            .map_err(business)?;
        return Ok(serde_json::json!({"rows": rows}));
    }
    let affected = sqlx::query_with(sqlx::AssertSqlSafe(sql), arguments)
        .execute(&mut *connection)
        .await
        .map_err(|error| PgTransactionError::Persistence(PersistenceError::from(error)))?
        .rows_affected();
    if command.kind == EVIDENCE_BINDING_VERSION && affected != 1 {
        return Err(business(stale()));
    }
    Ok(serde_json::json!({"rowsAffected": affected}))
}

pub async fn customer_authority_wave3_statement(
    connection: &mut PgConnection,
    command: &CustomerAuthorityWave3Command,
) -> Result<CustomerAuthorityWave3Statement, PgTransactionError<BusinessError>> {
    let statement = plan_customer_authority_wave3(command).map_err(business)?;
    let _ = execute_customer_authority_wave3(connection, command).await?;
    Ok(statement)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::customer_authority_wave3::plan;
    use serde_json::json;

    #[test]
    fn planned_statements_convert_to_executable_form() {
        let update = plan(
            EVIDENCE_BINDING_VERSION,
            vec![json!(1), json!("b"), json!("c"), json!(2)],
        )
        .unwrap();
        assert_eq!(
            positional_sql(&update.sql, update.values.len()).unwrap(),
            "UPDATE customer_access_bindings SET version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3 AND version=$4"
        );
        let audit = plan(
            PORTAL_ACCESS_AUDIT,
            vec![
                json!("u"),
                json!("e@x"),
                json!("e@x"),
                json!(1),
                json!("i"),
                json!(2),
                json!("u"),
                json!("u2"),
                json!("o.kind IN ('sales','quote')"),
            ],
        )
        .unwrap();
        let sql = positional_sql(&audit.sql, audit.values.len()).unwrap();
        assert!(!sql.contains('?'), "{sql}");
        assert!(sql.contains("%PREDICATE%") == false, "{sql}");
        assert!(sql.contains("o.kind IN ('sales','quote')"), "{sql}");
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

    fn wave3_request<'a>(
        headers: &'a HeaderMap,
        holding_slug: &'a str,
        kind: &'a str,
        values: &'a [Value],
    ) -> CustomerAuthorityWave3Request<'a> {
        CustomerAuthorityWave3Request {
            host: "acme.example.test",
            holding_slug,
            headers,
            kind,
            values,
            now: 7,
            key: "key-1",
        }
    }

    fn event_values() -> Vec<Value> {
        vec![
            json!("event-1"),
            json!("binding-1"),
            json!(1),
            json!("actor-1"),
            json!("bound"),
            json!(2),
        ]
    }

    #[test]
    fn scope_prefers_slug_then_company_then_holding_header() {
        let both = headers(&[
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-holding", "acme"),
        ]);
        assert_eq!(scope_of("acme", &both).unwrap(), "acme");
        assert_eq!(scope_of("", &both).unwrap(), "company-1");
        let holding_only = headers(&[("x-erpx-context-holding", "acme")]);
        assert_eq!(scope_of("", &holding_only).unwrap(), "acme");
    }

    #[test]
    fn scope_rejects_duplicate_missing_and_overlong_values() {
        let duplicate = headers(&[
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-company", "company-2"),
        ]);
        let error = scope_of("", &duplicate).unwrap_err();
        assert_eq!(error.code, "CUSTOMER_AUTHORITY_WAVE3_REQUEST_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert!(scope_of("", &HeaderMap::new()).is_err());
        let long_slug = "ก".repeat(201);
        assert!(scope_of(&long_slug, &HeaderMap::new()).is_err());
        let nul_slug = "a\0b";
        assert!(scope_of(nul_slug, &HeaderMap::new()).is_err());
    }

    #[tokio::test]
    async fn execute_plan_rejects_unknown_kind_before_pool_lookup() {
        let backend = PgCustomerAuthorityWave3::new(BTreeMap::new());
        let empty = HeaderMap::new();
        let values = event_values();
        let error = backend
            .execute_plan(wave3_request(
                &empty,
                "unknown-tenant",
                "bogus.kind",
                &values,
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "CUSTOMER_AUTHORITY_WAVE3_WRITE_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }

    #[tokio::test]
    async fn execute_plan_fails_closed_for_unknown_tenant() {
        let backend = PgCustomerAuthorityWave3::new(BTreeMap::new());
        let empty = HeaderMap::new();
        let values = event_values();
        let error = backend
            .execute_plan(wave3_request(
                &empty,
                "unknown-tenant",
                crate::domain::customer_authority_wave3::EVIDENCE_EVENT,
                &values,
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "CUSTOMER_AUTHORITY_WAVE3_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        let company_headers = headers(&[("x-erpx-context-company", "company-9")]);
        let error = backend
            .execute_plan(wave3_request(
                &company_headers,
                "",
                crate::domain::customer_authority_wave3::EVIDENCE_EVENT,
                &values,
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "CUSTOMER_AUTHORITY_WAVE3_UNAVAILABLE");
    }

    #[tokio::test]
    async fn port_and_backend_statements_plan_each_kind() {
        let backend = PgCustomerAuthorityWave3::new(BTreeMap::new());
        let empty = HeaderMap::new();
        let cases: Vec<(&str, Vec<Value>)> = vec![
            (
                crate::domain::customer_authority_wave3::EVIDENCE_BINDING_VERSION,
                vec![json!(1), json!("b"), json!("c"), json!(2)],
            ),
            (
                crate::domain::customer_authority_wave3::EVIDENCE_EVENT,
                event_values(),
            ),
            (
                PORTAL_ACCESS_AUDIT,
                vec![
                    json!("u"),
                    json!("e@x"),
                    json!("e@x"),
                    json!(1),
                    json!("i"),
                    json!(2),
                    json!("u2"),
                    json!("u3"),
                    json!("o.kind IN ('sales','quote')"),
                ],
            ),
        ];
        for (kind, values) in cases {
            let command = CustomerAuthorityWave3Command {
                kind: kind.to_owned(),
                values: values.clone(),
                now: 7,
            };
            let planned = CustomerAuthorityWave3Port::statement(&backend, &command)
                .await
                .unwrap();
            assert_eq!(planned, plan(kind, values.clone()).unwrap());
            let via_http = CustomerAuthorityWave3Backend::statement(
                &backend,
                wave3_request(&empty, "acme", kind, &values),
            )
            .await
            .unwrap();
            assert_eq!(via_http, planned);
        }
        let bad = CustomerAuthorityWave3Command {
            kind: "bogus.kind".to_owned(),
            values: vec![],
            now: 0,
        };
        assert!(
            CustomerAuthorityWave3Port::statement(&backend, &bad)
                .await
                .is_err()
        );
    }

    #[test]
    fn stale_version_is_a_conflict_not_silent_success() {
        assert_eq!(stale().code, "CUSTOMER_AUTHORITY_WAVE3_STALE");
        assert_eq!(stale().kind, FailureKind::Conflict);
        assert_eq!(
            transaction_required().code,
            "CUSTOMER_AUTHORITY_WAVE3_TRANSACTION_REQUIRED"
        );
    }
}
