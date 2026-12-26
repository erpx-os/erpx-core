//! Native Finance period close-check snapshot command.
//!
//! Owner successor of the retained TS chain
//! `application/engines.ts` (`snapshotCloseChecks`) over
//! `adapters/finance-engines.ts` (`snapshotCloseChecks` wrapper +
//! `commitCloseSnapshot` port) for
//! `POST .../finance/periods/{id}/close-checks` (200). The reads
//! execute the registered plans `finance_rd_engine_period`,
//! `finance_rd_engine_close_draft_journals`,
//! `finance_rd_engine_close_draft_invoices`,
//! `finance_rd_engine_close_unmatched_bank` and
//! `finance_rd_engine_close_unapproved_calculations` verbatim on
//! the caller's serializable unit (landed GET-owner shape). The
//! fifth check, `open-manufacturing`, has no registered plan in
//! TS: the adapter reads it through the native period-close
//! workspace HTTP transport (`nativePeriodCloseReadiness`). This
//! owner executes the landed period-close readiness count SQL
//! (`SELECT COUNT(*) FROM manufacturing_orders WHERE company_id=$1
//! AND status IN ('reserved','in_progress','awaiting_qc')`,
//! `adapters/period_close.rs` readiness) on the same unit instead
//! (REPORT D-openmfg).
//!
//! Write shape: one `finance_close_check` insert per check with
//! typed binds on the caller's unit using the exact admitted
//! statement SQL from `modules/collaboration/server/src/adapters/
//! notification_statement.rs` (`finance_close_check` kind,
//! `ON CONFLICT(period_id,check_key,source_version) DO NOTHING`),
//! then the workflow receipt envelope committed through the
//! admitted `finance_command_receipt` kind with the retained TS
//! `nativeFinanceCommandCommit` values
//! `[operation, recordId, version, userId, now, command, receipt,
//! key]` (landed C2/C3/C5 shape). The source version is the TS
//! `digest` input byte-for-byte (`SHA-256` over
//! `JSON.stringify({periodId, version, values})` with values in
//! `{key, count, status}` order) so a re-snapshot of unchanged
//! facts recomputes the same `source_version`; cross-cutover
//! parity is probed before pinning (REPORT W-E4-HASH).
//! Composition owns the session, the `finance.write` permission,
//! the `finance.close` purchase decision (explicit capability in
//! the TS wrapper, settle-existing) and the serializable unit;
//! this module rechecks the decided facts and the Company scope
//! through its row reads. Calculation-run digits it consumes ride
//! the landed calculation-runs owner surface (assumed base, see
//! lane REPORT): the unapproved-calculations count reads
//! `finance_calculation_runs` rows directly and needs no
//! calculation helper at runtime.
use super::finance_billing_correction_command::{fresh_id, sha256_hex};
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use erpx_platform_runtime_server::public::postgres::{
    PersistenceError, PgTransactionError,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row};

pub(crate) type Error = PgTransactionError<BusinessError>;

const RECEIPT_KIND: &str = "finance_command_receipt";
const SNAPSHOT_OPERATION: &str = "finance.close.check";

/// Organization-id actor for the owner fingerprint. Carries no
/// session proof.
#[derive(Clone, Debug)]
pub struct FinancePeriodCloseCheckCommandActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Option<Value>,
    pub iam: Option<Value>,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub person_user_ids: Vec<String>,
}

/// Facts composition already proved: the `finance.write` grant
/// and the purchase decision (`withFinancePurchasedCommand`,
/// explicit `finance.close`, settle-existing). When package
/// enforcement is disabled the purchase fact is ignored, exactly
/// like the TS boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinancePeriodCloseCheckCommandFacts {
    pub has_write_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// One close-check value (`CloseCheck` in `domain/engines.ts`):
/// a count plus its pass/block status.
#[derive(Clone, Debug, Serialize)]
pub struct CloseCheckValue {
    pub key: String,
    pub count: i64,
    pub status: String,
}

/// Snapshot result (`snapshotCloseChecks` output in
/// `application/engines.ts`).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FinancePeriodCloseCheckResult {
    pub period_id: String,
    pub source_version: String,
    pub checks: Vec<CloseCheckValue>,
    pub ready: bool,
}

struct PeriodRow {
    close_version: i64,
    start_date: String,
    end_date: String,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_PERIOD_CLOSE_CHECK_COMMAND_UNAVAILABLE",
        "The period close check command is unavailable.",
    )
    .into()
}

fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

fn rule(status: u16, code: &'static str, message: &'static str) -> Error {
    let kind = if status == 403 {
        FailureKind::Forbidden
    } else if status == 404 {
        FailureKind::NotFound
    } else if status == 409 {
        FailureKind::Conflict
    } else {
        FailureKind::InvalidInput
    };
    BusinessError::new(kind, code, message).into()
}

fn permission_required() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
    .into()
}

fn package_required() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "An accounting product or included foundation is required.",
    )
    .into()
}

fn idempotency_conflict() -> Error {
    conflict(
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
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

/// Snapshot lock for every table this command reads or writes,
/// including `manufacturing_orders` for the open-manufacturing
/// count and `finance_close_checks` for the snapshot inserts
/// (landed SHARE shape; the writes ride the same unit).
pub async fn lock_finance_period_close_check_command_sources(
    c: &mut PgConnection,
) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_periods,finance_journals,finance_invoices,finance_bank_transactions,finance_calculation_runs,finance_close_checks,manufacturing_orders IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn optional_string(value: &Option<String>) -> String {
    value.as_ref().map_or_else(|| "null".to_owned(), |text| json_string(text))
}

fn fingerprint(
    actor: &FinancePeriodCloseCheckCommandActor,
    operation: &str,
    record_id: &str,
    input_json: &str,
) -> String {
    let authority = actor
        .authority
        .as_ref()
        .map_or_else(String::new, |value| format!(",\"authority\":{value}"));
    sha256_hex(&format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":{}{},\"company\":{},\"branch\":{},\"department\":{},\"operation\":{},\"recordId\":{},\"input\":{}}}",
        json_string(&actor.user_id),
        json_string(&actor.assignment_id),
        json_string(&actor.role),
        authority,
        json_string(&actor.company_id),
        optional_string(&actor.branch_id),
        optional_string(&actor.department_id),
        json_string(operation),
        json_string(record_id),
        input_json,
    ))
}

fn authority_value(actor: &FinancePeriodCloseCheckCommandActor) -> Value {
    let mut authority = serde_json::Map::new();
    authority.insert("role".to_owned(), json!(actor.role));
    authority.insert("assignmentId".to_owned(), json!(actor.assignment_id));
    if let Some(iam) = &actor.iam {
        authority.insert("iam".to_owned(), iam.clone());
    }
    if let Some(Value::Object(fields)) = &actor.authority {
        for (key, value) in fields {
            authority.insert(key.clone(), value.clone());
        }
    }
    authority.insert("companyId".to_owned(), json!(actor.company_id));
    authority.insert(
        "branchId".to_owned(),
        actor.branch_id.clone().map_or(Value::Null, Value::String),
    );
    authority.insert(
        "departmentId".to_owned(),
        actor
            .department_id
            .clone()
            .map_or(Value::Null, Value::String),
    );
    Value::Object(authority)
}

/// TS gate order: purchase (wrapper) before permission
/// (application `authorize`), enforcement-disabled ignores the
/// purchase fact exactly like the TS boundary.
fn authorize_snapshot(facts: &FinancePeriodCloseCheckCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    Ok(())
}

fn actor_coherent(actor: &FinancePeriodCloseCheckCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

fn valid_period_id(period_id: &str) -> bool {
    !period_id.is_empty()
        && period_id.encode_utf16().count() <= 200
        && period_id.chars().all(|ch| !ch.is_control())
}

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

fn plan_sql(kind: &str, binds: usize) -> Result<String, Error> {
    let plan = super::native_finance_read_sql::read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds {
        return Err(unavailable());
    }
    Ok(postgres_sql(plan.sql))
}

struct ReceiptRow {
    operation: String,
    request_hash: String,
    record_id: String,
    result_json: String,
}

async fn read_receipt(
    c: &mut PgConnection,
    command: &CommandKey,
) -> Result<Option<ReceiptRow>, Error> {
    let saved = sqlx::query(
        "SELECT operation,request_hash,record_id,result_json FROM command_receipts \
         WHERE command_id=$1 FOR UPDATE",
    )
    .bind(command.as_str())
    .fetch_optional(&mut *c)
    .await?;
    saved
        .map(|row| {
            Ok(ReceiptRow {
                operation: row.try_get("operation")?,
                request_hash: row.try_get("request_hash")?,
                record_id: row.try_get("record_id")?,
                result_json: row
                    .try_get::<Option<String>, _>("result_json")?
                    .ok_or_else(unavailable)?,
            })
        })
        .transpose()
}

/// Snapshot replay (TS `replayCommand` inside
/// `nativeFinanceCommandCommit`): the stored receipt wins when
/// operation and fingerprint (over the `{periodId}` input) match.
async fn replay_stored(
    c: &mut PgConnection,
    actor: &FinancePeriodCloseCheckCommandActor,
    command: &CommandKey,
    operation: &str,
    input_json: &str,
) -> Result<Option<String>, Error> {
    let Some(receipt) = read_receipt(c, command).await? else {
        return Ok(None);
    };
    let expected = fingerprint(actor, operation, &receipt.record_id, input_json);
    if receipt.operation != operation || receipt.request_hash != expected {
        return Err(idempotency_conflict());
    }
    Ok(Some(receipt.result_json))
}

struct ReceiptCommit<'a, T> {
    operation: &'a str,
    record_id: &'a str,
    version: i64,
    request_hash: &'a str,
    command: &'a CommandKey,
    now: i64,
    result: &'a T,
}

async fn commit_receipt<T>(
    c: &mut PgConnection,
    actor: &FinancePeriodCloseCheckCommandActor,
    input: ReceiptCommit<'_, T>,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let ReceiptCommit {
        operation,
        record_id,
        version,
        request_hash,
        command,
        now,
        result,
    } = input;
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let expected = serde_json::to_value(result).map_err(|_| unavailable())?;
    let mut repository = PgFinanceOwnerWriteRepository::new(&mut *c, company);
    {
        let envelope = repository.envelope_mut();
        envelope.operation = Some(operation.to_owned());
        envelope.record_id = Some(record_id.to_owned());
        envelope.request_hash = Some(request_hash.to_owned());
        envelope.result = Some(expected.clone());
        envelope.authority = Some(authority_value(actor));
    }
    let values = vec![
        json!(operation),
        json!(record_id),
        json!(version.to_string()),
        json!(actor.user_id),
        json!(now.to_string()),
        json!("command"),
        json!("receipt"),
        json!(command.as_str()),
    ];
    let outcome = execute_command(RECEIPT_KIND, values, command.as_str(), now, &mut repository)
        .await
        .map_err(Error::from)?;
    if outcome.result.as_ref() != Some(&expected) {
        return Err(unavailable());
    }
    Ok(result.clone())
}

async fn get_period(
    c: &mut PgConnection,
    company: &str,
    period_id: &str,
) -> Result<Option<PeriodRow>, Error> {
    let sql = plan_sql("finance_rd_engine_period", 2)?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(period_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(PeriodRow {
            close_version: row.try_get("close_version")?,
            start_date: row.try_get("start_date")?,
            end_date: row.try_get("end_date")?,
        })
    })
    .transpose()
}

/// One registered count plan executed verbatim (TS
/// `nativeFinanceReadScalarFirst(..., "n") ?? 0`).
async fn close_count(
    c: &mut PgConnection,
    kind: &str,
    binds: &[&str],
) -> Result<i64, Error> {
    let sql = plan_sql(kind, binds.len())?;
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        query = query.bind(*bind);
    }
    let row = query.fetch_one(&mut *c).await?;
    Ok(row.try_get::<i64, _>("n")?)
}

/// Open-manufacturing count: the landed period-close readiness
/// SQL on this unit (see module doc, REPORT D-openmfg).
async fn open_manufacturing_count(
    c: &mut PgConnection,
    company: &str,
) -> Result<i64, Error> {
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM manufacturing_orders WHERE company_id=$1 AND status IN ('reserved','in_progress','awaiting_qc')",
    )
    .bind(company)
    .fetch_one(&mut *c)
    .await?;
    Ok(count)
}

/// `JSON.stringify(check)` for one check value, in the TS
/// `{key, count, status}` construction order (`detail_json`).
fn close_check_detail_json(check: &CloseCheckValue) -> String {
    format!(
        "{{\"key\":{},\"count\":{},\"status\":{}}}",
        json_string(&check.key),
        check.count,
        json_string(&check.status),
    )
}

/// TS `digest({periodId, version: period.close_version, values})`
/// input, byte-for-byte (`JSON.stringify`, no spaces).
fn close_checks_digest_input(
    period_id: &str,
    close_version: i64,
    checks: &[CloseCheckValue],
) -> String {
    let mut values = String::from("[");
    for (index, check) in checks.iter().enumerate() {
        if index > 0 {
            values.push(',');
        }
        values.push_str(&close_check_detail_json(check));
    }
    values.push(']');
    format!(
        "{{\"periodId\":{},\"version\":{},\"values\":{}}}",
        json_string(period_id),
        close_version,
        values,
    )
}

fn parse_stored_result(raw: &str) -> Result<FinancePeriodCloseCheckResult, Error> {
    let value: Value = serde_json::from_str(raw).map_err(|_| unavailable())?;
    let object = value.as_object().ok_or_else(unavailable)?;
    let period_id = object
        .get("periodId")
        .and_then(Value::as_str)
        .ok_or_else(unavailable)?
        .to_owned();
    let source_version = object
        .get("sourceVersion")
        .and_then(Value::as_str)
        .ok_or_else(unavailable)?
        .to_owned();
    let raw_checks = object
        .get("checks")
        .and_then(Value::as_array)
        .ok_or_else(unavailable)?;
    let mut checks = Vec::with_capacity(raw_checks.len());
    for raw_check in raw_checks {
        let check = raw_check.as_object().ok_or_else(unavailable)?;
        checks.push(CloseCheckValue {
            key: check
                .get("key")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            count: check
                .get("count")
                .and_then(Value::as_i64)
                .ok_or_else(unavailable)?,
            status: check
                .get("status")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
        });
    }
    let ready = object
        .get("ready")
        .and_then(Value::as_bool)
        .ok_or_else(unavailable)?;
    Ok(FinancePeriodCloseCheckResult {
        period_id,
        source_version,
        checks,
        ready,
    })
}

/// Snapshot the five period close checks (`snapshotCloseChecks`).
/// TS order is preserved exactly: authorize, period read (404),
/// counts, digest, replay inside the commit, then one insert per
/// check and the receipt. There is no request body and no
/// self-review or version guard in the retained chain.
pub async fn snapshot_period_close_checks(
    c: &mut PgConnection,
    actor: &FinancePeriodCloseCheckCommandActor,
    facts: &FinancePeriodCloseCheckCommandFacts,
    command: &CommandKey,
    period_id: &str,
    now: i64,
) -> Result<FinancePeriodCloseCheckResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) || !valid_period_id(period_id) {
        return Err(unavailable());
    }
    authorize_snapshot(facts)?;
    let period = get_period(c, &actor.company_id, period_id)
        .await?
        .ok_or_else(|| {
            rule(
                404,
                "PERIOD_NOT_FOUND",
                "Accounting period not found.",
            )
        })?;
    let draft_journals = close_count(
        c,
        "finance_rd_engine_close_draft_journals",
        &[&actor.company_id, period_id],
    )
    .await?;
    let draft_invoices = close_count(
        c,
        "finance_rd_engine_close_draft_invoices",
        &[&actor.company_id, &period.start_date, &period.end_date],
    )
    .await?;
    let unmatched_bank = close_count(
        c,
        "finance_rd_engine_close_unmatched_bank",
        &[&actor.company_id, &period.start_date, &period.end_date],
    )
    .await?;
    let open_manufacturing = open_manufacturing_count(c, &actor.company_id).await?;
    let unapproved_calculations = close_count(
        c,
        "finance_rd_engine_close_unapproved_calculations",
        &[&actor.company_id, period_id],
    )
    .await?;
    let raw = [
        ("draft-journals", draft_journals),
        ("draft-invoices", draft_invoices),
        ("unmatched-bank", unmatched_bank),
        ("open-manufacturing", open_manufacturing),
        ("unapproved-calculations", unapproved_calculations),
    ];
    let checks: Vec<CloseCheckValue> = raw
        .iter()
        .map(|(key, count)| CloseCheckValue {
            key: (*key).to_owned(),
            count: *count,
            status: if *count != 0 { "block" } else { "pass" }.to_owned(),
        })
        .collect();
    let ready = checks.iter().all(|check| check.status == "pass");
    let source_version = sha256_hex(&close_checks_digest_input(
        period_id,
        period.close_version,
        &checks,
    ));
    let result = FinancePeriodCloseCheckResult {
        period_id: period_id.to_owned(),
        source_version: source_version.clone(),
        checks,
        ready,
    };
    let input_json = format!("{{\"periodId\":{}}}", json_string(period_id));
    if let Some(raw_stored) = replay_stored(c, actor, command, SNAPSHOT_OPERATION, &input_json)
        .await?
    {
        return parse_stored_result(&raw_stored);
    }
    // One admitted `finance_close_check` insert per check, in TS
    // array order. A replayed snapshot (same source version) has
    // already returned above; the conflict arm only absorbs a
    // same-facts snapshot committed under a different key.
    for check in &result.checks {
        let id = fresh_id(c).await?;
        sqlx::query(
            "INSERT INTO finance_close_checks(id,company_id,period_id,check_key,source_version,status,count_value,detail_json,checked_at,checked_by) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT(period_id,check_key,source_version) DO NOTHING",
        )
        .bind(&id)
        .bind(&actor.company_id)
        .bind(period_id)
        .bind(&check.key)
        .bind(&source_version)
        .bind(&check.status)
        .bind(check.count)
        .bind(close_check_detail_json(check))
        .bind(now)
        .bind(&actor.user_id)
        .execute(&mut *c)
        .await?;
    }
    let request_hash = fingerprint(actor, SNAPSHOT_OPERATION, period_id, &input_json);
    commit_receipt(
        c,
        actor,
        ReceiptCommit {
            operation: SNAPSHOT_OPERATION,
            record_id: period_id,
            version: period.close_version,
            request_hash: &request_hash,
            command,
            now,
            result: &result,
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> FinancePeriodCloseCheckCommandActor {
        FinancePeriodCloseCheckCommandActor {
            user_id: "closer".to_owned(),
            assignment_id: "assignment".to_owned(),
            role: "finance_operator".to_owned(),
            authority: None,
            iam: None,
            company_id: "company".to_owned(),
            branch_id: None,
            department_id: None,
            person_user_ids: vec![],
        }
    }

    fn facts() -> FinancePeriodCloseCheckCommandFacts {
        FinancePeriodCloseCheckCommandFacts {
            has_write_permission: true,
            purchased: true,
            enforcement_disabled: false,
        }
    }

    fn business_code(error: &Error) -> &str {
        match error {
            Error::Business(error) => &error.code,
            Error::Persistence(_) => "PERSISTENCE",
        }
    }

    #[test]
    fn authorize_checks_purchase_before_permission() {
        let denied = FinancePeriodCloseCheckCommandFacts {
            purchased: false,
            ..facts()
        };
        assert_eq!(
            business_code(&authorize_snapshot(&denied).unwrap_err()),
            "PACKAGE_REQUIRED"
        );
        let no_write = FinancePeriodCloseCheckCommandFacts {
            has_write_permission: false,
            ..facts()
        };
        assert_eq!(
            business_code(&authorize_snapshot(&no_write).unwrap_err()),
            "PERMISSION_REQUIRED"
        );
        assert!(authorize_snapshot(&facts()).is_ok());
        let disabled = FinancePeriodCloseCheckCommandFacts {
            purchased: false,
            enforcement_disabled: true,
            ..facts()
        };
        assert!(authorize_snapshot(&disabled).is_ok());
    }

    #[test]
    fn digest_input_matches_ts_json_stringify() {
        let checks = vec![
            CloseCheckValue {
                key: "draft-journals".to_owned(),
                count: 0,
                status: "pass".to_owned(),
            },
            CloseCheckValue {
                key: "unmatched-bank".to_owned(),
                count: 2,
                status: "block".to_owned(),
            },
        ];
        assert_eq!(
            close_checks_digest_input("period-1", 3, &checks),
            "{\"periodId\":\"period-1\",\"version\":3,\"values\":[{\"key\":\"draft-journals\",\"count\":0,\"status\":\"pass\"},{\"key\":\"unmatched-bank\",\"count\":2,\"status\":\"block\"}]}"
        );
        assert_eq!(
            close_check_detail_json(&checks[1]),
            "{\"key\":\"unmatched-bank\",\"count\":2,\"status\":\"block\"}"
        );
    }

    #[test]
    fn coherent_actor_and_period_id_gates() {
        assert!(actor_coherent(&actor()));
        let mut blank = actor();
        blank.user_id = String::new();
        assert!(!actor_coherent(&blank));
        assert!(valid_period_id("period-1"));
        assert!(!valid_period_id(""));
        assert!(!valid_period_id("bad\nid"));
    }
}




