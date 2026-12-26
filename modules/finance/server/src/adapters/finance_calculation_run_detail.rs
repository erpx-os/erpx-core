//! Native Finance calculation-run detail read for
//! `GET .../finance/calculation-runs/{run_id}`.
//!
//! Owner successor of the TS chain in `adapters/finance-engines.ts`:
//! `calculationRunDetail` gates the read with
//! `withFinancePurchasedRead` on the `finance.advanced` capability
//! (history purpose, non-shared) and the application layer
//! additionally requires `finance.read`, then returns the run row
//! spread with its three JSON text columns parsed (`input_json`,
//! `result_json`, `explanation_json`) and the run's events:
//! `{ ...run, input, result, explanation, events }`. The run and
//! event plans `finance_rd_engine_calculation_run` and
//! `finance_rd_engine_run_events` (`native_finance_read_sql.rs`)
//! execute verbatim on the caller's serializable unit; only the `?`
//! placeholders are renumbered to Postgres `$n` form. A missing run
//! fails with the TS `CALCULATION_NOT_FOUND` 404, before any events
//! read. The composition backend witnesses the permission and
//! purchase facts and supplies them through [`ReadFacts`]; this
//! module rechecks them before reading.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection};

use super::downstream_reads::ReadFacts;
use super::native_finance_read_sql::{
    FINANCE_RD_ENGINE_RUN_EVENTS, RD_ENGINE_CALCULATION_RUN, read_statement,
};

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_CALCULATION_RUN_UNAVAILABLE",
        "The Finance calculation run is unavailable.",
    )
    .into()
}

fn not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "CALCULATION_NOT_FOUND",
        "Calculation run not found.",
    )
    .into()
}

fn forbidden(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Forbidden, code, message).into()
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FINANCE_OWNER_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("FINANCE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Snapshot lock for the tables the detail plans scan. SHARE mode
/// matches the sibling owner reads (no writer ownership is taken).
pub async fn lock_finance_calculation_run_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query("LOCK TABLE finance_calculation_runs,finance_calculation_events IN SHARE MODE")
        .execute(c)
        .await?;
    Ok(())
}

fn valid_company(company: &str) -> Result<(), Error> {
    if company.is_empty() || company.chars().count() > 200 {
        return Err(unavailable());
    }
    Ok(())
}

fn valid_run_id(run_id: &str) -> Result<(), Error> {
    if run_id.is_empty()
        || run_id.encode_utf16().count() > 200
        || run_id.chars().any(char::is_control)
    {
        return Err(unavailable());
    }
    Ok(())
}

/// TS gate order: `finance.read` (application), then the
/// `finance.advanced` purchased read (history purpose). When package
/// enforcement is disabled the purchase fact is ignored, exactly like
/// `withFinancePurchasedRead` in the TypeScript adapter.
pub fn finance_calculation_run_authorized(facts: &ReadFacts) -> Result<(), Error> {
    if !facts.has_permission {
        return Err(forbidden(
            "FINANCE_PERMISSION_REQUIRED",
            "Finance read permission is required.",
        ));
    }
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(forbidden(
            "PACKAGE_REQUIRED",
            "An accounting product or included foundation is required.",
        ));
    }
    Ok(())
}

/// Renumber plan `?` placeholders to Postgres `$n`. The detail plans
/// carry no `?` inside string literals, so a positional rewrite is
/// exact.
fn postgres_sql(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut position = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            position += 1;
            out.push('$');
            out.push_str(&position.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn parse(value: String) -> Result<Value, Error> {
    serde_json::from_str(&value).map_err(|_| unavailable())
}

/// Execute a plan whose binds are all text (or null), returning every
/// row as one JSON value per row.
async fn json_rows(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Vec<Value>, Error> {
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = format!(
        "SELECT to_jsonb(t)::text FROM ({}) t",
        postgres_sql(plan.sql)
    );
    let mut statement = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        statement = statement.bind(*bind);
    }
    statement
        .fetch_all(&mut *c)
        .await?
        .into_iter()
        .map(parse)
        .collect()
}

/// Execute a plan whose binds are all text (or null), returning the
/// first row as one JSON value when present.
async fn json_first(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Option<Value>, Error> {
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = format!(
        "SELECT to_jsonb(t)::text FROM ({}) t",
        postgres_sql(plan.sql)
    );
    let mut statement = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        statement = statement.bind(*bind);
    }
    statement
        .fetch_optional(&mut *c)
        .await?
        .map(parse)
        .transpose()
}

/// One `JSON.parse(String(run[field]))` step of the TS detail
/// assembly. The `*_json` columns are NOT NULL JSON-valid text, so in
/// practice the field is always a string holding valid JSON; the
/// coercion below keeps the remaining TS outcomes exact (a null
/// field parses from `"null"`, a number or boolean parses from its
/// text form, an object or array stringifies to non-JSON and fails).
fn parse_json_field(row: &serde_json::Map<String, Value>, field: &str) -> Result<Value, Error> {
    let value = row.get(field).ok_or_else(unavailable)?;
    match value {
        Value::Null => Ok(Value::Null),
        Value::String(text) => serde_json::from_str(text).map_err(|_| unavailable()),
        Value::Number(number) => {
            serde_json::from_str(&number.to_string()).map_err(|_| unavailable())
        }
        Value::Bool(flag) => Ok(Value::Bool(*flag)),
        Value::Array(_) | Value::Object(_) => Err(unavailable()),
    }
}

/// Assemble the TS detail object `{ ...run, input, result,
/// explanation, events }`: every run column is retained (including
/// the `*_json` text columns) and the parsed fields plus events are
/// set, replacing any same-named run column exactly like the TS
/// spread-then-assign order.
fn assemble_detail(run: Value, events: Vec<Value>) -> Result<Value, Error> {
    let Value::Object(mut row) = run else {
        return Err(unavailable());
    };
    let input = parse_json_field(&row, "input_json")?;
    let result = parse_json_field(&row, "result_json")?;
    let explanation = parse_json_field(&row, "explanation_json")?;
    row.insert("input".to_owned(), input);
    row.insert("result".to_owned(), result);
    row.insert("explanation".to_owned(), explanation);
    row.insert("events".to_owned(), Value::Array(events));
    Ok(Value::Object(row))
}

/// Calculation-run detail: the run row spread with its parsed
/// input/result/explanation and its events, exactly as the TS
/// `calculationRunDetail` application returned it. A run outside the
/// caller's Company is not found.
pub async fn read_finance_calculation_run_detail(
    c: &mut PgConnection,
    run_id: &str,
    company: &str,
    facts: &ReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    valid_run_id(run_id)?;
    finance_calculation_run_authorized(facts)?;
    let run = json_first(c, RD_ENGINE_CALCULATION_RUN, &[Some(run_id), Some(company)])
        .await?
        .ok_or_else(not_found)?;
    let events = json_rows(c, FINANCE_RD_ENGINE_RUN_EVENTS, &[Some(run_id)]).await?;
    assemble_detail(run, events)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(error: &Error) -> &str {
        match error {
            Error::Business(error) => &error.code,
            Error::Persistence(error) => error.code,
        }
    }

    fn granted() -> ReadFacts {
        ReadFacts {
            has_permission: true,
            purchased: true,
            enforcement_disabled: false,
        }
    }

    #[test]
    fn detail_plans_resolve_with_their_bind_counts() {
        let run_plan = read_statement(RD_ENGINE_CALCULATION_RUN).unwrap();
        assert_eq!(run_plan.bind_count, 2);
        assert_eq!(
            run_plan.sql,
            "SELECT * FROM finance_calculation_runs WHERE id=? AND company_id=?"
        );
        let events_plan = read_statement(FINANCE_RD_ENGINE_RUN_EVENTS).unwrap();
        assert_eq!(events_plan.bind_count, 1);
        assert_eq!(
            events_plan.sql,
            "SELECT * FROM finance_calculation_events WHERE run_id=? ORDER BY version"
        );
    }

    #[test]
    fn postgres_sql_renumbers_both_binds_in_order() {
        assert_eq!(
            postgres_sql("SELECT * FROM finance_calculation_runs WHERE id=? AND company_id=?"),
            "SELECT * FROM finance_calculation_runs WHERE id=$1 AND company_id=$2"
        );
        assert_eq!(postgres_sql("SELECT 1"), "SELECT 1");
    }

    #[test]
    fn validate_scope_rejects_empty_overlong_and_control_facts() {
        assert!(valid_company("company-1").is_ok());
        assert_eq!(
            code(&valid_company("").unwrap_err()),
            "FINANCE_CALCULATION_RUN_UNAVAILABLE"
        );
        assert!(valid_run_id("calc-key-1").is_ok());
        assert_eq!(
            code(&valid_run_id("").unwrap_err()),
            "FINANCE_CALCULATION_RUN_UNAVAILABLE"
        );
        assert_eq!(
            code(&valid_run_id("calc\n1").unwrap_err()),
            "FINANCE_CALCULATION_RUN_UNAVAILABLE"
        );
        let overlong = "x".repeat(201);
        assert_eq!(
            code(&valid_run_id(&overlong).unwrap_err()),
            "FINANCE_CALCULATION_RUN_UNAVAILABLE"
        );
    }

    #[test]
    fn authorize_requires_permission_then_purchase() {
        let denied = finance_calculation_run_authorized(&ReadFacts {
            has_permission: false,
            ..granted()
        })
        .unwrap_err();
        assert_eq!(code(&denied), "FINANCE_PERMISSION_REQUIRED");

        let unpurchased = finance_calculation_run_authorized(&ReadFacts {
            purchased: false,
            ..granted()
        })
        .unwrap_err();
        assert_eq!(code(&unpurchased), "PACKAGE_REQUIRED");

        assert!(
            finance_calculation_run_authorized(&ReadFacts {
                purchased: false,
                enforcement_disabled: true,
                ..granted()
            })
            .is_ok()
        );
        assert!(finance_calculation_run_authorized(&granted()).is_ok());
    }

    #[test]
    fn not_found_carries_the_ts_code_and_message() {
        let error = not_found();
        let Error::Business(error) = error else {
            panic!("expected business error");
        };
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "CALCULATION_NOT_FOUND");
        assert_eq!(error.message, "Calculation run not found.");
    }

    fn run_row() -> Value {
        serde_json::json!({
            "id": "calc-key-1",
            "company_id": "company-1",
            "kind": "allocation",
            "status": "prepared",
            "version": 1,
            "input_json": "{\"total\":\"100.00\",\"weights\":[{\"key\":\"a\",\"weight\":\"1\"}]}",
            "result_json": "{\"allocations\":[{\"key\":\"a\",\"amount\":\"100.00\"}]}",
            "explanation_json": "{\"engine\":\"erpx-deterministic-v1\",\"label\":\"Allocation\",\"humanApprovalRequired\":true}",
        })
    }

    #[test]
    fn assemble_spreads_the_run_and_parses_the_json_fields() {
        let events = vec![serde_json::json!({
            "id": "event-1",
            "run_id": "calc-key-1",
            "version": 1,
            "action": "prepare",
        })];
        let detail = assemble_detail(run_row(), events).unwrap();
        // TS spread retains every run column, *_json text included.
        assert_eq!(
            detail.get("input_json").and_then(Value::as_str),
            Some("{\"total\":\"100.00\",\"weights\":[{\"key\":\"a\",\"weight\":\"1\"}]}")
        );
        assert_eq!(
            detail.get("input"),
            Some(&serde_json::json!({
                "total": "100.00",
                "weights": [{"key": "a", "weight": "1"}],
            }))
        );
        assert_eq!(
            detail.get("result"),
            Some(&serde_json::json!({
                "allocations": [{"amount": "100.00", "key": "a"}],
            }))
        );
        assert_eq!(
            detail
                .get("explanation")
                .and_then(|value| value.get("engine")),
            Some(&Value::String("erpx-deterministic-v1".to_owned()))
        );
        assert_eq!(
            detail.get("events"),
            Some(&serde_json::json!([{
                "action": "prepare",
                "id": "event-1",
                "run_id": "calc-key-1",
                "version": 1,
            }]))
        );
        assert_eq!(
            detail.get("status").and_then(Value::as_str),
            Some("prepared")
        );
    }

    #[test]
    fn assemble_replaces_same_named_columns_like_ts_spread_then_assign() {
        let mut row = run_row();
        row.as_object_mut()
            .unwrap()
            .insert("input".to_owned(), Value::String("stale".to_owned()));
        row.as_object_mut()
            .unwrap()
            .insert("events".to_owned(), Value::String("stale".to_owned()));
        let detail = assemble_detail(row, Vec::new()).unwrap();
        assert!(detail.get("input").unwrap().is_object());
        assert_eq!(detail.get("events"), Some(&Value::Array(Vec::new())));
    }

    #[test]
    fn assemble_rejects_non_object_rows_and_unparseable_json_fields() {
        assert_eq!(
            code(&assemble_detail(Value::Null, Vec::new()).unwrap_err()),
            "FINANCE_CALCULATION_RUN_UNAVAILABLE"
        );
        let mut bad_text = run_row();
        bad_text
            .as_object_mut()
            .unwrap()
            .insert("input_json".to_owned(), Value::String("oops".to_owned()));
        assert_eq!(
            code(&assemble_detail(bad_text, Vec::new()).unwrap_err()),
            "FINANCE_CALCULATION_RUN_UNAVAILABLE"
        );
        let mut missing = run_row();
        missing.as_object_mut().unwrap().remove("result_json");
        assert_eq!(
            code(&assemble_detail(missing, Vec::new()).unwrap_err()),
            "FINANCE_CALCULATION_RUN_UNAVAILABLE"
        );
        let mut object_field = run_row();
        object_field.as_object_mut().unwrap().insert(
            "explanation_json".to_owned(),
            serde_json::json!({"engine": "x"}),
        );
        assert_eq!(
            code(&assemble_detail(object_field, Vec::new()).unwrap_err()),
            "FINANCE_CALCULATION_RUN_UNAVAILABLE"
        );
    }

    #[test]
    fn parse_json_field_mirrors_ts_string_coercion() {
        let null_row: serde_json::Map<String, Value> =
            serde_json::from_str(r#"{"input_json":null}"#).unwrap();
        assert_eq!(
            parse_json_field(&null_row, "input_json").unwrap(),
            Value::Null
        );
        let number_row: serde_json::Map<String, Value> =
            serde_json::from_str(r#"{"input_json":42}"#).unwrap();
        assert_eq!(
            parse_json_field(&number_row, "input_json").unwrap(),
            serde_json::json!(42)
        );
        let bool_row: serde_json::Map<String, Value> =
            serde_json::from_str(r#"{"input_json":true}"#).unwrap();
        assert_eq!(
            parse_json_field(&bool_row, "input_json").unwrap(),
            Value::Bool(true)
        );
    }
}
