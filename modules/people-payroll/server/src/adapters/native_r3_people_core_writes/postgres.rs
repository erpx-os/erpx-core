//! sqlx execution of the seven people core writes (Table D D28-D34).
//! This is the only layer that executes SQL for these operations: the
//! retained `people_payroll_stmt_*` writes, `people_payroll_rd_*`
//! reads, `pp_guard_*` conditions, the organization graph snapshot
//! pair, the roster reads, the identity revocation, the workflow
//! decision-evidence insert and the finance money-snapshot insert are
//! rendered verbatim from their owner registries and executed on the
//! caller's transaction. No TypeScript SQL remains for this slice.

use super::application::{
    CoreWriteFuture, CoreWriteStore, CoreWrites, FinishRequest, InsertCompensation,
    InsertEngagement, InsertPerson, assign_pay_group, create_compensation, create_engagement,
    create_pay_group, create_person, transition_compensation, transition_engagement,
};
use super::domain::{
    AssignPayGroupInput, CompensationScopedRow, CoreWriteActor, CreateCompensationInput,
    CreateEngagementInput, CreatePayGroupInput, CreatePersonInput, EngagementScopedRow,
    EngagementUserRow, ReceiptRow, RosterPerson, RosterPosition, TransitionCompensationInput,
    TransitionEngagementInput, unavailable, unprocessable,
};
use crate::adapters::native_command_sql::statement;
use crate::adapters::native_guard_sql::guard_statement;
use crate::adapters::native_read_sql::{RD_ORG_ENGAGEMENT_ACTIVE_LEVEL_ABSENT, read_statement};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// `people_payroll_stmt_5` verbatim (owner command registry).
pub const SQL_CREATE_PERSON: &str = r#"INSERT INTO hr_people(id,user_id,company_id,legal_name,preferred_name,email,phone,country_code,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)"#;
/// `people_payroll_stmt_6` verbatim.
pub const SQL_CREATE_ENGAGEMENT: &str = r#"INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,job_title,currency,pay_group_id,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17)"#;
/// `people_payroll_stmt_7` verbatim.
pub const SQL_CREATE_COMPENSATION: &str = r#"INSERT INTO hr_compensation_revisions(id,engagement_id,effective_from,effective_to,pay_frequency,base_amount_minor,hourly_rate_minor,daily_rate_minor,standard_daily_hours,expected_hours,currency,components_json,status,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,'draft',$13,$14,$15)"#;
/// `people_payroll_stmt_8` verbatim.
pub const SQL_ASSIGN_PAY_GROUP: &str =
    r#"UPDATE hr_engagements SET pay_group_id=$1,version=version+1,updated_at=$2 WHERE id=$3"#;
/// `people_payroll_stmt_9` verbatim.
pub const SQL_UPDATE_COMPENSATION: &str = r#"UPDATE hr_compensation_revisions SET status=$1,approved_by=$2,version=version+1,updated_at=$3 WHERE id=$4"#;
/// `people_payroll_stmt_10` verbatim.
pub const SQL_UPDATE_ENGAGEMENT: &str = r#"UPDATE hr_engagements SET status=$1,end_date=CASE WHEN $2='ended' THEN $3 ELSE end_date END,version=version+1,updated_at=$4 WHERE id=$5"#;
/// `people_payroll_stmt_11` verbatim.
pub const SQL_SYNC_EMPLOYEE: &str = r#"UPDATE employees SET status=CASE WHEN EXISTS(SELECT 1 FROM hr_engagements WHERE person_id=$1 AND status='active') THEN 'active' ELSE 'inactive' END WHERE person_id=$2"#;
/// `people_payroll_stmt_16` verbatim.
pub const SQL_CREATE_PAY_GROUP: &str = r#"INSERT INTO hr_pay_groups(id,company_id,name,country_code,currency,frequency,timezone,overtime_multiplier_bps,proration_method,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)"#;
/// `people_payroll_stmt_4` verbatim.
pub const SQL_HR_RECEIPT: &str = r#"INSERT INTO hr_command_receipts(command_id,operation,request_hash,result_json,created_at) VALUES($1,$2,$3,$4,$5)"#;
/// `wf_native_payroll_owner_facts_11` verbatim (workflow owner registry).
pub const SQL_DECISION_EVIDENCE: &str = "INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)";
/// `money_snapshot_insert` verbatim (finance owner registry).
pub const SQL_MONEY_SNAPSHOT: &str = "INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)";
/// `w_owner_revoke_engagement` verbatim (identity-access owner registry).
pub const SQL_REVOKE_ASSIGNMENTS: &str = r#"UPDATE assignments SET revoked_at=$1,version=version+1 WHERE user_id=$2 AND company_id=$3 AND revoked_at IS NULL AND NOT EXISTS(SELECT 1 FROM (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) hr_engagements WHERE person_id=$4 AND status='active')"#;
/// `org_read_organization_graph` verbatim (organization owner registry).
pub const SQL_ORG_GRAPH_SNAPSHOT: &str = r#"SELECT jsonb_build_object(
 'people',(SELECT jsonb_agg(p.snapshot ORDER BY p.id) FROM (SELECT person.id,person.company_id,to_jsonb(person) snapshot FROM hr_people person) p WHERE p.company_id=$1),
 'engagements',(SELECT jsonb_agg(e.snapshot ORDER BY e.id) FROM (SELECT engagement.id,engagement.company_id,to_jsonb(engagement) snapshot FROM hr_engagements engagement) e WHERE e.company_id=$2),
 'positions',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM organization_positions p WHERE p.company_id=$3),
 'levels',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM staff_levels l WHERE l.company_id=$4),
 'nodes',(SELECT jsonb_agg(to_jsonb(n) ORDER BY n.id) FROM organization_nodes n WHERE n.company_id=$5)
)::text snapshot"#;
/// `org_guard_organization_graph` condition verbatim.
pub const SQL_ORG_GRAPH_GUARD: &str = r#"((SELECT jsonb_build_object(
 'people',(SELECT jsonb_agg(p.snapshot ORDER BY p.id) FROM (SELECT person.id,person.company_id,to_jsonb(person) snapshot FROM hr_people person) p WHERE p.company_id=?),
 'engagements',(SELECT jsonb_agg(e.snapshot ORDER BY e.id) FROM (SELECT engagement.id,engagement.company_id,to_jsonb(engagement) snapshot FROM hr_engagements engagement) e WHERE e.company_id=?),
 'positions',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM organization_positions p WHERE p.company_id=?),
 'levels',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM staff_levels l WHERE l.company_id=?),
 'nodes',(SELECT jsonb_agg(to_jsonb(n) ORDER BY n.id) FROM organization_nodes n WHERE n.company_id=?)
)::text snapshot)::jsonb = ?::jsonb)"#;
/// `org_readrosterpeople` verbatim (organization roster registry).
pub const SQL_ROSTER_PEOPLE: &str = "SELECT p.id person_id,p.user_id,p.legal_name,p.email,p.version::bigint person_version, p.status person_status,e.id engagement_id,e.version::bigint engagement_version, e.company_id,e.branch_id,e.department_id,e.position_id,e.manager_person_id, e.level_id,l.level_number::bigint level_number,l.name level_name,e.status, e.start_date,e.end_date,e.job_title FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id LEFT JOIN staff_levels l ON l.id=e.level_id AND l.company_id=e.company_id AND l.active=1 WHERE p.company_id=$1 AND p.merged_into_id IS NULL AND p.status<>'archived' AND e.worker_type='employee' AND e.status<>'ended' ORDER BY p.legal_name,e.id";
/// `org_readrosterpositions` verbatim.
pub const SQL_ROSTER_POSITIONS: &str = "SELECT p.id,p.company_id,p.branch_id,p.department_id,p.title,p.level_id, p.reports_to_position_id,p.requirements, p.is_ceo::bigint is_ceo,p.roster_required::bigint roster_required, p.active::bigint active,p.version::bigint version, l.level_number::bigint level_number FROM organization_positions p JOIN staff_levels l ON l.id=p.level_id AND l.company_id=p.company_id WHERE p.company_id=$1 ORDER BY l.level_number,p.title,p.id";
/// `org_read_level_number` verbatim.
pub const SQL_LEVEL_NUMBER: &str =
    "SELECT level_number FROM staff_levels WHERE company_id=$1 AND id=$2 AND active=1";
/// Company currency-scale read (finance `ports.scale` table).
pub const SQL_COMPANY_SCALE: &str =
    "SELECT scale::bigint FROM company_currency_scales WHERE company_id=$1 AND currency=$2";
/// Company FX-rate list read (finance `companyRates` table rows).
pub const SQL_COMPANY_RATES: &str = "SELECT id,currency,effective_date::text AS effective_date,currency_per_usd::text AS currency_per_usd,confirmed_at::bigint AS confirmed_at FROM company_fx_rates WHERE company_id=$1";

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
    statement(kind)
        .map(|found| found.sql)
        .ok_or_else(unavailable)
}

fn read_sql(kind: &str) -> Result<String, BusinessError> {
    read_statement(kind)
        .map(|found| renumber(found.sql))
        .ok_or_else(unavailable)
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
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

fn bind_value<'q>(
    query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    value: &Value,
) -> sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments> {
    match value {
        Value::Null => query.bind(None::<String>),
        Value::Bool(flag) => query.bind(*flag),
        Value::String(text) => query.bind(text.clone()),
        Value::Number(number) => match number.as_i64() {
            Some(int) => query.bind(int),
            None => query.bind(number.as_f64().unwrap_or(0.0)),
        },
        other => query.bind(other.to_string()),
    }
}

// ---- finance money snapshot (scale, rates, conversion) --------------------

#[derive(Clone, Debug)]
struct ManualRate {
    id: String,
    currency: String,
    effective_date: String,
    currency_per_usd: String,
    confirmed_at: i64,
}

fn currency_catalogue() -> &'static BTreeMap<String, Option<i64>> {
    static CATALOGUE: OnceLock<BTreeMap<String, Option<i64>>> = OnceLock::new();
    CATALOGUE.get_or_init(|| {
        let text = include_str!("../../../../../../platform/catalogue/src/iso-4217-current.json");
        let parsed: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let mut map = BTreeMap::new();
        if let Some(items) = parsed.get("currencies").and_then(Value::as_array) {
            for item in items {
                if let (Some(code), scale) = (
                    item.get("code").and_then(Value::as_str),
                    item.get("scale").and_then(Value::as_i64),
                ) {
                    map.insert(code.to_owned(), scale);
                }
            }
        }
        map
    })
}

/// `decimalUnits(value, 18)` (`platform/contracts/src/company-money.ts`).
fn decimal_units_18(value: &str) -> Result<num_bigint::BigInt, BusinessError> {
    use num_bigint::BigInt;
    let text = value.trim();
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (whole, frac) = match digits.split_once('.') {
        Some((whole, frac)) => (whole, frac),
        None => (digits, ""),
    };
    if whole.is_empty()
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !frac.bytes().all(|b| b.is_ascii_digit())
        || frac.len() > 18
    {
        return Err(unavailable());
    }
    let mut frac_padded = frac.to_owned();
    while frac_padded.len() < 18 {
        frac_padded.push('0');
    }
    let mut scaled = format!("{whole}{frac_padded}");
    while scaled.len() > 1 && scaled.starts_with('0') {
        scaled.remove(0);
    }
    let units: BigInt = scaled.parse().map_err(|_| unavailable())?;
    Ok(if negative { -units } else { units })
}

fn divide_rounded(
    numerator: &num_bigint::BigInt,
    denominator: &num_bigint::BigInt,
) -> Result<num_bigint::BigInt, BusinessError> {
    use num_bigint::BigInt;
    use num_traits::{Signed, Zero};
    if *denominator <= BigInt::zero() {
        return Err(unavailable());
    }
    let negative = numerator.is_negative();
    let absolute = numerator.abs();
    let half = denominator.clone() / BigInt::from(2);
    let rounded = (absolute + half) / denominator.clone();
    Ok(if negative { -rounded } else { rounded })
}

/// `resolveRate` (`platform/contracts/src/company-money.ts:53`): dated
/// match wins, else latest confirmed. Id tie-break is byte order where
/// the retained JS uses locale order (documented deviation). Returns
/// `(rate_id, currency_per_usd, used_latest_fallback)`; USD resolves to
/// the synthetic `("1")` quote with an empty id.
fn resolve_rate(
    rates: &[ManualRate],
    currency: &str,
    date: &str,
) -> Option<(String, String, bool)> {
    if currency == "USD" {
        return Some((String::new(), "1".to_owned(), false));
    }
    let mut matches: Vec<&ManualRate> = rates
        .iter()
        .filter(|rate| rate.currency == currency)
        .collect();
    if matches.is_empty() {
        return None;
    }
    matches.sort_by(|a, b| {
        b.effective_date
            .cmp(&a.effective_date)
            .then(b.confirmed_at.cmp(&a.confirmed_at))
            .then(b.id.cmp(&a.id))
    });
    if let Some(dated) = matches
        .iter()
        .find(|rate| rate.effective_date.as_str() <= date)
    {
        return Some((dated.id.clone(), dated.currency_per_usd.clone(), false));
    }
    let mut by_confirmed = matches.clone();
    by_confirmed.sort_by_key(|rate| std::cmp::Reverse(rate.confirmed_at));
    by_confirmed
        .first()
        .map(|rate| (rate.id.clone(), rate.currency_per_usd.clone(), true))
}

async fn pg_date(
    connection: &mut PgConnection,
    text: &str,
) -> Result<sqlx::types::time::Date, BusinessError> {
    let row = sqlx::query("SELECT $1::date AS d")
        .bind(text)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| db_error())?;
    row.try_get::<sqlx::types::time::Date, _>("d")
        .map_err(|_| db_error())
}

fn scale_mismatch(currency: &str, configured: i64) -> BusinessError {
    unprocessable(
        "CURRENCY_SCALE_MISMATCH",
        Box::leak(
            format!("A {currency} transaction must use {configured} decimal places.")
                .into_boxed_str(),
        ),
    )
}

pub struct PgCoreWriteStore<'c> {
    connection: &'c mut PgConnection,
}

struct MoneySnapshot<'a> {
    company_id: &'a str,
    source_id: &'a str,
    amount_kind: &'a str,
    transaction_date: &'a str,
    currency: &'a str,
    required_scale: i64,
    amount_units: i64,
    now: i64,
}

impl<'c> PgCoreWriteStore<'c> {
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

    async fn exec(&mut self, sql: &str, binds: Vec<Value>) -> Result<(), BusinessError> {
        self.in_transaction()?;
        let mut query = sqlx::query(AssertSqlSafe(sql));
        for value in &binds {
            query = bind_value(query, value);
        }
        query
            .execute(&mut *self.connection)
            .await
            .map_err(|_| db_error())?;
        Ok(())
    }

    async fn snapshot_money_inner(
        &mut self,
        snapshot: MoneySnapshot<'_>,
    ) -> Result<(), BusinessError> {
        let MoneySnapshot {
            company_id,
            source_id,
            amount_kind,
            transaction_date,
            currency,
            required_scale,
            amount_units,
            now,
        } = snapshot;
        self.in_transaction()?;
        let company_scale: Option<i64> = sqlx::query(SQL_COMPANY_SCALE)
            .bind(company_id)
            .bind(currency)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(|_| db_error())?
            .and_then(|row| integer(&row, "scale").ok());
        let catalogue = currency_catalogue();
        let definition = catalogue.get(&currency.to_uppercase());
        let configured = match definition {
            None => {
                return Err(unprocessable(
                    "CURRENCY_SCALE_MISMATCH",
                    Box::leak(format!("Unknown ISO 4217 currency: {currency}").into_boxed_str()),
                ));
            }
            Some(Some(scale)) => *scale,
            Some(None) => match company_scale {
                Some(scale) if (0..=12).contains(&scale) => scale,
                _ => {
                    return Err(unprocessable(
                        "CURRENCY_SCALE_MISMATCH",
                        Box::leak(
                            format!("{currency} needs a company currency scale before transactions can be recorded.")
                                .into_boxed_str(),
                        ),
                    ));
                }
            },
        };
        if configured != required_scale {
            return Err(scale_mismatch(currency, configured));
        }
        let rate_rows = sqlx::query(SQL_COMPANY_RATES)
            .bind(company_id)
            .fetch_all(&mut *self.connection)
            .await
            .map_err(|_| db_error())?;
        let mut rates = Vec::with_capacity(rate_rows.len());
        for row in &rate_rows {
            rates.push(ManualRate {
                id: row.try_get("id").map_err(|_| db_error())?,
                currency: row.try_get("currency").map_err(|_| db_error())?,
                effective_date: row.try_get("effective_date").map_err(|_| db_error())?,
                currency_per_usd: row
                    .try_get::<String, _>("currency_per_usd")
                    .map_err(|_| db_error())?,
                confirmed_at: integer(row, "confirmed_at")?,
            });
        }
        let source = resolve_rate(&rates, currency, transaction_date);
        let target = resolve_rate(&rates, "USD", transaction_date);
        let (
            Some((source_id_rate, source_per_usd, source_fallback)),
            Some((_, target_per_usd, target_fallback)),
        ) = (source, target)
        else {
            return Err(unprocessable(
                "MANUAL_RATE_REQUIRED",
                Box::leak(
                    format!("A confirmed manual {currency}/USD rate is required.").into_boxed_str(),
                ),
            ));
        };
        let source_units = decimal_units_18(&source_per_usd)?;
        let target_units = decimal_units_18(&target_per_usd)?;
        if source_units <= num_bigint::BigInt::from(0)
            || target_units <= num_bigint::BigInt::from(0)
        {
            return Err(unavailable());
        }
        let numerator = num_bigint::BigInt::from(amount_units)
            * &target_units
            * num_bigint::BigInt::from(10).pow(2);
        let denominator = source_units * num_bigint::BigInt::from(10).pow(configured as u32);
        let usd = divide_rounded(&numerator, &denominator)?;
        let usd_units: i64 = usd.to_string().parse().map_err(|_| db_error())?;
        sqlx::query(SQL_MONEY_SNAPSHOT)
            .bind(company_id)
            .bind("hr_compensation_revision")
            .bind(source_id)
            .bind(amount_kind)
            .bind(pg_date(&mut *self.connection, transaction_date).await?)
            .bind(currency)
            .bind(configured as i32)
            .bind(amount_units)
            .bind(usd_units)
            .bind(if source_id_rate.is_empty() {
                None
            } else {
                Some(source_id_rate.as_str())
            })
            .bind(source_fallback || target_fallback)
            .bind(now)
            .execute(&mut *self.connection)
            .await
            .map_err(|_| db_error())?;
        Ok(())
    }
}

fn v_text(value: &str) -> Value {
    Value::String(value.to_owned())
}

fn v_opt(value: Option<&str>) -> Value {
    match value {
        Some(text) => Value::String(text.to_owned()),
        None => Value::Null,
    }
}

fn v_int(value: i64) -> Value {
    Value::Number(value.into())
}

impl CoreWriteStore for PgCoreWriteStore<'_> {
    fn current_receipt<'a>(&'a mut self, key: &'a str) -> CoreWriteFuture<'a, Option<ReceiptRow>> {
        Box::pin(async move {
            self.in_transaction()?;
            let row = sqlx::query("SELECT record_id,request_hash,result_json FROM command_receipts WHERE command_id=$1")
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

    fn current_record_id<'a>(&'a mut self, key: &'a str) -> CoreWriteFuture<'a, Option<String>> {
        Box::pin(async move {
            self.in_transaction()?;
            let row = sqlx::query("SELECT record_id FROM command_receipts WHERE command_id=$1")
                .bind(key)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| db_error())?;
            row.map(|row| {
                row.try_get::<String, _>("record_id")
                    .map_err(|_| db_error())
            })
            .transpose()
        })
    }

    fn legacy_receipt<'a>(&'a mut self, key: &'a str) -> CoreWriteFuture<'a, bool> {
        Box::pin(async move {
            self.in_transaction()?;
            let sql = read_sql(crate::adapters::native_read_sql::RD_PAYROLL_COMMAND_RECEIPT)?;
            let found = sqlx::query(AssertSqlSafe(sql))
                .bind(key)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| db_error())?
                .is_some();
            Ok(found)
        })
    }

    fn finish<'a>(&'a mut self, request: &'a FinishRequest) -> CoreWriteFuture<'a, ()> {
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
                    "This command key belongs to a different request.",
                ));
            }
            sqlx::query(
                "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
            )
            .bind(format!("people-core-audit-{}", request.key))
            .bind(&request.key)
            .bind(&request.user_id)
            .bind(&request.assignment_id)
            .bind(&request.operation)
            .bind(&request.record_type)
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
                "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
            )
            .bind(format!("people-core-outbox-{}", request.key))
            .bind(&request.key)
            .bind(&request.operation)
            .bind(&request.record_type)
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

    fn insert_hr_receipt<'a>(
        &'a mut self,
        key: &'a str,
        operation: &'a str,
        digest: &'a str,
        result_json: &'a str,
        now: i64,
    ) -> CoreWriteFuture<'a, ()> {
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

    fn insert_person<'a>(&'a mut self, person: &'a InsertPerson) -> CoreWriteFuture<'a, ()> {
        Box::pin(async move {
            let sql = registry_sql("people_payroll_stmt_5")?;
            debug_assert_eq!(sql, SQL_CREATE_PERSON);
            self.exec(
                sql,
                vec![
                    v_text(&person.id),
                    Value::Null,
                    v_text(&person.company_id),
                    v_text(&person.legal_name),
                    v_opt(person.preferred_name.as_deref()),
                    v_opt(person.email.as_deref()),
                    v_opt(person.phone.as_deref()),
                    v_text(&person.country_code),
                    v_text(&person.user_id),
                    v_int(person.now),
                    v_int(person.now),
                ],
            )
            .await
        })
    }

    fn person_exists<'a>(
        &'a mut self,
        person_id: &'a str,
        company_id: &'a str,
    ) -> CoreWriteFuture<'a, bool> {
        Box::pin(async move {
            self.in_transaction()?;
            let sql = read_sql("people_payroll_rd_payroll_person_engagement")?;
            let found = sqlx::query(AssertSqlSafe(sql))
                .bind(person_id)
                .bind(company_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| db_error())?
                .is_some();
            Ok(found)
        })
    }

    fn insert_engagement<'a>(
        &'a mut self,
        engagement: &'a InsertEngagement,
    ) -> CoreWriteFuture<'a, ()> {
        Box::pin(async move {
            let sql = registry_sql("people_payroll_stmt_6")?;
            debug_assert_eq!(sql, SQL_CREATE_ENGAGEMENT);
            self.exec(
                sql,
                vec![
                    v_text(&engagement.id),
                    v_text(&engagement.person_id),
                    v_text(&engagement.company_id),
                    v_opt(engagement.branch_id.as_deref()),
                    v_opt(engagement.department_id.as_deref()),
                    v_text(&engagement.worker_type),
                    v_text(&engagement.employment_type),
                    v_text("onboarding"),
                    v_text(&engagement.start_date),
                    v_opt(engagement.end_date.as_deref()),
                    v_opt(engagement.manager_person_id.as_deref()),
                    v_text(&engagement.job_title),
                    v_text(&engagement.currency),
                    v_opt(engagement.pay_group_id.as_deref()),
                    v_text(&engagement.user_id),
                    v_int(engagement.now),
                    v_int(engagement.now),
                ],
            )
            .await
        })
    }

    fn engagement_scoped<'a>(
        &'a mut self,
        engagement_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CoreWriteFuture<'a, Option<EngagementScopedRow>> {
        Box::pin(async move {
            self.in_transaction()?;
            let sql = read_sql("people_payroll_rd_payroll_engagement_scoped")?;
            let row = sqlx::query(AssertSqlSafe(sql))
                .bind(engagement_id)
                .bind(company_id)
                .bind(branch_id)
                .bind(branch_id)
                .bind(department_id)
                .bind(department_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| db_error())?;
            row.map(|row| {
                Ok(EngagementScopedRow {
                    currency: row.try_get("currency").map_err(|_| db_error())?,
                    version: integer(&row, "version")?,
                })
            })
            .transpose()
        })
    }

    fn guard<'a>(
        &'a mut self,
        kind: &'a str,
        binds: Vec<Value>,
        fail: BusinessError,
    ) -> CoreWriteFuture<'a, ()> {
        Box::pin(async move {
            self.in_transaction()?;
            let statement = guard_statement(kind).ok_or_else(unavailable)?;
            let sql = format!("SELECT {}", renumber(statement.condition));
            let mut query = sqlx::query(AssertSqlSafe(sql));
            for value in &binds {
                query = bind_value(query, value);
            }
            let held: bool = query
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| db_error())?
                .try_get(0)
                .map_err(|_| db_error())?;
            if held { Ok(()) } else { Err(fail) }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn snapshot_money<'a>(
        &'a mut self,
        company_id: &'a str,
        source_id: &'a str,
        amount_kind: &'a str,
        transaction_date: &'a str,
        currency: &'a str,
        required_scale: i64,
        amount_units: i64,
        now: i64,
    ) -> CoreWriteFuture<'a, ()> {
        Box::pin(async move {
            self.snapshot_money_inner(MoneySnapshot {
                company_id,
                source_id,
                amount_kind,
                transaction_date,
                currency,
                required_scale,
                amount_units,
                now,
            })
            .await
        })
    }

    fn insert_compensation<'a>(
        &'a mut self,
        compensation: &'a InsertCompensation,
    ) -> CoreWriteFuture<'a, ()> {
        Box::pin(async move {
            let sql = registry_sql("people_payroll_stmt_7")?;
            debug_assert_eq!(sql, SQL_CREATE_COMPENSATION);
            self.exec(
                sql,
                vec![
                    v_text(&compensation.id),
                    v_text(&compensation.engagement_id),
                    v_text(&compensation.effective_from),
                    v_opt(compensation.effective_to.as_deref()),
                    v_text(&compensation.pay_frequency),
                    v_int(compensation.base),
                    v_int(compensation.hourly),
                    v_int(compensation.daily),
                    Value::Number(
                        serde_json::Number::from_f64(compensation.standard_daily_hours)
                            .unwrap_or_else(|| serde_json::Number::from(0)),
                    ),
                    Value::Number(
                        serde_json::Number::from_f64(compensation.expected_hours)
                            .unwrap_or_else(|| serde_json::Number::from(0)),
                    ),
                    v_text(&compensation.currency),
                    v_text(&compensation.components_json),
                    v_text(&compensation.user_id),
                    v_int(compensation.now),
                    v_int(compensation.now),
                ],
            )
            .await
        })
    }

    fn active_level_absent<'a>(
        &'a mut self,
        engagement_id: &'a str,
        company_id: &'a str,
    ) -> CoreWriteFuture<'a, bool> {
        Box::pin(async move {
            self.in_transaction()?;
            let sql = read_sql(RD_ORG_ENGAGEMENT_ACTIVE_LEVEL_ABSENT)?;
            let found = sqlx::query(AssertSqlSafe(sql))
                .bind(engagement_id)
                .bind(company_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| db_error())?
                .is_some();
            Ok(found)
        })
    }

    fn assign_pay_group<'a>(
        &'a mut self,
        pay_group_id: Option<&'a str>,
        now: i64,
        engagement_id: &'a str,
    ) -> CoreWriteFuture<'a, ()> {
        Box::pin(async move {
            let sql = registry_sql("people_payroll_stmt_8")?;
            debug_assert_eq!(sql, SQL_ASSIGN_PAY_GROUP);
            self.exec(
                sql,
                vec![v_opt(pay_group_id), v_int(now), v_text(engagement_id)],
            )
            .await
        })
    }

    fn compensation_draft_exists<'a>(
        &'a mut self,
        compensation_id: &'a str,
        company_id: &'a str,
    ) -> CoreWriteFuture<'a, bool> {
        Box::pin(async move {
            self.in_transaction()?;
            let sql = read_sql("people_payroll_rd_payroll_compensation_draft")?;
            let found = sqlx::query(AssertSqlSafe(sql))
                .bind(compensation_id)
                .bind(company_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| db_error())?
                .is_some();
            Ok(found)
        })
    }

    fn compensation_scoped<'a>(
        &'a mut self,
        compensation_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CoreWriteFuture<'a, Option<CompensationScopedRow>> {
        Box::pin(async move {
            self.in_transaction()?;
            let sql = read_sql("people_payroll_rd_payroll_compensation_scoped")?;
            let row = sqlx::query(AssertSqlSafe(sql))
                .bind(compensation_id)
                .bind(company_id)
                .bind(branch_id)
                .bind(branch_id)
                .bind(department_id)
                .bind(department_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| db_error())?;
            row.map(|row| {
                Ok(CompensationScopedRow {
                    created_by: optional_text(&row, "created_by"),
                    engagement_id: row.try_get("engagement_id").map_err(|_| db_error())?,
                    effective_from: row
                        .try_get::<String, _>("effective_from")
                        .map_err(|_| db_error())?,
                    effective_to: optional_text(&row, "effective_to"),
                })
            })
            .transpose()
        })
    }

    fn update_compensation<'a>(
        &'a mut self,
        status: &'a str,
        user_id: &'a str,
        now: i64,
        compensation_id: &'a str,
    ) -> CoreWriteFuture<'a, ()> {
        Box::pin(async move {
            let sql = registry_sql("people_payroll_stmt_9")?;
            debug_assert_eq!(sql, SQL_UPDATE_COMPENSATION);
            self.exec(
                sql,
                vec![
                    v_text(status),
                    v_text(user_id),
                    v_int(now),
                    v_text(compensation_id),
                ],
            )
            .await
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_decision_evidence<'a>(
        &'a mut self,
        id: &'a str,
        command_id: &'a str,
        compensation_id: &'a str,
        action: &'a str,
        user_id: &'a str,
        assignment_id: &'a str,
        reviewed_version: i64,
        input_digest: &'a str,
        now: i64,
    ) -> CoreWriteFuture<'a, ()> {
        Box::pin(async move {
            self.exec(
                SQL_DECISION_EVIDENCE,
                vec![
                    v_text(id),
                    v_text(command_id),
                    v_text(compensation_id),
                    v_text(action),
                    v_text(user_id),
                    v_text(assignment_id),
                    v_int(reviewed_version),
                    v_text(input_digest),
                    v_int(now),
                ],
            )
            .await
        })
    }

    fn org_graph_snapshot<'a>(&'a mut self, company_id: &'a str) -> CoreWriteFuture<'a, String> {
        Box::pin(async move {
            self.in_transaction()?;
            let row = sqlx::query(SQL_ORG_GRAPH_SNAPSHOT)
                .bind(company_id)
                .bind(company_id)
                .bind(company_id)
                .bind(company_id)
                .bind(company_id)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| db_error())?;
            row.try_get::<Option<String>, _>("snapshot")
                .map_err(|_| db_error())?
                .ok_or_else(db_error)
        })
    }

    fn org_graph_guard<'a>(
        &'a mut self,
        company_id: &'a str,
        snapshot: &'a str,
        fail: BusinessError,
    ) -> CoreWriteFuture<'a, ()> {
        Box::pin(async move {
            self.in_transaction()?;
            let sql = format!("SELECT {}", renumber(SQL_ORG_GRAPH_GUARD));
            let held: Option<bool> = sqlx::query(AssertSqlSafe(sql))
                .bind(company_id)
                .bind(company_id)
                .bind(company_id)
                .bind(company_id)
                .bind(company_id)
                .bind(snapshot)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| db_error())?
                .try_get(0)
                .map_err(|_| db_error())?;
            if held == Some(true) {
                Ok(())
            } else {
                Err(fail)
            }
        })
    }

    fn engagement_user_scoped<'a>(
        &'a mut self,
        engagement_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CoreWriteFuture<'a, Option<EngagementUserRow>> {
        Box::pin(async move {
            self.in_transaction()?;
            let sql = read_sql("people_payroll_rd_payroll_engagement_user_scoped")?;
            let row = sqlx::query(AssertSqlSafe(sql))
                .bind(engagement_id)
                .bind(company_id)
                .bind(branch_id)
                .bind(branch_id)
                .bind(department_id)
                .bind(department_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| db_error())?;
            row.map(|row| {
                Ok(EngagementUserRow {
                    person_id: row.try_get("person_id").map_err(|_| db_error())?,
                    user_id: optional_text(&row, "user_id"),
                    status: row.try_get("status").map_err(|_| db_error())?,
                    start_date: row
                        .try_get::<String, _>("start_date")
                        .map_err(|_| db_error())?,
                    branch_id: optional_text(&row, "branch_id"),
                    department_id: optional_text(&row, "department_id"),
                    position_id: optional_text(&row, "position_id"),
                    level_id: optional_text(&row, "level_id"),
                    manager_person_id: optional_text(&row, "manager_person_id"),
                })
            })
            .transpose()
        })
    }

    fn roster_people<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> CoreWriteFuture<'a, Vec<RosterPerson>> {
        Box::pin(async move {
            self.in_transaction()?;
            let rows = sqlx::query(SQL_ROSTER_PEOPLE)
                .bind(company_id)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(|_| db_error())?;
            rows.iter()
                .map(|row| {
                    Ok(RosterPerson {
                        person_id: row.try_get("person_id").map_err(|_| db_error())?,
                        company_id: row.try_get("company_id").map_err(|_| db_error())?,
                        branch_id: optional_text(row, "branch_id"),
                        department_id: optional_text(row, "department_id"),
                        position_id: optional_text(row, "position_id"),
                        manager_person_id: optional_text(row, "manager_person_id"),
                        level_id: optional_text(row, "level_id"),
                        level_number: row.try_get::<Option<i64>, _>("level_number").ok().flatten(),
                        status: row.try_get("status").map_err(|_| db_error())?,
                        person_status: row.try_get("person_status").map_err(|_| db_error())?,
                        start_date: row
                            .try_get::<String, _>("start_date")
                            .map_err(|_| db_error())?,
                        end_date: optional_text(row, "end_date"),
                    })
                })
                .collect()
        })
    }

    fn roster_positions<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> CoreWriteFuture<'a, Vec<RosterPosition>> {
        Box::pin(async move {
            self.in_transaction()?;
            let rows = sqlx::query(SQL_ROSTER_POSITIONS)
                .bind(company_id)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(|_| db_error())?;
            rows.iter()
                .map(|row| {
                    Ok(RosterPosition {
                        id: row.try_get("id").map_err(|_| db_error())?,
                        company_id: row.try_get("company_id").map_err(|_| db_error())?,
                        branch_id: optional_text(row, "branch_id"),
                        department_id: optional_text(row, "department_id"),
                        is_ceo: integer(row, "is_ceo")?,
                        active: integer(row, "active")?,
                    })
                })
                .collect()
        })
    }

    fn level_number<'a>(
        &'a mut self,
        company_id: &'a str,
        level_id: &'a str,
    ) -> CoreWriteFuture<'a, Option<i64>> {
        Box::pin(async move {
            self.in_transaction()?;
            let row = sqlx::query(SQL_LEVEL_NUMBER)
                .bind(company_id)
                .bind(level_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| db_error())?;
            row.map(|row| integer(&row, "level_number")).transpose()
        })
    }

    fn update_engagement_transition<'a>(
        &'a mut self,
        status: &'a str,
        end_date: Option<&'a str>,
        now: i64,
        engagement_id: &'a str,
    ) -> CoreWriteFuture<'a, ()> {
        Box::pin(async move {
            let sql = registry_sql("people_payroll_stmt_10")?;
            debug_assert_eq!(sql, SQL_UPDATE_ENGAGEMENT);
            self.exec(
                sql,
                vec![
                    v_text(status),
                    v_text(status),
                    v_opt(end_date),
                    v_int(now),
                    v_text(engagement_id),
                ],
            )
            .await
        })
    }

    fn sync_employee_status<'a>(&'a mut self, person_id: &'a str) -> CoreWriteFuture<'a, ()> {
        Box::pin(async move {
            let sql = registry_sql("people_payroll_stmt_11")?;
            debug_assert_eq!(sql, SQL_SYNC_EMPLOYEE);
            self.exec(sql, vec![v_text(person_id), v_text(person_id)])
                .await
        })
    }

    fn revoke_assignments<'a>(
        &'a mut self,
        now: i64,
        user_id: &'a str,
        company_id: &'a str,
        person_id: &'a str,
    ) -> CoreWriteFuture<'a, ()> {
        Box::pin(async move {
            self.exec(
                SQL_REVOKE_ASSIGNMENTS,
                vec![
                    v_int(now),
                    v_text(user_id),
                    v_text(company_id),
                    v_text(person_id),
                ],
            )
            .await
        })
    }

    fn insert_pay_group<'a>(
        &'a mut self,
        group_id: &'a str,
        company_id: &'a str,
        input: &'a CreatePayGroupInput,
        user_id: &'a str,
        now: i64,
    ) -> CoreWriteFuture<'a, ()> {
        Box::pin(async move {
            let sql = registry_sql("people_payroll_stmt_16")?;
            debug_assert_eq!(sql, SQL_CREATE_PAY_GROUP);
            self.exec(
                sql,
                vec![
                    v_text(group_id),
                    v_text(company_id),
                    v_text(&input.name),
                    v_text(&input.country_code),
                    v_text(&input.currency),
                    v_text(&input.frequency),
                    v_text(&input.timezone),
                    v_int(input.overtime_multiplier_bps),
                    v_text(&input.proration_method),
                    v_text(user_id),
                    v_int(now),
                    v_int(now),
                ],
            )
            .await
        })
    }
}

pub struct PgCoreWrites {
    pool: DatabasePool,
}

impl PgCoreWrites {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl CoreWrites for PgCoreWrites {
    fn create_person<'a>(
        &'a self,
        actor: &'a CoreWriteActor,
        input: &'a CreatePersonInput,
        key: &'a str,
    ) -> CoreWriteFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let person_id = format!("person-{}", uuid::Uuid::new_v4());
        let now = now_ms();
        let actor = actor.clone();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let key = key.clone();
                let person_id = person_id.clone();
                Box::pin(async move {
                    let mut store = PgCoreWriteStore::new(connection);
                    create_person(&mut store, &actor, &input, &key, &person_id, now)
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

    fn create_engagement<'a>(
        &'a self,
        actor: &'a CoreWriteActor,
        input: &'a CreateEngagementInput,
        key: &'a str,
    ) -> CoreWriteFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let engagement_id = format!("eng-{}", uuid::Uuid::new_v4());
        let now = now_ms();
        let actor = actor.clone();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let key = key.clone();
                let engagement_id = engagement_id.clone();
                Box::pin(async move {
                    let mut store = PgCoreWriteStore::new(connection);
                    create_engagement(&mut store, &actor, &input, &key, &engagement_id, now)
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

    fn assign_pay_group<'a>(
        &'a self,
        actor: &'a CoreWriteActor,
        engagement_id: &'a str,
        input: &'a AssignPayGroupInput,
        key: &'a str,
    ) -> CoreWriteFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let now = now_ms();
        let actor = actor.clone();
        let engagement_id = engagement_id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let engagement_id = engagement_id.clone();
                let input = input.clone();
                let key = key.clone();
                Box::pin(async move {
                    let mut store = PgCoreWriteStore::new(connection);
                    assign_pay_group(&mut store, &actor, &engagement_id, &input, &key, now)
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

    fn transition_engagement<'a>(
        &'a self,
        actor: &'a CoreWriteActor,
        engagement_id: &'a str,
        input: &'a TransitionEngagementInput,
        key: &'a str,
    ) -> CoreWriteFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let now = now_ms();
        let actor = actor.clone();
        let engagement_id = engagement_id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let engagement_id = engagement_id.clone();
                let input = input.clone();
                let key = key.clone();
                Box::pin(async move {
                    let mut store = PgCoreWriteStore::new(connection);
                    transition_engagement(&mut store, &actor, &engagement_id, &input, &key, now)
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

    fn create_compensation<'a>(
        &'a self,
        actor: &'a CoreWriteActor,
        input: &'a CreateCompensationInput,
        key: &'a str,
    ) -> CoreWriteFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let now = now_ms();
        let actor = actor.clone();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let key = key.clone();
                Box::pin(async move {
                    let mut store = PgCoreWriteStore::new(connection);
                    create_compensation(&mut store, &actor, &input, &key, now)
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

    fn transition_compensation<'a>(
        &'a self,
        actor: &'a CoreWriteActor,
        compensation_id: &'a str,
        input: &'a TransitionCompensationInput,
        key: &'a str,
    ) -> CoreWriteFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let evidence_id = uuid::Uuid::new_v4().to_string();
        let now = now_ms();
        let actor = actor.clone();
        let compensation_id = compensation_id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let compensation_id = compensation_id.clone();
                let input = input.clone();
                let key = key.clone();
                let evidence_id = evidence_id.clone();
                Box::pin(async move {
                    let mut store = PgCoreWriteStore::new(connection);
                    transition_compensation(
                        &mut store,
                        &actor,
                        &compensation_id,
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

    fn create_pay_group<'a>(
        &'a self,
        actor: &'a CoreWriteActor,
        input: &'a CreatePayGroupInput,
        key: &'a str,
    ) -> CoreWriteFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let group_id = format!("paygrp-{}", uuid::Uuid::new_v4());
        let now = now_ms();
        let actor = actor.clone();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let key = key.clone();
                let group_id = group_id.clone();
                Box::pin(async move {
                    let mut store = PgCoreWriteStore::new(connection);
                    create_pay_group(&mut store, &actor, &input, &key, &group_id, now)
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
    use crate::adapters::native_guard_sql::{
        PP_GUARD_COMPENSATION_OVERLAP, PP_GUARD_COMPENSATION_REVISION_VERSION,
        PP_GUARD_ENGAGEMENT_VERSION, PP_GUARD_ENGAGEMENT_VERSION_CURRENCY,
        PP_GUARD_ENGAGEMENT_VERSION_SCOPED, PP_GUARD_ORG_ACTIVE_LEVEL_ENGAGEMENT,
        PP_GUARD_ORG_ENGAGEMENT_LEVEL_ACTIVE, PP_GUARD_PAY_GROUP_NULL_OR_ACTIVE,
    };

    #[test]
    fn write_statements_match_owner_registries_verbatim() {
        for (kind, sql, binds) in [
            ("people_payroll_stmt_5", SQL_CREATE_PERSON, 11),
            ("people_payroll_stmt_6", SQL_CREATE_ENGAGEMENT, 17),
            ("people_payroll_stmt_7", SQL_CREATE_COMPENSATION, 15),
            ("people_payroll_stmt_8", SQL_ASSIGN_PAY_GROUP, 3),
            ("people_payroll_stmt_9", SQL_UPDATE_COMPENSATION, 4),
            ("people_payroll_stmt_10", SQL_UPDATE_ENGAGEMENT, 5),
            ("people_payroll_stmt_11", SQL_SYNC_EMPLOYEE, 2),
            ("people_payroll_stmt_16", SQL_CREATE_PAY_GROUP, 12),
            ("people_payroll_stmt_4", SQL_HR_RECEIPT, 5),
        ] {
            let found = statement(kind).unwrap();
            assert_eq!(found.sql, sql, "{kind}");
            assert_eq!(found.bind_count, binds, "{kind}");
        }
        for (kind, binds) in [
            (PP_GUARD_ENGAGEMENT_VERSION_CURRENCY, 3),
            (PP_GUARD_ENGAGEMENT_VERSION_SCOPED, 7),
            (PP_GUARD_PAY_GROUP_NULL_OR_ACTIVE, 3),
            (PP_GUARD_COMPENSATION_REVISION_VERSION, 3),
            (PP_GUARD_COMPENSATION_OVERLAP, 4),
            (PP_GUARD_ENGAGEMENT_VERSION, 4),
            (PP_GUARD_ORG_ACTIVE_LEVEL_ENGAGEMENT, 1),
            (PP_GUARD_ORG_ENGAGEMENT_LEVEL_ACTIVE, 1),
        ] {
            assert_eq!(guard_statement(kind).unwrap().bind_count, binds, "{kind}");
        }
        assert_eq!(
            renumber(
                "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND version=? AND currency=?)"
            ),
            "EXISTS(SELECT 1 FROM hr_engagements WHERE id=$1 AND version=$2 AND currency=$3)"
        );
        assert_eq!(renumber(SQL_ORG_GRAPH_GUARD).matches('$').count(), 6);
    }

    #[test]
    fn catalogue_and_rate_resolution_match_contract() {
        let catalogue = currency_catalogue();
        assert_eq!(catalogue.get("THB").copied().flatten(), Some(2));
        assert_eq!(catalogue.get("JPY").copied().flatten(), Some(0));
        let rates = vec![ManualRate {
            id: "fx-1".into(),
            currency: "THB".into(),
            effective_date: "2026-01-01".into(),
            currency_per_usd: "35.5".into(),
            confirmed_at: 10,
        }];
        let (id, per_usd, fallback) = resolve_rate(&rates, "THB", "2026-06-01").unwrap();
        assert_eq!(id, "fx-1");
        assert_eq!(per_usd, "35.5");
        assert!(!fallback);
        assert_eq!(resolve_rate(&rates, "USD", "2026-06-01").unwrap().1, "1");
        assert!(resolve_rate(&rates, "EUR", "2026-06-01").is_none());
        let units = decimal_units_18("35.5").unwrap();
        assert_eq!(units.to_string(), "35500000000000000000");
    }

    /// Live-Postgres profile: creates a leased disposable database from
    /// `ERPX_TEST_ADMIN_URL` (same lease discipline as
    /// `tests/support/rust-postgres.rs`), migrates the HoldingWrite
    /// track, seeds one company, then executes all seven writes through
    /// `PgCoreWrites` and asserts the persisted rows. Skips quietly
    /// when the test admin URL is not configured.
    #[tokio::test]
    async fn postgres_profile_executes_all_seven_writes() {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, MigrationTrack, PoolLimits, connect_pool, load_migrations,
            migrate_database,
        };
        use sqlx::{Connection, PgConnection, postgres::PgConnectOptions};
        use std::str::FromStr;

        let Ok(admin_url) = std::env::var("ERPX_TEST_ADMIN_URL") else {
            eprintln!("skipping postgres profile: ERPX_TEST_ADMIN_URL unset");
            return;
        };
        let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
        assert_eq!(admin_options.get_host(), "127.0.0.1");
        assert_eq!(admin_options.get_port(), 5432);
        assert_eq!(admin_options.get_database(), Some("postgres"));
        let mut admin = PgConnection::connect_with(&admin_options)
            .await
            .expect("test administrator unavailable");
        let token = uuid::Uuid::new_v4().simple().to_string();
        let name = format!("erpx_dev_rust_{token}");
        let lease = format!("erpx-rust-test:{token}");
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let run = async {
            sqlx::raw_sql(AssertSqlSafe(format!(
                "REVOKE CONNECT ON DATABASE \"{name}\" FROM PUBLIC; COMMENT ON DATABASE \"{name}\" IS '{lease}'"
            )))
            .execute(&mut admin)
            .await
            .unwrap();
            let config =
                DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
            let pool = connect_pool(
                &config,
                PoolLimits {
                    max_connections: 2,
                    acquire_timeout: std::time::Duration::from_secs(5),
                },
            )
            .await
            .unwrap();
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../migrations/postgres");
            let files = load_migrations(root, MigrationTrack::HoldingWrite)
                .await
                .unwrap();
            migrate_database(&pool, MigrationTrack::HoldingWrite, &files)
                .await
                .unwrap();
            sqlx::raw_sql(
                "INSERT INTO staff_levels(id,company_id,code,name,rank,active,version,created_at,updated_at,level_number) VALUES('lvl-1','company','staff','Staff',5,1,1,0,0,5),('lvl-2','company','mgr','Manager',2,1,1,0,0,2);\
                 INSERT INTO organization_positions(id,company_id,title,level_id,is_ceo,roster_required,active,version,created_by,created_at,updated_at) VALUES('pos-1','company','Clerk','lvl-1',0,0,1,1,'user',0,0),('pos-2','company','Manager','lvl-2',0,0,1,1,'user',0,0);\
                 INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES('boss-person','boss-user','company','Boss','TH','user',0,0);\
                 INSERT INTO hr_engagements(id,person_id,company_id,position_id,level_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) VALUES('boss-eng','boss-person','company','pos-2','lvl-2','employee','salaried','active','2026-01-01','Manager','USD','user',0,0);",
            )
            .execute(pool.raw())
            .await
            .unwrap();

            let writer = PgCoreWrites::new(pool.clone());
            let actor = CoreWriteActor {
                company_id: "company".into(),
                user_id: "user-1".into(),
                assignment_id: "assign-1".into(),
                role: "hr".into(),
                permissions: vec![
                    "people.manage".into(),
                    "people.compensation.approve".into(),
                    "payroll.prepare".into(),
                ],
                branch_id: None,
                department_id: None,
                beta: true,
            };
            let person_input = super::super::domain::parse_create_person(
                &serde_json::json!({"legalName":"Jane Doe","countryCode":"TH"}),
            )
            .unwrap();
            let created = writer
                .create_person(&actor, &person_input, "pg-cmd-0001")
                .await
                .unwrap();
            let person_id = created["id"].as_str().unwrap().to_owned();
            assert!(person_id.starts_with("person-"), "{created}");
            // Replay returns the same receipt without a second row.
            let replayed = writer
                .create_person(&actor, &person_input, "pg-cmd-0001")
                .await
                .unwrap();
            assert_eq!(replayed, created);

            let group_input = super::super::domain::parse_create_pay_group(
                &serde_json::json!({"name":"USD monthly","countryCode":"TH","currency":"USD","frequency":"monthly"}),
            )
            .unwrap();
            let group = writer
                .create_pay_group(&actor, &group_input, "pg-cmd-0002")
                .await
                .unwrap();
            let group_id = group["id"].as_str().unwrap().to_owned();
            assert_eq!(group["status"], "active");

            let eng_input = super::super::domain::parse_create_engagement(
                &serde_json::json!({"personId":person_id,"workerType":"employee","employmentType":"salaried","startDate":"2026-01-01","jobTitle":"Clerk","currency":"USD","payGroupId":group_id}),
            )
            .unwrap();
            let engagement = writer
                .create_engagement(&actor, &eng_input, "pg-cmd-0003")
                .await
                .unwrap();
            let engagement_id = engagement["id"].as_str().unwrap().to_owned();
            assert_eq!(engagement["status"], "onboarding");

            // Give the new engagement a level + position + manager so
            // activation validation passes, directly in the fixture DB.
            sqlx::query("UPDATE hr_engagements SET level_id='lvl-1', position_id='pos-1', manager_person_id='boss-person' WHERE id=$1")
                .bind(&engagement_id)
                .execute(pool.raw())
                .await
                .unwrap();
            let assign_input = super::super::domain::parse_assign_pay_group(
                &serde_json::json!({"payGroupId":group_id,"expectedVersion":1}),
            )
            .unwrap();
            let assigned = writer
                .assign_pay_group(&actor, &engagement_id, &assign_input, "pg-cmd-0004")
                .await
                .unwrap();
            assert_eq!(assigned["version"], 2);

            let transition_input = super::super::domain::parse_transition_engagement(
                &serde_json::json!({"status":"active","expectedVersion":2}),
            )
            .unwrap();
            let active = writer
                .transition_engagement(&actor, &engagement_id, &transition_input, "pg-cmd-0005")
                .await
                .unwrap();
            assert_eq!(active["status"], "active");

            let comp_input = super::super::domain::parse_create_compensation(
                &serde_json::json!({"engagementId":engagement_id,"effectiveFrom":"2026-01-01","payFrequency":"monthly","baseAmount":"100.00","currency":"USD"}),
            )
            .unwrap();
            let comp = writer
                .create_compensation(&actor, &comp_input, "pg-cmd-0006")
                .await
                .unwrap();
            assert_eq!(comp["id"], "comp-pg-cmd-0006");
            assert_eq!(comp["status"], "draft");

            let comp_transition = super::super::domain::parse_transition_compensation(
                &serde_json::json!({"status":"approved","expectedVersion":1}),
            )
            .unwrap();
            let approver = CoreWriteActor {
                user_id: "approver-1".into(),
                ..actor.clone()
            };
            let approved = writer
                .transition_compensation(
                    &approver,
                    "comp-pg-cmd-0006",
                    &comp_transition,
                    "pg-cmd-0007",
                )
                .await
                .unwrap();
            assert_eq!(approved["status"], "approved");

            let snapshots: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_id='comp-pg-cmd-0006'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(snapshots, 3, "base/hourly/daily USD snapshots");
            let comp_status: String = sqlx::query_scalar(
                "SELECT status FROM hr_compensation_revisions WHERE id='comp-pg-cmd-0006'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(comp_status, "approved");
            pool.close().await;
        };
        let outcome = run.await;
        // Drop the leased database best-effort (retry while backends drain).
        for attempt in 0..30 {
            match sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
                .execute(&mut admin)
                .await
            {
                Ok(_) => break,
                Err(error)
                    if error.as_database_error().and_then(|e| e.code()).as_deref()
                        == Some("55006")
                        && attempt < 29 =>
                {
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
                Err(error) => panic!("owned test database cleanup failed: {error:?}"),
            }
        }
        outcome
    }
}
