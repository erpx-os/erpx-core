use crate::application::field_sharing::{
    AppGrantBatchReceipt, InstallationPairRepository, PairAppGrantRepository, PairFuture,
};
use crate::domain::field_sharing::{
    AppGrantBatchOutcome, FieldAccess, FieldAccessGrant, FieldClass, FieldDisposition,
    FieldSharingKey, FieldSharingPolicy, InstallationId, InstallationPair, PairAppGrant,
    PairAppGrantState, PairDirection, PairState, PublicationRegistry, PublishedField,
    SharingDisposition, SnapshotFreshness, app_grant_invalid, field_policy_invalid,
    pair_revision_stale,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
use serde::Deserialize;
use sqlx::{Connection, PgConnection, Row};

pub type FieldSharingError = PgTransactionError<BusinessError>;


fn stored_invalid() -> FieldSharingError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FIELD_SHARING_STORED_INVALID",
        "The stored installation pair record is unavailable.",
    )
    .into()
}

fn record_id(
    row: &sqlx::postgres::PgRow,
    column: &str,
) -> Result<RecordId, FieldSharingError> {
    RecordId::new(row.try_get::<String, _>(column)?).map_err(|_| stored_invalid())
}

fn map_pair(row: &sqlx::postgres::PgRow) -> Result<InstallationPair, FieldSharingError> {
    let state = PairState::parse(&row.try_get::<String, _>("state")?).ok_or_else(stored_invalid)?;
    Ok(InstallationPair {
        id: record_id(row, "id")?,
        holding_id: HoldingId::new(row.try_get::<String, _>("holding_id")?)
            .map_err(|_| stored_invalid())?,
        company_id: CompanyId::new(row.try_get::<String, _>("company_id")?)
            .map_err(|_| stored_invalid())?,
        initiator_company_id: CompanyId::new(row.try_get::<String, _>("initiator_company_id")?)
            .map_err(|_| stored_invalid())?,
        peer_company_id: CompanyId::new(row.try_get::<String, _>("peer_company_id")?)
            .map_err(|_| stored_invalid())?,
        initiator_installation_id: InstallationId::new(
            row.try_get::<String, _>("initiator_installation_id")?,
        )
        .map_err(|_| stored_invalid())?,
        peer_installation_id: InstallationId::new(row.try_get::<String, _>("peer_installation_id")?)
            .map_err(|_| stored_invalid())?,
        peer_fingerprint: row.try_get("peer_fingerprint")?,
        agreement_ref: row.try_get("agreement_ref")?,
        grant_revision: row.try_get("grant_revision")?,
        state,
        version: row.try_get("version")?,
        initiator_person_id: row.try_get("initiator_person_id")?,
        initiator_user_id: UserId::new(row.try_get::<String, _>("initiator_user_id")?)
            .map_err(|_| stored_invalid())?,
        peer_approver_person_id: row.try_get("peer_approver_person_id")?,
        peer_approver_user_id: row
            .try_get::<Option<String>, _>("peer_approver_user_id")?
            .map(|value| UserId::new(value))
            .transpose()
            .map_err(|_| stored_invalid())?,
        proposed_at: row.try_get("proposed_at")?,
        effective_at: row.try_get("effective_at")?,
        expires_at: row.try_get("expires_at")?,
        decided_at: row.try_get("decided_at")?,
        terminal_at: row.try_get("terminal_at")?,
    })
}

fn map_grant(row: &sqlx::postgres::PgRow) -> Result<PairAppGrant, FieldSharingError> {
    let mut directions = Vec::new();
    for value in row.try_get::<Vec<String>, _>("directions")? {
        directions.push(PairDirection::parse(&value).ok_or_else(stored_invalid)?);
    }
    let state =
        PairAppGrantState::parse(&row.try_get::<String, _>("state")?).ok_or_else(stored_invalid)?;
    Ok(PairAppGrant {
        pair_id: record_id(row, "pair_id")?,
        package_id: row.try_get("package_id")?,
        directions,
        permission_ids: row.try_get("permission_ids")?,
        grant_revision: row.try_get("grant_revision")?,
        state,
        version: row.try_get("version")?,
    })
}

fn map_access(row: &sqlx::postgres::PgRow) -> Result<FieldAccessGrant, FieldSharingError> {
    let disposition: Option<String> = row.try_get("disposition")?;
    let range_min: Option<i64> = row.try_get("range_min")?;
    let range_max: Option<i64> = row.try_get("range_max")?;
    let can_read: bool = row.try_get("can_read")?;
    let can_write: bool = row.try_get("can_write")?;
    let can_export: bool = row.try_get("can_export")?;
    let access = match (disposition.as_deref(), range_min, range_max) {
        (None, None, None) => FieldAccess::DENY_ALL,
        (Some("locked"), None, None) => FieldAccess {
            disposition: FieldDisposition::Locked,
            can_read,
            can_write,
            can_export,
        },
        (Some("ranged"), Some(min), Some(max)) => FieldAccess {
            disposition: FieldDisposition::Ranged { min, max },
            can_read,
            can_write,
            can_export,
        },
        (Some("delegated"), Some(min), Some(max)) => FieldAccess {
            disposition: FieldDisposition::Delegated { min, max },
            can_read,
            can_write,
            can_export,
        },
        _ => return Err(stored_invalid()),
    };
    access.validate().map_err(|_| stored_invalid())?;
    Ok(FieldAccessGrant {
        key: FieldSharingKey {
            app_id: row.try_get("app_id")?,
            module_id: row.try_get("module_id")?,
            record_type: row.try_get("record_type")?,
            field_id: row.try_get("field_id")?,
        },
        access,
    })
}

pub struct PgFieldSharing<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgFieldSharing<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    async fn ready(&mut self) -> Result<(), FieldSharingError> {
        if !self.connection.is_in_transaction() {
            return Err(PersistenceError::new("FIELD_SHARING_TRANSACTION_REQUIRED").into());
        }
        Ok(())
    }

    async fn fetch_pair(
        connection: &mut PgConnection,
        pair_id: &str,
        lock: bool,
    ) -> Result<Option<InstallationPair>, FieldSharingError> {
        let row = if lock {
            sqlx::query("SELECT id,holding_id,company_id,initiator_company_id,peer_company_id,initiator_installation_id,peer_installation_id,peer_fingerprint,agreement_ref,grant_revision,state,version,initiator_person_id,initiator_user_id,peer_approver_person_id,peer_approver_user_id,proposed_at,effective_at,expires_at,decided_at,terminal_at FROM installation_pairs WHERE id=$1 FOR UPDATE")
            .bind(pair_id)
            .fetch_optional(&mut *connection)
            .await?
        } else {
            sqlx::query("SELECT id,holding_id,company_id,initiator_company_id,peer_company_id,initiator_installation_id,peer_installation_id,peer_fingerprint,agreement_ref,grant_revision,state,version,initiator_person_id,initiator_user_id,peer_approver_person_id,peer_approver_user_id,proposed_at,effective_at,expires_at,decided_at,terminal_at FROM installation_pairs WHERE id=$1")
            .bind(pair_id)
            .fetch_optional(&mut *connection)
            .await?
        };
        row.as_ref().map(map_pair).transpose()
    }

    pub async fn load_publication_registry(
        &mut self,
        pair: &InstallationPair,
        source_installation_id: &InstallationId,
        target_installation_id: &InstallationId,
        freshness: SnapshotFreshness,
    ) -> Result<PublicationRegistry, FieldSharingError> {
        self.ready().await?;
        let rows = sqlx::query(
            "SELECT app_id,module_id,record_type,field_id,sharing,purpose,effective_at,\
             field_class,fresh_until FROM installation_pair_field_sharing WHERE pair_id=$1 \
             ORDER BY app_id,module_id,record_type,field_id",
        )
        .bind(pair.id.as_str())
        .fetch_all(&mut *self.connection)
        .await?;
        let mut fields = Vec::new();
        let mut freshest: Option<i64> = None;
        for row in &rows {
            let Some(class) = row
                .try_get::<Option<String>, _>("field_class")?
                .and_then(|value| FieldClass::parse(&value))
            else {
                continue;
            };
            if !class.is_publishable() {
                continue;
            }
            let sharing =
                SharingDisposition::parse(&row.try_get::<String, _>("sharing")?)
                    .ok_or_else(stored_invalid)?;
            if sharing == SharingDisposition::NotShareable {
                continue;
            }
            let Some(until) = row.try_get::<Option<i64>, _>("fresh_until")? else {
                continue;
            };
            freshest = Some(freshest.map_or(until, |current: i64| current.min(until)));
            fields.push(PublishedField {
                key: FieldSharingKey {
                    app_id: row.try_get("app_id")?,
                    module_id: row.try_get("module_id")?,
                    record_type: row.try_get("record_type")?,
                    field_id: row.try_get("field_id")?,
                },
                sharing,
                purpose: row.try_get("purpose")?,
                kind: class,
                effective_at: row.try_get("effective_at")?,
            });
        }
        let mut freshness = freshness;
        if let Some(until) = freshest {
            freshness.fresh_until = freshness.fresh_until.min(until);
        }
        Ok(PublicationRegistry {
            pair_id: pair.id.clone(),
            company_id: pair.company_id.clone(),
            source_installation_id: source_installation_id.clone(),
            target_installation_id: target_installation_id.clone(),
            grant_revision: pair.grant_revision.clone(),
            freshness,
            fields,
        })
    }

    pub async fn save_field_sharing_policies(
        &mut self,
        policies: &[FieldSharingPolicy],
        accesses: &[FieldAccessGrant],
    ) -> Result<(), FieldSharingError> {
        self.ready().await?;
        let mut seen: Vec<FieldSharingKey> = Vec::with_capacity(accesses.len());
        for grant in accesses {
            grant.access.validate()?;
            if seen.contains(&grant.key) || !policies.iter().any(|policy| policy.key() == grant.key)
            {
                return Err(field_policy_invalid().into());
            }
            seen.push(grant.key.clone());
        }
        for policy in policies {
            policy.validate()?;
            let access = accesses
                .iter()
                .find(|grant| grant.key == policy.key())
                .map(|grant| grant.access);
            let disposition = access.map(|value| value.disposition.as_str());
            let range_min = access.and_then(|value| match value.disposition {
                FieldDisposition::Ranged { min, .. } | FieldDisposition::Delegated { min, .. } => {
                    Some(min)
                }
                FieldDisposition::Locked => None,
            });
            let range_max = access.and_then(|value| match value.disposition {
                FieldDisposition::Ranged { max, .. } | FieldDisposition::Delegated { max, .. } => {
                    Some(max)
                }
                FieldDisposition::Locked => None,
            });
            let written = sqlx::query(
                "INSERT INTO installation_pair_field_sharing(pair_id,app_id,module_id,\
                 record_type,field_id,sharing,purpose,approver_person_id,effective_at,\
                 grant_revision,version,field_class,fresh_until,disposition,range_min,range_max,\
                 can_read,can_write,can_export,created_at,updated_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,\
                 floor(extract(epoch from clock_timestamp())*1000)::bigint,\
                 floor(extract(epoch from clock_timestamp())*1000)::bigint) \
                 ON CONFLICT(pair_id,app_id,module_id,record_type,field_id) DO UPDATE SET \
                 sharing=EXCLUDED.sharing,purpose=EXCLUDED.purpose,\
                 approver_person_id=EXCLUDED.approver_person_id,effective_at=EXCLUDED.effective_at,\
                 grant_revision=EXCLUDED.grant_revision,version=EXCLUDED.version,\
                 field_class=EXCLUDED.field_class,fresh_until=EXCLUDED.fresh_until,\
                 disposition=EXCLUDED.disposition,range_min=EXCLUDED.range_min,\
                 range_max=EXCLUDED.range_max,can_read=EXCLUDED.can_read,\
                 can_write=EXCLUDED.can_write,can_export=EXCLUDED.can_export,\
                 updated_at=EXCLUDED.updated_at \
                 WHERE installation_pair_field_sharing.version = EXCLUDED.version - 1",
            )
            .bind(policy.pair_id.as_str())
            .bind(&policy.app_id)
            .bind(&policy.module_id)
            .bind(&policy.record_type)
            .bind(&policy.field_id)
            .bind(policy.sharing.as_str())
            .bind(&policy.purpose)
            .bind(&policy.approver_person_id)
            .bind(policy.effective_at)
            .bind(&policy.grant_revision)
            .bind(policy.version)
            .bind(policy.field_class.map(|kind| kind.as_str()))
            .bind(policy.fresh_until)
            .bind(disposition)
            .bind(range_min)
            .bind(range_max)
            .bind(access.is_some_and(|value| value.can_read))
            .bind(access.is_some_and(|value| value.can_write))
            .bind(access.is_some_and(|value| value.can_export))
            .execute(&mut *self.connection)
            .await?;
            if written.rows_affected() != 1 {
                return Err(pair_revision_stale().into());
            }
        }
        Ok(())
    }

    pub async fn load_field_accesses(
        &mut self,
        pair_id: &str,
    ) -> Result<Vec<FieldAccessGrant>, FieldSharingError> {
        self.ready().await?;
        let rows = sqlx::query(
            "SELECT app_id,module_id,record_type,field_id,disposition,range_min,range_max,\
             can_read,can_write,can_export FROM installation_pair_field_sharing \
             WHERE pair_id=$1 ORDER BY app_id,module_id,record_type,field_id",
        )
        .bind(pair_id)
        .fetch_all(&mut *self.connection)
        .await?;
        rows.iter().map(map_access).collect()
    }
}

impl InstallationPairRepository for PgFieldSharing<'_> {
    type Error = FieldSharingError;

    fn load_pair<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Option<InstallationPair>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            Self::fetch_pair(&mut *self.connection, pair_id, false).await
        })
    }

    fn load_policies<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<FieldSharingPolicy>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let rows = sqlx::query(
                "SELECT pair_id,app_id,module_id,record_type,field_id,sharing,purpose,\
                 approver_person_id,effective_at,grant_revision,version,field_class,fresh_until \
                 FROM installation_pair_field_sharing WHERE pair_id=$1 \
                 ORDER BY app_id,module_id,record_type,field_id",
            )
            .bind(pair_id)
            .fetch_all(&mut *self.connection)
            .await?;
            let mut policies = Vec::with_capacity(rows.len());
            for row in &rows {
                let field_class = match row.try_get::<Option<String>, _>("field_class")? {
                    Some(value) => Some(
                        FieldClass::parse(&value).ok_or_else(stored_invalid)?,
                    ),
                    None => None,
                };
                policies.push(FieldSharingPolicy {
                    pair_id: record_id(row, "pair_id")?,
                    app_id: row.try_get("app_id")?,
                    module_id: row.try_get("module_id")?,
                    record_type: row.try_get("record_type")?,
                    field_id: row.try_get("field_id")?,
                    sharing: SharingDisposition::parse(&row.try_get::<String, _>("sharing")?)
                        .ok_or_else(stored_invalid)?,
                    purpose: row.try_get("purpose")?,
                    approver_person_id: row.try_get("approver_person_id")?,
                    effective_at: row.try_get("effective_at")?,
                    grant_revision: row.try_get("grant_revision")?,
                    version: row.try_get("version")?,
                    field_class,
                    fresh_until: row.try_get("fresh_until")?,
                });
            }
            Ok(policies)
        })
    }

    fn save_pair<'a>(
        &'a mut self,
        pair: &'a InstallationPair,
    ) -> PairFuture<'a, InstallationPair, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let written = sqlx::query(
                "INSERT INTO installation_pairs(id,holding_id,company_id,initiator_company_id,\
                 peer_company_id,initiator_installation_id,peer_installation_id,peer_fingerprint,\
                 agreement_ref,grant_revision,state,version,initiator_person_id,initiator_user_id,\
                 peer_approver_person_id,peer_approver_user_id,proposed_at,effective_at,expires_at,\
                 decided_at,terminal_at,created_at,updated_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,\
                 floor(extract(epoch from clock_timestamp())*1000)::bigint,\
                 floor(extract(epoch from clock_timestamp())*1000)::bigint) \
                 ON CONFLICT(id) DO UPDATE SET peer_fingerprint=EXCLUDED.peer_fingerprint,\
                 agreement_ref=EXCLUDED.agreement_ref,grant_revision=EXCLUDED.grant_revision,\
                 state=EXCLUDED.state,version=EXCLUDED.version,\
                 peer_approver_person_id=EXCLUDED.peer_approver_person_id,\
                 peer_approver_user_id=EXCLUDED.peer_approver_user_id,\
                 effective_at=EXCLUDED.effective_at,expires_at=EXCLUDED.expires_at,\
                 decided_at=EXCLUDED.decided_at,terminal_at=EXCLUDED.terminal_at,\
                 updated_at=EXCLUDED.updated_at \
                 WHERE installation_pairs.version = EXCLUDED.version - 1",
            )
            .bind(pair.id.as_str())
            .bind(pair.holding_id.as_str())
            .bind(pair.company_id.as_str())
            .bind(pair.initiator_company_id.as_str())
            .bind(pair.peer_company_id.as_str())
            .bind(pair.initiator_installation_id.as_str())
            .bind(pair.peer_installation_id.as_str())
            .bind(&pair.peer_fingerprint)
            .bind(&pair.agreement_ref)
            .bind(&pair.grant_revision)
            .bind(pair.state.as_str())
            .bind(pair.version)
            .bind(&pair.initiator_person_id)
            .bind(pair.initiator_user_id.as_str())
            .bind(&pair.peer_approver_person_id)
            .bind(pair.peer_approver_user_id.as_ref().map(|value| value.as_str()))
            .bind(pair.proposed_at)
            .bind(pair.effective_at)
            .bind(pair.expires_at)
            .bind(pair.decided_at)
            .bind(pair.terminal_at)
            .execute(&mut *self.connection)
            .await?;
            if written.rows_affected() != 1 {
                return Err(pair_revision_stale().into());
            }
            Ok(pair.clone())
        })
    }
}

#[derive(Deserialize)]
struct StoredOutcome {
    revision: String,
    grants: Vec<PairAppGrant>,
}

impl PairAppGrantRepository for PgFieldSharing<'_> {
    type Error = FieldSharingError;

    fn load_pair<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Option<InstallationPair>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            Self::fetch_pair(&mut *self.connection, pair_id, true).await
        })
    }

    fn load_app_grants<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<PairAppGrant>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let rows = sqlx::query(
                "SELECT pair_id,package_id,directions,permission_ids,grant_revision,state,version \
                 FROM installation_pair_app_grants WHERE pair_id=$1 ORDER BY package_id",
            )
            .bind(pair_id)
            .fetch_all(&mut *self.connection)
            .await?;
            rows.iter().map(map_grant).collect()
        })
    }

    fn save_app_grants<'a>(
        &'a mut self,
        _pair_id: &'a str,
        grants: &'a [PairAppGrant],
    ) -> PairFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            for grant in grants {
                grant.validate()?;
                let directions: Vec<&str> =
                    grant.directions.iter().map(|value| value.as_str()).collect();
                sqlx::query(
                    "INSERT INTO installation_pair_app_grants(pair_id,package_id,directions,\
                     permission_ids,grant_revision,state,version,created_at,updated_at) \
                     VALUES($1,$2,$3,$4,$5,$6,$7,\
                     floor(extract(epoch from clock_timestamp())*1000)::bigint,\
                     floor(extract(epoch from clock_timestamp())*1000)::bigint) \
                     ON CONFLICT(pair_id,package_id) DO UPDATE SET \
                     directions=EXCLUDED.directions,permission_ids=EXCLUDED.permission_ids,\
                     grant_revision=EXCLUDED.grant_revision,state=EXCLUDED.state,\
                     version=EXCLUDED.version,updated_at=EXCLUDED.updated_at \
                     WHERE installation_pair_app_grants.directions IS DISTINCT FROM EXCLUDED.directions \
                     OR installation_pair_app_grants.permission_ids IS DISTINCT FROM EXCLUDED.permission_ids \
                     OR installation_pair_app_grants.grant_revision IS DISTINCT FROM EXCLUDED.grant_revision \
                     OR installation_pair_app_grants.state IS DISTINCT FROM EXCLUDED.state \
                     OR installation_pair_app_grants.version IS DISTINCT FROM EXCLUDED.version",
                )
                .bind(grant.pair_id.as_str())
                .bind(&grant.package_id)
                .bind(&directions)
                .bind(&grant.permission_ids)
                .bind(&grant.grant_revision)
                .bind(grant.state.as_str())
                .bind(grant.version)
                .execute(&mut *self.connection)
                .await?;
            }
            Ok(())
        })
    }

    fn load_app_grant_receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> PairFuture<'a, Option<AppGrantBatchReceipt>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT digest,grants FROM installation_pair_app_grant_batches \
                 WHERE idempotency_key=$1",
            )
            .bind(key)
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else {
                return Ok(None);
            };
            let stored: StoredOutcome = serde_json::from_value(row.try_get::<serde_json::Value, _>("grants")?)
                .map_err(|_| stored_invalid())?;
            Ok(Some(AppGrantBatchReceipt {
                key: key.to_owned(),
                digest: row.try_get("digest")?,
                outcome: AppGrantBatchOutcome {
                    revision: stored.revision,
                    grants: stored.grants,
                },
            }))
        })
    }

    fn save_app_grant_receipt<'a>(
        &'a mut self,
        receipt: &'a AppGrantBatchReceipt,
    ) -> PairFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let Some(pair_id) = receipt.outcome.grants.first().map(|grant| grant.pair_id.as_str()) else {
                return Err(app_grant_invalid().into());
            };
            let payload = serde_json::json!({
                "revision": receipt.outcome.revision,
                "grants": receipt.outcome.grants,
            });
            let grants = serde_json::to_string(&payload).map_err(|_| app_grant_invalid())?;
            sqlx::query(
                "INSERT INTO installation_pair_app_grant_batches(idempotency_key,digest,pair_id,\
                 revision,grants,created_at) \
                 VALUES($1,$2,$3,$4,$5::jsonb,\
                 floor(extract(epoch from clock_timestamp())*1000)::bigint)",
            )
            .bind(&receipt.key)
            .bind(&receipt.digest)
            .bind(pair_id)
            .bind(&receipt.outcome.revision)
            .bind(grants)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
}
