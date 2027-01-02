use crate::command_plan::native_read_sql::{
    MAINTENANCE_RD_WORK_HISTORY, PlanClass, PlanStatement, plan_statement,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, RecordId, UserId,
};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection};
use sqlx::{Arguments, Column, Connection, Row, TypeInfo};

pub const MAX_ROWS: usize = 5000;
pub const MAX_TEXT: usize = 1_048_576;

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "MAINTENANCE_PLAN_QUERY_INVALID",
        "Use one registered Maintenance plan kind and its bounded values.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_MAINTENANCE_PLAN_UNAVAILABLE",
        "The native Maintenance plan execution is unavailable.",
    )
}

pub fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MAINTENANCE_PLAN_TRANSACTION_REQUIRED",
        "The Maintenance plan lock requires the caller's transaction.",
    )
}

fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub fn pg_sql(sql: &str) -> String {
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
    out
}

pub fn bind_values(values: &[Value]) -> Result<PgArguments, BusinessError> {
    let mut arguments = PgArguments::default();
    for value in values {
        match value {
            Value::Null => arguments
                .add(Option::<String>::None)
                .map_err(|_| invalid())?,
            Value::Bool(flag) => arguments.add(*flag).map_err(|_| invalid())?,
            Value::Number(number) => {
                if let Some(int) = number.as_i64() {
                    arguments.add(int).map_err(|_| invalid())?;
                } else if let Some(float) = number.as_f64() {
                    arguments.add(float).map_err(|_| invalid())?;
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
            Value::Array(_) | Value::Object(_) => return Err(invalid()),
        }
    }
    Ok(arguments)
}

pub fn resolve_plan(kind: &str, values: &[Value]) -> Result<&'static PlanStatement, BusinessError> {
    let statement = plan_statement(kind).ok_or_else(invalid)?;
    if values.len() != statement.bind_count {
        return Err(invalid());
    }
    Ok(statement)
}

pub fn returns_rows(statement: &PlanStatement) -> bool {
    matches!(statement.class, PlanClass::Read | PlanClass::Guard)
}

pub fn row_to_json(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let mut object = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name();
        let value = cell(row, column)?;
        object.insert(name.to_owned(), value);
    }
    Ok(Value::Object(object))
}

fn cell(
    row: &sqlx::postgres::PgRow,
    column: &sqlx::postgres::PgColumn,
) -> Result<Value, BusinessError> {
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
            .map(|v| Value::from(i64::from(v)))
            .unwrap_or(Value::Null)),
        "INT4" => Ok(row
            .try_get::<Option<i32>, _>(name)
            .map_err(|_| unavailable())?
            .map(|v| Value::from(i64::from(v)))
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
                Some(v) => serde_json::Number::from_f64(v)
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

pub fn effective_sql(statement: &PlanStatement) -> String {
    let converted = pg_sql(statement.sql);
    let base = if statement.class == PlanClass::Guard {
        format!("SELECT ({converted}) AS allowed")
    } else {
        converted
    };
    if matches!(statement.class, PlanClass::Read | PlanClass::Guard)
        && !binds_of(statement, BindKind::Limit).is_empty()
    {
        base
    } else if matches!(statement.class, PlanClass::Read | PlanClass::Guard) {
        format!("{} LIMIT {MAX_ROWS}", base.trim_end())
    } else {
        base
    }
}

pub(crate) async fn execute_plan_statement(
    connection: &mut PgConnection,
    statement: &PlanStatement,
    values: &[Value],
) -> Result<Value, BusinessError> {
    if statement.class == PlanClass::Lock && !connection.is_in_transaction() {
        return Err(transaction_required());
    }
    let arguments = bind_values(values)?;
    let sql = effective_sql(statement);
    if returns_rows(statement) {
        let rows = sqlx::query_with(sqlx::AssertSqlSafe(sql), arguments)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        let rows = rows
            .iter()
            .map(row_to_json)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(serde_json::json!({"rows": rows}))
    } else {
        let result = sqlx::query_with(sqlx::AssertSqlSafe(sql), arguments)
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(serde_json::json!({"affected": result.rows_affected()}))
    }
}

#[derive(Clone, Debug)]
pub struct MaintenancePlanAccess {
    pub company_id: CompanyId,
    pub branch_id: Option<RecordId>,
    pub department_id: Option<RecordId>,
    pub user_id: UserId,
    pub assignment_id: AssignmentId,
    pub role: String,
    pub maintenance_module: bool,
    pub can_read: bool,
    pub can_write: bool,
}

impl MaintenancePlanAccess {
    pub fn from_context(current: &AuthorizedWorkContext) -> Self {
        let selection = current.selection();
        let workspace = selection.workspace();
        let assignment = selection.assignment();
        Self {
            company_id: workspace.company_id.clone(),
            branch_id: workspace.branch_id.clone(),
            department_id: workspace.department_id.clone(),
            user_id: current.user_id().clone(),
            assignment_id: assignment.id.clone(),
            role: assignment.role.clone(),
            maintenance_module: current.modules().iter().any(|module| module == "maintenance"),
            can_read: current.has_permission("records.read"),
            can_write: current.has_permission("records.write"),
        }
    }
}

pub fn require_plan_access(
    access: &MaintenancePlanAccess,
    statement: &PlanStatement,
) -> Result<(), BusinessError> {
    if !access.maintenance_module {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "MODULE_FORBIDDEN",
            "Your current role cannot access maintenance.",
        ));
    }
    let allowed = match statement.class {
        PlanClass::Read | PlanClass::Guard => access.can_read,
        PlanClass::Write | PlanClass::Lock => access.can_write,
    };
    if !allowed {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "FORBIDDEN",
            "Your current role cannot run this Maintenance plan.",
        ));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BindKind {
    Company,
    Branch,
    Department,
    User,
    Assignment,
    Role,
    Limit,
    Other,
}

fn placeholder_positions(sql: &str) -> Vec<usize> {
    let mut placeholders: Vec<usize> = Vec::new();
    let mut quoted: Option<u8> = None;
    let bytes = sql.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        match quoted {
            Some(b'\'') => {
                if byte == b'\'' {
                    if bytes.get(index + 1) == Some(&b'\'') {
                        index += 1;
                    } else {
                        quoted = None;
                    }
                }
            }
            Some(_) => {
                if byte == b'"' {
                    quoted = None;
                }
            }
            None if byte == b'\'' || byte == b'"' => quoted = Some(byte),
            None if byte == b'?' => placeholders.push(index),
            _ => {}
        }
        index += 1;
    }
    placeholders
}

fn classify_binds(statement: &PlanStatement) -> Vec<BindKind> {
    let sql = statement.sql;
    placeholder_positions(sql)
        .into_iter()
        .map(|position| {
            let before = sql[..position].trim_end();
            let after = sql[position + 1..].trim_start();
            let company_equals = before.ends_with('=')
                && before[..before.len() - 1]
                    .trim_end()
                    .ends_with("company_id");
            let company_alias = after.starts_with("::text")
                && after["::text".len()..]
                    .trim_start()
                    .starts_with("company_id");
            if before.ends_with("LIMIT") {
                BindKind::Limit
            } else if company_equals || company_alias {
                BindKind::Company
            } else if before.ends_with("branch_id=") {
                BindKind::Branch
            } else if before.ends_with("department_id=") {
                BindKind::Department
            } else if before.ends_with("g.id=") {
                BindKind::Assignment
            } else if before.ends_with("g.role=") {
                BindKind::Role
            } else if before.ends_with("user_id=") {
                BindKind::User
            } else if after.starts_with("::text IS NULL OR") {
                let rest = after
                    .trim_start_matches("::text IS NULL OR")
                    .trim_start();
                let head = rest.split(')').next().unwrap_or(rest);
                if head.contains("branch_id=") {
                    BindKind::Branch
                } else if head.contains("department_id=") {
                    BindKind::Department
                } else {
                    BindKind::Other
                }
            } else {
                BindKind::Other
            }
        })
        .collect()
}

fn binds_of(statement: &PlanStatement, kind: BindKind) -> Vec<usize> {
    classify_binds(statement)
        .into_iter()
        .enumerate()
        .filter_map(|(bind, found)| (found == kind).then_some(bind))
        .collect()
}

pub fn company_binds(statement: &PlanStatement) -> Vec<usize> {
    binds_of(statement, BindKind::Company)
}

fn scoped_value(access: &MaintenancePlanAccess, kind: BindKind) -> Option<Value> {
    match kind {
        BindKind::Company => Some(Value::String(access.company_id.as_str().to_owned())),
        BindKind::Branch => Some(match &access.branch_id {
            Some(value) => Value::String(value.as_str().to_owned()),
            None => Value::Null,
        }),
        BindKind::Department => Some(match &access.department_id {
            Some(value) => Value::String(value.as_str().to_owned()),
            None => Value::Null,
        }),
        BindKind::User => Some(Value::String(access.user_id.as_str().to_owned())),
        BindKind::Assignment => Some(Value::String(access.assignment_id.as_str().to_owned())),
        BindKind::Role => Some(Value::String(access.role.clone())),
        BindKind::Limit => Some(Value::from(MAX_ROWS as i64)),
        BindKind::Other => None,
    }
}

pub fn scope_plan_values(
    statement: &PlanStatement,
    access: &MaintenancePlanAccess,
    values: &[Value],
) -> Result<Vec<Value>, BusinessError> {
    if values.len() != statement.bind_count {
        return Err(invalid());
    }
    let binds = classify_binds(statement);
    if !binds.contains(&BindKind::Company) {
        return Err(invalid());
    }
    let mut scoped = values.to_vec();
    for (bind, kind) in binds.into_iter().enumerate() {
        if let Some(value) = scoped_value(access, kind) {
            scoped[bind] = value;
        }
    }
    Ok(scoped)
}

fn history_work_id<'a>(values: &'a [Value]) -> Result<&'a str, BusinessError> {
    values
        .first()
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(invalid)
}

async fn history_in_scope(
    connection: &mut PgConnection,
    access: &MaintenancePlanAccess,
    work_id: &str,
) -> Result<bool, BusinessError> {
    let branch_id = access
        .branch_id
        .as_ref()
        .map(|value| value.as_str().to_owned());
    let department_id = access
        .department_id
        .as_ref()
        .map(|value| value.as_str().to_owned());
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM maintenance_work_orders WHERE id=$1 AND company_id=$2 AND ($3::text IS NULL OR branch_id=$3) AND ($4::text IS NULL OR department_id=$4))",
    )
    .bind(work_id)
    .bind(access.company_id.as_str())
    .bind(branch_id)
    .bind(department_id)
    .fetch_one(&mut *connection)
    .await
    .map_err(|_| unavailable())
}

pub async fn execute_plan_statement_scoped(
    connection: &mut PgConnection,
    access: &MaintenancePlanAccess,
    statement: &PlanStatement,
    values: &[Value],
) -> Result<Value, BusinessError> {
    require_plan_access(access, statement)?;
    if statement.kind == MAINTENANCE_RD_WORK_HISTORY {
        let work_id = history_work_id(values)?;
        if !history_in_scope(connection, access, work_id).await? {
            return Ok(serde_json::json!({"rows": []}));
        }
        return execute_plan_statement(connection, statement, values).await;
    }
    let values = scope_plan_values(statement, access, values)?;
    execute_plan_statement(connection, statement, &values).await
}

pub struct PgMaintenancePlanExecutor {
    pool: DatabasePool,
}

impl PgMaintenancePlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub async fn execute_scoped(
        &self,
        access: &MaintenancePlanAccess,
        kind: &str,
        values: &[Value],
    ) -> Result<Value, BusinessError> {
        let statement = resolve_plan(kind, values)?;
        require_plan_access(access, statement)?;
        if statement.kind == MAINTENANCE_RD_WORK_HISTORY {
            let work_id = history_work_id(values)?.to_owned();
            let access = access.clone();
            let values = values.to_vec();
            let unit = PgUnitOfWork::new(self.pool.clone());
            return unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let values = values.clone();
                    let access = access.clone();
                    let work_id = work_id.clone();
                    Box::pin(async move {
                        if !history_in_scope(connection, &access, &work_id)
                            .await
                            .map_err(PgTransactionError::Business)?
                        {
                            return Ok(serde_json::json!({"rows": []}));
                        }
                        execute_plan_statement(connection, statement, &values)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(persistence);
        }
        let values = scope_plan_values(statement, access, values)?;
        let unit = PgUnitOfWork::new(self.pool.clone());
        unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let values = values.clone();
            Box::pin(async move {
                execute_plan_statement(connection, statement, &values)
                    .await
                    .map_err(PgTransactionError::Business)
            })
        })
        .await
        .map_err(persistence)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_plan::native_read_sql::STATEMENTS;
    use serde_json::json;

    #[test]
    fn bind_values_accept_scalars_and_reject_composite_values() {
        let arguments = bind_values(&[
            Value::Null,
            Value::Bool(true),
            json!(42),
            json!(-7),
            json!(1.5),
            json!("h001"),
        ]);
        assert!(arguments.is_ok());
        assert!(bind_values(&[json!([1, 2])]).is_err());
        assert!(bind_values(&[json!({"a": 1})]).is_err());
    }

    #[test]
    fn pg_sql_numbers_placeholders_outside_literals() {
        assert_eq!(
            pg_sql("SELECT '?' , ?::text, \"a?b\", (?,?)"),
            "SELECT '?' , $1::text, \"a?b\", ($2,$3)"
        );
        assert_eq!(pg_sql("SELECT 'it''s ?', ?"), "SELECT 'it''s ?', $1");
        assert_eq!(pg_sql("LOCK TABLE t"), "LOCK TABLE t");
    }

    #[test]
    fn every_registered_kind_resolves_and_converts_with_exact_arity() {
        assert_eq!(STATEMENTS.len(), 38);
        for statement in STATEMENTS {
            let values = vec![Value::Null; statement.bind_count];
            assert_eq!(
                resolve_plan(statement.kind, &values).unwrap().kind,
                statement.kind
            );
            let converted = pg_sql(statement.sql);
            let mut bind = 0usize;
            let mut chars = converted.chars().peekable();
            while let Some(character) = chars.next() {
                match character {
                    '\'' | '"' => {
                        while let Some(next) = chars.next() {
                            if next == character {
                                if chars.peek() == Some(&character) {
                                    chars.next();
                                    continue;
                                }
                                break;
                            }
                        }
                    }
                    '?' => panic!("unconverted placeholder in {}", statement.kind),
                    '$' => {
                        let mut digits = String::new();
                        while let Some(next) = chars.peek() {
                            if next.is_ascii_digit() {
                                digits.push(chars.next().unwrap());
                            } else {
                                break;
                            }
                        }
                        bind += 1;
                        assert_eq!(digits, bind.to_string(), "{}", statement.kind);
                    }
                    _ => {}
                }
            }
            assert_eq!(bind, statement.bind_count, "{}", statement.kind);
        }
    }

    #[test]
    fn resolve_rejects_unknown_kind_wrong_arity_and_composite_binds() {
        assert!(resolve_plan("maintenance_rd_missing", &[]).is_err());
        assert!(resolve_plan("maintenance_rd_work_history", &[]).is_err());
        assert!(
            resolve_plan("maintenance_rd_work_history", &[json!(["a"]), json!(["b"])]).is_err()
        );
        let statement = resolve_plan("maintenance_rd_work_history", &[json!([1, 2])]).unwrap();
        assert_eq!(statement.class, PlanClass::Read);
        assert!(bind_values(&[json!([1, 2])]).is_err());
    }

    #[test]
    fn history_work_id_requires_nonempty_first_string() {
        assert_eq!(history_work_id(&[json!("work-1")]).unwrap(), "work-1");
        assert!(history_work_id(&[]).is_err());
        assert!(history_work_id(&[Value::Null]).is_err());
        assert!(history_work_id(&[json!("")]).is_err());
        assert!(history_work_id(&[json!(42)]).is_err());
        assert!(history_work_id(&[json!(["work-1"])]).is_err());
    }

    #[test]
    fn class_routing_separates_rows_from_effects() {
        for kind in [
            "maintenance_rd_work_history",
            "maintenance_gd_attachment_work",
        ] {
            let statement = plan_statement(kind).unwrap();
            assert!(returns_rows(statement), "{kind}");
        }
        for kind in [
            "maintenance_wr_attachment_work_version",
            "maintenance_lk_package_sources",
        ] {
            let statement = plan_statement(kind).unwrap();
            assert!(!returns_rows(statement), "{kind}");
        }
    }

    #[test]
    fn bind_values_counts_text_bounds_in_unicode_scalars() {
        assert!(bind_values(&[Value::String("é".repeat(MAX_TEXT))]).is_ok());
        assert!(bind_values(&[Value::String("é".repeat(MAX_TEXT + 1))]).is_err());
    }

    fn access() -> MaintenancePlanAccess {
        MaintenancePlanAccess {
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: Some(RecordId::new("branch-1").unwrap()),
            department_id: Some(RecordId::new("dept-1").unwrap()),
            user_id: UserId::new("user-1").unwrap(),
            assignment_id: AssignmentId::new("assignment-1").unwrap(),
            role: "maintainer".to_owned(),
            maintenance_module: true,
            can_read: true,
            can_write: true,
        }
    }

    fn foreign(count: usize) -> Vec<Value> {
        (0..count).map(|index| json!(format!("foreign-{index}"))).collect()
    }

    #[test]
    fn company_binds_match_registered_statement_shapes() {
        let cases: [(&str, &[usize]); 9] = [
            ("maintenance_rd_attachment_image", &[1]),
            ("maintenance_rd_work_items", &[1]),
            ("maintenance_rd_work_assets", &[0]),
            ("maintenance_rd_work_downtime", &[0]),
            ("maintenance_rd_package_facts", &[0]),
            ("maintenance_gd_attachment_work", &[1]),
            (
                "maintenance_rd_exec_metric_open_work_orders_enforced_branch",
                &[3],
            ),
            (
                "maintenance_rd_exec_metric_asset_downtime_enforced_asset",
                &[5],
            ),
            ("maintenance_rd_calendar_facts_shadow", &[0, 15, 23]),
        ];
        for (kind, expected) in cases {
            let statement = plan_statement(kind).unwrap();
            assert_eq!(company_binds(statement).as_slice(), expected, "{kind}");
        }
        for statement in STATEMENTS {
            let binds = company_binds(statement);
            assert!(
                binds.windows(2).all(|pair| pair[0] < pair[1]),
                "{}",
                statement.kind
            );
            assert!(
                binds.iter().all(|bind| *bind < statement.bind_count),
                "{}",
                statement.kind
            );
        }
        assert!(
            company_binds(plan_statement("maintenance_rd_work_history").unwrap()).is_empty()
        );
        assert!(
            company_binds(
                plan_statement("maintenance_wr_attachment_work_version").unwrap()
            )
            .is_empty()
        );
    }

    #[test]
    fn scope_overwrites_foreign_company_binds() {
        let guard = plan_statement("maintenance_gd_attachment_work").unwrap();
        let scoped = scope_plan_values(
            guard,
            &access(),
            &[json!("work-1"), json!("company-foreign"), json!(3)],
        )
        .unwrap();
        assert_eq!(scoped, vec![json!("work-1"), json!("company-1"), json!(3)]);
        assert!(scope_plan_values(guard, &access(), &[json!("work-1")]).is_err());
        let history = plan_statement("maintenance_rd_work_history").unwrap();
        assert!(scope_plan_values(history, &access(), &[json!("work-1")]).is_err());
        let facts = plan_statement("maintenance_rd_package_facts").unwrap();
        let scoped = scope_plan_values(facts, &access(), &[json!("company-foreign"), json!("assets")])
            .unwrap();
        assert_eq!(scoped, vec![json!("company-1"), json!("assets")]);
    }

    #[test]
    fn scope_overwrites_branch_department_reviewer_and_limit_binds() {
        let items = plan_statement("maintenance_rd_work_items").unwrap();
        let scoped = scope_plan_values(items, &access(), &foreign(6)).unwrap();
        assert_eq!(
            scoped,
            vec![
                json!("user-1"),
                json!("company-1"),
                json!("branch-1"),
                json!("branch-1"),
                json!("dept-1"),
                json!("dept-1"),
            ]
        );
        let mut unscoped = access();
        unscoped.branch_id = None;
        unscoped.department_id = None;
        let assets = plan_statement("maintenance_rd_work_assets").unwrap();
        let scoped = scope_plan_values(assets, &unscoped, &foreign(5)).unwrap();
        assert_eq!(
            scoped,
            vec![json!("company-1"), Value::Null, Value::Null, Value::Null, Value::Null]
        );
        let downtime = plan_statement("maintenance_rd_work_downtime").unwrap();
        let scoped = scope_plan_values(downtime, &access(), &foreign(12)).unwrap();
        assert_eq!(scoped[0], json!("company-1"));
        assert_eq!(scoped[1], json!("branch-1"));
        assert_eq!(scoped[2], json!("branch-1"));
        assert_eq!(scoped[3], json!("dept-1"));
        assert_eq!(scoped[4], json!("dept-1"));
        assert_eq!(scoped[5], json!("foreign-5"));
        assert_eq!(scoped[11], json!(MAX_ROWS as i64));
    }

    #[test]
    fn scope_overwrites_assignment_triples_and_calendar_limit() {
        let calendar = plan_statement("maintenance_rd_calendar_facts_true").unwrap();
        let scoped = scope_plan_values(calendar, &access(), &foreign(16)).unwrap();
        assert_eq!(scoped[0], json!("company-1"));
        assert_eq!(scoped[1], json!("branch-1"));
        assert_eq!(scoped[2], json!("branch-1"));
        assert_eq!(scoped[3], json!("dept-1"));
        assert_eq!(scoped[4], json!("dept-1"));
        assert_eq!(scoped[5], json!("foreign-5"));
        assert_eq!(scoped[8], json!("foreign-8"));
        assert_eq!(scoped[10], json!("foreign-10"));
        assert_eq!(scoped[11], json!("foreign-11"));
        assert_eq!(scoped[15], json!(MAX_ROWS as i64));
        let shadow = plan_statement("maintenance_rd_calendar_facts_shadow").unwrap();
        let scoped = scope_plan_values(shadow, &access(), &foreign(32)).unwrap();
        for index in [20, 28] {
            assert_eq!(scoped[index], json!("assignment-1"));
        }
        for index in [21, 29] {
            assert_eq!(scoped[index], json!("user-1"));
        }
        for index in [22, 30] {
            assert_eq!(scoped[index], json!("maintainer"));
        }
        assert_eq!(scoped[15], json!("company-1"));
        assert_eq!(scoped[23], json!("company-1"));
        assert_eq!(scoped[16], json!("branch-1"));
        assert_eq!(scoped[31], json!(MAX_ROWS as i64));
        let enforced =
            plan_statement("maintenance_rd_exec_metric_open_work_orders_enforced_branch").unwrap();
        let scoped = scope_plan_values(enforced, &access(), &foreign(8)).unwrap();
        assert_eq!(
            scoped,
            vec![
                json!("assignment-1"),
                json!("user-1"),
                json!("maintainer"),
                json!("company-1"),
                json!("branch-1"),
                json!("branch-1"),
                json!("dept-1"),
                json!("dept-1"),
            ]
        );
    }

    #[test]
    fn effective_sql_caps_reads_without_limit_bind_and_keeps_limit_binds() {
        let items = plan_statement("maintenance_rd_work_items").unwrap();
        assert!(effective_sql(items).ends_with(&format!("LIMIT {MAX_ROWS}")));
        let downtime = plan_statement("maintenance_rd_work_downtime").unwrap();
        let sql = effective_sql(downtime);
        assert!(sql.ends_with("LIMIT $12"));
        assert_eq!(sql.matches(&format!("LIMIT {MAX_ROWS}")).count(), 0);
        for statement in STATEMENTS {
            let sql = effective_sql(statement);
            match statement.class {
                PlanClass::Read | PlanClass::Guard => {
                    assert!(
                        sql.contains(&format!("LIMIT {MAX_ROWS}")) || sql.contains("LIMIT ?") || sql.contains("LIMIT $"),
                        "{}",
                        statement.kind
                    );
                }
                PlanClass::Write | PlanClass::Lock => assert!(!sql.contains(&format!("LIMIT {MAX_ROWS}"))),
            }
        }
    }

    #[test]
    fn access_requires_module_and_class_permission() {
        let read = plan_statement("maintenance_rd_work_items").unwrap();
        let write = PlanStatement {
            kind: "maintenance_wr_test",
            sql: "UPDATE maintenance_work_orders SET version=? WHERE id=? AND company_id=?",
            bind_count: 3,
            class: PlanClass::Write,
        };
        let mut denied = access();
        denied.maintenance_module = false;
        assert_eq!(
            require_plan_access(&denied, read).unwrap_err().code,
            "MODULE_FORBIDDEN"
        );
        let mut no_read = access();
        no_read.can_read = false;
        assert_eq!(
            require_plan_access(&no_read, read).unwrap_err().code,
            "FORBIDDEN"
        );
        assert!(require_plan_access(&no_read, &write).is_ok());
        let mut no_write = access();
        no_write.can_write = false;
        assert_eq!(
            require_plan_access(&no_write, &write).unwrap_err().code,
            "FORBIDDEN"
        );
        assert!(require_plan_access(&access(), read).is_ok());
        assert!(require_plan_access(&access(), &write).is_ok());
    }

    #[test]
    fn effective_sql_makes_every_class_executable() {
        for statement in STATEMENTS {
            let sql = effective_sql(statement);
            match statement.class {
                PlanClass::Read => assert!(
                    sql.starts_with("SELECT ") || sql.starts_with("WITH "),
                    "{}",
                    statement.kind
                ),
                PlanClass::Guard => assert!(
                    sql.starts_with("SELECT (EXISTS(SELECT 1 FROM "),
                    "{}",
                    statement.kind
                ),
                PlanClass::Write => {
                    assert!(sql.starts_with("UPDATE "), "{}", statement.kind)
                }
                PlanClass::Lock => {
                    assert!(sql.starts_with("LOCK TABLE "), "{}", statement.kind)
                }
            }
        }
        let guard = plan_statement("maintenance_gd_attachment_work").unwrap();
        assert_eq!(
            effective_sql(guard),
            "SELECT (EXISTS(SELECT 1 FROM maintenance_work_orders WHERE id=$1 AND company_id=$2 AND version=$3)) AS allowed LIMIT 5000"
        );
    }

    #[tokio::test]
    async fn executor_runs_guard_write_read_and_lock_against_postgres() {
        use sqlx::Connection;
        let Ok(url) = std::env::var("ERPX_TEST_ADMIN_URL") else {
            return;
        };
        let mut connection = sqlx::PgConnection::connect(&url).await.unwrap();
        let lock = plan_statement("maintenance_lk_package_sources").unwrap();
        let error = execute_plan_statement(&mut connection, lock, &[])
            .await
            .unwrap_err();
        assert_eq!(error.code, "MAINTENANCE_PLAN_TRANSACTION_REQUIRED");
        let mut tx = connection.begin().await.unwrap();
        sqlx::query("CREATE TEMP TABLE maintenance_work_orders(id text,company_id text,branch_id text,department_id text,version bigint,updated_at bigint)")
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query("CREATE TEMP TABLE maintenance_work_events(id text,work_order_id text,version bigint,action text)")
            .execute(&mut *tx)
            .await
            .unwrap();
        for table in [
            "maintenance_preventive_plans",
            "maintenance_preventive_events",
            "maintenance_preventive_occurrences",
        ] {
            sqlx::query(sqlx::AssertSqlSafe(
                format!("CREATE TEMP TABLE {table}(id text)").as_str(),
            ))
                .execute(&mut *tx)
                .await
                .unwrap();
        }
        sqlx::query("INSERT INTO maintenance_work_orders(id,company_id,version,updated_at)VALUES('work-1','company-1',3,10),('work-2','company-2',1,10)")
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query("INSERT INTO maintenance_work_events(id,work_order_id,version,action)VALUES('event-2','work-1',2,'schedule'),('event-1','work-1',1,'create'),('event-3','work-2',1,'create')")
            .execute(&mut *tx)
            .await
            .unwrap();
        let guard = plan_statement("maintenance_gd_attachment_work").unwrap();
        let allowed = execute_plan_statement(
            &mut *tx,
            guard,
            &[json!("work-1"), json!("company-1"), json!(3)],
        )
        .await
        .unwrap();
        assert_eq!(allowed, json!({"rows":[{"allowed":true}]}));
        let foreign = execute_plan_statement(
            &mut *tx,
            guard,
            &[json!("work-2"), json!("company-1"), json!(1)],
        )
        .await
        .unwrap();
        assert_eq!(foreign, json!({"rows":[{"allowed":false}]}));
        let write = plan_statement("maintenance_wr_attachment_work_version").unwrap();
        let stepped = execute_plan_statement(
            &mut *tx,
            write,
            &[json!(11), json!("work-1"), json!(3)],
        )
        .await
        .unwrap();
        assert_eq!(stepped, json!({"affected":1}));
        let stale = execute_plan_statement(
            &mut *tx,
            write,
            &[json!(12), json!("work-1"), json!(3)],
        )
        .await
        .unwrap();
        assert_eq!(stale, json!({"affected":0}));
        let history = plan_statement("maintenance_rd_work_history").unwrap();
        let rows = execute_plan_statement(&mut *tx, history, &[json!("work-1")])
            .await
            .unwrap();
        let rows = rows["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["action"], json!("create"));
        assert_eq!(rows[1]["action"], json!("schedule"));
        let out_of_scope = execute_plan_statement_scoped(
            &mut *tx,
            &access(),
            history,
            &[json!("work-1")],
        )
        .await
        .unwrap();
        assert_eq!(out_of_scope, json!({"rows": []}));
        sqlx::query("UPDATE maintenance_work_orders SET branch_id='branch-1',department_id='dept-1' WHERE id IN ('work-1','work-2')")
            .execute(&mut *tx)
            .await
            .unwrap();
        let in_scope = execute_plan_statement_scoped(
            &mut *tx,
            &access(),
            history,
            &[json!("work-1")],
        )
        .await
        .unwrap();
        assert_eq!(in_scope["rows"].as_array().unwrap().len(), 2);
        let foreign_rows = execute_plan_statement(&mut *tx, history, &[json!("work-2")])
            .await
            .unwrap();
        assert_eq!(foreign_rows["rows"].as_array().unwrap().len(), 1);
        let foreign = execute_plan_statement_scoped(
            &mut *tx,
            &access(),
            history,
            &[json!("work-2")],
        )
        .await
        .unwrap();
        assert_eq!(foreign, json!({"rows": []}));
        let mut unscoped = access();
        unscoped.branch_id = None;
        unscoped.department_id = None;
        let unscoped_rows = execute_plan_statement_scoped(
            &mut *tx,
            &unscoped,
            history,
            &[json!("work-1")],
        )
        .await
        .unwrap();
        assert_eq!(unscoped_rows["rows"].as_array().unwrap().len(), 2);
        let unscoped_foreign = execute_plan_statement_scoped(
            &mut *tx,
            &unscoped,
            history,
            &[json!("work-2")],
        )
        .await
        .unwrap();
        assert_eq!(unscoped_foreign, json!({"rows": []}));
        assert!(execute_plan_statement(&mut *tx, lock, &[]).await.is_ok());
        tx.rollback().await.unwrap();
    }
}
