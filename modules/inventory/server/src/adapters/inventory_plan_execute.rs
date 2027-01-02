use crate::adapters::native_command_http::{
    InventoryPlanExecuteFuture, InventoryPlanExecutePort, InventoryPlanExecuteRequest,
};
use crate::domain::native_command::ActorScope;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection, PgRow};
use sqlx::{Arguments, Column, Connection, Row, TypeInfo};

pub const MAX_ROWS: usize = 5000;
pub const MAX_TEXT: usize = 16 * 1024;

pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "INVENTORY_PLAN_EXECUTE_INVALID",
        "Use one executable planned Inventory statement.",
    )
}
pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_PLAN_EXECUTE_UNAVAILABLE",
        "The Inventory plan execution is unavailable.",
    )
}
pub fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_PLAN_EXECUTE_TRANSACTION_REQUIRED",
        "The Inventory plan lock requires the caller's transaction.",
    )
}
fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}
fn convert(sql: &str) -> (String, usize) {
    let mut out = String::with_capacity(sql.len() + 16);
    let mut bind = 0usize;
    let mut max_dollar = 0usize;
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
            '$' => {
                out.push(character);
                let mut digits = String::new();
                while let Some(next) = chars.peek() {
                    if next.is_ascii_digit() {
                        digits.push(chars.next().unwrap());
                    } else {
                        break;
                    }
                }
                if let Ok(number) = digits.parse::<usize>() {
                    max_dollar = max_dollar.max(number);
                }
                out.push_str(&digits);
            }
            _ => out.push(character),
        }
    }
    (out, if bind > 0 { bind } else { max_dollar })
}
pub fn pg_sql(sql: &str) -> String {
    convert(sql).0
}
pub fn placeholder_count(sql: &str) -> usize {
    convert(sql).1
}
pub fn bind_values(values: &[Value]) -> Result<PgArguments, BusinessError> {
    let mut arguments = PgArguments::default();
    for value in values {
        match value {
            Value::Null => arguments.add(Option::<String>::None).map_err(|_| invalid())?,
            Value::Bool(flag) => arguments.add(*flag).map_err(|_| invalid())?,
            Value::Number(number) => {
                if let Some(int) = number.as_i64() {
                    arguments.add(int).map_err(|_| invalid())?;
                } else {
                    return Err(invalid());
                }
            }
            Value::String(text) => {
                if text.chars().count() > MAX_TEXT {
                    return Err(invalid());
                }
                arguments.add(text.clone()).map_err(|_| invalid())?;
            }
            Value::Array(items) => {
                if !items.is_empty()
                    && items.iter().all(|item| matches!(item, Value::String(_)))
                {
                    let mut texts = Vec::with_capacity(items.len());
                    for item in items {
                        let text = item.as_str().unwrap_or_default();
                        if text.chars().count() > MAX_TEXT {
                            return Err(invalid());
                        }
                        texts.push(text.to_owned());
                    }
                    arguments.add(texts).map_err(|_| invalid())?;
                } else if let Some(ints) =
                    items.iter().map(Value::as_i64).collect::<Option<Vec<_>>>()
                {
                    if ints.is_empty() {
                        return Err(invalid());
                    }
                    arguments.add(ints).map_err(|_| invalid())?;
                } else {
                    return Err(invalid());
                }
            }
            Value::Object(_) => return Err(invalid()),
        }
    }
    Ok(arguments)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedPlan {
    pub kind: String,
    pub sql: String,
    pub binds: Vec<Value>,
    pub guard: bool,
    pub lock: bool,
    pub write: bool,
}
pub fn is_lock_sql(sql: &str) -> bool {
    sql.contains("FOR UPDATE")
        || sql.contains("FOR SHARE")
        || sql.contains("LOCK TABLE")
        || sql.contains("pg_advisory_xact_lock")
}
pub fn returns_rows(sql: &str) -> bool {
    let head = sql.trim_start().to_ascii_uppercase();
    (head.starts_with("SELECT") || head.starts_with("WITH")) && !sql.contains("pg_advisory_xact_lock")
}
pub fn executes_read(kind: &str) -> bool {
    crate::adapters::native_command_sql::read_statement(kind).is_some()
}
pub fn executes_guard(kind: &str) -> bool {
    crate::adapters::native_command_sql::guard_statement(kind).is_some()
}
pub fn executes_write(kind: &str) -> bool {
    crate::adapters::native_command_sql::write_statement(kind).is_some()
}
pub fn executes_plan(kind: &str) -> bool {
    executes_read(kind) || executes_guard(kind) || executes_write(kind)
}
pub fn executes_lock(kind: &str) -> bool {
    crate::adapters::native_command_sql::lock_statement(kind).is_some()
}
pub fn resolves(kind: &str) -> bool {
    executes_plan(kind) || executes_lock(kind)
}
fn resolved(
    kind: &str,
    sql: &str,
    binds: Vec<Value>,
    guard: bool,
    lock: bool,
    write: bool,
) -> Result<ResolvedPlan, BusinessError> {
    if placeholder_count(sql) != binds.len() {
        return Err(invalid());
    }
    Ok(ResolvedPlan {
        kind: kind.to_owned(),
        sql: sql.to_owned(),
        binds,
        guard,
        lock,
        write,
    })
}
pub fn resolve_plan(kind: &str, values: &[Value]) -> Result<ResolvedPlan, BusinessError> {
    if let Some(lock) = crate::adapters::native_command_sql::lock_statement(kind) {
        if values.len() != lock.bind_count {
            return Err(invalid());
        }
        return resolved(kind, lock.sql, values.to_vec(), false, true, false);
    }
    if let Some(guard) = crate::adapters::native_command_sql::guard_statement(kind) {
        if values.len() != guard.bind_count {
            return Err(invalid());
        }
        return resolved(kind, guard.condition, values.to_vec(), true, false, false);
    }
    if let Some(write) = crate::adapters::native_command_sql::write_statement(kind) {
        if values.len() != write.bind_count {
            return Err(invalid());
        }
        return resolved(kind, write.sql, values.to_vec(), false, false, true);
    }
    let statement = crate::adapters::native_command_sql::read_statement(kind).ok_or_else(invalid)?;
    if values.len() != statement.bind_count {
        return Err(invalid());
    }
    resolved(kind, statement.sql, values.to_vec(), false, false, false)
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
            .map(|value| Value::from(i64::from(value)))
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

pub const PARENT_KIND: &str =
    crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSFERS_TRANSIT_PARENT;
pub fn parent_actor(
    kind: &str,
    values: &[Value],
    company_id: &str,
    actor: &Option<ActorScope>,
) -> Result<(), BusinessError> {
    if kind != PARENT_KIND {
        return Ok(());
    }
    let actor = actor
        .as_ref()
        .ok_or_else(crate::domain::native_command::forbidden)?;
    actor.validate()?;
    if !actor.has(crate::application::native_command::READ_PERMISSION)
        || !actor.has(crate::application::native_command::PREPARE_PERMISSION)
    {
        return Err(crate::domain::native_command::forbidden());
    }
    if actor.company != company_id {
        return Err(crate::domain::native_command::forbidden());
    }
    for index in [0, 3] {
        match values.get(index).and_then(Value::as_str) {
            Some(value) if !value.is_empty() => {}
            _ => return Err(invalid()),
        }
    }
    if values.get(1).and_then(Value::as_str) != Some(actor.company.as_str()) {
        return Err(crate::domain::native_command::forbidden());
    }
    for index in [2, 4] {
        if values.get(index).and_then(Value::as_i64).is_none() {
            return Err(invalid());
        }
    }
    for index in [5, 6] {
        match (actor.branch.as_deref(), values.get(index)) {
            (Some(branch), Some(value)) if value.as_str() == Some(branch) => {}
            (None, Some(value)) if value.is_null() => {}
            (_, Some(value)) if value.is_null() || value.is_string() => {
                return Err(crate::domain::native_command::forbidden());
            }
            _ => return Err(invalid()),
        }
    }
    if values.get(7).and_then(Value::as_str) != Some(actor.assignment.as_str()) {
        return Err(crate::domain::native_command::forbidden());
    }
    if values.get(8).and_then(Value::as_str) != Some(actor.user.as_str()) {
        return Err(crate::domain::native_command::forbidden());
    }
    let version = values
        .get(9)
        .and_then(Value::as_i64)
        .ok_or_else(invalid)?;
    if version != actor.assignment_version {
        return Err(crate::domain::native_command::forbidden());
    }
    Ok(())
}
pub const TRANSIT_KIND: &str =
    crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSIT;
pub fn transit_actor(
    kind: &str,
    values: &[Value],
    company_id: &str,
    actor: &Option<ActorScope>,
) -> Result<(), BusinessError> {
    if kind != TRANSIT_KIND {
        return Ok(());
    }
    let actor = actor
        .as_ref()
        .ok_or_else(crate::domain::native_command::forbidden)?;
    actor.validate()?;
    if !actor.has(crate::application::native_command::READ_PERMISSION)
        || !actor.has(crate::application::native_command::PREPARE_PERMISSION)
    {
        return Err(crate::domain::native_command::forbidden());
    }
    if actor.company != company_id {
        return Err(crate::domain::native_command::forbidden());
    }
    match values.get(0).and_then(Value::as_str) {
        Some(value) if !value.is_empty() => {}
        _ => return Err(invalid()),
    }
    if values.get(1).and_then(Value::as_str) != Some(actor.company.as_str()) {
        return Err(crate::domain::native_command::forbidden());
    }
    if values.get(2).and_then(Value::as_i64).is_none() {
        return Err(invalid());
    }
    if values.get(3).and_then(Value::as_str) != Some(actor.assignment.as_str()) {
        return Err(crate::domain::native_command::forbidden());
    }
    if values.get(4).and_then(Value::as_str) != Some(actor.user.as_str()) {
        return Err(crate::domain::native_command::forbidden());
    }
    match values.get(5).and_then(Value::as_str) {
        Some(value) if !value.is_empty() => {}
        _ => return Err(invalid()),
    }
    let version = values
        .get(6)
        .and_then(Value::as_i64)
        .ok_or_else(invalid)?;
    if version != actor.assignment_version {
        return Err(crate::domain::native_command::forbidden());
    }
    Ok(())
}
pub async fn execute_plan_statement(
    connection: &mut PgConnection,
    sql: &str,
    values: &[Value],
    guard: bool,
) -> Result<Value, BusinessError> {
    if is_lock_sql(sql) && !connection.is_in_transaction() {
        return Err(transaction_required());
    }
    if placeholder_count(sql) != values.len() {
        return Err(invalid());
    }
    let arguments = bind_values(values)?;
    let converted = pg_sql(sql);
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
        let rows = rows.iter().map(row_to_json).collect::<Result<Vec<_>, _>>()?;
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
    values: &[Value],
) -> Result<Value, BusinessError> {
    if kind == PARENT_KIND || kind == TRANSIT_KIND {
        return Err(crate::domain::native_command::forbidden());
    }
    let resolved = resolve_plan(kind, values)?;
    execute_plan_statement(connection, &resolved.sql, &resolved.binds, resolved.guard).await
}
pub struct PgInventoryPlanExecutor {
    pool: DatabasePool,
}
impl PgInventoryPlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
    pub fn resolves(kind: &str) -> bool {
        resolves(kind)
    }
}
impl InventoryPlanExecutePort for PgInventoryPlanExecutor {
    fn execute_plan<'a>(
        &'a self,
        request: InventoryPlanExecuteRequest<'a>,
    ) -> InventoryPlanExecuteFuture<'a> {
        Box::pin(async move {
            let resolved = resolve_plan(request.kind, request.values)?;
            parent_actor(request.kind, request.values, request.company_id, &request.actor)?;
            transit_actor(request.kind, request.values, request.company_id, &request.actor)?;
            let unit = PgUnitOfWork::new(self.pool.clone());
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let resolved = resolved.clone();
                Box::pin(async move {
                    execute_plan_statement(connection, &resolved.sql, &resolved.binds, resolved.guard)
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
    use serde_json::json;

    fn dummies(count: usize) -> Vec<Value> {
        (0..count).map(|index| json!(index)).collect()
    }

    #[test]
    fn pg_sql_numbers_placeholders_outside_literals() {
        assert_eq!(
            pg_sql("SELECT '?' , ?::text, \"a?b\", (?,?)"),
            "SELECT '?' , $1::text, \"a?b\", ($2,$3)"
        );
        assert_eq!(pg_sql("SELECT 'it''s ?', ?"), "SELECT 'it''s ?', $1");
        assert_eq!(pg_sql("LOCK TABLE t"), "LOCK TABLE t");
        assert_eq!(pg_sql("UPDATE t SET a=$1 WHERE id=$2"), "UPDATE t SET a=$1 WHERE id=$2");
        assert_eq!(placeholder_count("SELECT ? , ?"), 2);
        assert_eq!(placeholder_count("UPDATE t SET a=$1 WHERE id=$2"), 2);
        assert_eq!(placeholder_count("SELECT 1"), 0);
    }

    #[test]
    fn bind_values_counts_text_in_unicode_scalars() {
        assert!(bind_values(&[json!("\u{1f600}".repeat(MAX_TEXT))]).is_ok());
        assert!(bind_values(&[json!("\u{00e9}".repeat(MAX_TEXT))]).is_ok());
        assert!(bind_values(&[json!("\u{00e9}".repeat(MAX_TEXT + 1))]).is_err());
        assert!(bind_values(&[json!(vec!["\u{1f600}".repeat(MAX_TEXT)])]).is_ok());
        assert!(bind_values(&[json!(vec!["\u{00e9}".repeat(MAX_TEXT + 1)])]).is_err());
        assert!(bind_values(&[json!(vec![1, 2]), json!(true), Value::Null]).is_ok());
        assert!(bind_values(&[json!({"k": "\u{00e9}".repeat(MAX_TEXT)})]).is_err());
        assert!(bind_values(&[json!(1.5)]).is_err());
        assert!(bind_values(&[json!({"k": 1})]).is_err());
        assert!(bind_values(&[json!([])]).is_err());
        assert!(bind_values(&[json!([1, "a"])]).is_err());
        assert!(bind_values(&[json!([1.5, 2])]).is_err());
    }

    #[test]
    fn resolve_covers_reads_guards_writes_and_locks() {
        let read = resolve_plan(crate::adapters::native_command_sql::RD_COUNT_STATUS, &dummies(2)).unwrap();
        assert_eq!(read.sql, "SELECT status FROM inventory_counts WHERE id=? AND company_id=?");
        assert!(!read.guard && !read.lock && !read.write);
        let ready = resolve_plan(crate::adapters::native_command_sql::RD_SCHEMA_READY_POS, &[]).unwrap();
        assert_eq!(ready.binds.len(), 0);
        let guard = resolve_plan(crate::adapters::native_command_sql::GUARD_NO_LOT_BALANCE, &dummies(2)).unwrap();
        assert!(guard.guard && !guard.lock && !guard.write);
        let write = resolve_plan(crate::adapters::native_command_sql::WR_ATTACHMENT_VERSION_COUNTS, &dummies(3)).unwrap();
        assert!(write.write && !write.guard && !write.lock);
        assert_eq!(write.sql, "UPDATE inventory_counts SET version=version+1,updated_at=? WHERE id=? AND version=?");
        let stock = resolve_plan("inventory_stmt_9", &dummies(4)).unwrap();
        assert!(stock.write);
        assert!(stock.sql.starts_with("UPDATE commerce_stock"));
        assert_eq!(placeholder_count(&stock.sql), 4);
        let table_lock = resolve_plan(crate::adapters::native_command_sql::LOCK_COMPANY_PACKAGE_GRANTS, &[]).unwrap();
        assert!(table_lock.lock && table_lock.sql.starts_with("LOCK TABLE "));
        let row_lock = resolve_plan(crate::adapters::native_command_sql::LOCK_COUNT_ATTACHMENT_COUNT, &dummies(2)).unwrap();
        assert!(row_lock.lock && row_lock.sql.contains("FOR SHARE"));
    }

    #[test]
    fn resolve_rejects_forged_kinds_and_wrong_arity() {
        for kind in ["", "bogus", "SELECT * FROM inventory_counts", "inventory_rd_not_registered", "inventory_stmt_16"] {
            assert_eq!(resolve_plan(kind, &dummies(2)).unwrap_err().code, "INVENTORY_PLAN_EXECUTE_INVALID", "{kind}");
            assert!(!resolves(kind), "{kind}");
        }
        assert!(resolve_plan(crate::adapters::native_command_sql::RD_COUNT_STATUS, &dummies(1)).is_err());
        assert!(resolve_plan(crate::adapters::native_command_sql::RD_COUNT_STATUS, &dummies(3)).is_err());
        assert!(resolve_plan(crate::adapters::native_command_sql::GUARD_NO_LOT_BALANCE, &dummies(1)).is_err());
        assert!(resolve_plan(crate::adapters::native_command_sql::LOCK_COMPANY_PACKAGE_GRANTS, &dummies(1)).is_err());
        assert!(resolve_plan("inventory_stmt_9", &dummies(3)).is_err());
    }

    #[test]
    fn every_guard_lock_and_write_kind_resolves_with_exact_arity() {
        use crate::adapters::native_command_sql::*;
        for kind in [
            GUARD_COUNT_FILE_QUALITY_SOURCE,
            GUARD_COUNT_FILE_OWNER,
            GUARD_NO_LATER_LEDGER_MOVEMENT,
            GUARD_NO_LOT_BALANCE,
            GUARD_LOT_BALANCE_TUPLE,
            GUARD_COMMERCE_ORDER_LINE_AVAILABLE,
            GUARD_TRANSFER_FILE_OWNER,
            GUARD_TRANSIT_FILE_OWNER,
            GUARD_ATTACHMENT_OWNER_COUNTS,
            GUARD_ATTACHMENT_OWNER_TRANSFERS,
            GUARD_ATTACHMENT_OWNER_TRANSFERS_TRANSIT_PARENT,
            GUARD_ATTACHMENT_OWNER_TRANSIT,
            GUARD_ATTACHMENT_OWNER_LOTS,
            GUARD_ATTACHMENT_OWNER_LANDED_COSTS,
            GUARD_COUNT_AUTHORITY,
            GUARD_TRANSFER_AUTHORITY,
            GUARD_TRANSIT_AUTHORITY,
            GUARD_COUNT_FILE_INITIAL_SOURCE_DEV,
            GUARD_COUNT_FILE_INITIAL_SOURCE_PROD,
            GUARD_COUNT_FILE_SERVICE_SOURCE_DEV,
            GUARD_COUNT_FILE_SERVICE_SOURCE_PROD,
            GUARD_COUNT_FILE_POS_SOURCE_DEV,
            GUARD_COUNT_FILE_POS_SOURCE_PROD,
            GUARD_COUNT_FILE_MANUFACTURING_SOURCE_DEV,
            GUARD_COUNT_FILE_MANUFACTURING_SOURCE_PROD,
            INVENTORY_GUARD_LANDED_ATTACHMENT_SOURCE,
        ] {
            let guard = guard_statement(kind).expect(kind);
            let resolved = resolve_plan(kind, &dummies(guard.bind_count)).unwrap_or_else(|_| panic!("{kind}"));
            assert!(resolved.guard && resolved.sql == guard.condition, "{kind}");
            assert!(executes_guard(kind) && resolves(kind), "{kind}");
        }
        for kind in [
            LOCK_COMPANY_PACKAGE_GRANTS,
            LOCK_COUNT_SOURCE_RECEIPTS,
            LOCK_COUNT_SOURCE_INVENTORY,
            LOCK_COUNT_SOURCE_INVENTORY_LEDGER,
            LOCK_ATTACHMENT_READ_SOURCES,
            LOCK_MANUFACTURING_PACKAGE_OBLIGATIONS,
            LOCK_POS_PACKAGE_OBLIGATIONS,
            LOCK_SALES_PACKAGE_OBLIGATIONS,
            LOCK_SUPPLY_PACKAGE_OBLIGATIONS,
            LOCK_PMS_PACKAGE_OBLIGATIONS,
            LOCK_HOSPITALITY_STOCK,
            LOCK_COUNT_ATTACHMENT_COUNT,
            LOCK_TRANSFER_ATTACHMENT_TRANSFER,
            LOCK_TRANSFER_ATTACHMENT_TRANSIT,
            LOCK_ASSIGNMENT_ROW,
            INVENTORY_LOCK_COMMERCE_ATTACHMENT_STOCK_SOURCES,
            INVENTORY_LOCK_COMMERCE_OWNER_STOCK_SOURCES,
            INVENTORY_LOCK_COMMERCE_OWNER_MOVEMENT_SOURCES,
            INVENTORY_LOCK_FINANCE_TRANSFER_SOURCES,
            INVENTORY_LOCK_LANDED_COST_SOURCES,
            INVENTORY_LOCK_MAINTENANCE_SETTLEMENT_SOURCES,
            INVENTORY_LOCK_POSTING_STOCK_SOURCES,
        ] {
            let lock = lock_statement(kind).expect(kind);
            let resolved = resolve_plan(kind, &dummies(lock.bind_count)).unwrap_or_else(|_| panic!("{kind}"));
            assert!(resolved.lock && resolved.sql == lock.sql, "{kind}");
            assert!(executes_lock(kind) && resolves(kind), "{kind}");
        }
        for (kind, binds) in [
            (WR_ATTACHMENT_VERSION_COUNTS, 3usize),
            (WR_ATTACHMENT_VERSION_TRANSFERS, 3),
            (WR_ATTACHMENT_VERSION_TRANSIT, 3),
            (WR_ATTACHMENT_VERSION_LOTS, 2),
            (WR_ATTACHMENT_VERSION_LANDED_COSTS, 3),
            ("inventory_stmt_1", 9),
            ("inventory_stmt_2", 3),
            ("inventory_stmt_3", 4),
            ("inventory_stmt_4", 1),
            ("inventory_stmt_5", 4),
            ("inventory_stmt_6", 2),
            ("inventory_stmt_7", 10),
            ("inventory_stmt_8", 1),
            ("inventory_stmt_9", 4),
            ("inventory_stmt_10", 2),
            ("inventory_stmt_11", 7),
            ("inventory_stmt_12", 4),
            ("inventory_stmt_13", 4),
            ("inventory_stmt_14", 3),
            ("inventory_stmt_15", 4),
        ] {
            let write = write_statement(kind).expect(kind);
            assert_eq!(write.bind_count, binds, "{kind}");
            let resolved = resolve_plan(kind, &dummies(binds)).unwrap_or_else(|_| panic!("{kind}"));
            assert!(resolved.write && resolved.sql == write.sql, "{kind}");
            assert!(executes_write(kind) && resolves(kind), "{kind}");
        }
        for kind in [RD_COUNT_STATUS, RD_STOCK_COUNT_ROW, RD_SCHEMA_READY_POS, RD_LEDGER_SUPPLEMENT_ROWS] {
            let read = crate::adapters::native_command_sql::read_statement(kind).expect(kind);
            let resolved = resolve_plan(kind, &dummies(read.bind_count)).unwrap_or_else(|_| panic!("{kind}"));
            assert_eq!(resolved.sql, read.sql, "{kind}");
            assert!(executes_read(kind) && resolves(kind), "{kind}");
        }
    }

    #[test]
    fn lock_and_row_classification_separates_effects_from_reads() {
        let share = crate::adapters::native_command_sql::lock_statement(crate::adapters::native_command_sql::LOCK_COUNT_ATTACHMENT_COUNT).unwrap();
        assert!(is_lock_sql(share.sql) && returns_rows(share.sql));
        let table = crate::adapters::native_command_sql::lock_statement(crate::adapters::native_command_sql::LOCK_COMPANY_PACKAGE_GRANTS).unwrap();
        assert!(is_lock_sql(table.sql) && !returns_rows(table.sql));
        let read = crate::adapters::native_command_sql::read_statement(crate::adapters::native_command_sql::RD_COUNT_STATUS).unwrap();
        assert!(!is_lock_sql(read.sql) && returns_rows(read.sql));
        let guard = crate::adapters::native_command_sql::guard_statement(crate::adapters::native_command_sql::GUARD_NO_LOT_BALANCE).unwrap();
        assert!(!returns_rows(guard.condition));
        let write = crate::adapters::native_command_sql::write_statement(crate::adapters::native_command_sql::WR_ATTACHMENT_VERSION_COUNTS).unwrap();
        assert!(!returns_rows(write.sql) && !is_lock_sql(write.sql));
    }

    #[test]
    fn parent_actor_requires_actor_read_prepare_and_company() {
        let values = json!(["transfer-1", "company-1", 3, "transit-1", 1, Value::Null, Value::Null, "assignment-1", "user-1", 1]);
        let good = crate::domain::native_command::ActorScope::from_session(
            "user-1".to_owned(),
            "company-1".to_owned(),
            None,
            "assignment-1".to_owned(),
            1,
            1,
            vec!["inventory.read".to_owned(), "inventory.prepare".to_owned()],
            vec!["inventory".to_owned()],
        )
        .unwrap();
        parent_actor(PARENT_KIND, values.as_array().unwrap(), "company-1", &Some(good.clone())).unwrap();
        assert_eq!(
            parent_actor(PARENT_KIND, values.as_array().unwrap(), "company-1", &None).unwrap_err().code,
            "INVENTORY_ACTOR_FORBIDDEN"
        );
        parent_actor(
            crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSFERS,
            json!(["transfer-1", "company-1", 3]).as_array().unwrap(),
            "company-1",
            &None,
        )
        .unwrap();
        let read_only = crate::domain::native_command::ActorScope::from_session(
            "user-1".to_owned(),
            "company-1".to_owned(),
            None,
            "assignment-1".to_owned(),
            1,
            1,
            vec!["inventory.read".to_owned()],
            vec!["inventory".to_owned()],
        )
        .unwrap();
        assert_eq!(
            parent_actor(PARENT_KIND, values.as_array().unwrap(), "company-1", &Some(read_only))
                .unwrap_err()
                .code,
            "INVENTORY_ACTOR_FORBIDDEN"
        );
        assert_eq!(
            parent_actor(PARENT_KIND, values.as_array().unwrap(), "company-2", &Some(good.clone()))
                .unwrap_err()
                .code,
            "INVENTORY_ACTOR_FORBIDDEN"
        );
        assert_eq!(
            parent_actor(
                PARENT_KIND,
                json!(["transfer-1", "company-2", 3, "transit-1", 1]).as_array().unwrap(),
                "company-1",
                &Some(good),
            )
            .unwrap_err()
            .code,
            "INVENTORY_ACTOR_FORBIDDEN"
        );
    }

    #[test]
    fn parent_actor_rejects_bad_binds() {
        let good = crate::domain::native_command::ActorScope::from_session(
            "user-1".to_owned(),
            "company-1".to_owned(),
            None,
            "assignment-1".to_owned(),
            1,
            1,
            vec!["inventory.read".to_owned(), "inventory.prepare".to_owned()],
            vec!["inventory".to_owned()],
        )
        .unwrap();
        for values in [
            json!(["", "company-1", 3, "transit-1", 1]),
            json!(["transfer-1", "company-1", "3", "transit-1", 1]),
            json!(["transfer-1", "company-1", 3, 7, 1]),
            json!(["transfer-1", "company-1", Value::Null, "transit-1", 1, Value::Null, Value::Null, "assignment-1", "user-1", 1]),
            json!(["transfer-1", "company-1", 3, "transit-1", Value::Null, Value::Null, Value::Null, "assignment-1", "user-1", 1]),
            json!(["transfer-1", "company-1", 3, "", 1, Value::Null, Value::Null, "assignment-1", "user-1", 1]),
            json!(["transfer-1", "company-1", 3]),
            json!(["transfer-1", "company-1", 3, "transit-1"]),
        ] {
            assert_eq!(
                parent_actor(PARENT_KIND, values.as_array().unwrap(), "company-1", &Some(good.clone()))
                    .unwrap_err()
                    .code,
                "INVENTORY_PLAN_EXECUTE_INVALID"
            );
        }
    }

    #[test]
    fn parent_actor_rejects_unpinned_membership_binds() {
        let good = crate::domain::native_command::ActorScope::from_session(
            "user-1".to_owned(),
            "company-1".to_owned(),
            None,
            "assignment-1".to_owned(),
            1,
            1,
            vec!["inventory.read".to_owned(), "inventory.prepare".to_owned()],
            vec!["inventory".to_owned()],
        )
        .unwrap();
        for values in [
            json!(["transfer-1", "company-1", 3, "transit-1", 1, Value::Null, Value::Null, "assignment-2", "user-1", 1]),
            json!(["transfer-1", "company-1", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-1", 1]),
            json!(["transfer-1", "company-1", 3, "transit-1", 1, Value::Null, Value::Null, "assignment-1", "user-1", 2]),
            json!(["transfer-1", "company-1", 3, "transit-1", 1, Value::Null, Value::Null, "assignment-1", "user-2", 1]),
        ] {
            assert_eq!(
                parent_actor(PARENT_KIND, values.as_array().unwrap(), "company-1", &Some(good.clone()))
                    .unwrap_err()
                    .code,
                "INVENTORY_ACTOR_FORBIDDEN"
            );
        }
    }

    #[test]
    fn transit_actor_requires_actor_read_prepare_and_company() {
        let values = json!(["transit-1", "company-1", 1, "assignment-1", "user-1", "approver", 1]);
        let good = crate::domain::native_command::ActorScope::from_session(
            "user-1".to_owned(),
            "company-1".to_owned(),
            None,
            "assignment-1".to_owned(),
            1,
            1,
            vec!["inventory.read".to_owned(), "inventory.prepare".to_owned()],
            vec!["inventory".to_owned()],
        )
        .unwrap();
        transit_actor(TRANSIT_KIND, values.as_array().unwrap(), "company-1", &Some(good.clone())).unwrap();
        assert_eq!(
            transit_actor(TRANSIT_KIND, values.as_array().unwrap(), "company-1", &None).unwrap_err().code,
            "INVENTORY_ACTOR_FORBIDDEN"
        );
        transit_actor(
            crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSFERS,
            json!(["transfer-1", "company-1", 3]).as_array().unwrap(),
            "company-1",
            &None,
        )
        .unwrap();
        transit_actor(
            crate::adapters::native_command_sql::GUARD_TRANSIT_FILE_OWNER,
            json!(["transit-1", "company-1"]).as_array().unwrap(),
            "company-1",
            &None,
        )
        .unwrap();
        transit_actor(PARENT_KIND, values.as_array().unwrap(), "company-1", &None).unwrap();
        for permissions in [
            vec!["inventory.read".to_owned()],
            vec!["inventory.prepare".to_owned()],
        ] {
            let partial = crate::domain::native_command::ActorScope::from_session(
                "user-1".to_owned(),
                "company-1".to_owned(),
                None,
                "assignment-1".to_owned(),
                1,
                1,
                permissions,
                vec!["inventory".to_owned()],
            )
            .unwrap();
            assert_eq!(
                transit_actor(TRANSIT_KIND, values.as_array().unwrap(), "company-1", &Some(partial))
                    .unwrap_err()
                    .code,
                "INVENTORY_ACTOR_FORBIDDEN"
            );
        }
        assert_eq!(
            transit_actor(TRANSIT_KIND, values.as_array().unwrap(), "company-2", &Some(good.clone()))
                .unwrap_err()
                .code,
            "INVENTORY_ACTOR_FORBIDDEN"
        );
        assert_eq!(
            transit_actor(
                TRANSIT_KIND,
                json!(["transit-1", "company-2", 1, "assignment-1", "user-1", "approver", 1]).as_array().unwrap(),
                "company-1",
                &Some(good),
            )
            .unwrap_err()
            .code,
            "INVENTORY_ACTOR_FORBIDDEN"
        );
    }

    #[test]
    fn transit_actor_rejects_swapped_assignment_and_user() {
        let values = json!(["transit-1", "company-1", 1, "assignment-1", "user-1", "approver", 1]);
        let good = crate::domain::native_command::ActorScope::from_session(
            "user-1".to_owned(),
            "company-1".to_owned(),
            None,
            "assignment-1".to_owned(),
            1,
            1,
            vec!["inventory.read".to_owned(), "inventory.prepare".to_owned()],
            vec!["inventory".to_owned()],
        )
        .unwrap();
        assert_eq!(
            transit_actor(
                TRANSIT_KIND,
                json!(["transit-1", "company-1", 1, "user-1", "assignment-1", "approver", 1]).as_array().unwrap(),
                "company-1",
                &Some(good.clone()),
            )
            .unwrap_err()
            .code,
            "INVENTORY_ACTOR_FORBIDDEN"
        );
        let swapped = crate::domain::native_command::ActorScope::from_session(
            "assignment-1".to_owned(),
            "company-1".to_owned(),
            None,
            "user-1".to_owned(),
            1,
            1,
            vec!["inventory.read".to_owned(), "inventory.prepare".to_owned()],
            vec!["inventory".to_owned()],
        )
        .unwrap();
        assert_eq!(
            transit_actor(TRANSIT_KIND, values.as_array().unwrap(), "company-1", &Some(swapped))
                .unwrap_err()
                .code,
            "INVENTORY_ACTOR_FORBIDDEN"
        );
        for values in [
            json!(["transit-1", "company-1", 1, "assignment-2", "user-1", "approver", 1]),
            json!(["transit-1", "company-1", 1, "assignment-1", "user-2", "approver", 1]),
            json!(["transit-1", "company-1", 1, "assignment-1", "user-1", "approver", 2]),
        ] {
            assert_eq!(
                transit_actor(TRANSIT_KIND, values.as_array().unwrap(), "company-1", &Some(good.clone()))
                    .unwrap_err()
                    .code,
                "INVENTORY_ACTOR_FORBIDDEN"
            );
        }
    }

    #[test]
    fn transit_actor_rejects_bad_binds() {
        let good = crate::domain::native_command::ActorScope::from_session(
            "user-1".to_owned(),
            "company-1".to_owned(),
            None,
            "assignment-1".to_owned(),
            1,
            1,
            vec!["inventory.read".to_owned(), "inventory.prepare".to_owned()],
            vec!["inventory".to_owned()],
        )
        .unwrap();
        for values in [
            json!(["", "company-1", 1, "assignment-1", "user-1", "approver", 1]),
            json!(["transit-1", "company-1", "1", "assignment-1", "user-1", "approver", 1]),
            json!(["transit-1", "company-1", 1, "assignment-1", "user-1", "", 1]),
            json!(["transit-1", "company-1", 1, "assignment-1", "user-1", 7, 1]),
            json!(["transit-1", "company-1", 1, "assignment-1", "user-1", "approver", "1"]),
        ] {
            assert_eq!(
                transit_actor(TRANSIT_KIND, values.as_array().unwrap(), "company-1", &Some(good.clone()))
                    .unwrap_err()
                    .code,
                "INVENTORY_PLAN_EXECUTE_INVALID"
            );
        }
    }
}
