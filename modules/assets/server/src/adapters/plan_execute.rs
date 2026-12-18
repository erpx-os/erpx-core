use crate::adapters::native_read::{BoundPlan, ReadScope, bind};
use crate::adapters::native_read_http::{
    AssetsPlanExecuteFuture, AssetsPlanExecutePort, AssetsPlanExecuteRequest,
};
use crate::public::native_read::{
    BindField, invalid, is_owner_guard, is_owner_lock, is_owner_read, plan as registry_plan,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection, PgRow};
use sqlx::{Arguments, Column, Connection, Row, TypeInfo};

pub const MAX_ROWS: usize = 5000;
pub const MAX_TEXT: usize = 16 * 1024;

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ASSETS_READ_PLAN_UNAVAILABLE",
        "The Assets read service is unavailable.",
    )
}

pub fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ASSETS_READ_PLAN_TRANSACTION_REQUIRED",
        "The Assets plan lock requires the caller's transaction.",
    )
}

fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub fn integer_field(field: BindField) -> bool {
    matches!(
        field,
        BindField::FromMs
            | BindField::ToMs
            | BindField::AssignmentVersion
            | BindField::RoleRevision
            | BindField::IdentityVersion
            | BindField::EmergencyUntil
            | BindField::Revision
            | BindField::HrAppointmentVersion
    )
}

fn convert(sql: &str) -> (String, usize) {
    let mut out = String::with_capacity(sql.len() + 16);
    let mut bind = 0usize;
    let mut chars = sql.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '\'' | '"' => {
                out.push(character);
                while let Some(next) = chars.next() {
                    out.push(next);
                    if next == character {
                        if chars.peek() == Some(&character) {
                            out.push(chars.next().unwrap());
                            continue;
                        }
                        break;
                    }
                }
            }
            '?' => {
                bind += 1;
                out.push('$');
                out.push_str(&bind.to_string());
            }
            _ => out.push(character),
        }
    }
    (out, bind)
}

pub fn pg_sql(sql: &str) -> String {
    convert(sql).0
}

pub fn bind_values(
    fields: &[BindField],
    binds: &[Option<String>],
) -> Result<PgArguments, BusinessError> {
    if fields.len() != binds.len() {
        return Err(invalid());
    }
    let mut arguments = PgArguments::default();
    for (field, value) in fields.iter().zip(binds.iter()) {
        if integer_field(*field) {
            let parsed: Option<i64> = match value.as_deref() {
                None => None,
                Some(raw) => Some(raw.parse::<i64>().map_err(|_| invalid())?),
            };
            arguments.add(parsed).map_err(|_| invalid())?;
        } else {
            if value.as_deref().is_some_and(|text| text.chars().count() > MAX_TEXT) {
                return Err(invalid());
            }
            arguments
                .add(value.clone())
                .map_err(|_| invalid())?;
        }
    }
    Ok(arguments)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedPlan {
    pub kind: String,
    pub sql: String,
    pub fields: Vec<BindField>,
    pub binds: Vec<Option<String>>,
    pub guard: bool,
    pub lock: bool,
}

pub fn resolve_plan(kind: &str, scope: &ReadScope<'_>) -> Result<ResolvedPlan, BusinessError> {
    let (guard, lock) = if is_owner_read(kind) {
        (false, false)
    } else if is_owner_guard(kind) {
        (true, false)
    } else if is_owner_lock(kind) {
        (false, true)
    } else {
        return Err(invalid());
    };
    let bound: BoundPlan = bind(kind, scope)?;
    let entry = registry_plan(kind).ok_or_else(invalid)?;
    if entry.sql != bound.sql || entry.binds.len() != bound.binds.len() {
        return Err(invalid());
    }
    if convert(bound.sql).1 != bound.binds.len() {
        return Err(invalid());
    }
    Ok(ResolvedPlan {
        kind: bound.kind.to_owned(),
        sql: bound.sql.to_owned(),
        fields: entry.binds.to_vec(),
        binds: bound.binds,
        guard,
        lock,
    })
}

pub fn is_lock_sql(sql: &str) -> bool {
    sql.contains("FOR UPDATE")
        || sql.contains("FOR SHARE")
        || sql.contains("LOCK TABLE")
        || sql.contains("pg_advisory_xact_lock")
}

pub fn returns_rows(sql: &str) -> bool {
    let head = sql.trim_start().to_ascii_uppercase();
    (head.starts_with("SELECT") || head.starts_with("WITH"))
        && !sql.contains("pg_advisory_xact_lock")
}

pub fn row_to_json(row: &PgRow) -> Result<Value, BusinessError> {
    let mut object = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name();
        let value = cell(row, column)?;
        object.insert(name.to_owned(), value);
    }
    Ok(Value::Object(object))
}

fn cell(row: &PgRow, column: &sqlx::postgres::PgColumn) -> Result<Value, BusinessError> {
    let name = column.name();
    match column.type_info().name() {
        "BOOL" => Ok(row
            .try_get::<Option<bool>, _>(name)
            .map_err(|_| unavailable())?
            .map(Value::from)
            .unwrap_or(Value::Null)),
        "INT2" => Ok(row
            .try_get::<Option<i16>, _>(name)
            .map_err(|_| unavailable())?
            .map(|value| Value::from(i64::from(value)))
            .unwrap_or(Value::Null)),
        "INT4" => Ok(row
            .try_get::<Option<i32>, _>(name)
            .map_err(|_| unavailable())?
            .map(|value| Value::from(i64::from(value)))
            .unwrap_or(Value::Null)),
        "INT8" => Ok(row
            .try_get::<Option<i64>, _>(name)
            .map_err(|_| unavailable())?
            .map(Value::from)
            .unwrap_or(Value::Null)),
        "FLOAT4" | "FLOAT8" => {
            let raw = row
                .try_get::<Option<f64>, _>(name)
                .map_err(|_| unavailable())?;
            match raw {
                None => Ok(Value::Null),
                Some(value) => serde_json::Number::from_f64(value)
                    .map(Value::Number)
                    .ok_or_else(unavailable),
            }
        }
        "JSON" | "JSONB" => Ok(row
            .try_get::<Option<Value>, _>(name)
            .map_err(|_| unavailable())?
            .unwrap_or(Value::Null)),
        _ => {
            if let Ok(Some(text)) = row.try_get::<Option<String>, _>(name) {
                return Ok(Value::String(text));
            }
            if let Ok(None::<String>) = row.try_get::<Option<String>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(Some(int)) = row.try_get::<Option<i64>, _>(name) {
                return Ok(Value::from(int));
            }
            if let Ok(None::<i64>) = row.try_get::<Option<i64>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(Some(float)) = row.try_get::<Option<f64>, _>(name) {
                return Ok(Value::from(float));
            }
            if let Ok(None::<f64>) = row.try_get::<Option<f64>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(value) = row.try_get::<Option<Value>, _>(name) {
                return Ok(value.unwrap_or(Value::Null));
            }
            Err(unavailable())
        }
    }
}

pub async fn execute_plan_statement(
    connection: &mut PgConnection,
    sql: &str,
    fields: &[BindField],
    binds: &[Option<String>],
    guard: bool,
) -> Result<Value, BusinessError> {
    if is_lock_sql(sql) && !connection.is_in_transaction() {
        return Err(transaction_required());
    }
    let arguments = bind_values(fields, binds)?;
    let (converted, count) = convert(sql);
    if count != binds.len() {
        return Err(invalid());
    }
    let effective = if guard {
        format!("SELECT ({converted}) AS allowed")
    } else {
        converted
    };
    if guard || returns_rows(sql) {
        let rows = sqlx::query_with(sqlx::AssertSqlSafe(effective), arguments)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        if rows.len() > MAX_ROWS {
            return Err(unavailable());
        }
        let rows = rows
            .iter()
            .map(row_to_json)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(serde_json::json!({"rows": rows}))
    } else {
        let result = sqlx::query_with(sqlx::AssertSqlSafe(effective), arguments)
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(serde_json::json!({"affected": result.rows_affected()}))
    }
}

pub async fn execute_plan(
    connection: &mut PgConnection,
    kind: &str,
    scope: &ReadScope<'_>,
) -> Result<Value, BusinessError> {
    let resolved = resolve_plan(kind, scope)?;
    execute_plan_statement(
        connection,
        &resolved.sql,
        &resolved.fields,
        &resolved.binds,
        resolved.guard,
    )
    .await
}

pub struct PgAssetsPlanExecutor {
    pool: DatabasePool,
}

impl PgAssetsPlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub fn resolves(kind: &str) -> bool {
        is_owner_read(kind) || is_owner_guard(kind) || is_owner_lock(kind)
    }
}

impl AssetsPlanExecutePort for PgAssetsPlanExecutor {
    fn execute_plan<'a>(
        &'a self,
        request: AssetsPlanExecuteRequest<'a>,
    ) -> AssetsPlanExecuteFuture<'a> {
        Box::pin(async move {
            let scope = request.scope.as_scope(request.actor);
            let resolved = resolve_plan(request.kind, &scope)?;
            let unit = PgUnitOfWork::new(self.pool.clone());
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let resolved = resolved.clone();
                Box::pin(async move {
                    execute_plan_statement(
                        connection,
                        &resolved.sql,
                        &resolved.fields,
                        &resolved.binds,
                        resolved.guard,
                    )
                    .await
                    .map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(persistence)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::native_read as kinds;

    fn full_scope<'a>() -> ReadScope<'a> {
        ReadScope {
            asset_id: Some("asset-1"),
            company_id: Some("company-1"),
            is_base: Some(true),
            target_id: Some("target-1"),
            assignment_id: Some("assignment-1"),
            user_id: Some("user-1"),
            role: Some("owner"),
            branch_id: None,
            department_id: Some("department-1"),
            finance_asset_id: Some("finance-1"),
            witness: Some("witness-1"),
            from_ms: Some(1_704_067_200_000),
            to_ms: Some(1_735_689_600_000),
            assignment_version: Some(7),
            role_revision: Some(3),
            session_id: Some("session-1"),
            identity_version: Some(2),
            emergency_until: Some(9_999_999_999_999),
            revision: Some(5),
            hr_appointment_version: Some(11),
        }
    }

    #[test]
    fn pg_sql_numbers_placeholders_outside_literals() {
        assert_eq!(
            pg_sql("SELECT '?' , ?::text, \"a?b\", (?,?)"),
            "SELECT '?' , $1::text, \"a?b\", ($2,$3)"
        );
        assert_eq!(pg_sql("SELECT 'it''s ?', ?"), "SELECT 'it''s ?', $1");
        assert_eq!(pg_sql("LOCK TABLE t"), "LOCK TABLE t");
        assert_eq!(convert("SELECT ? , ?").1, 2);
    }

    #[test]
    fn bind_values_counts_text_in_scalars_and_parses_integer_channels() {
        let fields = [BindField::CompanyId, BindField::FromMs, BindField::BranchId];
        assert!(bind_values(
            &fields,
            &[
                Some("\u{1f600}".repeat(MAX_TEXT)),
                Some("1704067200000".to_owned()),
                None,
            ]
        )
        .is_ok());
        assert!(bind_values(
            &fields,
            &[Some("\u{00e9}".repeat(MAX_TEXT + 1)), None, None]
        )
        .is_err());
        assert!(bind_values(&fields, &[Some("not-a-number".to_owned()), None, None]).is_ok());
        assert!(bind_values(
            &[BindField::FromMs],
            &[Some("not-a-number".to_owned())]
        )
        .is_err());
        assert!(bind_values(&fields, &[Some("company-1".to_owned())]).is_err());
    }

    #[test]
    fn integer_channels_match_the_composition_mapping() {
        let all = [
            BindField::AssetId,
            BindField::CompanyId,
            BindField::IsBase,
            BindField::TargetId,
            BindField::AssignmentId,
            BindField::UserId,
            BindField::Role,
            BindField::BranchId,
            BindField::DepartmentId,
            BindField::FinanceAssetId,
            BindField::Witness,
            BindField::FromMs,
            BindField::ToMs,
            BindField::AssignmentVersion,
            BindField::RoleRevision,
            BindField::SessionId,
            BindField::IdentityVersion,
            BindField::EmergencyUntil,
            BindField::Revision,
            BindField::HrAppointmentVersion,
        ];
        let flags: Vec<bool> = all.iter().map(|field| integer_field(*field)).collect();
        assert_eq!(
            flags,
            vec![
                false, false, false, false, false, false, false, false, false, false, false,
                true, true, true, true, false, true, true, true, true,
            ]
        );
    }

    #[test]
    fn resolve_covers_reads_guards_and_locks_with_exact_sql() {
        let read = resolve_plan(kinds::RD_RECORD_ASSET_SOURCE, &full_scope()).unwrap();
        assert_eq!(read.sql, kinds::plan(kinds::RD_RECORD_ASSET_SOURCE).unwrap().sql);
        assert!(!read.guard && !read.lock);
        assert_eq!(read.binds.len(), 9);
        let guard = resolve_plan(kinds::GD_FILE_AUTHORITY, &full_scope()).unwrap();
        assert!(guard.guard && !guard.lock);
        assert!(guard.sql.starts_with("(SELECT EXISTS("));
        let witness = resolve_plan(kinds::GD_OWNER_SOURCE, &full_scope()).unwrap();
        assert!(witness.guard && witness.sql.ends_with(")=?"));
        let lock = resolve_plan(kinds::LK_FINANCE_ASSET, &full_scope()).unwrap();
        assert!(lock.lock && !lock.guard);
        assert_eq!(lock.sql, "LOCK TABLE finance_assets IN SHARE MODE");
        assert!(lock.binds.is_empty());
        let share = resolve_plan(kinds::LK_ASSIGNMENT, &full_scope()).unwrap();
        assert!(share.lock && share.sql.contains("FOR SHARE"));
        assert_eq!(
            share.binds,
            vec![Some("assignment-1".to_owned()), Some("company-1".to_owned())]
        );
    }

    #[test]
    fn resolve_rejects_predicates_forged_kinds_and_missing_scope() {
        for kind in kinds::predicate_kinds() {
            assert_eq!(
                resolve_plan(kind, &full_scope()).unwrap_err().code,
                "ASSETS_READ_PLAN_INVALID",
                "{kind}"
            );
            assert!(!PgAssetsPlanExecutor::resolves(kind), "{kind}");
        }
        for kind in ["bogus.read", "", "SELECT * FROM operational_assets"] {
            assert_eq!(
                resolve_plan(kind, &full_scope()).unwrap_err().code,
                "ASSETS_READ_PLAN_INVALID",
                "{kind}"
            );
        }
        assert_eq!(
            resolve_plan(kinds::RD_FS_ASSET_ATTACHMENT_IMAGE, &ReadScope::default())
                .unwrap_err()
                .code,
            "ASSETS_READ_SCOPE_REQUIRED"
        );
    }

    #[test]
    fn every_read_guard_and_lock_kind_resolves_with_exact_arity() {
        for kind in kinds::kinds()
            .chain(kinds::guard_kinds())
            .chain(kinds::lock_kinds())
        {
            let resolved = resolve_plan(kind, &full_scope())
                .unwrap_or_else(|e| panic!("{kind}: {e:?}"));
            assert_eq!(resolved.sql, kinds::plan(kind).unwrap().sql, "{kind}");
            assert_eq!(resolved.fields.len(), resolved.binds.len(), "{kind}");
            assert_eq!(convert(&resolved.sql).1, resolved.binds.len(), "{kind}");
            assert!(PgAssetsPlanExecutor::resolves(kind), "{kind}");
        }
    }

    #[test]
    fn company_scoped_kinds_require_company_and_bind_it() {
        for kind in [
            kinds::RD_FS_ASSET_SOURCE_ROWS,
            kinds::RD_PKG_ASSET_SOURCES,
            kinds::RD_PKG_LINKS,
            kinds::RD_METRIC_SOURCE_OPEN_ASSETS,
            kinds::RD_METRIC_SOURCE_OPEN_WORK,
        ] {
            assert_eq!(
                resolve_plan(kind, &ReadScope::default()).unwrap_err().code,
                "ASSETS_READ_SCOPE_REQUIRED",
                "{kind}"
            );
            let resolved = resolve_plan(kind, &full_scope()).unwrap();
            assert_eq!(resolved.binds, vec![Some("company-1".to_owned())], "{kind}");
        }
        for kind in [
            kinds::RD_ASSET_EXISTS,
            kinds::RD_WORK_EXISTS,
            kinds::RD_PLAN_EXISTS,
        ] {
            let resolved = resolve_plan(kind, &full_scope()).unwrap();
            assert_eq!(
                resolved.binds,
                vec![Some("target-1".to_owned()), Some("company-1".to_owned())],
                "{kind}"
            );
            assert!(resolved.sql.contains("company_id=?"), "{kind}");
        }
    }

    #[test]
    fn lock_and_row_classification_separates_effects_from_reads() {
        let share = kinds::plan(kinds::LK_ASSIGNMENT).unwrap();
        assert!(is_lock_sql(share.sql));
        assert!(returns_rows(share.sql));
        let table_lock = kinds::plan(kinds::LK_FINANCE_ASSET).unwrap();
        assert!(is_lock_sql(table_lock.sql));
        assert!(!returns_rows(table_lock.sql));
        let read = kinds::plan(kinds::RD_RECORD_ASSET_SOURCE).unwrap();
        assert!(!is_lock_sql(read.sql));
        assert!(returns_rows(read.sql));
        let guard = kinds::plan(kinds::GD_FILE_AUTHORITY).unwrap();
        assert!(!returns_rows(guard.sql));
    }
}
