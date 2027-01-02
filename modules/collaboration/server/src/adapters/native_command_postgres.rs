//! Owner Postgres adapter for native Collaboration commands.
//!
//! This is the only place in the migrated path that holds executable SQL text
//! for admitted statements. It runs each admitted statement and its positional
//! values on the caller-owned serializable connection, then writes the
//! receipt/audit/outbox ledger in that same unit. It never opens a transaction,
//! never mints authority and never accepts caller SQL.
use crate::adapters::native_command_http::{
    NativeCommandHttpBackend, NativeCommandHttpExecuteFuture, NativeCommandHttpFuture,
    NativeCommandHttpRequest, NativeCommandHttpResponse,
};
use crate::application::native_command::{
    admit, execute_native_command, NativeCommandFuture, NativeCommandRepository,
};
use crate::domain::native_command::{self, NativeCommand};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use serde_json::{Value, json};
use sqlx::postgres::PgArguments;
use sqlx::query::Query;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};
use std::sync::Arc;

pub(crate) type Error = PgTransactionError<BusinessError>;

/// Adapter bound to one caller-owned connection for the lifetime of a command.
pub struct PgNativeCommandRepository<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgNativeCommandRepository<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }
}

/// De-number `$n` placeholders back to the `?` template form the
/// caller-transaction plan contract expects.
fn plan_template(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut chars = sql.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '$' {
            let mut digits = String::new();
            while let Some(next) = chars.peek() {
                if next.is_ascii_digit() {
                    digits.push(chars.next().unwrap());
                } else {
                    break;
                }
            }
            if digits.is_empty() {
                out.push('$');
                out.push_str(&digits);
            } else {
                out.push('?');
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Render owner `?` placeholders into sqlx's positional `$n` form. Only the
/// placeholder syntax changes; the statement text itself is owner-authored.
fn render(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut n = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            n += 1;
            out.push('$');
            out.push_str(&n.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

type BoundQuery<'q> = Query<'q, sqlx::Postgres, PgArguments>;

fn bind(query: BoundQuery<'_>, value: Value) -> Result<BoundQuery<'_>, BusinessError> {
    match value {
        Value::Null => Ok(query.bind(Option::<&str>::None)),
        Value::Bool(flag) => Ok(query.bind(flag)),
        Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                Ok(query.bind(integer))
            } else if number.is_u64() {
                Err(native_command::invalid())
            } else {
                match number.as_f64() {
                    Some(float) if float.is_finite() => Ok(query.bind(float)),
                    _ => Err(native_command::invalid()),
                }
            }
        }
        Value::String(text) => Ok(query.bind(text)),
        Value::Array(items) => {
            if items.is_empty() {
                return Err(native_command::invalid());
            }
            if items.iter().all(|item| matches!(item, Value::String(_))) {
                let mut values = Vec::with_capacity(items.len());
                for item in &items {
                    match item.as_str() {
                        Some(text) => values.push(text.to_owned()),
                        None => return Err(native_command::invalid()),
                    }
                }
                Ok(query.bind(values))
            } else if items.iter().all(|item| matches!(item, Value::Number(_))) {
                let mut values = Vec::with_capacity(items.len());
                for item in &items {
                    match item.as_i64() {
                        Some(integer) => values.push(integer),
                        None => return Err(native_command::invalid()),
                    }
                }
                Ok(query.bind(values))
            } else {
                Ok(query.bind(Value::Array(items).to_string()))
            }
        }
        Value::Object(_) => Ok(query.bind(value.to_string())),
    }
}

impl NativeCommandRepository for PgNativeCommandRepository<'_> {
    fn connection(&mut self) -> Option<&mut PgConnection> {
        Some(&mut *self.connection)
    }

    fn execute<'a>(
        &'a mut self,
        sql: &'a str,
        values: &'a [Value],
        _key: &'a str,
    ) -> NativeCommandFuture<'a, u64> {
        Box::pin(async move {
            if !self.connection.is_in_transaction() {
                return Err(native_command::unavailable());
            }
            let rendered = render(sql);
            let mut query = sqlx::query(AssertSqlSafe(rendered.as_str()));
            for value in values {
                query = bind(query, value.clone())?;
            }
            let result = query
                .execute(&mut *self.connection)
                .await
                .map_err(|_| native_command::unavailable())?;
            Ok(result.rows_affected())
        })
    }
}

/// Deterministic ledger identity derived from the admitted envelope. Mirrors
/// the People Payroll/Finance receipt shape so replay returns the exact result.
#[derive(Clone, Debug)]
struct Receipt {
    operation: String,
    record_id: String,
    request_hash: String,
    result_json: String,
    authority_json: String,
    record_version: i64,
    record_type: String,
}

impl Receipt {
    fn from_command(
        command: &NativeCommand,
        _key: &str,
        rows: u64,
        company: &str,
        actor: &str,
    ) -> Result<Self, Error> {
        let operation = command
            .operation
            .clone()
            .unwrap_or_else(|| command.kind.clone());
        let record_id = command
            .record_id
            .clone()
            .unwrap_or_else(|| command.kind.clone());
        if let Some(body_company) = command
            .authority
            .as_ref()
            .and_then(|value| value.get("companyId"))
            .and_then(Value::as_str)
            && body_company != company
        {
            return Err(native_command::context_invalid().into());
        }
        let canonical = json!({
            "kind": command.kind,
            "operation": operation,
            "recordId": record_id,
            "target": command.target,
            "predicate": command.predicate,
            "values": command.values,
            "followups": command
                .followups
                .iter()
                .map(|followup| json!({
                    "kind": followup.kind,
                    "values": followup.values,
                    "target": followup.target,
                    "predicate": followup.predicate,
                }))
                .collect::<Vec<_>>(),
        });
        let request_hash = match &command.request_hash {
            Some(hash) => hash.clone(),
            None => crate::adapters::command_ledger::fingerprint_value(&operation, &canonical),
        };
        let result = command
            .result
            .clone()
            .unwrap_or_else(|| json!({"kind": command.kind, "rows": rows}));
        let authority = json!({"companyId": company, "userId": actor});
        let record_version = result
            .get("version")
            .and_then(Value::as_i64)
            .filter(|value| *value >= 1)
            .unwrap_or(1);
        let record_type = operation
            .split('.')
            .next()
            .unwrap_or(operation.as_str())
            .to_owned();
        Ok(Self {
            operation,
            record_id,
            request_hash,
            result_json: serde_json::to_string(&result).map_err(|_| invalid())?,
            authority_json: serde_json::to_string(&authority).map_err(|_| invalid())?,
            record_version,
            record_type,
        })
    }
}

fn invalid() -> Error {
    native_command::invalid().into()
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(business) => business,
        PgTransactionError::Persistence(_) => native_command::unavailable(),
    }
}

/// Receipt insert shared by the executing ledger and the caller-transaction
/// plan: upsert by command key returning the stored fingerprint so the
/// executing caller can refuse an idempotency conflict atomically.
const RECEIPT_SQL: &str = "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO UPDATE SET command_id=excluded.command_id RETURNING request_hash";
const AUDIT_SQL: &str = "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,(SELECT authority_json FROM command_receipts WHERE command_id=$2))";
const OUTBOX_SQL: &str = "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)";

/// Write receipt, audit and outbox with the caller key/operation/fingerprint/
/// result/authority on the same serializable unit as the owner statements.
pub(crate) struct LedgerWrite<'a> {
    pub(crate) key: &'a str,
    pub(crate) actor: &'a str,
    pub(crate) assignment: &'a str,
    pub(crate) company: &'a str,
    pub(crate) now: i64,
    pub(crate) command: &'a NativeCommand,
    pub(crate) rows: u64,
}

async fn replay_receipt(
    connection: &mut PgConnection,
    key: &str,
    identity: &Receipt,
    company: &str,
    actor: &str,
) -> Result<Option<Value>, Error> {
    let row = sqlx::query(
        "SELECT operation,actor_id,request_hash,record_id,result_json,authority_json FROM command_receipts WHERE command_id=$1 FOR SHARE",
    )
    .bind(key)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let stored_operation: String = row.try_get(0)?;
    let stored_actor: String = row.try_get(1)?;
    let stored_hash: String = row.try_get(2)?;
    let stored_record: String = row.try_get(3)?;
    let raw: Option<String> = row.try_get(4)?;
    let authority: Option<String> = row.try_get(5)?;
    let stored_company = authority
        .as_deref()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|value| value.get("companyId").and_then(Value::as_str).map(str::to_owned));
    if crate::adapters::command_ledger::legacy_receipt(
        &stored_hash,
        stored_company.as_deref(),
    ) {
        sqlx::query("DELETE FROM command_receipts WHERE command_id=$1")
            .bind(key)
            .execute(&mut *connection)
            .await?;
        return Ok(None);
    }
    if stored_operation != identity.operation
        || stored_actor != actor
        || stored_hash != identity.request_hash
        || stored_record != identity.record_id
        || stored_company.as_deref() != Some(company)
    {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        )
        .into());
    }
    let raw = raw.ok_or_else(|| Error::from(native_command::unavailable()))?;
    serde_json::from_str(&raw)
        .map(Some)
        .map_err(|_| Error::from(native_command::unavailable()))
}

pub(crate) async fn write_ledger(
    connection: &mut PgConnection,
    write: LedgerWrite<'_>,
) -> Result<Value, Error> {
    let LedgerWrite {
        key,
        actor,
        assignment,
        company,
        now,
        command,
        rows,
    } = write;
    crate::adapters::command_ledger::require_serializable(
        connection,
        "COLLABORATION_NATIVE_UNIT_REQUIRED",
    )
    .await?;
    let receipt = Receipt::from_command(command, key, rows, company, actor)?;
    let stored = sqlx::query_scalar::<_, String>(
        RECEIPT_SQL,
    )
    .bind(key)
    .bind(&receipt.operation)
    .bind(actor)
    .bind(&receipt.request_hash)
    .bind(&receipt.record_id)
    .bind(&receipt.result_json)
    .bind(now)
    .bind(&receipt.authority_json)
    .fetch_one(&mut *connection)
    .await?;
    if stored != receipt.request_hash {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        )
        .into());
    }
    sqlx::query(
        AUDIT_SQL,
    )
    .bind(format!("collab-native-audit-{key}"))
    .bind(key)
    .bind(actor)
    .bind(assignment)
    .bind(&receipt.operation)
    .bind(&receipt.record_type)
    .bind(&receipt.record_id)
    .bind(receipt.record_version)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    sqlx::query(
        OUTBOX_SQL,
    )
    .bind(format!("collab-native-outbox-{key}"))
    .bind(key)
    .bind(&receipt.operation)
    .bind(&receipt.record_type)
    .bind(&receipt.record_id)
    .bind(receipt.record_version)
    .bind(&receipt.result_json)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    serde_json::from_str(&receipt.result_json).map_err(|_| invalid())
}

/// Guard that a caller Company is present before any owner write.
pub(crate) fn require_company(company: &str) -> Result<(), BusinessError> {
    if company.is_empty() || company.chars().count() > 200 {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "COLLABORATION_NATIVE_COMPANY_REQUIRED",
            "The current Company context is unavailable.",
        ));
    }
    Ok(())
}

fn header<'a>(headers: &'a erpx_platform_runtime_server::public::http_support::HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?.to_str().ok()?;
    if values.next().is_some() {
        return None;
    }
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

/// Self-contained backend bound to one caller Holding pool. It executes the
/// admitted statement family and the workflow ledger in a single serializable
/// unit: no second transaction, no TypeScript writer and no caller SQL.
pub struct PgCollaborationNativeBackend<C> {
    pool: DatabasePool,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> PgCollaborationNativeBackend<C> {
    pub fn new(pool: DatabasePool, clock: Arc<C>) -> Self {
        Self { pool, clock }
    }

    fn resolve(
        &self,
        request: &NativeCommandHttpRequest<'_>,
    ) -> Result<(String, String, String, NativeCommand, String, i64), BusinessError> {
        let company = header(request.headers, "x-erpx-context-company")
            .ok_or_else(native_command::context_invalid)?
            .to_owned();
        require_company(&company)?;
        if let Some(body_company) = request
            .command
            .authority
            .as_ref()
            .and_then(|value| value.get("companyId"))
            .and_then(Value::as_str)
            && body_company != company
        {
            return Err(native_command::context_invalid());
        }
        let actor = header(request.headers, "x-erpx-context-user")
            .filter(|value| !value.is_empty())
            .ok_or_else(native_command::context_invalid)?
            .to_owned();
        if request
            .headers
            .get_all("x-erpx-context-assignment")
            .iter()
            .count()
            > 1
        {
            return Err(native_command::context_invalid());
        }
        let assignment = header(request.headers, "x-erpx-context-assignment")
            .unwrap_or("")
            .to_owned();
        let command = request.command.clone();
        let key = request.key.as_str().to_owned();
        let now = if command.now > 0 {
            command.now
        } else {
            self.clock.now().get()
        };
        Ok((company, actor, assignment, command, key, now))
    }

    async fn run_execute(
        &self,
        company: &str,
        actor: &str,
        assignment: &str,
        command: &NativeCommand,
        key: &str,
        now: i64,
    ) -> Result<(Value, u64), BusinessError> {
        let company_owned = company.to_owned();
        let actor_owned = actor.to_owned();
        let assignment_owned = assignment.to_owned();
        let command_owned = command.clone();
        let key_owned = key.to_owned();
        let pool = self.pool.clone();
        let written = PgUnitOfWork::new(pool)
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let command = command_owned.clone();
                let key = key_owned.clone();
                let company = company_owned.clone();
                let actor = actor_owned.clone();
                let assignment = assignment_owned.clone();
                Box::pin(async move {
                    let identity = Receipt::from_command(&command, &key, 0, &company, &actor)?;
                    match replay_receipt(connection, &key, &identity, &company, &actor).await? {
                        Some(stored) => Ok((stored, 0)),
                        None => {
                            let rows = {
                                let mut repository =
                                    PgNativeCommandRepository::new(connection);
                                execute_native_command(&command, &key, &mut repository)
                                    .await?
                                    .rows
                            };
                            let result = write_ledger(
                                connection,
                                LedgerWrite {
                                    key: &key,
                                    actor: &actor,
                                    assignment: &assignment,
                                    company: &company,
                                    now,
                                    command: &command,
                                    rows,
                                },
                            )
                            .await?;
                            Ok((result, rows))
                        }
                    }
                })
            })
            .await
            .map_err(business)?;
        Ok(written)
    }

    fn planned_data(
        command: &NativeCommand,
        key: &str,
        company: &str,
        actor: &str,
        assignment: &str,
        now: i64,
    ) -> Result<Value, BusinessError> {
        let family = admit(command)?;
        let receipt =
            Receipt::from_command(command, key, 0, company, actor).map_err(business)?;
        let receipt_index = family.len();
        let mut statements: Vec<Value> = family
            .iter()
            .map(|statement| json!({"sql": statement.sql, "values": statement.values}))
            .collect();
        statements.push(json!({
            "sql": plan_template(RECEIPT_SQL),
            "values": [
                key,
                receipt.operation,
                actor,
                receipt.request_hash,
                receipt.record_id,
                receipt.result_json,
                now,
                receipt.authority_json,
            ],
        }));
        statements.push(json!({
            "sql": plan_template(AUDIT_SQL),
            "values": [
                format!("collab-native-audit-{key}"),
                key,
                actor,
                assignment,
                receipt.operation,
                receipt.record_type,
                receipt.record_id,
                receipt.record_version,
                now,
            ],
        }));
        statements.push(json!({
            "sql": plan_template(OUTBOX_SQL),
            "values": [
                format!("collab-native-outbox-{key}"),
                key,
                receipt.operation,
                receipt.record_type,
                receipt.record_id,
                receipt.record_version,
                receipt.result_json,
                now,
            ],
        }));
        let result: Value =
            serde_json::from_str(&receipt.result_json).map_err(|_| native_command::invalid())?;
        Ok(json!({
            "kind": command.kind,
            "statements": statements,
            "receiptIndex": receipt_index,
            "result": result,
        }))
    }
}

impl<C: Clock + Send + Sync + 'static> NativeCommandHttpBackend for PgCollaborationNativeBackend<C> {
    fn execute<'a>(&'a self, request: NativeCommandHttpRequest<'a>) -> NativeCommandHttpFuture<'a> {
        Box::pin(async move {
            let (company, actor, assignment, command, key, now) = self.resolve(&request)?;
            let kind = command.kind.clone();
            let (written, _rows) = self
                .run_execute(&company, &actor, &assignment, &command, &key, now)
                .await?;
            Ok(NativeCommandHttpResponse {
                data: written,
                context: json!({"companyId": company, "kind": kind}),
            })
        })
    }

    /// Caller-transaction plan admission: validate the whole family and
    /// return the business statements plus the receipt/audit/outbox
    /// ledger statements for execution on the caller's already-open
    /// unit. A command without a result envelope cannot be planned
    /// (its receipt rows are only known after execution); callers fall
    /// back to `execute` for those.
    fn plan<'a>(
        &'a self,
        request: NativeCommandHttpRequest<'a>,
    ) -> NativeCommandHttpFuture<'a> {
        Box::pin(async move {
            let (company, actor, assignment, command, key, now) = self.resolve(&request)?;
            if command.result.is_none() {
                return Err(native_command::invalid());
            }
            let data = Self::planned_data(&command, &key, &company, &actor, &assignment, now)?;
            Ok(NativeCommandHttpResponse {
                data,
                context: json!({"companyId": company}),
            })
        })
    }

    fn execute_plan<'a>(
        &'a self,
        request: NativeCommandHttpRequest<'a>,
    ) -> NativeCommandHttpExecuteFuture<'a> {
        Box::pin(async move {
            let (company, actor, assignment, command, key, now) = self.resolve(&request)?;
            let (written, rows) = self
                .run_execute(&company, &actor, &assignment, &command, &key, now)
                .await?;
            let data = if command.result.is_some() {
                let mut planned =
                    Self::planned_data(&command, &key, &company, &actor, &assignment, now)?;
                if let Value::Object(object) = &mut planned {
                    object.insert("rows".to_owned(), json!(rows));
                    object.insert("executed".to_owned(), json!(true));
                }
                planned
            } else {
                json!({"kind": command.kind, "rows": rows, "executed": true, "result": written})
            };
            Ok(Some(NativeCommandHttpResponse {
                data,
                context: json!({"companyId": company}),
            }))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_converts_only_placeholders() {
        assert_eq!(
            render("INSERT INTO t(a,b,c) VALUES(?,?,?::jsonb)"),
            "INSERT INTO t(a,b,c) VALUES($1,$2,$3::jsonb)"
        );
    }

    #[test]
    fn receipt_hash_is_derived_and_authority_is_server_built() {
        let command = NativeCommand::parse(&json!({
            "kind":"msg_room_insert",
            "values":["r-1"],
            "authority":{"companyId":"company-1","userId":"mallory"}
        }))
        .unwrap();
        let receipt =
            Receipt::from_command(&command, "key-0001", 1, "company-1", "user-1").unwrap();
        assert_eq!(receipt.request_hash.len(), 64);
        assert!(receipt.request_hash.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(receipt.request_hash, "key-0001");
        let authority: Value = serde_json::from_str(&receipt.authority_json).unwrap();
        assert_eq!(authority["companyId"], json!("company-1"));
        assert_eq!(authority["userId"], json!("user-1"));
        let other = NativeCommand::parse(&json!({
            "kind":"msg_room_insert",
            "values":["r-2"],
            "authority":{"companyId":"company-1"}
        }))
        .unwrap();
        assert_ne!(
            Receipt::from_command(&other, "key-0001", 1, "company-1", "user-1")
                .unwrap()
                .request_hash,
            receipt.request_hash
        );
        let foreign = NativeCommand::parse(&json!({
            "kind":"msg_room_insert",
            "values":["r-1"],
            "authority":{"companyId":"company-2"}
        }))
        .unwrap();
        assert!(Receipt::from_command(&foreign, "key-0001", 1, "company-1", "user-1").is_err());
    }

    #[test]
    fn receipt_hash_prefers_validated_envelope_hash() {
        let envelope = "a".repeat(64);
        let command = NativeCommand::parse(&json!({
            "kind":"msg_room_insert",
            "values":["r-1"],
            "operation":"social.draft.save",
            "recordId":"post-draft-1",
            "requestHash":envelope,
            "authority":{"companyId":"company-1"}
        }))
        .unwrap();
        let receipt =
            Receipt::from_command(&command, "key-0001", 1, "company-1", "user-1").unwrap();
        assert_eq!(receipt.request_hash, envelope);
        let changed = NativeCommand::parse(&json!({
            "kind":"msg_room_insert",
            "values":["r-2"],
            "operation":"social.draft.save",
            "recordId":"post-draft-1",
            "requestHash":envelope,
            "authority":{"companyId":"company-1"}
        }))
        .unwrap();
        assert_eq!(
            Receipt::from_command(&changed, "key-0001", 1, "company-1", "user-1")
                .unwrap()
                .request_hash,
            envelope
        );
    }

    #[tokio::test]
    async fn resolve_rejects_body_company_and_missing_actor() {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        use erpx_platform_shared_server::public::CommandKey;
        let pool = connect_pool_lazy(
            &DatabaseConfig::from_url("postgres://erpx_test_admin@127.0.0.1:1/postgres")
                .unwrap(),
            PoolLimits::default(),
        )
        .unwrap();
        let backend = PgCollaborationNativeBackend::new(
            pool,
            Arc::new(crate::adapters::push_session_backend::SystemPushClock),
        );
        let key = CommandKey::new("key-0001").unwrap();
        let mut headers = erpx_platform_runtime_server::public::http_support::HeaderMap::new();
        let body_only = NativeCommand::parse(&json!({
            "kind":"msg_room_insert",
            "values":["r-1"],
            "authority":{"companyId":"company-1"}
        }))
        .unwrap();
        {
            let request = NativeCommandHttpRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &body_only,
                key: &key,
            };
            assert!(backend.resolve(&request).is_err());
        }
        headers.insert(
            "x-erpx-context-company",
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_str(
                "company-1",
            )
            .unwrap(),
        );
        {
            let request = NativeCommandHttpRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &body_only,
                key: &key,
            };
            assert!(backend.resolve(&request).is_err());
        }
        headers.insert(
            "x-erpx-context-user",
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_str("user-1")
                .unwrap(),
        );
        {
            let request = NativeCommandHttpRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &body_only,
                key: &key,
            };
            assert!(backend.resolve(&request).is_ok());
        }
        let mismatched = NativeCommand::parse(&json!({
            "kind":"msg_room_insert",
            "values":["r-1"],
            "authority":{"companyId":"company-2"}
        }))
        .unwrap();
        let request = NativeCommandHttpRequest {
            host: "",
            holding_slug: "",
            headers: &headers,
            command: &mismatched,
            key: &key,
        };
        assert!(backend.resolve(&request).is_err());
    }
}
