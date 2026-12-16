//! sqlx execution of the migrated country-packs read. This is the only layer
//! that executes SQL for this operation: the `readListCountryPacksEffect`
//! statement from `adapters/people-payroll.ts` is rendered verbatim (no binds).
//! Columns, ordering and shape are unchanged. No IAM authority, commercial
//! package admission or command write happens here.

use super::application::{CREATE_OPERATION, CountryPackActor, CountryPackFuture, CountryPacksRead, authority_json, fingerprint, transition_operation};
use super::domain::{CountryPackRow, CreateCountryPackInput, CreatedCountryPack, TransitionCountryPackInput, TransitionedCountryPack, evidence_missing, invalid, invalid_transition, pack_changed, pack_not_found, parse_create_input, parse_transition_input, recognized_thai_pack, self_review_forbidden, unavailable, valid_id, write_unavailable};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgTransactionError, PgUnitOfWork, TransactionOptions,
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

use sqlx::{Connection, PgConnection};
type Error = PgTransactionError<BusinessError>;

fn refused(error: BusinessError) -> Error { error.into() }

fn unavailable_write() -> Error { write_unavailable().into() }

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("PAYROLL_COMMAND_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("PAYROLL_COMMAND_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}



use erpx_platform_shared_server::public::{CommandKey, FailureKind};
pub const SQL_INSERT_COUNTRY_PACK: &str = "INSERT INTO hr_country_packs(id,country_code,version,status,rules_json,export_formats_json,created_by,created_at,updated_at,adapter_id,source_digest,effective_from,effective_to) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)";
pub const SQL_INSERT_COUNTRY_PACK_SHA256: &str = "75031ccfec089515fcb78304b49bb7edbbc2e5e7691c4a643c8972037af1f0e7";
pub const SQL_TRANSITION_COUNTRY_PACK: &str = "UPDATE hr_country_packs SET status=$1,approval_evidence=$2,validated_by=$3,record_version=record_version+1,updated_at=$4 WHERE id=$5";
pub const SQL_TRANSITION_COUNTRY_PACK_SHA256: &str = "54f0687eb15d180d40e3a76e1e13d45e25ad4a1b326d472e895e1b22ae684f02";
pub const SQL_READ_TRANSITION_PACK: &str = "SELECT status,country_code,version,rules_json,created_by,record_version,source_digest,adapter_id FROM hr_country_packs WHERE id=$1";
pub const SQL_READ_TRANSITION_PACK_SHA256: &str = "1c2e0259518564829946f82e879d25c176ab60db77b077faa8c8aa4e17bb912f";
pub const SQL_GUARD_COUNTRY_PACK_STATUS: &str = "SELECT 1 FROM hr_country_packs WHERE id=$1 AND status=$2 AND record_version=$3 AND source_digest=$4";
pub const SQL_GUARD_COUNTRY_PACK_STATUS_SHA256: &str = "e9ec39ef3e7f084607da1d60140ded7a422f01247b94b48876c78f29821b0f60";
pub const SQL_DECISION_EVIDENCE_INSERT: &str = "INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)";
pub const SQL_DECISION_EVIDENCE_INSERT_SHA256: &str = "6399b3e120ba81a251d11d5e45204f5aedc96e4aeb616b25b9f43bb7c466e77d";
struct PackRow {
    status: String, country_code: String, version: String,
    rules_json: String, created_by: String, record_version: i64,
    source_digest: Option<String>, adapter_id: Option<String>,
}


async fn replay_country_pack(
    c: &mut PgConnection,
    actor: &CountryPackActor,
    key: &CommandKey,
    operation: &str,
    record_id: &str,
    input_value: &serde_json::Value,
) -> Result<Option<serde_json::Value>, Error> {
    let row = sqlx::query(
        "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1 AND operation=$2 \
         AND record_id=$3 AND actor_id=$4 AND authority_json::jsonb->>'companyId'=$5",
    )
    .bind(key.as_str())
    .bind(operation)
    .bind(record_id)
    .bind(&actor.user_id)
    .bind(&actor.company_id)
    .fetch_optional(&mut *c)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let saved: String = row.try_get("request_hash").map_err(|_| unavailable())?;
    if saved != fingerprint(actor, operation, record_id, input_value) {
        return Err(refused(BusinessError::new(
            FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        )));
    }
    let raw: Option<String> = row.try_get("result_json").map_err(|_| unavailable())?;
    let value = raw
        .and_then(|value| serde_json::from_str::<serde_json::Value>(&value).ok())
        .ok_or_else(unavailable)?;
    Ok(Some(value))
}

async fn replay_create_receipt(
    c: &mut PgConnection,
    actor: &CountryPackActor,
    key: &CommandKey,
    input: &CreateCountryPackInput,
) -> Result<Option<serde_json::Value>, Error> {
    let record_id = format!("pack-{}", key.as_str());
    let input_value = serde_json::to_value(input).map_err(|_| unavailable_write())?;
    replay_country_pack(c, actor, key, CREATE_OPERATION, &record_id, &input_value).await
}

async fn replay_country_pack_receipt(
    c: &mut PgConnection,
    actor: &CountryPackActor,
    key: &CommandKey,
    operation: &str,
    pack_id: &str,
    input: &TransitionCountryPackInput,
) -> Result<Option<serde_json::Value>, Error> {
    let input_value = serde_json::to_value(input).map_err(|_| unavailable_write())?;
    replay_country_pack(c, actor, key, operation, pack_id, &input_value).await
}

async fn retain_country_pack_receipt(
    c: &mut PgConnection,
    actor: &CountryPackActor,
    key: &CommandKey,
    operation: &str,
    record_id: &str,
    request_hash: &str,
    result: &serde_json::Value,
    record_version: i64,
    now: i64,
) -> Result<(), Error> {
    let authority = authority_json(actor);
    let result_json = result.to_string();
    sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(key.as_str())
    .bind(operation)
    .bind(&actor.user_id)
    .bind(request_hash)
    .bind(record_id)
    .bind(&result_json)
    .bind(now)
    .bind(&authority)
    .execute(&mut *c)
    .await?;
    let record_type = operation
        .split('.')
        .take(2)
        .collect::<Vec<_>>()
        .join("_");
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
         VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7,$4,$8,$9)",
    )
    .bind(key.as_str())
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(operation)
    .bind(&record_type)
    .bind(record_id)
    .bind(record_version)
    .bind(now)
    .bind(&authority)
    .execute(&mut *c)
    .await?;
    let payload = serde_json::json!({
        "authority": serde_json::from_str::<serde_json::Value>(&authority).unwrap_or(serde_json::Value::Null),
        "id": record_id,
        "companyId": actor.company_id,
        "branchId": serde_json::Value::Null,
        "departmentId": serde_json::Value::Null,
        "version": record_version,
    });
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(key.as_str())
    .bind(operation)
    .bind(&record_type)
    .bind(record_id)
    .bind(record_version)
    .bind(payload.to_string())
    .bind(now)
    .execute(&mut *c)
    .await?;
    Ok(())
}

pub async fn country_pack_receipt_prior(c: &mut PgConnection, key: &CommandKey) -> Result<bool, Error> {
    let row = sqlx::query("SELECT 1 FROM command_receipts WHERE command_id=$1")
        .bind(key.as_str())
        .fetch_optional(&mut *c)
        .await?;
    Ok(row.is_some())
}

pub async fn create_country_pack(
    c: &mut PgConnection, actor: &CountryPackActor, body: &serde_json::Value,
    key: &CommandKey, now: i64,
) -> Result<serde_json::Value, Error> {
    serializable(c).await?;
    let input = parse_create_input(body).map_err(refused)?;
    // Replay-by-key probe (TS command() :658-667): stored record_id
    // feeds the fingerprint, so probe precedes id generation.
    if let Some(prior) = replay_create_receipt(c, actor, key, &input).await? {
        return Ok(prior);
    }
    let recognized = match recognized_thai_pack(&input.rules, &input.country_code, &input.version) {
        Ok(recognized) => Some(recognized),
        Err(error) if error.code == "PAYROLL_ADAPTER_RULES_UNSUPPORTED" => None,
        Err(error) => return Err(refused(error)),
    };
    let pack_id = format!("pack-{}", key.as_str());
    let result = CreatedCountryPack {
        id: pack_id.clone(), country_code: input.country_code.clone(),
        version: input.version.clone(), status: "testing".to_owned(),
        record_version: 1,
        adapter_id: recognized.as_ref().map(|r| r.adapter_id.to_owned()),
    };
    sqlx::query(SQL_INSERT_COUNTRY_PACK)
        .bind(&pack_id).bind(&input.country_code).bind(&input.version).bind("testing")
        .bind(serde_json::to_string(&input.rules).map_err(|_| unavailable_write())?)
        .bind(serde_json::to_string(&input.export_formats).map_err(|_| unavailable_write())?)
        .bind(&actor.user_id).bind(now).bind(now)
        .bind(recognized.as_ref().map(|r| r.adapter_id))
        .bind(recognized.as_ref().map(|r| r.source_digest))
        .bind(recognized.as_ref().map(|r| r.effective_from))
        .bind(recognized.as_ref().map(|r| r.effective_to))
        .execute(&mut *c).await.map_err(|_| unavailable_write())?;
    let value = serde_json::to_value(&result).map_err(|_| unavailable_write())?;
    let input_value = serde_json::to_value(&input).map_err(|_| unavailable_write())?;
    retain_country_pack_receipt(c, actor, key, CREATE_OPERATION, &pack_id, &fingerprint(actor, CREATE_OPERATION, &pack_id, &input_value), &value, 1, now).await?;
    Ok(value)
}
pub async fn transition_country_pack(
    c: &mut PgConnection, actor: &CountryPackActor, pack_id: &str,
    body: &serde_json::Value, key: &CommandKey, now: i64,
) -> Result<serde_json::Value, Error> {
    serializable(c).await?;
    let input = parse_transition_input(body).map_err(refused)?;
    let operation = transition_operation(&input.status);
    if let Some(prior) = replay_country_pack_receipt(c, actor, key, &operation, pack_id, &input).await? {
        return Ok(prior);
    }
    let row = sqlx::query(SQL_READ_TRANSITION_PACK).bind(pack_id)
        .fetch_optional(&mut *c).await.map_err(|_| unavailable_write())?;
    let Some(row) = row else { return Err(refused(pack_not_found())); };
    let pack = PackRow {
        status: text(&row, "status")?, country_code: text(&row, "country_code")?,
        version: text(&row, "version")?, rules_json: text(&row, "rules_json")?,
        created_by: text(&row, "created_by")?, record_version: integer(&row, "record_version")?,
        source_digest: optional_text(&row, "source_digest"),
        adapter_id: optional_text(&row, "adapter_id"),
    };
    if pack.record_version != input.expected_version {
        return Err(refused(pack_changed()));
    }
    if actor.same_person(&pack.created_by) {
        return Err(refused(self_review_forbidden()));
    }
    let allowed = (pack.status == "testing" && input.status == "validated")
        || (pack.status == "validated" && input.status == "active")
        || (pack.status == "active" && input.status == "superseded");
    if !allowed {
        return Err(refused(invalid_transition()));
    }
    let rules: serde_json::Value = serde_json::from_str(&pack.rules_json).map_err(|_| unavailable_write())?;
    let recognized = recognized_thai_pack(&rules, &pack.country_code, &pack.version).map_err(refused)?;
    if pack.source_digest.as_deref() != Some(recognized.source_digest)
        || pack.adapter_id.as_deref() != Some(recognized.adapter_id) {
        return Err(refused(evidence_missing()));
    }
    let guard = sqlx::query(SQL_GUARD_COUNTRY_PACK_STATUS)
        .bind(pack_id).bind(&pack.status).bind(pack.record_version).bind(&pack.source_digest)
        .fetch_optional(&mut *c).await.map_err(|_| unavailable_write())?;
    if guard.is_none() {
        return Err(refused(pack_changed()));
    }
    let updated = sqlx::query(SQL_TRANSITION_COUNTRY_PACK)
        .bind(&input.status).bind(&input.proof).bind(&actor.user_id).bind(now).bind(pack_id)
        .execute(&mut *c).await.map_err(|_| unavailable_write())?;
    if updated.rows_affected() != 1 {
        return Err(refused(pack_changed()));
    }
    sqlx::query(SQL_DECISION_EVIDENCE_INSERT)
        .bind(format!("country-pack-evidence-{}", key.as_str()))
        .bind(key.as_str()).bind(pack_id).bind(&operation)
        .bind(&actor.user_id).bind(&actor.assignment_id)
        .bind(pack.record_version).bind(recognized.source_digest).bind(now)
        .execute(&mut *c).await.map_err(|_| unavailable_write())?;
    let result = TransitionedCountryPack {
        id: pack_id.to_owned(), status: input.status.clone(),
        record_version: pack.record_version + 1,
    };
    let value = serde_json::to_value(&result).map_err(|_| unavailable_write())?;
    let input_value = serde_json::to_value(&input).map_err(|_| unavailable_write())?;
    retain_country_pack_receipt(c, actor, key, &operation, pack_id, &fingerprint(actor, &operation, pack_id, &input_value), &value, pack.record_version + 1, now).await?;
    Ok(value)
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
}
