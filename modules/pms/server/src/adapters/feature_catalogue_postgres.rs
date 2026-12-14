//! PostgreSQL owner adapter for the native feature catalogue.
//!
//! This layer executes only PMS-owned SQL: the retained
//! `pms_rd_rollout_list` read, the `pms_w001` rollout upsert (the
//! authoritative owner-write statement, `$` binds), the
//! `pms_guard_rollout_version` version read and the
//! `feature.rollout.change` command receipt read/insert on the
//! caller's serializable unit. No SQL or table name is caller input.
//!
//! Unprovable owner-locally, left to composition ports (see
//! `application::feature_catalogue`): readiness, release acceptance,
//! engineering and inventory facts; the workflow replay fingerprint
//! and authority validation (composition supplies `request_hash`);
//! and the `authorityGuard` / release-guard command assertions, which
//! the retained executor runs beside this upsert in the same unit.
//! A stale expected version surfaces here as
//! `FEATURE_ROLLOUT_VERSION_CONFLICT`; the retained assertion-failure
//! mapping belongs to that executor.
use crate::application::feature_catalogue::{
    FeatureCatalogueReadRepository, FeatureRolloutWriter,
};
use crate::application::room_board::PmsBoardFuture;
use crate::domain::feature_catalogue::{
    FeatureRegistryEntry, FeatureRolloutChangeInput, FeatureRolloutChangeResult,
    FeatureRolloutRow, idempotency_conflict, version_conflict,
};
use crate::domain::room_board::PmsBoardActor;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row, postgres::PgRow};
use std::sync::OnceLock;

type Error = PgTransactionError<BusinessError>;

/// Retained `pms_rd_rollout_list` projection, byte-stable column order.
pub const ROLLOUT_LIST_SQL: &str = "SELECT module_id,rollout_state,version,reason,changed_at FROM company_feature_rollouts WHERE company_id=$1";
/// Retained `pms_w001` upsert with positional binds:
/// company, module, state, next version, reason, actor, now.
pub const ROLLOUT_UPSERT_SQL: &str = "INSERT INTO company_feature_rollouts(company_id,module_id,rollout_state,version,reason,changed_by,changed_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(company_id,module_id) DO UPDATE SET rollout_state=excluded.rollout_state,version=excluded.version,reason=excluded.reason,changed_by=excluded.changed_by,changed_at=excluded.changed_at";
/// Retained `pms_guard_rollout_version` condition as a scalar read.
pub const ROLLOUT_VERSION_SQL: &str = "SELECT COALESCE((SELECT version FROM company_feature_rollouts WHERE company_id=$1 AND module_id=$2),0)";

const RECEIPT_READ_SQL: &str = "SELECT operation,request_hash,record_id,result_json FROM command_receipts WHERE command_id=$1 FOR UPDATE";
const RECEIPT_INSERT_SQL: &str = "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING";
pub const FEATURE_ROLLOUT_OPERATION: &str = "feature.rollout.change";

fn read_invalid() -> Error {
    PgTransactionError::from(BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Unavailable,
        "FEATURE_CATALOGUE_READ_INVALID",
        "The feature catalogue could not be read.",
    ))
}

async fn serializable(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(read_invalid());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(read_invalid());
    }
    Ok(())
}

fn row_from(row: &PgRow) -> Result<FeatureRolloutRow, Error> {
    Ok(FeatureRolloutRow {
        module_id: row.try_get("module_id")?,
        rollout_state: row.try_get("rollout_state")?,
        version: row.try_get("version")?,
        reason: row.try_get("reason")?,
        changed_at: row.try_get("changed_at")?,
    })
}

/// Registry entries parsed once from the same catalogue JSON the TS
/// `moduleRegistry` loads (`platform/catalogue/src/module-registry.json`),
/// in registry order: id, name and section ids only.
pub fn registry_entries() -> &'static [FeatureRegistryEntry] {
    static ENTRIES: OnceLock<Vec<FeatureRegistryEntry>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        let value: Value = serde_json::from_str(include_str!(
            "../../../../../platform/catalogue/src/module-registry.json"
        ))
        .expect("module registry JSON must be valid");
        value
            .as_array()
            .expect("module registry must be an array")
            .iter()
            .map(|module| FeatureRegistryEntry {
                id: module["id"].as_str().expect("module id").to_owned(),
                name: module["name"].as_str().expect("module name").to_owned(),
                section_ids: module["sections"]
                    .as_array()
                    .map(|sections| {
                        sections
                            .iter()
                            .filter_map(|s| s["id"].as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default(),
            })
            .collect()
    })
}

/// Rollout read bound to the caller's connection or transaction.
pub struct PgFeatureCatalogueRead<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgFeatureCatalogueRead<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }
}

impl FeatureCatalogueReadRepository for PgFeatureCatalogueRead<'_> {
    type Error = Error;

    fn rollouts<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<FeatureRolloutRow>, Self::Error> {
        let company = company_id.to_owned();
        Box::pin(async move {
            let rows = sqlx::query(ROLLOUT_LIST_SQL)
                .bind(&company)
                .fetch_all(&mut *self.connection)
                .await?;
            rows.iter().map(row_from).collect()
        })
    }
}

/// Workflow command writer on the caller's serializable unit: receipt
/// replay plus version-guarded `pms_w001` upsert and receipt insert.
pub struct PgFeatureRolloutWriter<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgFeatureRolloutWriter<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    async fn upsert(
        connection: &mut PgConnection,
        actor: &PmsBoardActor,
        input: &FeatureRolloutChangeInput,
        next_version: i64,
        now: i64,
    ) -> Result<(), Error> {
        sqlx::query(ROLLOUT_UPSERT_SQL)
            .bind(&actor.company_id)
            .bind(&input.module_id)
            .bind(&input.state)
            .bind(next_version)
            .bind(&input.reason)
            .bind(&actor.user_id)
            .bind(now)
            .execute(&mut *connection)
            .await?;
        Ok(())
    }
}

impl FeatureRolloutWriter for PgFeatureRolloutWriter<'_> {
    type Error = Error;

    fn replay<'a>(
        &'a mut self,
        actor: &'a PmsBoardActor,
        key: &'a str,
        request_hash: &'a str,
        input: &'a FeatureRolloutChangeInput,
    ) -> PmsBoardFuture<'a, Option<FeatureRolloutChangeResult>, Self::Error> {
        let key = key.to_owned();
        let hash = request_hash.to_owned();
        let expected_record = input.command_id(&actor.company_id);
        Box::pin(async move {
            serializable(self.connection).await?;
            let row = sqlx::query(RECEIPT_READ_SQL)
                .bind(&key)
                .fetch_optional(&mut *self.connection)
                .await?;
            let Some(row) = row else { return Ok(None) };
            let operation: String = row.try_get("operation")?;
            let stored_hash: String = row.try_get("request_hash")?;
            let record: String = row.try_get("record_id")?;
            if operation != FEATURE_ROLLOUT_OPERATION
                || stored_hash != hash
                || record != expected_record
            {
                return Err(Error::from(idempotency_conflict()));
            }
            let raw: Option<String> = row.try_get("result_json")?;
            let result = raw
                .and_then(|value| serde_json::from_str::<FeatureRolloutChangeResult>(&value).ok())
                .ok_or_else(|| Error::from(idempotency_conflict()))?;
            Ok(Some(result))
        })
    }

    fn commit<'a>(
        &'a mut self,
        actor: &'a PmsBoardActor,
        key: &'a str,
        request_hash: &'a str,
        input: &'a FeatureRolloutChangeInput,
        next_version: i64,
        now: i64,
    ) -> PmsBoardFuture<'a, FeatureRolloutChangeResult, Self::Error> {
        let actor = actor.clone();
        let key = key.to_owned();
        let hash = request_hash.to_owned();
        let input = input.clone();
        Box::pin(async move {
            serializable(self.connection).await?;
            let current: i64 = sqlx::query_scalar(ROLLOUT_VERSION_SQL)
                .bind(&actor.company_id)
                .bind(&input.module_id)
                .fetch_one(&mut *self.connection)
                .await?;
            if current != input.expected_version {
                return Err(Error::from(version_conflict()));
            }
            Self::upsert(
                self.connection,
                &actor,
                &input,
                next_version,
                now,
            )
            .await?;
            let result = FeatureRolloutChangeResult {
                id: input.module_id.clone(),
                state: input.state.clone(),
                version: next_version,
            };
            let raw = serde_json::to_string(&result).map_err(|_| Error::from(idempotency_conflict()))?;
            let changed = sqlx::query(RECEIPT_INSERT_SQL)
                .bind(&key)
                .bind(FEATURE_ROLLOUT_OPERATION)
                .bind(&actor.user_id)
                .bind(&hash)
                .bind(input.command_id(&actor.company_id))
                .bind(raw)
                .bind(now)
                .bind(Option::<String>::None)
                .execute(&mut *self.connection)
                .await?
                .rows_affected();
            if changed != 1 {
                return Err(Error::from(idempotency_conflict()));
            }
            Ok(result)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_pins_retained_statements() {
        assert_eq!(
            ROLLOUT_LIST_SQL,
            "SELECT module_id,rollout_state,version,reason,changed_at FROM company_feature_rollouts WHERE company_id=$1"
        );
        assert!(ROLLOUT_UPSERT_SQL.contains("INSERT INTO company_feature_rollouts"));
        assert!(ROLLOUT_UPSERT_SQL.contains("ON CONFLICT(company_id,module_id) DO UPDATE"));
        assert!(ROLLOUT_VERSION_SQL.contains("COALESCE((SELECT version FROM company_feature_rollouts"));
    }

    #[test]
    fn registry_entries_match_catalogue_json_shape() {
        let entries = registry_entries();
        assert_eq!(entries.len(), 33);
        assert_eq!(entries[0].id, "brand");
        assert_eq!(entries[0].name, "Brand");
        assert!(entries[0].section_ids.contains(&"drafts".to_owned()));
        let pms = entries.iter().find(|e| e.id == "pms").expect("pms entry");
        assert!(!pms.section_ids.is_empty());
        let legal = entries.iter().find(|e| e.id == "legal").expect("legal entry");
        assert!(!legal.name.is_empty());
        assert_eq!(entries.last().expect("last").id, "manage_erpx");
    }
}
