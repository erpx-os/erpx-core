//! sqlx execution of the migrated country-packs read. This is the only layer
//! that executes SQL for this operation: the `readListCountryPacksEffect`
//! statement from `adapters/people-payroll.ts` is rendered verbatim (no binds).
//! Columns, ordering and shape are unchanged. No IAM authority, commercial
//! package admission or command write happens here.

use super::application::{CountryPackFuture, CountryPacksRead};
use super::domain::{CountryPackRow, invalid, unavailable, valid_id};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::Row;

/// Exact retained statement; `?` renumbering is unnecessary (there are no
/// binds). Company scope is enforced by the owning service target, not a
/// predicate, matching the TS reader where country packs are global reference
/// data.
pub const SQL_COUNTRY_PACKS: &str = r#"SELECT id,country_code,version,status,effective_from,effective_to,adapter_id,source_digest,record_version,export_formats_json,validated_by,updated_at FROM hr_country_packs ORDER BY country_code,version DESC"#;

/// SHA-256 of the executed statement, pinned in the owner contract test.
pub const SQL_ORACLE_SHA256: &str =
    "58051148dfbe30f2337fcaeb15edb453c21ba84a9d6fbff9fd5558090b156e3e";

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get::<String, _>(column).map_err(|_| unavailable())
}

fn optional_text(row: &sqlx::postgres::PgRow, column: &str) -> Option<String> {
    row.try_get::<Option<String>, _>(column).ok().flatten()
}

fn integer(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    row.try_get::<Option<i64>, _>(column)
        .ok()
        .flatten()
        .or_else(|| {
            row.try_get::<Option<i32>, _>(column)
                .ok()
                .flatten()
                .map(i64::from)
        })
        .ok_or_else(unavailable)
}

fn formats(row: &sqlx::postgres::PgRow) -> Result<serde_json::Value, BusinessError> {
    if let Ok(value) = row.try_get::<serde_json::Value, _>("export_formats_json") {
        return Ok(value);
    }
    match optional_text(row, "export_formats_json") {
        Some(raw) => serde_json::from_str(&raw).map_err(|_| unavailable()),
        None => Ok(serde_json::Value::Null),
    }
}

fn pack(row: &sqlx::postgres::PgRow) -> Result<CountryPackRow, BusinessError> {
    Ok(CountryPackRow {
        id: text(row, "id")?,
        country_code: text(row, "country_code")?,
        version: text(row, "version")?,
        status: text(row, "status")?,
        effective_from: optional_text(row, "effective_from"),
        effective_to: optional_text(row, "effective_to"),
        adapter_id: optional_text(row, "adapter_id"),
        source_digest: optional_text(row, "source_digest"),
        record_version: integer(row, "record_version")?,
        export_formats_json: formats(row)?,
        validated_by: optional_text(row, "validated_by"),
        updated_at: text(row, "updated_at")?,
    })
}

pub struct PgCountryPacksRead {
    pool: DatabasePool,
}

impl PgCountryPacksRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl CountryPacksRead for PgCountryPacksRead {
    fn packs<'a>(&'a self, company: &'a str) -> CountryPackFuture<'a, Vec<CountryPackRow>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = company.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                Box::pin(async move {
                    if !valid_id(&company) {
                        return Err(invalid().into());
                    }
                    let rows = sqlx::query(SQL_COUNTRY_PACKS)
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    rows.iter()
                        .map(pack)
                        .collect::<Result<Vec<_>, BusinessError>>()
                        .map_err(Into::into)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}

use super::application::{
    CountryPackWriteStore, CountryPacksWrite, FinishRequest, InsertPack,
    create_country_pack, transition_country_pack,
};
use super::domain::{
    CountryPackActor, CreateCountryPackInput, PackReadRow, ReceiptRow, TransitionCountryPackInput,
};
use crate::adapters::native_command_sql::statement;
use crate::adapters::native_guard_sql::{PP_GUARD_COUNTRY_PACK_STATUS, guard_statement};
use crate::adapters::native_read_sql::{RD_PAYROLL_COUNTRY_PACK, read_statement};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use std::time::{SystemTime, UNIX_EPOCH};

/// `people_payroll_stmt_17` verbatim (owner command registry).
pub const SQL_CREATE_COUNTRY_PACK: &str = r#"INSERT INTO hr_country_packs(id,country_code,version,status,rules_json,export_formats_json,created_by,created_at,updated_at,adapter_id,source_digest,effective_from,effective_to) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)"#;
/// `people_payroll_stmt_4` verbatim (owner command registry).
pub const SQL_HR_RECEIPT: &str = r#"INSERT INTO hr_command_receipts(command_id,operation,request_hash,result_json,created_at) VALUES($1,$2,$3,$4,$5)"#;
/// `people_payroll_stmt_18` verbatim (owner command registry).
pub const SQL_UPDATE_COUNTRY_PACK: &str = r#"UPDATE hr_country_packs SET status=$1,approval_evidence=$2,validated_by=$3,record_version=record_version+1,updated_at=$4 WHERE id=$5"#;
/// `pp_guard_country_pack_status` condition verbatim (owner guard registry).
pub const SQL_COUNTRY_PACK_GUARD: &str = "EXISTS(SELECT 1 FROM hr_country_packs WHERE id=? AND status=? AND record_version=? AND source_digest=?)";
/// `people_payroll_rd_payroll_country_pack` verbatim (owner read registry).
pub const SQL_READ_COUNTRY_PACK: &str = "SELECT status,country_code,version,rules_json,created_by,record_version,source_digest,adapter_id FROM hr_country_packs WHERE id=?";
/// `people_payroll_rd_payroll_command_receipt` verbatim (owner read registry).
pub const SQL_LEGACY_RECEIPT: &str = "SELECT 1 FROM hr_command_receipts WHERE command_id=?";
/// `wf_native_payroll_owner_facts_14` verbatim (workflow owner registry).
pub const SQL_DECISION_EVIDENCE: &str = "INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)";

/// `?` → `$n` outside single-quoted literals (registry SQL shape).
pub fn renumber(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0usize;
    let mut chars = sql.chars().peekable();
    let mut in_literal = false;
    while let Some(ch) = chars.next() {
        match ch {
            '\'' => {
                out.push(ch);
                if in_literal && chars.peek() == Some(&'\'') {
                    out.push(chars.next().unwrap());
                } else {
                    in_literal = !in_literal;
                }
            }
            '?' if !in_literal => {
                index += 1;
                out.push('$');
                out.push_str(&index.to_string());
            }
            _ => out.push(ch),
        }
    }
    out
}

fn db_error() -> BusinessError {
    unavailable()
}

fn registry_sql(kind: &str) -> Result<&'static str, BusinessError> {
    statement(kind).map(|found| found.sql).ok_or_else(unavailable)
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

pub struct PgCountryPackWriteStore<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgCountryPackWriteStore<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    fn in_transaction(&self) -> Result<(), BusinessError> {
        if self.connection.is_in_transaction() {
            Ok(())
        } else {
            Err(db_error())
        }
    }
}

impl CountryPackWriteStore for PgCountryPackWriteStore<'_> {
    fn current_receipt<'a>(&'a mut self, key: &'a str) -> CountryPackFuture<'a, Option<ReceiptRow>> {
        Box::pin(async move {
            self.in_transaction()?;
            let row = sqlx::query(
                "SELECT record_id,request_hash,result_json FROM command_receipts WHERE command_id=$1",
            )
            .bind(key)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(|_| db_error())?;
            row.map(|row| {
                Ok(ReceiptRow {
                    record_id: row.try_get("record_id").map_err(|_| db_error())?,
                    request_hash: row.try_get("request_hash").map_err(|_| db_error())?,
                    result_json: row
                        .try_get::<Option<String>, _>("result_json")
                        .map_err(|_| db_error())?,
                })
            })
            .transpose()
        })
    }

    fn legacy_receipt<'a>(&'a mut self, key: &'a str) -> CountryPackFuture<'a, bool> {
        Box::pin(async move {
            self.in_transaction()?;
            let statement =
                read_statement(crate::adapters::native_read_sql::RD_PAYROLL_COMMAND_RECEIPT)
                    .ok_or_else(unavailable)?;
            debug_assert_eq!(statement.sql, SQL_LEGACY_RECEIPT);
            let sql = renumber(statement.sql);
            let found = sqlx::query(AssertSqlSafe(sql))
                .bind(key)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| db_error())?
                .is_some();
            Ok(found)
        })
    }

    fn finish<'a>(&'a mut self, request: &'a FinishRequest) -> CountryPackFuture<'a, ()> {
        Box::pin(async move {
            self.in_transaction()?;
            let changed = sqlx::query(
                "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
            )
            .bind(&request.key)
            .bind(&request.operation)
            .bind(&request.user_id)
            .bind(&request.request_hash)
            .bind(&request.record_id)
            .bind(request.result.to_string())
            .bind(request.now)
            .bind(&request.authority_json)
            .execute(&mut *self.connection)
            .await
            .map_err(|_| db_error())?
            .rows_affected();
            if changed != 1 {
                return Err(BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::Conflict,
                    "IDEMPOTENCY_CONFLICT",
                    "This command key was already used with different request data.",
                ));
            }
            sqlx::query(
                "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES($1,$2,$3,$4,$5,'hr_country_pack',$6,$7,$8,$9,$10)",
            )
            .bind(format!("country-pack-audit-{}", request.key))
            .bind(&request.key)
            .bind(&request.user_id)
            .bind(&request.assignment_id)
            .bind(&request.operation)
            .bind(&request.record_id)
            .bind(request.version)
            .bind(&request.operation)
            .bind(request.now)
            .bind(&request.authority_json)
            .execute(&mut *self.connection)
            .await
            .map_err(|_| db_error())?;
            let authority: Value =
                serde_json::from_str(&request.authority_json).unwrap_or(Value::Null);
            let payload = serde_json::json!({
                "authority": authority,
                "id": request.record_id,
                "state": request.result.get("status").and_then(Value::as_str).unwrap_or(""),
                "companyId": request.company_id,
                "version": request.version,
            })
            .to_string();
            sqlx::query(
                "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,'hr_country_pack',$4,$5,$6,$7)",
            )
            .bind(format!("country-pack-outbox-{}", request.key))
            .bind(&request.key)
            .bind(&request.operation)
            .bind(&request.record_id)
            .bind(request.version)
            .bind(payload)
            .bind(request.now)
            .execute(&mut *self.connection)
            .await
            .map_err(|_| db_error())?;
            Ok(())
        })
    }

    fn insert_pack<'a>(&'a mut self, pack: &'a InsertPack) -> CountryPackFuture<'a, ()> {
        Box::pin(async move {
            self.in_transaction()?;
            let sql = registry_sql("people_payroll_stmt_17")?;
            debug_assert_eq!(sql, SQL_CREATE_COUNTRY_PACK);
            sqlx::query(AssertSqlSafe(sql))
                .bind(&pack.id)
                .bind(&pack.country_code)
                .bind(&pack.version)
                .bind("testing")
                .bind(&pack.rules_json)
                .bind(&pack.export_formats_json)
                .bind(&pack.user_id)
                .bind(pack.now)
                .bind(pack.now)
                .bind(&pack.adapter_id)
                .bind(&pack.source_digest)
                .bind(&pack.effective_from)
                .bind(&pack.effective_to)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| db_error())?;
            Ok(())
        })
    }

    fn insert_hr_receipt<'a>(
        &'a mut self,
        key: &'a str,
        operation: &'a str,
        digest: &'a str,
        result_json: &'a str,
        now: i64,
    ) -> CountryPackFuture<'a, ()> {
        Box::pin(async move {
            self.in_transaction()?;
            let sql = registry_sql("people_payroll_stmt_4")?;
            debug_assert_eq!(sql, SQL_HR_RECEIPT);
            sqlx::query(AssertSqlSafe(sql))
                .bind(key)
                .bind(operation)
                .bind(digest)
                .bind(result_json)
                .bind(now)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| db_error())?;
            Ok(())
        })
    }

    fn read_pack<'a>(&'a mut self, pack_id: &'a str) -> CountryPackFuture<'a, Option<PackReadRow>> {
        Box::pin(async move {
            self.in_transaction()?;
            let statement = read_statement(RD_PAYROLL_COUNTRY_PACK).ok_or_else(unavailable)?;
            debug_assert_eq!(statement.sql, SQL_READ_COUNTRY_PACK);
            let sql = renumber(statement.sql);
            let row = sqlx::query(AssertSqlSafe(sql))
                .bind(pack_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| db_error())?;
            row.map(|row| {
                Ok(PackReadRow {
                    status: row.try_get("status").map_err(|_| db_error())?,
                    country_code: row.try_get("country_code").map_err(|_| db_error())?,
                    version: row.try_get("version").map_err(|_| db_error())?,
                    rules_json: row.try_get("rules_json").map_err(|_| db_error())?,
                    created_by: optional_text(&row, "created_by"),
                    record_version: integer(&row, "record_version")?,
                    source_digest: optional_text(&row, "source_digest"),
                    adapter_id: optional_text(&row, "adapter_id"),
                })
            })
            .transpose()
        })
    }

    fn guard_pack_status<'a>(
        &'a mut self,
        pack_id: &'a str,
        status: &'a str,
        record_version: i64,
        source_digest: Option<&'a str>,
        fail: BusinessError,
    ) -> CountryPackFuture<'a, ()> {
        Box::pin(async move {
            self.in_transaction()?;
            let statement =
                guard_statement(PP_GUARD_COUNTRY_PACK_STATUS).ok_or_else(unavailable)?;
            debug_assert_eq!(statement.condition, SQL_COUNTRY_PACK_GUARD);
            let sql = format!("SELECT {}", renumber(statement.condition));
            let held: bool = sqlx::query(AssertSqlSafe(sql))
                .bind(pack_id)
                .bind(status)
                .bind(record_version)
                .bind(source_digest)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| db_error())?
                .try_get(0)
                .map_err(|_| db_error())?;
            if held {
                Ok(())
            } else {
                Err(fail)
            }
        })
    }

    fn update_pack<'a>(
        &'a mut self,
        status: &'a str,
        proof: &'a str,
        user_id: &'a str,
        now: i64,
        pack_id: &'a str,
    ) -> CountryPackFuture<'a, ()> {
        Box::pin(async move {
            self.in_transaction()?;
            let sql = registry_sql("people_payroll_stmt_18")?;
            debug_assert_eq!(sql, SQL_UPDATE_COUNTRY_PACK);
            sqlx::query(AssertSqlSafe(sql))
                .bind(status)
                .bind(proof)
                .bind(user_id)
                .bind(now)
                .bind(pack_id)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| db_error())?;
            Ok(())
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_decision_evidence<'a>(
        &'a mut self,
        id: &'a str,
        command_id: &'a str,
        pack_id: &'a str,
        action: &'a str,
        user_id: &'a str,
        assignment_id: &'a str,
        reviewed_version: i64,
        input_digest: &'a str,
        now: i64,
    ) -> CountryPackFuture<'a, ()> {
        Box::pin(async move {
            self.in_transaction()?;
            sqlx::query(AssertSqlSafe(SQL_DECISION_EVIDENCE))
                .bind(id)
                .bind(command_id)
                .bind(pack_id)
                .bind(action)
                .bind(user_id)
                .bind(assignment_id)
                .bind(reviewed_version)
                .bind(input_digest)
                .bind(now)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| db_error())?;
            Ok(())
        })
    }
}

pub struct PgCountryPacksWrite {
    pool: DatabasePool,
}

impl PgCountryPacksWrite {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl CountryPacksWrite for PgCountryPacksWrite {
    fn create<'a>(
        &'a self,
        actor: &'a CountryPackActor,
        input: &'a CreateCountryPackInput,
        key: &'a str,
    ) -> CountryPackFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let pack_id = format!("pack-{}", uuid::Uuid::new_v4());
        let now = now_ms();
        let actor = actor.clone();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let key = key.clone();
                let pack_id = pack_id.clone();
                Box::pin(async move {
                    let mut store = PgCountryPackWriteStore::new(connection);
                    create_country_pack(&mut store, &actor, &input, &key, &pack_id, now)
                        .await
                        .map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }

    fn transition<'a>(
        &'a self,
        actor: &'a CountryPackActor,
        pack_id: &'a str,
        input: &'a TransitionCountryPackInput,
        key: &'a str,
    ) -> CountryPackFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let evidence_id = uuid::Uuid::new_v4().to_string();
        let now = now_ms();
        let actor = actor.clone();
        let pack_id = pack_id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let pack_id = pack_id.clone();
                let input = input.clone();
                let key = key.clone();
                let evidence_id = evidence_id.clone();
                Box::pin(async move {
                    let mut store = PgCountryPackWriteStore::new(connection);
                    transition_country_pack(
                        &mut store,
                        &actor,
                        &pack_id,
                        &input,
                        &key,
                        &evidence_id,
                        now,
                    )
                    .await
                    .map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::Digest;

    #[test]
    fn statement_keeps_the_retained_projection_and_order() {
        assert!(SQL_COUNTRY_PACKS.starts_with("SELECT id,country_code,version,status,"));
        assert!(SQL_COUNTRY_PACKS.contains("export_formats_json,validated_by,updated_at"));
        assert!(SQL_COUNTRY_PACKS.contains("FROM hr_country_packs"));
        assert!(SQL_COUNTRY_PACKS.ends_with("ORDER BY country_code,version DESC"));
        assert!(!SQL_COUNTRY_PACKS.contains('?'));
        assert!(!SQL_COUNTRY_PACKS.contains("WHERE"));
    }

    #[test]
    fn sql_oracle_matches_the_owner_constant() {
        let hex = sha2::Sha256::digest(SQL_COUNTRY_PACKS.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        assert_eq!(hex, SQL_ORACLE_SHA256);
    }

    #[test]
    fn write_statements_match_owner_registries_verbatim() {
        assert_eq!(
            statement("people_payroll_stmt_17").unwrap().sql,
            SQL_CREATE_COUNTRY_PACK
        );
        assert_eq!(statement("people_payroll_stmt_17").unwrap().bind_count, 13);
        assert_eq!(
            statement("people_payroll_stmt_4").unwrap().sql,
            SQL_HR_RECEIPT
        );
        assert_eq!(
            statement("people_payroll_stmt_18").unwrap().sql,
            SQL_UPDATE_COUNTRY_PACK
        );
        assert_eq!(
            guard_statement(PP_GUARD_COUNTRY_PACK_STATUS).unwrap().condition,
            SQL_COUNTRY_PACK_GUARD
        );
        assert_eq!(
            read_statement(RD_PAYROLL_COUNTRY_PACK).unwrap().sql,
            SQL_READ_COUNTRY_PACK
        );
        assert_eq!(
            read_statement(crate::adapters::native_read_sql::RD_PAYROLL_COMMAND_RECEIPT)
                .unwrap()
                .sql,
            SQL_LEGACY_RECEIPT
        );
        assert_eq!(
            renumber(SQL_COUNTRY_PACK_GUARD),
            "EXISTS(SELECT 1 FROM hr_country_packs WHERE id=$1 AND status=$2 AND record_version=$3 AND source_digest=$4)"
        );
        assert_eq!(
            renumber(SQL_READ_COUNTRY_PACK),
            "SELECT status,country_code,version,rules_json,created_by,record_version,source_digest,adapter_id FROM hr_country_packs WHERE id=$1"
        );
    }
}
