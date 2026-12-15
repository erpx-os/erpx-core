//! Production `HirePayGroupEnginePort` for the native R3 hire-handoff
//! pay-group creation: the retained `createHireHandoffPayGroup`
//! (`people-payroll.ts:452`) over `withHireHandoffPayGroupCommand`
//! (`hire-handoff-pay-group.ts:44`) on one serializable Holding unit.
//!
//! Order mirrors the retained command: Company-HR authority
//! (permissions + scope, security identity reads), `leases()` fences,
//! queued-command authority for `people.manage` then `payroll.prepare`
//! plus production module activation, accepted-hire source row + image
//! witness, command-receipt read, enforced `recruit.offers` purchase
//! decision (`history` on replay, `settle-existing` otherwise), the
//! boundary writer fence, then either envelope-bound replay or the
//! eligibility/consumed/currency/same-currency gates, the pay-group
//! insert and the receipt/audit/outbox ledger. Finance deferred
//! constraints flush, authority and source images re-read, and the
//! created pay-group image is verified field-for-field before commit.
//! The five People-owned statements (`postgres`) stage inside this
//! unit; `PgHirePayGroupStore` remains for owner-local paths.
//!
//! Deferred to the lead's composition wiring, as on sibling slices:
//! the purchase `command_assertions` guard rows and workflow
//! assertion clearing (the decision reader carries the same enforced
//! denial), the sealed WorkContext/IAM-mutation assertion guards, the
//! full `PMS_RD_ROLLOUT_ACTIVE` release predicate and engineering
//! roster bypass behind the production module check, and the
//! session/authority/IAM-version stamps no bounded header mints yet
//! (a cross-era replay of a TypeScript receipt therefore answers
//! `IDEMPOTENCY_CONFLICT`).

use super::application::{HirePayGroupEnginePort, HirePayGroupFuture};
use super::domain::{
    HirePayGroupActor, HirePayGroupInput, HireSourceFacts, already_available, already_consumed,
    conflict, eligible, envelope, feature_coming_soon, fingerprint, hire_handoff_not_found,
    idempotency_conflict, invalid, normalize_input, queued_authority_changed,
    require_company_authority, unavailable, unprocessable, utc_date, valid_hire_pay_group,
    valid_id,
};
use super::postgres::{
    SQL_FINANCE_FLUSH, SQL_HIRE_HANDOFF_CONSUMED, SQL_HIRE_PAY_GROUP_IMAGE, SQL_HIRE_PAY_GROUPS,
    SQL_HIRE_RECEIPT_REPLAY, SQL_HIRE_SOURCE_IMAGE, SQL_HIRE_SOURCE_ROW, SQL_LOCK_COMPANY_ADVISORY,
    SQL_LOCK_COMPANY_GRANT_IDS, SQL_LOCK_COMPANY_PACKAGE_GRANTS, SQL_LOCK_HIRE_COMMAND_RECEIPTS,
    SQL_LOCK_PACKAGE_SETTLEMENT, SQL_LOCK_QUEUED_AUTHORITY_SHARE, SQL_LOCK_QUEUED_ORGANIZATION,
    SQL_LOCK_QUEUED_PEOPLE, SQL_LOCK_SCHEDULED_FEATURE_SOURCES, SQL_LOCK_SCHEDULED_RELEASE_SOURCES,
    SQL_LOCK_TALENT_HIRE_PEOPLE_SOURCE, SQL_LOCK_TALENT_OWNER_SOURCES, SQL_MODULE_ACTIVE,
    SQL_PAY_GROUP_INSERT, SQL_QUEUED_ASSIGNMENT_VERSION, SQL_QUEUED_PERMISSION_AUTHORITY,
};
use erpx_commercial_server::public::capability_decision::PgCapabilityDecisionReader;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, current_package_catalogue,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, TimestampMillis};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::time::{SystemTime, UNIX_EPOCH};

pub const OPERATION: &str = "people.pay-group.create";
pub const CAPABILITY: &str = "recruit.offers";

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;
type TxError = PgTransactionError<BusinessError>;

fn map_err(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn write_err(error: sqlx::Error) -> TxError {
    if error
        .as_database_error()
        .and_then(|value| value.code())
        .as_deref()
        == Some("23505")
    {
        conflict(
            "CONFLICT",
            "The hire pay-group record changed, or this value already exists. Refresh and review again.",
        )
        .into()
    } else {
        error.into()
    }
}

fn now_ms() -> TxResult<i64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .map_err(|_| TxError::Business(unavailable()))
}

fn production_env() -> bool {
    std::env::var("NODE_ENV").ok().as_deref() == Some("production")
}

async fn exec(connection: &mut PgConnection, sql: &'static str) -> TxResult<()> {
    sqlx::query(sql)
        .execute(&mut *connection)
        .await
        .map_err(write_err)?;
    Ok(())
}

/// Retained `leases()` (hire-handoff-pay-group.ts:33) in retained
/// order: settlement fence, hire-receipt/talent/people source fences,
/// queued-authority fences, scheduled-feature fences (production
/// only), then the purchase Company fence + grant rows.
async fn leases(
    connection: &mut PgConnection,
    company: &str,
    production: bool,
) -> TxResult<()> {
    for sql in [
        SQL_LOCK_PACKAGE_SETTLEMENT,
        SQL_LOCK_HIRE_COMMAND_RECEIPTS,
        SQL_LOCK_TALENT_OWNER_SOURCES,
        SQL_LOCK_TALENT_HIRE_PEOPLE_SOURCE,
        SQL_LOCK_QUEUED_AUTHORITY_SHARE,
        SQL_LOCK_QUEUED_ORGANIZATION,
        SQL_LOCK_QUEUED_PEOPLE,
    ] {
        exec(connection, sql).await?;
    }
    if production {
        exec(connection, SQL_LOCK_SCHEDULED_FEATURE_SOURCES).await?;
        exec(connection, SQL_LOCK_SCHEDULED_RELEASE_SOURCES).await?;
    }
    sqlx::query(SQL_LOCK_COMPANY_ADVISORY)
        .bind(format!("commercial.package:company:{company}"))
        .execute(&mut *connection)
        .await
        .map_err(write_err)?;
    sqlx::query(SQL_LOCK_COMPANY_GRANT_IDS)
        .bind(company)
        .fetch_all(&mut *connection)
        .await
        .map_err(write_err)?;
    Ok(())
}

/// Retained queued-command authority for one permission
/// (`pc_queued_permission_authority` then
/// `pc_queued_assignment_version`): returns the current assignment
/// version stamped into the authority image. Session/WorkContext and
/// IAM-version field compares bind absent (see module doc).
async fn queued_authority(
    connection: &mut PgConnection,
    actor: &HirePayGroupActor,
    permission: &str,
) -> TxResult<i64> {
    let Some(role) = actor.role.as_deref() else {
        return Err(queued_authority_changed(
            "The original queued assignment or principal is no longer current.",
        )
        .into());
    };
    let allowed: bool = sqlx::query_scalar(SQL_QUEUED_PERMISSION_AUTHORITY)
        .bind(&actor.assignment_id)
        .bind(&actor.user_id)
        .bind(role)
        .bind(permission)
        .bind(&actor.user_id)
        .bind(Option::<String>::None)
        .bind(Option::<i64>::None)
        .bind(&actor.assignment_id)
        .bind(Option::<i64>::None)
        .bind(&actor.company_id)
        .bind(actor.branch_id.as_deref())
        .bind(actor.department_id.as_deref())
        .fetch_one(&mut *connection)
        .await
        .map_err(write_err)?;
    if !allowed {
        return Err(queued_authority_changed(
            "The original queued assignment or principal is no longer current.",
        )
        .into());
    }
    let version: Option<i64> = sqlx::query_scalar(SQL_QUEUED_ASSIGNMENT_VERSION)
        .bind(&actor.assignment_id)
        .bind(&actor.company_id)
        .bind(&actor.user_id)
        .bind(role)
        .fetch_optional(&mut *connection)
        .await
        .map_err(write_err)?;
    match version {
        Some(version) if version != 0 => Ok(version),
        _ => Err(queued_authority_changed("The original queued assignment is unavailable.").into()),
    }
}

/// Retained `authority()` (hire-handoff-pay-group.ts:31): queued
/// `people.manage`, queued `payroll.prepare` (the returned current
/// image), then production module activation for `talent` and
/// `people_payroll`.
async fn authority(
    connection: &mut PgConnection,
    actor: &HirePayGroupActor,
    production: bool,
) -> TxResult<i64> {
    queued_authority(connection, actor, "people.manage").await?;
    let current = queued_authority(connection, actor, "payroll.prepare").await?;
    for module in ["talent", "people_payroll"] {
        if production {
            let row: Option<i32> = sqlx::query_scalar(SQL_MODULE_ACTIVE)
                .bind(&actor.company_id)
                .bind(module)
                .fetch_optional(&mut *connection)
                .await
                .map_err(write_err)?;
            if row.is_none() {
                return Err(feature_coming_soon(
                    "This company has not activated this workflow for the pilot",
                )
                .into());
            }
        }
    }
    Ok(current)
}

/// Enforced purchase decision for `recruit.offers` (retained mode is
/// hard `enforced` on this command): denial carries the decision code.
async fn require_purchase(
    connection: &mut PgConnection,
    company: &str,
    purpose: CapabilityPurpose,
    now: i64,
) -> TxResult<()> {
    let company_id = CompanyId::new(company).map_err(|_| TxError::Business(unavailable()))?;
    let catalogue = current_package_catalogue().map_err(TxError::Business)?;
    let mut reader = PgCapabilityDecisionReader::new(company_id, &mut *connection, &catalogue);
    reader
        .require(
            CAPABILITY,
            purpose,
            PackageEnforcementMode::Enforced,
            TimestampMillis::new(now),
        )
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(error) => TxError::Business(error),
            PgTransactionError::Persistence(error) => TxError::Persistence(error),
        })?;
    Ok(())
}

async fn source_row(
    connection: &mut PgConnection,
    company: &str,
    handoff_id: &str,
) -> TxResult<Option<HireSourceFacts>> {
    let row = sqlx::query(SQL_HIRE_SOURCE_ROW)
        .bind(handoff_id)
        .bind(company)
        .fetch_optional(&mut *connection)
        .await
        .map_err(write_err)?;
    let Some(row) = row else {
        return Ok(None);
    };
    let text = |column: &str| -> TxResult<String> {
        row.try_get::<Option<String>, _>(column)
            .map(|value| value.unwrap_or_default())
            .map_err(write_err)
    };
    let integer = |column: &str| -> TxResult<i64> {
        row.try_get::<Option<i64>, _>(column)
            .map(|value| value.unwrap_or_default())
            .map_err(write_err)
    };
    Ok(Some(HireSourceFacts {
        offer_status: text("offer_status")?,
        offer_version: integer("offer_version")?,
        source_offer_version: integer("source_offer_version")?,
        candidate_status: text("candidate_status")?,
        candidate_version: integer("candidate_version")?,
        retention_until: text("retention_until")?,
        consent_evidence: text("consent_evidence")?,
        accepted_evidence: text("accepted_evidence")?,
        currency: text("currency")?,
    }))
}

async fn source_image(
    connection: &mut PgConnection,
    actor: &HirePayGroupActor,
    handoff_id: &str,
) -> TxResult<Option<String>> {
    let row = sqlx::query(SQL_HIRE_SOURCE_IMAGE)
        .bind(handoff_id)
        .bind(&actor.company_id)
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .bind(actor.department_id.as_deref())
        .bind(actor.department_id.as_deref())
        .fetch_optional(&mut *connection)
        .await
        .map_err(write_err)?;
    match row {
        Some(row) => Ok(row.try_get::<Option<String>, _>("image").map_err(write_err)?),
        None => Ok(None),
    }
}

/// Retained `source()` (hire-handoff-pay-group.ts:35): row + image,
/// 404 when either is missing or the offer is not accepted.
async fn read_source(
    connection: &mut PgConnection,
    actor: &HirePayGroupActor,
    handoff_id: &str,
) -> TxResult<(HireSourceFacts, String)> {
    let row = source_row(connection, &actor.company_id, handoff_id).await?;
    let image = source_image(connection, actor, handoff_id).await?;
    match (row, image) {
        (Some(facts), Some(image)) if facts.offer_status == "accepted" => Ok((facts, image)),
        _ => Err(hire_handoff_not_found().into()),
    }
}

async fn same_currency_group_ids(
    connection: &mut PgConnection,
    company: &str,
    currency: &str,
) -> TxResult<Vec<String>> {
    let rows = sqlx::query(SQL_HIRE_PAY_GROUPS)
        .bind(company)
        .bind(currency)
        .fetch_all(&mut *connection)
        .await
        .map_err(write_err)?;
    rows.iter()
        .map(|row| row.try_get::<String, _>("id").map_err(write_err))
        .collect()
}

fn authority_json(actor: &HirePayGroupActor) -> Value {
    json!({
        "role": actor.role,
        "assignmentId": actor.assignment_id,
        "companyId": actor.company_id,
        "branchId": actor.branch_id,
        "departmentId": actor.department_id,
        "userId": actor.user_id,
    })
}

/// Retained receipt/audit/outbox ledger (`nativePpLedger` shapes):
/// receipt first (conflict on a duplicate key), then audit and outbox
/// under the caller key, all on this unit.
async fn insert_ledger(
    connection: &mut PgConnection,
    actor: &HirePayGroupActor,
    key: &str,
    request_hash: &str,
    record_id: &str,
    result: &Value,
    now: i64,
) -> TxResult<()> {
    let authority = authority_json(actor);
    let authority_text = authority.to_string();
    let changed = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,\
         result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
         ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind(OPERATION)
    .bind(&actor.user_id)
    .bind(request_hash)
    .bind(record_id)
    .bind(serde_json::to_string(result).map_err(|_| TxError::Business(unavailable()))?)
    .bind(now)
    .bind(&authority_text)
    .execute(&mut *connection)
    .await
    .map_err(write_err)?
    .rows_affected();
    if changed != 1 {
        return Err(idempotency_conflict().into());
    }
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,\
         record_id,record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,$10) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("pp-native-audit-{key}"))
    .bind(key)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(OPERATION)
    .bind("people")
    .bind(record_id)
    .bind(1_i64)
    .bind(now)
    .bind(&authority_text)
    .execute(&mut *connection)
    .await
    .map_err(write_err)?;
    let payload = json!({
        "operation": OPERATION,
        "recordId": record_id,
        "requestHash": request_hash,
        "result": result,
        "authority": authority,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,\
         aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("pp-native-outbox-{key}"))
    .bind(key)
    .bind(OPERATION)
    .bind("people")
    .bind(record_id)
    .bind(1_i64)
    .bind(&payload)
    .bind(now)
    .execute(&mut *connection)
    .await
    .map_err(write_err)?;
    Ok(())
}

/// Created-image field witness (hire-handoff-pay-group.ts:60): the
/// stored row must match the normalized input exactly.
fn witness_matches(image: &str, input: &HirePayGroupInput, user_id: &str) -> bool {
    let Ok(row) = serde_json::from_str::<Value>(image) else {
        return false;
    };
    let text = |column: &str| row.get(column).and_then(Value::as_str);
    let overtime = row
        .get("overtime_multiplier_bps")
        .and_then(|value| {
            value
                .as_i64()
                .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
        })
        .unwrap_or_default();
    text("name") == Some(input.name.as_str())
        && text("country_code") == Some(input.country_code.as_str())
        && text("currency") == Some(input.currency.as_str())
        && text("frequency") == Some(input.frequency.as_str())
        && text("timezone") == Some(input.timezone.as_str())
        && overtime == input.overtime_bps
        && text("proration_method") == Some(input.proration_method.as_str())
        && text("status") == Some("active")
        && text("created_by") == Some(user_id)
}

/// Production engine over one Holding pool. Composition mounts it via
/// `HirePayGroupPorts::with_pg` (or `with_production_pg`).
pub struct PgHirePayGroupEngine {
    pool: DatabasePool,
}

impl PgHirePayGroupEngine {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl HirePayGroupEnginePort for PgHirePayGroupEngine {
    fn create_pay_group<'a>(
        &'a self,
        actor: &'a HirePayGroupActor,
        handoff_id: &'a str,
        body: &'a Value,
        key: &'a str,
    ) -> HirePayGroupFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let who = actor.clone();
        let handoff = handoff_id.to_owned();
        let raw = body.clone();
        let command_key = key.to_owned();
        let production = production_env();
        Box::pin(async move {
            require_company_authority(&who)?;
            if !valid_id(&handoff) || !valid_id(&who.company_id) || !valid_id(&who.user_id) {
                return Err(invalid("VALIDATION_FAILED", "Missing context header."));
            }
            if !valid_hire_pay_group(&raw) {
                return Err(invalid(
                    "VALIDATION_FAILED",
                    "Invalid hire pay-group preparation.",
                ));
            }
            let Some((expected_offer, expected_candidate, input)) = normalize_input(&raw) else {
                return Err(invalid(
                    "VALIDATION_FAILED",
                    "Invalid hire pay-group preparation.",
                ));
            };
            let company = who.company_id.clone();
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let who = who.clone();
                let handoff = handoff.clone();
                let key = command_key.clone();
                let input = input.clone();
                let company = company.clone();
                Box::pin(async move {
                    leases(&mut *connection, &company, production).await?;
                    let authorized = authority(&mut *connection, &who, production).await?;
                    let (before, before_image) =
                        read_source(&mut *connection, &who, &handoff).await?;
                    let receipt =
                        sqlx::query(SQL_HIRE_RECEIPT_REPLAY).bind(&key).fetch_optional(&mut *connection).await.map_err(write_err)?;
                    let purpose = if receipt.is_some() {
                        CapabilityPurpose::History
                    } else {
                        CapabilityPurpose::SettleExisting
                    };
                    let now = now_ms()?;
                    require_purchase(&mut *connection, &company, purpose, now).await?;
                    exec(&mut *connection, SQL_LOCK_COMPANY_PACKAGE_GRANTS).await?;
                    let bound = envelope(&handoff, expected_offer, expected_candidate, &input);
                    let (result_id, replay) = match receipt {
                        Some(row) => {
                            let record_id: String =
                                row.try_get("record_id").map_err(write_err)?;
                            let stored_hash: String =
                                row.try_get("request_hash").map_err(write_err)?;
                            if stored_hash
                                != fingerprint(&who, OPERATION, &record_id, &bound)
                            {
                                return Err(idempotency_conflict().into());
                            }
                            let stored: Option<String> =
                                row.try_get("result_json").map_err(write_err)?;
                            let parsed = stored
                                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                                .filter(|value| {
                                    value.get("id").and_then(Value::as_str).is_some()
                                })
                                .ok_or_else(|| TxError::Business(unavailable()))?;
                            (
                                parsed["id"].as_str().unwrap_or_default().to_owned(),
                                true,
                            )
                        }
                        None => {
                            let today = utc_date(now);
                            if !eligible(&before, &today)
                                || before.offer_version != expected_offer
                                || before.candidate_version != expected_candidate
                            {
                                return Err(conflict(
                                    "HIRE_HANDOFF_SOURCE_CHANGED",
                                    "Review the current accepted offer and candidate before pay-group preparation.",
                                )
                                .into());
                            }
                            let consumed = sqlx::query(SQL_HIRE_HANDOFF_CONSUMED)
                                .bind(&handoff)
                                .bind(&company)
                                .fetch_optional(&mut *connection)
                                .await
                                .map_err(write_err)?;
                            if consumed.is_some() {
                                return Err(already_consumed().into());
                            }
                            if input.currency != before.currency {
                                return Err(unprocessable(
                                    "HIRE_PAY_GROUP_INVALID",
                                    "The pay group must use the actual accepted offer currency.",
                                )
                                .into());
                            }
                            if !same_currency_group_ids(
                                &mut *connection,
                                &company,
                                &before.currency,
                            )
                            .await?
                            .is_empty()
                            {
                                return Err(already_available().into());
                            }
                            let group_id = format!("paygrp-{}", uuid::Uuid::new_v4());
                            sqlx::query(SQL_PAY_GROUP_INSERT)
                                .bind(&group_id)
                                .bind(&company)
                                .bind(&input.name)
                                .bind(&input.country_code)
                                .bind(&input.currency)
                                .bind(&input.frequency)
                                .bind(&input.timezone)
                                .bind(input.overtime_bps)
                                .bind(&input.proration_method)
                                .bind(&who.user_id)
                                .bind(now)
                                .bind(now)
                                .execute(&mut *connection)
                                .await
                                .map_err(write_err)?;
                            let result = json!({
                                "id": group_id,
                                "name": input.name,
                                "countryCode": input.country_code,
                                "currency": input.currency,
                                "frequency": input.frequency,
                                "timezone": input.timezone,
                                "overtimeMultiplierBps": input.overtime_bps,
                                "prorationMethod": input.proration_method,
                                "status": "active",
                            });
                            let hash =
                                fingerprint(&who, OPERATION, &group_id, &bound);
                            insert_ledger(
                                &mut *connection,
                                &who,
                                &key,
                                &hash,
                                &group_id,
                                &result,
                                now,
                            )
                            .await?;
                            (group_id, false)
                        }
                    };
                    for sql in SQL_FINANCE_FLUSH {
                        exec(&mut *connection, sql).await?;
                    }
                    let final_image =
                        authority(&mut *connection, &who, production).await?;
                    if final_image != authorized {
                        return Err(queued_authority_changed(
                            "The original HR preparation authority changed.",
                        )
                        .into());
                    }
                    let (_, after_image) =
                        read_source(&mut *connection, &who, &handoff).await?;
                    if after_image != before_image {
                        return Err(conflict(
                            "HIRE_PAY_GROUP_SOURCE_CHANGED",
                            "The accepted hire changed before pay-group creation committed.",
                        )
                        .into());
                    }
                    let image_row = sqlx::query(SQL_HIRE_PAY_GROUP_IMAGE)
                        .bind(&result_id)
                        .bind(&company)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(write_err)?;
                    let image = image_row
                        .and_then(|row| row.try_get::<Option<String>, _>("image").ok().flatten())
                        .ok_or_else(|| {
                            TxError::Business(conflict(
                                "HIRE_PAY_GROUP_SOURCE_CHANGED",
                                "The original Company pay group is unavailable.",
                            ))
                        })?;
                    if !replay {
                        let groups = same_currency_group_ids(
                            &mut *connection,
                            &company,
                            &before.currency,
                        )
                        .await?;
                        if !witness_matches(&image, &input, &who.user_id)
                            || groups.iter().any(|id| id != &result_id)
                        {
                            return Err(conflict(
                                "HIRE_PAY_GROUP_SOURCE_CHANGED",
                                "The actual created Company pay group changed before commit.",
                            )
                            .into());
                        }
                    }
                    require_purchase(&mut *connection, &company, purpose, now).await?;
                    Ok(json!({
                        "id": result_id,
                        "handoffId": handoff,
                        "status": "active",
                        "currency": input.currency,
                    }))
                })
            })
            .await
            .map_err(map_err)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hire_witness_matches_normalized_input() {
        let input = HirePayGroupInput {
            name: "Monthly THB".into(),
            country_code: "TH".into(),
            currency: "THB".into(),
            frequency: "monthly".into(),
            timezone: "UTC".into(),
            overtime_bps: 15_000,
            proration_method: "calendar_days".into(),
        };
        let image = json!({
            "name": "Monthly THB",
            "country_code": "TH",
            "currency": "THB",
            "frequency": "monthly",
            "timezone": "UTC",
            "overtime_multiplier_bps": 15_000,
            "proration_method": "calendar_days",
            "status": "active",
            "created_by": "u-1",
        })
        .to_string();
        assert!(witness_matches(&image, &input, "u-1"));
        assert!(!witness_matches(&image, &input, "u-2"));
        assert!(!witness_matches("not-json", &input, "u-1"));
    }

    #[tokio::test]
    async fn hire_engine_pre_tx_gates_fail_closed_without_db() {
        // Scope/permission gates run before any pool use: a lazy pool
        // to an unreachable host must never be touched by these calls.
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        let config =
            DatabaseConfig::from_url("postgres://unused:unused@127.0.0.1:1/unused").unwrap();
        let pool = connect_pool_lazy(&config, PoolLimits::default()).unwrap();
        let engine = PgHirePayGroupEngine::new(pool);
        let body = json!({
            "expectedOfferVersion": 3,
            "expectedCandidateVersion": 2,
            "input": {"name": "Monthly THB", "countryCode": "TH", "currency": "THB", "frequency": "monthly"},
        });
        let scoped = HirePayGroupActor {
            company_id: "acme-co".into(),
            user_id: "u-1".into(),
            assignment_id: "a-1".into(),
            permissions: vec!["people.manage".into(), "payroll.prepare".into()],
            role: Some("hr-role".into()),
            branch_id: Some("branch-1".into()),
            department_id: None,
        };
        let denied = engine
            .create_pay_group(&scoped, "handoff-1", &body, "key-1")
            .await
            .unwrap_err();
        assert_eq!(denied.code, "COMPANY_HR_SCOPE_REQUIRED");

        let unprivileged = HirePayGroupActor {
            permissions: vec!["people.manage".into()],
            branch_id: None,
            ..scoped
        };
        let denied = engine
            .create_pay_group(&unprivileged, "handoff-1", &body, "key-1")
            .await
            .unwrap_err();
        assert_eq!(denied.code, "PERMISSION_REQUIRED");
    }
}


