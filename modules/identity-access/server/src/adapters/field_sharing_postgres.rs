use crate::application::field_sharing::{
    AppGrantBatchReceipt, AuthoritativeRevocationSnapshot, DetachSuccessorProof,
    InstallationPairRepository, PairAppGrantRepository, PairCommandRepository, PairFuture,
    RestoreBarrierRepository,
};
use crate::domain::field_sharing::{
    AppGrantBatchOutcome, CommandCallerBinding, CommandIntent, CommandReceipt, CommandTarget,
    DetachWorkItem, FieldAccess, FieldAccessGrant, FieldClass,
    FieldDisposition, FieldRevocationTombstone, FieldSharingKey, FieldSharingPolicy,
    InstallationId, InstallationPair, PairAppGrant, PairAppGrantState, PairDirection, PairState,
    ProjectedField, PublicationRegistry, PublishedField, ReceiptOutcome, RevocationScope,
    SharingDisposition, SnapshotFreshness,
    app_grant_idempotency_conflict, app_grant_invalid, app_grant_version_stale,
    detach_revision_stale, detach_work_unresolved, field_policy_invalid, pair_revision_stale,
    revocation_tombstone_invalid, transport_invalid,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection, Row};

pub(crate) mod approval;
pub(crate) mod register;
pub(crate) mod revocations;

pub type FieldSharingError = PgTransactionError<BusinessError>;

fn stored_invalid() -> FieldSharingError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FIELD_SHARING_STORED_INVALID",
        "The stored installation pair record is unavailable.",
    )
    .into()
}

fn detach_pair_not_found() -> FieldSharingError {
    BusinessError::new(
        FailureKind::NotFound,
        "INSTALLATION_PAIR_NOT_FOUND",
        "Installation pair not found for this Company.",
    )
    .into()
}

fn detach_successor_proof_unsupported() -> FieldSharingError {
    BusinessError::new(
        FailureKind::Conflict,
        "DETACH_SUCCESSOR_PROOF_UNSUPPORTED",
        "This repository cannot load the successor permission proof for detachment.",
    )
    .into()
}

fn detach_successor_proof_invalid() -> FieldSharingError {
    BusinessError::new(
        FailureKind::Forbidden,
        "DETACH_SUCCESSOR_PROOF_INVALID",
        "The successor permission proof does not match this detachment approval.",
    )
    .into()
}

fn successor_proof_text(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
        && !value.chars().any(char::is_whitespace)
}

fn successor_proof_hex64(value: &str) -> bool {
    value.chars().count() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn command_conflict() -> FieldSharingError {
    BusinessError::new(
        FailureKind::Conflict,
        "PAIR_COMMAND_CONFLICT",
        "This pair command was already recorded with different content.",
    )
    .into()
}

fn restore_barrier_conflict() -> FieldSharingError {
    BusinessError::new(
        FailureKind::Conflict,
        "RESTORE_BARRIER_CONFLICT",
        "The restored revocation register conflicts with the authoritative source.",
    )
    .into()
}

async fn database_identity(
    connection: &mut PgConnection,
) -> Result<(String, String, i64), FieldSharingError> {
    let row = sqlx::query(
        "SELECT current_database() AS database_name,\
         (SELECT oid::text FROM pg_database WHERE datname=current_database()) AS database_oid,\
         floor(extract(epoch from pg_postmaster_start_time())*1000)::bigint AS postmaster_ms",
    )
    .fetch_one(&mut *connection)
    .await?;
    Ok((
        row.try_get("database_name")?,
        row.try_get("database_oid")?,
        row.try_get("postmaster_ms")?,
    ))
}

fn restore_barrier_incomplete() -> FieldSharingError {
    BusinessError::new(
        FailureKind::Conflict,
        "RESTORE_BARRIER_INCOMPLETE",
        "The authoritative revocation source is not complete for this restore.",
    )
    .into()
}

fn record_id(row: &sqlx::postgres::PgRow, column: &str) -> Result<RecordId, FieldSharingError> {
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
        peer_installation_id: InstallationId::new(
            row.try_get::<String, _>("peer_installation_id")?,
        )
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

#[allow(clippy::too_many_arguments)]
fn published_field(
    app_id: String,
    module_id: String,
    record_type: String,
    field_id: String,
    sharing: &str,
    purpose: String,
    effective_at: i64,
    field_class: Option<String>,
    fresh_until: Option<i64>,
) -> Result<(PublishedField, Option<i64>), FieldSharingError> {
    let sharing = SharingDisposition::parse(sharing).ok_or_else(stored_invalid)?;
    let kind = match field_class {
        Some(value) => FieldClass::parse(&value).ok_or_else(stored_invalid)?,
        None => FieldClass::Core,
    };
    let until = if kind.is_publishable() && sharing != SharingDisposition::NotShareable {
        fresh_until
    } else {
        None
    };
    Ok((
        PublishedField {
            key: FieldSharingKey {
                app_id,
                module_id,
                record_type,
                field_id,
            },
            sharing,
            purpose,
            kind,
            effective_at,
        },
        until,
    ))
}

#[derive(Clone, Deserialize, Serialize)]
struct StoredTarget {
    property_id: String,
    account_id: String,
    stay_id: String,
}

#[derive(Clone, Deserialize, Serialize)]
struct StoredField {
    app_id: String,
    module_id: String,
    record_type: String,
    field_id: String,
    value: i64,
    masked: bool,
}

fn map_intent(row: &sqlx::postgres::PgRow) -> Result<CommandIntent, FieldSharingError> {
    let stored: Vec<StoredField> =
        serde_json::from_value(row.try_get::<serde_json::Value, _>("fields")?)
            .map_err(|_| stored_invalid())?;
    let target = match row.try_get::<Option<serde_json::Value>, _>("target")? {
        None => None,
        Some(value) => {
            Some(serde_json::from_value::<StoredTarget>(value).map_err(|_| stored_invalid())?)
        }
    };
    let intent = CommandIntent {
        command_id: row.try_get("command_id")?,
        pair_id: record_id(row, "pair_id")?,
        company_id: CompanyId::new(row.try_get::<String, _>("company_id")?)
            .map_err(|_| stored_invalid())?,
        package_id: row.try_get("package_id")?,
        kind: row.try_get("kind")?,
        purpose: row.try_get("purpose")?,
        payload_hash: row.try_get("payload_hash")?,
        grant_revision: row.try_get("grant_revision")?,
        prepared_at: row.try_get("prepared_at")?,
        sent_at: row.try_get("sent_at")?,
        fields: stored
            .into_iter()
            .map(|field| ProjectedField {
                key: FieldSharingKey {
                    app_id: field.app_id,
                    module_id: field.module_id,
                    record_type: field.record_type,
                    field_id: field.field_id,
                },
                value: field.value,
                masked: field.masked,
            })
            .collect(),
        target: target.map(|stored| CommandTarget {
            property_id: stored.property_id,
            account_id: stored.account_id,
            stay_id: stored.stay_id,
        }),
    };
    intent.validate().map_err(|_| stored_invalid())?;
    Ok(intent)
}

fn intent_identity_matches(stored: &CommandIntent, intent: &CommandIntent) -> bool {
    stored.command_id == intent.command_id
        && stored.pair_id == intent.pair_id
        && stored.company_id == intent.company_id
        && stored.package_id == intent.package_id
        && stored.kind == intent.kind
        && stored.purpose == intent.purpose
        && stored.payload_hash == intent.payload_hash
        && stored.target == intent.target
        && stored.grant_revision == intent.grant_revision
        && stored.prepared_at == intent.prepared_at
        && stored.fields == intent.fields
}

fn restamped(stored: &CommandIntent, intent: &CommandIntent) -> bool {
    intent_identity_matches(stored, intent)
        && stored.sent_at.is_some()
        && intent.sent_at.is_some()
        && intent.sent_at != stored.sent_at
}

fn map_caller_binding(
    row: &sqlx::postgres::PgRow,
) -> Result<CommandCallerBinding, FieldSharingError> {
    let binding = CommandCallerBinding {
        command_id: row.try_get("command_id")?,
        pair_id: record_id(row, "pair_id")?,
        company_id: CompanyId::new(row.try_get::<String, _>("company_id")?)
            .map_err(|_| stored_invalid())?,
        holding_id: HoldingId::new(row.try_get::<String, _>("holding_id")?)
            .map_err(|_| stored_invalid())?,
        branch_id: record_id(row, "branch_id")?,
        user_id: UserId::new(row.try_get::<String, _>("user_id")?)
            .map_err(|_| stored_invalid())?,
        submitted_at: row.try_get("submitted_at")?,
    };
    binding.validate().map_err(|_| stored_invalid())?;
    Ok(binding)
}

fn map_receipt(row: &sqlx::postgres::PgRow) -> Result<CommandReceipt, FieldSharingError> {
    let outcome =
        ReceiptOutcome::parse(&row.try_get::<String, _>("outcome")?).ok_or_else(stored_invalid)?;
    let receipt = CommandReceipt {
        command_id: row.try_get("command_id")?,
        pair_id: record_id(row, "pair_id")?,
        package_id: row.try_get("package_id")?,
        kind: row.try_get("kind")?,
        payload_hash: row.try_get("payload_hash")?,
        outcome,
        reason: row.try_get("reason")?,
        recorded_at: row.try_get("recorded_at")?,
        checked_at: row.try_get("checked_at")?,
    };
    receipt.validate().map_err(|_| stored_invalid())?;
    Ok(receipt)
}

fn receipt_core_matches(stored: &CommandReceipt, receipt: &CommandReceipt) -> bool {
    stored.command_id == receipt.command_id
        && stored.pair_id == receipt.pair_id
        && stored.package_id == receipt.package_id
        && stored.kind == receipt.kind
        && stored.payload_hash == receipt.payload_hash
}

fn receipt_identity_matches(stored: &CommandReceipt, receipt: &CommandReceipt) -> bool {
    receipt_core_matches(stored, receipt) && stored.outcome == receipt.outcome
}

fn stale_denied(receipt: &CommandReceipt) -> bool {
    receipt.outcome == ReceiptOutcome::Denied
        && receipt.reason.as_deref() == Some("FIELD_SHARING_POLICY_STALE")
}

fn stale_reconciles(stored: &CommandReceipt, receipt: &CommandReceipt) -> bool {
    stale_denied(stored) && receipt_core_matches(stored, receipt)
}

const RESTORED_PAIR_UPDATE_SQL: &str = "UPDATE installation_pairs SET state=$2,version=$3,\
    peer_approver_person_id=$4,peer_approver_user_id=$5,effective_at=$6,expires_at=$7,\
    decided_at=$8,terminal_at=$9,\
    updated_at=floor(extract(epoch from clock_timestamp())*1000)::bigint \
    WHERE id=$1 AND version=$10 AND state=$11 AND holding_id=$12 AND company_id=$13 \
    AND initiator_company_id=$14 AND peer_company_id=$15 AND initiator_installation_id=$16 \
    AND peer_installation_id=$17 AND peer_fingerprint=$18 AND agreement_ref=$19 \
    AND grant_revision=$20 AND initiator_person_id=$21 AND initiator_user_id=$22 \
    AND proposed_at=$23";

fn restored_pair_reconciles(stored: &InstallationPair, pair: &InstallationPair) -> bool {
    pair.id == stored.id
        && !stored.state.is_terminal()
        && pair.version > stored.version
        && pair.holding_id == stored.holding_id
        && pair.company_id == stored.company_id
        && pair.initiator_company_id == stored.initiator_company_id
        && pair.peer_company_id == stored.peer_company_id
        && pair.initiator_installation_id == stored.initiator_installation_id
        && pair.peer_installation_id == stored.peer_installation_id
        && pair.peer_fingerprint == stored.peer_fingerprint
        && pair.agreement_ref == stored.agreement_ref
        && pair.grant_revision == stored.grant_revision
        && pair.initiator_person_id == stored.initiator_person_id
        && pair.initiator_user_id == stored.initiator_user_id
        && pair.proposed_at == stored.proposed_at
}

fn map_successor_proof(
    row: &sqlx::postgres::PgRow,
    pair: &InstallationPair,
) -> Result<DetachSuccessorProof, FieldSharingError> {
    let pair_version: i64 = row.try_get("pair_version")?;
    if pair_version != pair.version {
        return Err(pair_revision_stale().into());
    }
    let grant_revision: String = row.try_get("grant_revision")?;
    if grant_revision != pair.grant_revision {
        return Err(detach_revision_stale().into());
    }
    let agreement_ref: String = row.try_get("agreement_ref")?;
    let branch_person: String = row.try_get("branch_approver_person_id")?;
    let centre_person: String = row.try_get("centre_approver_person_id")?;
    let manifest_ref: String = row.try_get("manifest_ref")?;
    let rollback_plan_ref: String = row.try_get("rollback_plan_ref")?;
    let branch_user = UserId::new(row.try_get::<String, _>("branch_approver_user_id")?)
        .map_err(|_| detach_successor_proof_invalid())?;
    let centre_user = UserId::new(row.try_get::<String, _>("centre_approver_user_id")?)
        .map_err(|_| detach_successor_proof_invalid())?;
    let replacement_sign_in_approved: bool = row.try_get("replacement_sign_in_approved")?;
    let verified_at: i64 = row.try_get("verified_at")?;
    if !successor_proof_hex64(&grant_revision)
        || agreement_ref != pair.agreement_ref
        || !successor_proof_text(&agreement_ref)
        || !successor_proof_text(&branch_person)
        || !successor_proof_text(&centre_person)
        || !successor_proof_text(&manifest_ref)
        || !successor_proof_text(&rollback_plan_ref)
        || manifest_ref == rollback_plan_ref
        || branch_person == centre_person
        || branch_user == centre_user
        || branch_person == pair.initiator_person_id
        || centre_person == pair.initiator_person_id
        || branch_user == pair.initiator_user_id
        || centre_user == pair.initiator_user_id
        || !replacement_sign_in_approved
        || verified_at <= 0
        || verified_at < pair.proposed_at
    {
        return Err(detach_successor_proof_invalid());
    }
    Ok(DetachSuccessorProof {
        pair_id: pair.id.clone(),
        pair_version,
        agreement_ref,
        grant_revision,
        branch_approver_person_id: branch_person,
        branch_approver_user_id: branch_user,
        centre_approver_person_id: centre_person,
        centre_approver_user_id: centre_user,
        manifest_ref,
        rollback_plan_ref,
        replacement_sign_in_approved: true,
        verified_at,
    })
}

fn detach_retention_exceptions_current(
    grant_revision: &str,
    tombstones: &[FieldRevocationTombstone],
    policies: &[FieldSharingPolicy],
) -> bool {
    tombstones.iter().all(|tombstone| {
        matches!(tombstone.scope, RevocationScope::Pair)
            || (tombstone.grant_revision == grant_revision
                && tombstone.field_version.is_some_and(|version| {
                    policies.iter().any(|policy| {
                        tombstone.scope_matches(policy)
                            && policy.version == version
                            && policy.grant_revision == tombstone.grant_revision
                            && policy.approver_person_id == tombstone.approver_person_id
                            && policy.effective_at <= tombstone.revoked_at
                    })
                }))
    })
}

#[allow(dead_code)]
pub(crate) struct DetachSuccessorProofWrite {
    pub branch_approver_person_id: String,
    pub branch_approver_user_id: UserId,
    pub centre_approver_person_id: String,
    pub centre_approver_user_id: UserId,
    pub manifest_ref: String,
    pub rollback_plan_ref: String,
    pub replacement_sign_in_approved: bool,
    pub verified_at: i64,
}

pub struct FieldSharingAuthoritativeSource<'s> {
    connection: &'s mut PgConnection,
    pair_id: RecordId,
    holding_id: HoldingId,
    company_id: CompanyId,
    connected_installation_id: InstallationId,
}

impl<'s> FieldSharingAuthoritativeSource<'s> {
    pub fn new(
        connection: &'s mut PgConnection,
        pair_id: RecordId,
        holding_id: HoldingId,
        company_id: CompanyId,
        connected_installation_id: InstallationId,
    ) -> Self {
        Self {
            connection,
            pair_id,
            holding_id,
            company_id,
            connected_installation_id,
        }
    }
}

const QUEUED_COUNT_SQL: &str = "SELECT count(*) AS eligible_total \
    FROM installation_pair_commands c WHERE c.pair_id=$1 AND NOT EXISTS \
    (SELECT 1 FROM installation_pair_command_receipts r \
    WHERE r.command_id=c.command_id) AND NOT (c.command_id = ANY($2))";

const QUEUED_PAGE_SQL: &str = "SELECT c.command_id,c.pair_id,c.company_id,c.package_id,\
    c.kind,c.purpose,c.payload_hash,c.grant_revision,c.prepared_at,c.sent_at,c.fields,\
    c.target FROM installation_pair_commands c WHERE c.pair_id=$1 AND NOT EXISTS \
    (SELECT 1 FROM installation_pair_command_receipts r \
    WHERE r.command_id=c.command_id) AND NOT (c.command_id = ANY($3)) \
    ORDER BY c.prepared_at,c.command_id LIMIT $2 FOR UPDATE OF c SKIP LOCKED";

pub struct PgFieldSharing<'c> {
    connection: &'c mut PgConnection,
    authoritative_source: Option<FieldSharingAuthoritativeSource<'c>>,
}

impl<'c> PgFieldSharing<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self {
            connection,
            authoritative_source: None,
        }
    }

    pub fn with_authoritative_source(
        connection: &'c mut PgConnection,
        source: FieldSharingAuthoritativeSource<'c>,
    ) -> Self {
        Self {
            connection,
            authoritative_source: Some(source),
        }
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

    async fn fetch_shared_pair(
        connection: &mut PgConnection,
        pair_id: &str,
    ) -> Result<Option<InstallationPair>, FieldSharingError> {
        let row = sqlx::query(
            "SELECT id,holding_id,company_id,initiator_company_id,peer_company_id,initiator_installation_id,peer_installation_id,peer_fingerprint,agreement_ref,grant_revision,state,version,initiator_person_id,initiator_user_id,peer_approver_person_id,peer_approver_user_id,proposed_at,effective_at,expires_at,decided_at,terminal_at FROM installation_pairs WHERE id=$1 FOR SHARE",
        )
        .bind(pair_id)
        .fetch_optional(&mut *connection)
        .await?;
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
            let (field, until) = published_field(
                row.try_get("app_id")?,
                row.try_get("module_id")?,
                row.try_get("record_type")?,
                row.try_get("field_id")?,
                &row.try_get::<String, _>("sharing")?,
                row.try_get("purpose")?,
                row.try_get("effective_at")?,
                row.try_get("field_class")?,
                row.try_get("fresh_until")?,
            )?;
            if let Some(until) = until {
                freshest = Some(freshest.map_or(until, |current: i64| current.min(until)));
            }
            fields.push(field);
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

    async fn require_detach_retention_exceptions_current(
        &mut self,
        stored: &InstallationPair,
    ) -> Result<(), FieldSharingError> {
        let tombstones = self
            .load_persisted_revocation_tombstones(stored.id.as_str())
            .await?;
        let policies =
            <Self as InstallationPairRepository>::load_policies(self, stored.id.as_str()).await?;
        if !detach_retention_exceptions_current(&stored.grant_revision, &tombstones, &policies) {
            return Err(revocation_tombstone_invalid().into());
        }
        Ok(())
    }

    #[allow(dead_code)]
    pub(crate) async fn record_detach_successor_proof(
        &mut self,
        pair_id: &str,
        expected_version: i64,
        expected_grant_revision: &str,
        now: i64,
        write: &DetachSuccessorProofWrite,
    ) -> Result<DetachSuccessorProof, FieldSharingError> {
        self.ready().await?;
        let Some(pair) = Self::fetch_pair(&mut *self.connection, pair_id, true).await? else {
            return Err(detach_pair_not_found());
        };
        if expected_version != pair.version {
            return Err(pair_revision_stale().into());
        }
        if expected_grant_revision != pair.grant_revision
            || !successor_proof_hex64(expected_grant_revision)
        {
            return Err(detach_revision_stale().into());
        }
        if !matches!(pair.state, PairState::Active | PairState::Suspended)
            || pair.initiator_company_id != pair.company_id
            || pair.peer_company_id != pair.company_id
            || !successor_proof_text(&pair.agreement_ref)
            || !successor_proof_text(&write.branch_approver_person_id)
            || !successor_proof_text(&write.centre_approver_person_id)
            || !successor_proof_text(&write.manifest_ref)
            || !successor_proof_text(&write.rollback_plan_ref)
            || write.manifest_ref == write.rollback_plan_ref
            || write.branch_approver_person_id == write.centre_approver_person_id
            || write.branch_approver_user_id == write.centre_approver_user_id
            || write.branch_approver_person_id == pair.initiator_person_id
            || write.centre_approver_person_id == pair.initiator_person_id
            || write.branch_approver_user_id == pair.initiator_user_id
            || write.centre_approver_user_id == pair.initiator_user_id
            || !write.replacement_sign_in_approved
            || write.verified_at <= 0
            || write.verified_at < pair.proposed_at
            || write.verified_at > now
            || now.saturating_sub(write.verified_at) > 86_400_000
            || pair.peer_approver_person_id.as_deref()
                != Some(write.centre_approver_person_id.as_str())
            || pair.peer_approver_user_id.as_ref() != Some(&write.centre_approver_user_id)
            || pair.decided_at.is_none()
        {
            return Err(detach_successor_proof_invalid());
        }
        let branch_anchor: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM installation_pair_field_sharing WHERE pair_id=$1 \
             AND approver_person_id=$2 AND grant_revision=$3)",
        )
        .bind(pair_id)
        .bind(&write.branch_approver_person_id)
        .bind(&pair.grant_revision)
        .fetch_one(&mut *self.connection)
        .await?;
        if !branch_anchor {
            return Err(detach_successor_proof_invalid());
        }
        let approvers = [
            (
                &write.branch_approver_person_id,
                &write.branch_approver_user_id,
                &pair.initiator_user_id,
            ),
            (
                &write.centre_approver_person_id,
                &write.centre_approver_user_id,
                &pair.initiator_user_id,
            ),
            (
                &write.centre_approver_person_id,
                &write.centre_approver_user_id,
                &write.branch_approver_user_id,
            ),
        ];
        for (person, user, other) in approvers {
            let authoritative: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM iam_members m WHERE m.company_id=$1 AND m.user_id=$2 \
                 AND m.person_id=$3 AND m.status='active') AND iam_principal_active($2,$1,$4) \
                 AND EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=$2 AND a.company_id=$1 \
                 AND a.revoked_at IS NULL AND iam_assignment_active(a.id,$4)) \
                 AND NOT iam_same_person($2,$5,$1)",
            )
            .bind(pair.company_id.as_str())
            .bind(user.as_str())
            .bind(person.as_str())
            .bind(write.verified_at)
            .bind(other.as_str())
            .fetch_one(&mut *self.connection)
            .await?;
            if !authoritative {
                return Err(detach_successor_proof_invalid());
            }
        }
        let existing = sqlx::query_scalar::<_, i64>(
            "SELECT version FROM installation_pair_detach_successor_proofs WHERE pair_id=$1",
        )
        .bind(pair_id)
        .fetch_optional(&mut *self.connection)
        .await;
        let existing = match existing {
            Ok(value) => value,
            Err(error)
                if matches!(
                    error.as_database_error().and_then(|e| e.code()).as_deref(),
                    Some("42P01" | "42703")
                ) =>
            {
                return Err(detach_successor_proof_unsupported());
            }
            Err(error) => return Err(error.into()),
        };
        let Some(version) = existing.unwrap_or(0).checked_add(1) else {
            return Err(pair_revision_stale().into());
        };
        let written = sqlx::query(
            "INSERT INTO installation_pair_detach_successor_proofs(pair_id,pair_version,\
             agreement_ref,grant_revision,branch_approver_person_id,branch_approver_user_id,\
             centre_approver_person_id,centre_approver_user_id,replacement_sign_in_approved,\
             verified_at,manifest_ref,rollback_plan_ref,version,created_at,updated_at) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,\
             floor(extract(epoch from clock_timestamp())*1000)::bigint,\
             floor(extract(epoch from clock_timestamp())*1000)::bigint) \
             ON CONFLICT(pair_id) DO UPDATE SET pair_version=EXCLUDED.pair_version,\
             agreement_ref=EXCLUDED.agreement_ref,grant_revision=EXCLUDED.grant_revision,\
             branch_approver_person_id=EXCLUDED.branch_approver_person_id,\
             branch_approver_user_id=EXCLUDED.branch_approver_user_id,\
             centre_approver_person_id=EXCLUDED.centre_approver_person_id,\
             centre_approver_user_id=EXCLUDED.centre_approver_user_id,\
             replacement_sign_in_approved=EXCLUDED.replacement_sign_in_approved,\
             verified_at=EXCLUDED.verified_at,manifest_ref=EXCLUDED.manifest_ref,\
             rollback_plan_ref=EXCLUDED.rollback_plan_ref,version=EXCLUDED.version,\
             updated_at=EXCLUDED.updated_at \
             WHERE installation_pair_detach_successor_proofs.version = EXCLUDED.version - 1",
        )
        .bind(pair_id)
        .bind(pair.version)
        .bind(&pair.agreement_ref)
        .bind(&pair.grant_revision)
        .bind(&write.branch_approver_person_id)
        .bind(write.branch_approver_user_id.as_str())
        .bind(&write.centre_approver_person_id)
        .bind(write.centre_approver_user_id.as_str())
        .bind(write.replacement_sign_in_approved)
        .bind(write.verified_at)
        .bind(&write.manifest_ref)
        .bind(&write.rollback_plan_ref)
        .bind(version)
        .execute(&mut *self.connection)
        .await;
        let written = match written {
            Ok(result) => result,
            Err(error)
                if matches!(
                    error.as_database_error().and_then(|e| e.code()).as_deref(),
                    Some("42P01" | "42703")
                ) =>
            {
                return Err(detach_successor_proof_unsupported());
            }
            Err(error) => return Err(error.into()),
        };
        if written.rows_affected() == 0 {
            let row = sqlx::query(
                "SELECT pair_version,agreement_ref,grant_revision,branch_approver_person_id,\
                 branch_approver_user_id,centre_approver_person_id,centre_approver_user_id,\
                 replacement_sign_in_approved,verified_at,manifest_ref,rollback_plan_ref \
                 FROM installation_pair_detach_successor_proofs WHERE pair_id=$1",
            )
            .bind(pair_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else {
                return Err(pair_revision_stale().into());
            };
            let stored = map_successor_proof(&row, &pair)?;
            if stored.branch_approver_person_id != write.branch_approver_person_id
                || stored.branch_approver_user_id != write.branch_approver_user_id
                || stored.centre_approver_person_id != write.centre_approver_person_id
                || stored.centre_approver_user_id != write.centre_approver_user_id
                || stored.verified_at != write.verified_at
                || stored.manifest_ref != write.manifest_ref
                || stored.rollback_plan_ref != write.rollback_plan_ref
            {
                return Err(pair_revision_stale().into());
            }
            return Ok(stored);
        }
        Ok(DetachSuccessorProof {
            pair_id: pair.id.clone(),
            pair_version: pair.version,
            agreement_ref: pair.agreement_ref.clone(),
            grant_revision: pair.grant_revision.clone(),
            branch_approver_person_id: write.branch_approver_person_id.clone(),
            branch_approver_user_id: write.branch_approver_user_id.clone(),
            centre_approver_person_id: write.centre_approver_person_id.clone(),
            centre_approver_user_id: write.centre_approver_user_id.clone(),
            manifest_ref: write.manifest_ref.clone(),
            rollback_plan_ref: write.rollback_plan_ref.clone(),
            replacement_sign_in_approved: true,
            verified_at: write.verified_at,
        })
    }

    pub async fn load_queued_command_intents_page(
        &mut self,
        pair_id: &str,
        limit: i64,
        skip_command_ids: &[String],
    ) -> Result<(Vec<CommandIntent>, i64), FieldSharingError> {
        self.ready().await?;
        let skip_ids: Vec<String> = skip_command_ids.to_vec();
        let row = sqlx::query(QUEUED_COUNT_SQL)
            .bind(pair_id)
            .bind(&skip_ids)
            .fetch_one(&mut *self.connection)
            .await?;
        let eligible_total: i64 = row.try_get("eligible_total")?;
        let rows = sqlx::query(QUEUED_PAGE_SQL)
            .bind(pair_id)
            .bind(limit.max(0))
            .bind(&skip_ids)
            .fetch_all(&mut *self.connection)
            .await?;
        let intents = rows.iter().map(map_intent).collect::<Result<Vec<_>, _>>()?;
        Ok((intents, eligible_total))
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
                    Some(value) => Some(FieldClass::parse(&value).ok_or_else(stored_invalid)?),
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
            let stored = Self::fetch_pair(&mut *self.connection, pair.id.as_str(), true).await?;
            let stored_terminal = stored
                .as_ref()
                .is_some_and(|row| row.state.is_terminal());
            let stored_version = stored.as_ref().map(|row| row.version);
            let tombstone = if pair.state.is_terminal() {
                let Some(stored) = stored else {
                    return Err(revocation_tombstone_invalid().into());
                };
                if stored.state.is_terminal() {
                    None
                } else {
                    let approver = self
                        .require_terminal_tombstone_evidence(&stored, pair)
                        .await?;
                    let tombstone = revocations::terminal_tombstone(pair, &approver)?;
                    if pair.state == PairState::Detached {
                        self.require_detach_retention_exceptions_current(&stored)
                            .await?;
                    }
                    Some(tombstone)
                }
            } else {
                None
            };
            if stored_terminal
                || stored_version
                    .is_some_and(|version| pair.version.checked_sub(1) != Some(version))
            {
                return Err(pair_revision_stale().into());
            }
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
                 WHERE installation_pairs.version = EXCLUDED.version - 1 AND installation_pairs.state NOT IN ('revoked', 'detached')",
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
            .bind(
                pair.peer_approver_user_id
                    .as_ref()
                    .map(|value| value.as_str()),
            )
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
            if let Some(tombstone) = &tombstone {
                self.record_revocation_tombstone(tombstone).await?;
            }
            Ok(pair.clone())
        })
    }

    fn load_revocation_tombstones<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<FieldRevocationTombstone>, Self::Error> {
        Box::pin(async move { self.load_persisted_revocation_tombstones(pair_id).await })
    }

    fn load_detach_open_work<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<DetachWorkItem>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let Some(pair) = Self::fetch_pair(&mut *self.connection, pair_id, false).await?
            else {
                return Err(detach_pair_not_found());
            };
            let company_id = pair.company_id.as_str();
            let mut open_work = false;
            let purchase_orders = sqlx::query(
                "SELECT id FROM commerce_orders WHERE company_id=$1 AND kind='purchase' \
                 AND state IN ('submitted','confirmed','partially_fulfilled') LIMIT 501",
            )
            .bind(company_id)
            .fetch_all(&mut *self.connection)
            .await?;
            open_work |= !purchase_orders.is_empty();
            let sales_orders = sqlx::query(
                "SELECT id FROM commerce_orders WHERE company_id=$1 AND kind='sales' \
                 AND state IN ('submitted','confirmed','partially_fulfilled') LIMIT 501",
            )
            .bind(company_id)
            .fetch_all(&mut *self.connection)
            .await?;
            open_work |= !sales_orders.is_empty();
            let invoices = sqlx::query(
                "SELECT id FROM finance_invoices WHERE company_id=$1 \
                 AND outstanding_minor>0 \
                 AND status IN ('draft','in_review','posted','partially_paid') LIMIT 501",
            )
            .bind(company_id)
            .fetch_all(&mut *self.connection)
            .await?;
            open_work |= !invoices.is_empty();
            let inventory_counts = sqlx::query(
                "SELECT id FROM inventory_counts WHERE company_id=$1 \
                 AND status IN ('draft','submitted','rejected') LIMIT 501",
            )
            .bind(company_id)
            .fetch_all(&mut *self.connection)
            .await?;
            open_work |= !inventory_counts.is_empty();
            let inventory_transfers = sqlx::query(
                "SELECT id FROM inventory_transfers WHERE company_id=$1 \
                 AND status IN ('draft','submitted','rejected') LIMIT 501",
            )
            .bind(company_id)
            .fetch_all(&mut *self.connection)
            .await?;
            open_work |= !inventory_transfers.is_empty();
            let journals = sqlx::query(
                "SELECT id FROM finance_journals WHERE company_id=$1 \
                 AND status IN ('draft','in_review') LIMIT 501",
            )
            .bind(company_id)
            .fetch_all(&mut *self.connection)
            .await?;
            open_work |= !journals.is_empty();
            let bank_transactions = sqlx::query(
                "SELECT id FROM finance_bank_transactions WHERE company_id=$1 \
                 AND match_status IN ('unmatched','proposed') LIMIT 501",
            )
            .bind(company_id)
            .fetch_all(&mut *self.connection)
            .await?;
            open_work |= !bank_transactions.is_empty();
            let pair_commands = sqlx::query(
                "SELECT c.command_id FROM installation_pair_commands c WHERE c.pair_id=$1 \
                 AND NOT EXISTS (SELECT 1 FROM installation_pair_command_receipts r \
                 WHERE r.command_id=c.command_id) LIMIT 501",
            )
            .bind(pair_id)
            .fetch_all(&mut *self.connection)
            .await?;
            open_work |= !pair_commands.is_empty();
            if open_work {
                return Err(detach_work_unresolved().into());
            }
            Ok(Vec::new())
        })
    }

    fn load_detach_successor_proof<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, DetachSuccessorProof, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let Some(pair) = Self::fetch_pair(&mut *self.connection, pair_id, false).await?
            else {
                return Err(detach_pair_not_found());
            };
            let fetched = sqlx::query(
                "SELECT pair_version,agreement_ref,grant_revision,branch_approver_person_id,\
                 branch_approver_user_id,centre_approver_person_id,centre_approver_user_id,\
                 replacement_sign_in_approved,verified_at,manifest_ref,rollback_plan_ref \
                 FROM installation_pair_detach_successor_proofs WHERE pair_id=$1",
            )
            .bind(pair_id)
            .fetch_optional(&mut *self.connection)
            .await;
            let row = match fetched {
                Ok(Some(row)) => row,
                Ok(None) => return Err(detach_successor_proof_unsupported()),
                Err(error)
                    if matches!(
                        error.as_database_error().and_then(|e| e.code()).as_deref(),
                        Some("42P01" | "42703")
                    ) =>
                {
                    return Err(detach_successor_proof_unsupported());
                }
                Err(error) => return Err(error.into()),
            };
            map_successor_proof(&row, &pair)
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
        pair_id: &'a str,
        grants: &'a [PairAppGrant],
    ) -> PairFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            for grant in grants {
                grant.validate()?;
                if grant.pair_id.as_str() != pair_id {
                    return Err(app_grant_invalid().into());
                }
                let directions: Vec<&str> = grant
                    .directions
                    .iter()
                    .map(|value| value.as_str())
                    .collect();
                let written = sqlx::query(
                    "INSERT INTO installation_pair_app_grants(pair_id,package_id,directions,\
                     permission_ids,grant_revision,state,version,created_at,updated_at) \
                     VALUES($1,$2,$3,$4,$5,$6,$7,\
                     floor(extract(epoch from clock_timestamp())*1000)::bigint,\
                     floor(extract(epoch from clock_timestamp())*1000)::bigint) \
                     ON CONFLICT(pair_id,package_id) DO UPDATE SET \
                     directions=EXCLUDED.directions,permission_ids=EXCLUDED.permission_ids,\
                     grant_revision=EXCLUDED.grant_revision,state=EXCLUDED.state,\
                     version=EXCLUDED.version,updated_at=EXCLUDED.updated_at \
                     WHERE (installation_pair_app_grants.directions IS DISTINCT FROM EXCLUDED.directions \
                     OR installation_pair_app_grants.permission_ids IS DISTINCT FROM EXCLUDED.permission_ids \
                     OR installation_pair_app_grants.grant_revision IS DISTINCT FROM EXCLUDED.grant_revision \
                     OR installation_pair_app_grants.state IS DISTINCT FROM EXCLUDED.state \
                     OR installation_pair_app_grants.version IS DISTINCT FROM EXCLUDED.version) \
                     AND EXCLUDED.version > installation_pair_app_grants.version",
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
                if written.rows_affected() == 0 {
                    let row = sqlx::query(
                        "SELECT pair_id,package_id,directions,permission_ids,grant_revision,state,version \
                         FROM installation_pair_app_grants WHERE pair_id=$1 AND package_id=$2",
                    )
                    .bind(grant.pair_id.as_str())
                    .bind(&grant.package_id)
                    .fetch_optional(&mut *self.connection)
                    .await?;
                    let stored = row.as_ref().map(map_grant).transpose()?;
                    if stored.as_ref() != Some(grant) {
                        return Err(app_grant_version_stale().into());
                    }
                }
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
            let stored: StoredOutcome =
                serde_json::from_value(row.try_get::<serde_json::Value, _>("grants")?)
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
            let Some(pair_id) = receipt
                .outcome
                .grants
                .first()
                .map(|grant| grant.pair_id.as_str())
            else {
                return Err(app_grant_invalid().into());
            };
            for grant in &receipt.outcome.grants {
                grant.validate()?;
                if grant.pair_id.as_str() != pair_id {
                    return Err(app_grant_invalid().into());
                }
            }
            let payload = serde_json::json!({
                "revision": receipt.outcome.revision,
                "grants": receipt.outcome.grants,
            });
            let grants = serde_json::to_string(&payload).map_err(|_| app_grant_invalid())?;
            let written = sqlx::query(
                "INSERT INTO installation_pair_app_grant_batches(idempotency_key,digest,pair_id,\
                 revision,grants,created_at) \
                 VALUES($1,$2,$3,$4,$5::jsonb,\
                 floor(extract(epoch from clock_timestamp())*1000)::bigint) \
                 ON CONFLICT(idempotency_key) DO NOTHING",
            )
            .bind(&receipt.key)
            .bind(&receipt.digest)
            .bind(pair_id)
            .bind(&receipt.outcome.revision)
            .bind(grants)
            .execute(&mut *self.connection)
            .await?;
            if written.rows_affected() == 0 {
                let row = sqlx::query(
                    "SELECT digest,grants FROM installation_pair_app_grant_batches \
                     WHERE idempotency_key=$1",
                )
                .bind(&receipt.key)
                .fetch_optional(&mut *self.connection)
                .await?;
                let Some(row) = row else {
                    return Err(stored_invalid());
                };
                let stored: StoredOutcome =
                    serde_json::from_value(row.try_get::<serde_json::Value, _>("grants")?)
                        .map_err(|_| stored_invalid())?;
                let digest: String = row.try_get("digest")?;
                if digest != receipt.digest
                    || stored.revision != receipt.outcome.revision
                    || stored.grants != receipt.outcome.grants
                {
                    return Err(app_grant_idempotency_conflict().into());
                }
            }
            Ok(())
        })
    }

    fn load_revocation_tombstones<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<FieldRevocationTombstone>, Self::Error> {
        Box::pin(async move { self.load_persisted_revocation_tombstones(pair_id).await })
    }
}

impl PairCommandRepository for PgFieldSharing<'_> {
    type Error = FieldSharingError;

    fn load_pair<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Option<InstallationPair>, Self::Error> {
        Box::pin(
            async move { <Self as InstallationPairRepository>::load_pair(self, pair_id).await },
        )
    }

    fn load_app_grants<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<PairAppGrant>, Self::Error> {
        Box::pin(
            async move { <Self as PairAppGrantRepository>::load_app_grants(self, pair_id).await },
        )
    }

    fn load_policies<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<FieldSharingPolicy>, Self::Error> {
        Box::pin(
            async move { <Self as InstallationPairRepository>::load_policies(self, pair_id).await },
        )
    }

    fn load_publication_registry<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Option<PublicationRegistry>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let Some(pair) = Self::fetch_pair(&mut *self.connection, pair_id, false).await? else {
                return Ok(None);
            };
            let captured_at = pair.effective_at.unwrap_or(pair.proposed_at);
            let freshness = SnapshotFreshness {
                source_installation_id: pair.initiator_installation_id.clone(),
                version: 1,
                captured_at,
                fresh_until: i64::MAX,
                digest: pair.grant_revision.clone(),
            };
            Ok(Some(
                Self::load_publication_registry(
                    self,
                    &pair,
                    &pair.initiator_installation_id.clone(),
                    &pair.peer_installation_id.clone(),
                    freshness,
                )
                .await?,
            ))
        })
    }

    fn load_field_access<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<FieldAccessGrant>, Self::Error> {
        Box::pin(async move { self.load_field_accesses(pair_id).await })
    }

    fn load_revocation_tombstones<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<FieldRevocationTombstone>, Self::Error> {
        Box::pin(async move { self.load_persisted_revocation_tombstones(pair_id).await })
    }

    fn load_command_intent<'a>(
        &'a mut self,
        command_id: &'a str,
    ) -> PairFuture<'a, Option<CommandIntent>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT command_id,pair_id,company_id,package_id,kind,purpose,payload_hash,\
                 grant_revision,prepared_at,sent_at,fields,target \
                 FROM installation_pair_commands WHERE command_id=$1",
            )
            .bind(command_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else {
                return Ok(None);
            };
            let intent = map_intent(&row)?;
            Ok(Some(intent))
        })
    }

    fn save_command_intent<'a>(
        &'a mut self,
        intent: &'a CommandIntent,
    ) -> PairFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            intent.validate()?;
            self.require_intent_fields_registered(intent).await?;
            let fields: Vec<StoredField> = intent
                .fields
                .iter()
                .map(|field| StoredField {
                    app_id: field.key.app_id.clone(),
                    module_id: field.key.module_id.clone(),
                    record_type: field.key.record_type.clone(),
                    field_id: field.key.field_id.clone(),
                    value: field.value,
                    masked: field.masked,
                })
                .collect();
            let fields_json = serde_json::to_string(&fields).map_err(|_| transport_invalid())?;
            let target_json = intent
                .target
                .as_ref()
                .map(|target| {
                    serde_json::to_string(&StoredTarget {
                        property_id: target.property_id.clone(),
                        account_id: target.account_id.clone(),
                        stay_id: target.stay_id.clone(),
                    })
                    .map_err(|_| transport_invalid())
                })
                .transpose()?;
            sqlx::query(
                "INSERT INTO installation_pair_commands(command_id,pair_id,company_id,\
                 package_id,kind,purpose,payload_hash,grant_revision,prepared_at,sent_at,fields,target) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11::jsonb,$12::jsonb) \
                 ON CONFLICT(command_id) DO NOTHING",
            )
            .bind(&intent.command_id)
            .bind(intent.pair_id.as_str())
            .bind(intent.company_id.as_str())
            .bind(&intent.package_id)
            .bind(&intent.kind)
            .bind(&intent.purpose)
            .bind(&intent.payload_hash)
            .bind(&intent.grant_revision)
            .bind(intent.prepared_at)
            .bind(intent.sent_at)
            .bind(fields_json)
            .bind(target_json)
            .execute(&mut *self.connection)
            .await?;
            let row = sqlx::query(
                "SELECT command_id,pair_id,company_id,package_id,kind,purpose,payload_hash,\
                 grant_revision,prepared_at,sent_at,fields,target \
                 FROM installation_pair_commands WHERE command_id=$1 FOR UPDATE",
            )
            .bind(&intent.command_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else {
                return Err(stored_invalid());
            };
            let stored = map_intent(&row)?;
            let exact = intent_identity_matches(&stored, intent);
            if !exact && !restamped(&stored, intent) {
                return Err(command_conflict());
            }
            if exact && stored.sent_at.is_none() {
                if let Some(sent_at) = intent.sent_at {
                    sqlx::query(
                        "UPDATE installation_pair_commands SET sent_at=$1 \
                         WHERE command_id=$2 AND sent_at IS NULL",
                    )
                    .bind(sent_at)
                    .bind(&intent.command_id)
                    .execute(&mut *self.connection)
                    .await?;
                }
            }
            Ok(())
        })
    }

    fn load_command_caller_binding<'a>(
        &'a mut self,
        command_id: &'a str,
    ) -> PairFuture<'a, Option<CommandCallerBinding>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT command_id,pair_id,company_id,holding_id,branch_id,user_id,\
                 submitted_at FROM installation_pair_command_callers WHERE command_id=$1",
            )
            .bind(command_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.as_ref().map(map_caller_binding).transpose()
        })
    }

    fn save_command_caller_binding<'a>(
        &'a mut self,
        binding: &'a CommandCallerBinding,
    ) -> PairFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            binding.validate()?;
            sqlx::query(
                "INSERT INTO installation_pair_command_callers(command_id,pair_id,company_id,\
                 holding_id,branch_id,user_id,submitted_at) VALUES($1,$2,$3,$4,$5,$6,$7) \
                 ON CONFLICT(command_id) DO NOTHING",
            )
            .bind(&binding.command_id)
            .bind(binding.pair_id.as_str())
            .bind(binding.company_id.as_str())
            .bind(binding.holding_id.as_str())
            .bind(binding.branch_id.as_str())
            .bind(binding.user_id.as_str())
            .bind(binding.submitted_at)
            .execute(&mut *self.connection)
            .await?;
            let row = sqlx::query(
                "SELECT command_id,pair_id,company_id,holding_id,branch_id,user_id,\
                 submitted_at FROM installation_pair_command_callers WHERE command_id=$1 \
                 FOR UPDATE",
            )
            .bind(&binding.command_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else {
                return Err(stored_invalid());
            };
            if map_caller_binding(&row)? != *binding {
                return Err(command_conflict());
            }
            Ok(())
        })
    }

    fn load_command_receipt<'a>(
        &'a mut self,
        command_id: &'a str,
    ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT command_id,pair_id,package_id,kind,payload_hash,outcome,reason,\
                 recorded_at,checked_at FROM installation_pair_command_receipts \
                 WHERE command_id=$1",
            )
            .bind(command_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.as_ref().map(map_receipt).transpose()
        })
    }

    fn save_command_receipt<'a>(
        &'a mut self,
        receipt: &'a CommandReceipt,
    ) -> PairFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            receipt.validate()?;
            let written = sqlx::query(
                "INSERT INTO installation_pair_command_receipts(command_id,pair_id,package_id,\
                 kind,payload_hash,outcome,reason,recorded_at,checked_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) \
                 ON CONFLICT(command_id) DO NOTHING",
            )
            .bind(&receipt.command_id)
            .bind(receipt.pair_id.as_str())
            .bind(&receipt.package_id)
            .bind(&receipt.kind)
            .bind(&receipt.payload_hash)
            .bind(receipt.outcome.as_str())
            .bind(&receipt.reason)
            .bind(receipt.recorded_at)
            .bind(receipt.checked_at)
            .execute(&mut *self.connection)
            .await?;
            if written.rows_affected() == 1 {
                return Ok(());
            }
            let row = sqlx::query(
                "SELECT command_id,pair_id,package_id,kind,payload_hash,outcome,reason,\
                 recorded_at,checked_at FROM installation_pair_command_receipts \
                 WHERE command_id=$1 FOR UPDATE",
            )
            .bind(&receipt.command_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else {
                return Err(stored_invalid());
            };
            let stored = map_receipt(&row)?;
            if stale_reconciles(&stored, receipt) {
                if receipt.checked_at >= stored.checked_at {
                    sqlx::query(
                        "UPDATE installation_pair_command_receipts SET outcome=$1,reason=$2,\
                         checked_at=$3 WHERE command_id=$4 AND checked_at <= $3",
                    )
                    .bind(receipt.outcome.as_str())
                    .bind(&receipt.reason)
                    .bind(receipt.checked_at)
                    .bind(&receipt.command_id)
                    .execute(&mut *self.connection)
                    .await?;
                }
                return Ok(());
            }
            if !receipt_identity_matches(&stored, receipt) {
                return Err(command_conflict());
            }
            if receipt.checked_at > stored.checked_at {
                sqlx::query(
                    "UPDATE installation_pair_command_receipts SET checked_at=$1 \
                     WHERE command_id=$2 AND checked_at < $1",
                )
                .bind(receipt.checked_at)
                .bind(&receipt.command_id)
                .execute(&mut *self.connection)
                .await?;
            }
            Ok(())
        })
    }

    fn load_queued_command_intents<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<CommandIntent>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let rows = sqlx::query(
                "SELECT c.command_id,c.pair_id,c.company_id,c.package_id,c.kind,c.purpose,\
                 c.payload_hash,c.grant_revision,c.prepared_at,c.sent_at,c.fields,c.target \
                 FROM installation_pair_commands c WHERE c.pair_id=$1 AND NOT EXISTS \
                 (SELECT 1 FROM installation_pair_command_receipts r \
                 WHERE r.command_id=c.command_id) \
                 ORDER BY c.prepared_at,c.command_id FOR UPDATE OF c SKIP LOCKED",
            )
            .bind(pair_id)
            .fetch_all(&mut *self.connection)
            .await?;
            rows.iter().map(map_intent).collect()
        })
    }
}

impl RestoreBarrierRepository for PgFieldSharing<'_> {
    type Error = FieldSharingError;

    fn load_pair<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Option<InstallationPair>, Self::Error> {
        Box::pin(
            async move { <Self as InstallationPairRepository>::load_pair(self, pair_id).await },
        )
    }

    fn load_policies<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<FieldSharingPolicy>, Self::Error> {
        Box::pin(
            async move { <Self as InstallationPairRepository>::load_policies(self, pair_id).await },
        )
    }

    fn load_restored_tombstones<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<FieldRevocationTombstone>, Self::Error> {
        Box::pin(async move { self.load_persisted_revocation_tombstones(pair_id).await })
    }

    fn load_authoritative_snapshot<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, AuthoritativeRevocationSnapshot, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let Some(source) = self.authoritative_source.as_mut() else {
                return Err(restore_barrier_incomplete());
            };
            if source.pair_id.as_str() != pair_id || source.connection.is_in_transaction() {
                return Err(restore_barrier_incomplete());
            }
            let holding_id = source.holding_id.clone();
            let company_id = source.company_id.clone();
            let connected_installation_id = source.connected_installation_id.clone();
            let restored_identity = database_identity(&mut *self.connection).await?;
            let mut tx = source
                .connection
                .begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ")
                .await?;
            let loaded = async {
                let row = sqlx::query(
                    "SELECT current_database() AS database_name,\
                     (SELECT oid::text FROM pg_database WHERE datname=current_database()) AS database_oid,\
                     floor(extract(epoch from pg_postmaster_start_time())*1000)::bigint AS postmaster_ms,\
                     floor(extract(epoch from transaction_timestamp())*1000)::bigint AS snapshot_ms,\
                     pg_is_in_recovery() AS source_in_recovery",
                )
                .fetch_one(&mut *tx)
                .await?;
                let source_identity = (
                    row.try_get::<String, _>("database_name")?,
                    row.try_get::<String, _>("database_oid")?,
                    row.try_get::<i64, _>("postmaster_ms")?,
                );
                if source_identity == restored_identity {
                    return Err(restore_barrier_incomplete());
                }
                let source_in_recovery: bool = row.try_get("source_in_recovery")?;
                let snapshot_ms: i64 = row.try_get("snapshot_ms")?;
                if source_in_recovery || snapshot_ms <= 0 {
                    return Err(restore_barrier_incomplete());
                }
                let Some(pair) = Self::fetch_shared_pair(&mut *tx, pair_id).await? else {
                    return Err(restore_barrier_incomplete());
                };
                if pair.id.as_str() != pair_id
                    || pair.holding_id != holding_id
                    || pair.company_id != company_id
                    || pair.initiator_company_id != company_id
                    || pair.peer_company_id != company_id
                    || (pair.initiator_installation_id != connected_installation_id
                        && pair.peer_installation_id != connected_installation_id)
                {
                    return Err(restore_barrier_incomplete());
                }
                let mut source_repo = PgFieldSharing::new(&mut *tx);
                let tombstones = source_repo
                    .load_persisted_revocation_tombstones(pair_id)
                    .await?;
                drop(source_repo);
                if tombstones
                    .iter()
                    .any(|tombstone| tombstone.revoked_at > snapshot_ms)
                    || pair.terminal_at.is_some_and(|at| at > snapshot_ms)
                {
                    return Err(restore_barrier_incomplete());
                }
                let complete_high_water_at = snapshot_ms;
                Ok(AuthoritativeRevocationSnapshot {
                    pair,
                    complete_high_water_at,
                    tombstones,
                })
            }
            .await;
            tx.rollback().await?;
            loaded
        })
    }

    fn record_tombstone<'a>(
        &'a mut self,
        tombstone: &'a FieldRevocationTombstone,
    ) -> PairFuture<'a, FieldRevocationTombstone, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            if Self::fetch_pair(&mut *self.connection, tombstone.pair_id.as_str(), true)
                .await?
                .is_none()
            {
                return Err(detach_pair_not_found());
            }
            let restored = self
                .load_persisted_revocation_tombstones(tombstone.pair_id.as_str())
                .await?;
            if let Some(existing) = restored.iter().find(|row| {
                row.pair_id == tombstone.pair_id
                    && row.scope == tombstone.scope
                    && row.field_version == tombstone.field_version
            }) {
                if existing != tombstone {
                    return Err(restore_barrier_conflict());
                }
                return Ok(existing.clone());
            }
            self.record_revocation_tombstone(tombstone).await
        })
    }

    fn save_restored_pair<'a>(
        &'a mut self,
        pair: &'a InstallationPair,
    ) -> PairFuture<'a, InstallationPair, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let stored = Self::fetch_pair(&mut *self.connection, pair.id.as_str(), true).await?;
            let Some(stored) = stored else {
                return Err(detach_pair_not_found());
            };
            if !restored_pair_reconciles(&stored, pair) {
                return Err(restore_barrier_conflict());
            }
            let written = sqlx::query(RESTORED_PAIR_UPDATE_SQL)
                .bind(pair.id.as_str())
                .bind(pair.state.as_str())
                .bind(pair.version)
                .bind(&pair.peer_approver_person_id)
                .bind(
                    pair.peer_approver_user_id
                        .as_ref()
                        .map(|value| value.as_str()),
                )
                .bind(pair.effective_at)
                .bind(pair.expires_at)
                .bind(pair.decided_at)
                .bind(pair.terminal_at)
                .bind(stored.version)
                .bind(stored.state.as_str())
                .bind(stored.holding_id.as_str())
                .bind(stored.company_id.as_str())
                .bind(stored.initiator_company_id.as_str())
                .bind(stored.peer_company_id.as_str())
                .bind(stored.initiator_installation_id.as_str())
                .bind(stored.peer_installation_id.as_str())
                .bind(&stored.peer_fingerprint)
                .bind(&stored.agreement_ref)
                .bind(&stored.grant_revision)
                .bind(&stored.initiator_person_id)
                .bind(stored.initiator_user_id.as_str())
                .bind(stored.proposed_at)
                .execute(&mut *self.connection)
                .await?;
            if written.rows_affected() != 1 {
                return Err(restore_barrier_conflict());
            }
            let saved = Self::fetch_pair(&mut *self.connection, pair.id.as_str(), false).await?;
            let Some(saved) = saved else {
                return Err(restore_barrier_conflict());
            };
            if saved != *pair {
                return Err(restore_barrier_conflict());
            }
            Ok(saved)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CommandIntent, CommandReceipt, CompanyId, FieldClass, FieldRevocationTombstone,
        FieldSharingPolicy, HoldingId, InstallationId, InstallationPair, PairState,
        QUEUED_COUNT_SQL, QUEUED_PAGE_SQL, RESTORED_PAIR_UPDATE_SQL, ReceiptOutcome, RecordId,
        RevocationScope, SharingDisposition, UserId, detach_retention_exceptions_current,
        intent_identity_matches, published_field, receipt_identity_matches, restamped,
        restored_pair_reconciles, stale_denied, stale_reconciles,
    };
    use crate::domain::field_sharing::CentralCopyRetention;

    fn intent(sent_at: Option<i64>) -> CommandIntent {
        CommandIntent {
            command_id: "cmd-1".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            purpose: "charge".to_owned(),
            payload_hash: "a".repeat(64),
            grant_revision: "b".repeat(64),
            prepared_at: 100,
            sent_at,
            fields: Vec::new(),
            target: None,
        }
    }

    #[test]
    fn queued_page_sql_limits_fetch_to_one_deterministic_page() {
        let limit = QUEUED_PAGE_SQL.find("LIMIT $2").expect("page SQL has LIMIT");
        let lock = QUEUED_PAGE_SQL
            .find("FOR UPDATE OF c SKIP LOCKED")
            .expect("page SQL locks only returned rows");
        assert!(limit < lock);
        assert!(QUEUED_PAGE_SQL.contains("ORDER BY c.prepared_at,c.command_id"));
        assert!(QUEUED_PAGE_SQL.contains("NOT EXISTS"));
        assert!(QUEUED_PAGE_SQL.contains("c.command_id = ANY($3)"));
    }

    #[test]
    fn queued_count_sql_counts_without_fetching_or_locking_rows() {
        assert!(QUEUED_COUNT_SQL.contains("count(*) AS eligible_total"));
        assert!(QUEUED_COUNT_SQL.contains("NOT EXISTS"));
        assert!(QUEUED_COUNT_SQL.contains("c.command_id = ANY($2)"));
        assert!(!QUEUED_COUNT_SQL.contains("FOR UPDATE"));
        assert!(!QUEUED_COUNT_SQL.contains("LIMIT"));
    }

    #[test]
    fn forbidden_published_rows_are_retained() {
        let (ancestor, until) = published_field(
            "crm".to_owned(),
            "crm".to_owned(),
            "lead".to_owned(),
            "lead.contact_detail".to_owned(),
            "not_shareable",
            "contact".to_owned(),
            150,
            Some("normal".to_owned()),
            Some(1_000),
        )
        .unwrap();
        assert_eq!(ancestor.key.field_id, "lead.contact_detail");
        assert_eq!(ancestor.sharing, SharingDisposition::NotShareable);
        assert_eq!(ancestor.kind, FieldClass::Normal);
        assert_eq!(until, None);
        let (core, until) = published_field(
            "crm".to_owned(),
            "crm".to_owned(),
            "lead".to_owned(),
            "lead.contact_name".to_owned(),
            "shareable",
            "contact".to_owned(),
            150,
            Some("core".to_owned()),
            Some(1_000),
        )
        .unwrap();
        assert_eq!(core.kind, FieldClass::Core);
        assert_eq!(until, None);
        let (unclassified, _) = published_field(
            "crm".to_owned(),
            "crm".to_owned(),
            "lead".to_owned(),
            "lead.brief".to_owned(),
            "shareable",
            "contact".to_owned(),
            150,
            None,
            Some(1_000),
        )
        .unwrap();
        assert_eq!(unclassified.kind, FieldClass::Core);
        let (shareable, until) = published_field(
            "crm".to_owned(),
            "crm".to_owned(),
            "lead".to_owned(),
            "lead.contact_name".to_owned(),
            "shareable",
            "contact".to_owned(),
            150,
            Some("normal".to_owned()),
            Some(1_000),
        )
        .unwrap();
        assert_eq!(shareable.sharing, SharingDisposition::Shareable);
        assert_eq!(until, Some(1_000));
        assert!(published_field(
            "crm".to_owned(),
            "crm".to_owned(),
            "lead".to_owned(),
            "lead.contact_name".to_owned(),
            "shareable",
            "contact".to_owned(),
            150,
            Some("bogus".to_owned()),
            Some(1_000),
        )
        .is_err());
    }

    #[test]
    fn restamp_requires_matching_identity() {
        let stored = intent(Some(200));
        assert!(intent_identity_matches(&stored, &intent(Some(210))));
        assert!(restamped(&stored, &intent(Some(210))));
        assert!(!restamped(&stored, &intent(Some(200))));
        assert!(!restamped(&stored, &intent(None)));
        assert!(!restamped(&intent(None), &intent(Some(200))));
    }

    #[test]
    fn tampered_intent_with_new_stamp_is_not_restamp() {
        let stored = intent(Some(200));
        let mut tampered = intent(Some(210));
        tampered.payload_hash = "c".repeat(64);
        assert!(!intent_identity_matches(&stored, &tampered));
        assert!(!restamped(&stored, &tampered));
    }

    fn receipt() -> CommandReceipt {
        CommandReceipt {
            command_id: "cmd-1".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            payload_hash: "a".repeat(64),
            outcome: ReceiptOutcome::Confirmed,
            reason: None,
            recorded_at: 200,
            checked_at: 200,
        }
    }

    #[test]
    fn matching_receipt_identity_matches_despite_stamp() {
        let stored = receipt();
        let mut retry = receipt();
        retry.checked_at = 300;
        assert!(receipt_identity_matches(&stored, &retry));
    }

    #[test]
    fn tampered_receipt_amount_is_not_match() {
        let stored = receipt();
        let mut retry = receipt();
        retry.payload_hash = "b".repeat(64);
        assert!(!receipt_identity_matches(&stored, &retry));
    }

    #[test]
    fn tampered_receipt_identity_is_not_match() {
        let stored = receipt();
        let mut wrong_pair = receipt();
        wrong_pair.pair_id = RecordId::new("pair-2").unwrap();
        assert!(!receipt_identity_matches(&stored, &wrong_pair));
        let mut wrong_outcome = receipt();
        wrong_outcome.outcome = ReceiptOutcome::Denied;
        assert!(!receipt_identity_matches(&stored, &wrong_outcome));
    }

    fn stale_receipt() -> CommandReceipt {
        let mut stored = receipt();
        stored.outcome = ReceiptOutcome::Denied;
        stored.reason = Some("FIELD_SHARING_POLICY_STALE".to_owned());
        stored
    }

    #[test]
    fn stale_denied_receipt_reconciles_to_confirmed_on_core_match() {
        let stored = stale_receipt();
        assert!(stale_denied(&stored));
        let mut retry = stored.clone();
        retry.outcome = ReceiptOutcome::Confirmed;
        retry.reason = None;
        retry.checked_at = 300;
        assert!(stale_reconciles(&stored, &retry));
        assert!(!receipt_identity_matches(&stored, &retry));
    }

    #[test]
    fn stale_denied_receipt_reconciles_same_outcome_new_reason() {
        let stored = stale_receipt();
        let mut retry = stored.clone();
        retry.reason = Some("PAIR_DESTINATION_OWNER_NOT_CONFIGURED".to_owned());
        retry.checked_at = 300;
        assert!(stale_reconciles(&stored, &retry));
        assert!(receipt_identity_matches(&stored, &retry));
    }

    #[test]
    fn accepted_receipt_never_reconciles_to_other_outcome() {
        let stored = receipt();
        let mut retry = stored.clone();
        retry.outcome = ReceiptOutcome::Denied;
        retry.reason = Some("FIELD_SHARING_POLICY_STALE".to_owned());
        retry.checked_at = 300;
        assert!(!stale_reconciles(&stored, &retry));
        let mut denied = receipt();
        denied.outcome = ReceiptOutcome::Denied;
        denied.reason = Some("PAIR_DESTINATION_OWNER_NOT_CONFIGURED".to_owned());
        assert!(!stale_denied(&denied));
        assert!(!stale_reconciles(&denied, &stored));
    }

    #[test]
    fn tampered_receipt_never_reconciles_stale_denied() {
        let stored = stale_receipt();
        let mut retry = stored.clone();
        retry.outcome = ReceiptOutcome::Confirmed;
        retry.reason = None;
        retry.checked_at = 300;
        retry.payload_hash = "b".repeat(64);
        assert!(!stale_reconciles(&stored, &retry));
        let mut wrong_pair = retry.clone();
        wrong_pair.payload_hash = stored.payload_hash.clone();
        wrong_pair.pair_id = RecordId::new("pair-2").unwrap();
        assert!(!stale_reconciles(&stored, &wrong_pair));
    }

    fn policy(version: i64, grant_revision: &str) -> FieldSharingPolicy {
        FieldSharingPolicy {
            pair_id: RecordId::new("pair-1").unwrap(),
            app_id: "pos".to_owned(),
            module_id: "pos".to_owned(),
            record_type: "room_charge".to_owned(),
            field_id: "room_charge.amount".to_owned(),
            sharing: SharingDisposition::Shareable,
            purpose: "charge".to_owned(),
            approver_person_id: "person-peer".to_owned(),
            effective_at: 150,
            grant_revision: grant_revision.to_owned(),
            version,
            field_class: Some(FieldClass::Normal),
            fresh_until: None,
        }
    }

    fn field_exception(policy: &FieldSharingPolicy) -> FieldRevocationTombstone {
        FieldRevocationTombstone::for_field(
            policy,
            "person-peer",
            "field-exception",
            450,
            CentralCopyRetention::RevokeCentralCopy,
            false,
        )
        .unwrap()
    }

    #[test]
    fn detach_retention_exception_current_at_exact_revision_passes() {
        let current = policy(1, &"a".repeat(64));
        let tombstones = vec![field_exception(&current)];
        assert!(detach_retention_exceptions_current(
            &"a".repeat(64),
            &tombstones,
            &[current]
        ));
    }

    #[test]
    fn detach_retention_exception_stale_revision_blocks_before_write() {
        let recorded = policy(1, &"a".repeat(64));
        let tombstones = vec![field_exception(&recorded)];
        let updated = policy(2, &"b".repeat(64));
        assert!(!detach_retention_exceptions_current(
            &"b".repeat(64),
            &tombstones,
            &[updated]
        ));
    }

    #[test]
    fn detach_retention_exception_superseded_version_blocks_before_write() {
        let recorded = policy(1, &"a".repeat(64));
        let tombstones = vec![field_exception(&recorded)];
        let updated = policy(2, &"a".repeat(64));
        assert!(!detach_retention_exceptions_current(
            &"a".repeat(64),
            &tombstones,
            &[updated]
        ));
    }

    #[test]
    fn detach_retention_pair_tombstone_needs_no_policy() {
        let pair_tombstone = FieldRevocationTombstone {
            pair_id: RecordId::new("pair-1").unwrap(),
            scope: RevocationScope::Pair,
            grant_revision: "a".repeat(64),
            field_version: None,
            revoked_at: 450,
            approver_person_id: "person-peer".to_owned(),
            reason: "pair-detached".to_owned(),
            retention: CentralCopyRetention::Retain,
            evidence_under_hold: true,
        };
        assert!(detach_retention_exceptions_current(
            &"a".repeat(64),
            &[pair_tombstone],
            &[]
        ));
    }

    fn restored_pair(state: PairState, version: i64) -> InstallationPair {
        InstallationPair {
            id: RecordId::new("pair-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            initiator_company_id: CompanyId::new("company-1").unwrap(),
            peer_company_id: CompanyId::new("company-1").unwrap(),
            initiator_installation_id: InstallationId::new("install-a").unwrap(),
            peer_installation_id: InstallationId::new("install-b").unwrap(),
            peer_fingerprint: "a".repeat(64),
            agreement_ref: "agreement-1".to_owned(),
            grant_revision: "b".repeat(64),
            state,
            version,
            initiator_person_id: "person-initiator".to_owned(),
            initiator_user_id: UserId::new("user-initiator").unwrap(),
            peer_approver_person_id: None,
            peer_approver_user_id: None,
            proposed_at: 100,
            effective_at: None,
            expires_at: None,
            decided_at: None,
            terminal_at: None,
        }
    }

    #[test]
    fn authoritative_advance_reconciles_stale_pair() {
        let stored = restored_pair(PairState::Active, 2);
        let mut authoritative = restored_pair(PairState::Revoked, 5);
        authoritative.peer_approver_person_id = Some("person-peer".to_owned());
        authoritative.peer_approver_user_id = Some(UserId::new("user-peer").unwrap());
        authoritative.effective_at = Some(150);
        authoritative.decided_at = Some(400);
        authoritative.terminal_at = Some(500);
        assert!(restored_pair_reconciles(&stored, &authoritative));
    }

    #[test]
    fn terminal_stored_pair_never_reconciles() {
        for state in [PairState::Revoked, PairState::Detached] {
            let stored = restored_pair(state, 2);
            assert!(!restored_pair_reconciles(
                &stored,
                &restored_pair(state, 3)
            ));
            assert!(!restored_pair_reconciles(
                &stored,
                &restored_pair(PairState::Active, 3)
            ));
        }
    }

    #[test]
    fn non_advancing_version_never_reconciles() {
        let stored = restored_pair(PairState::Active, 2);
        assert!(!restored_pair_reconciles(
            &stored,
            &restored_pair(PairState::Suspended, 2)
        ));
        assert!(!restored_pair_reconciles(
            &stored,
            &restored_pair(PairState::Suspended, 1)
        ));
    }

    #[test]
    fn identity_mismatch_never_reconciles() {
        let stored = restored_pair(PairState::Active, 2);
        let mut mismatches = Vec::new();
        let mut pair = restored_pair(PairState::Revoked, 3);
        pair.id = RecordId::new("pair-2").unwrap();
        mismatches.push(pair);
        let mut pair = restored_pair(PairState::Revoked, 3);
        pair.holding_id = HoldingId::new("holding-2").unwrap();
        mismatches.push(pair);
        let mut pair = restored_pair(PairState::Revoked, 3);
        pair.peer_company_id = CompanyId::new("company-2").unwrap();
        mismatches.push(pair);
        let mut pair = restored_pair(PairState::Revoked, 3);
        pair.peer_installation_id = InstallationId::new("install-z").unwrap();
        mismatches.push(pair);
        let mut pair = restored_pair(PairState::Revoked, 3);
        pair.peer_fingerprint = "c".repeat(64);
        mismatches.push(pair);
        let mut pair = restored_pair(PairState::Revoked, 3);
        pair.agreement_ref = "agreement-2".to_owned();
        mismatches.push(pair);
        let mut pair = restored_pair(PairState::Revoked, 3);
        pair.grant_revision = "d".repeat(64);
        mismatches.push(pair);
        let mut pair = restored_pair(PairState::Revoked, 3);
        pair.initiator_user_id = UserId::new("user-other").unwrap();
        mismatches.push(pair);
        let mut pair = restored_pair(PairState::Revoked, 3);
        pair.proposed_at = 101;
        mismatches.push(pair);
        for pair in &mismatches {
            assert!(!restored_pair_reconciles(&stored, pair));
        }
    }

    #[test]
    fn restored_update_binds_stored_identity() {
        for fragment in [
            "version=$10 AND state=$11",
            "holding_id=$12",
            "company_id=$13",
            "initiator_company_id=$14",
            "peer_company_id=$15",
            "initiator_installation_id=$16",
            "peer_installation_id=$17",
            "peer_fingerprint=$18",
            "agreement_ref=$19",
            "grant_revision=$20",
            "initiator_person_id=$21",
            "initiator_user_id=$22",
            "proposed_at=$23",
        ] {
            assert!(RESTORED_PAIR_UPDATE_SQL.contains(fragment), "{fragment}");
        }
    }
}
