//! PostgreSQL staff upload staging (`POST /legal/upload/{id}` and
//! executed copies): the composition-bound `LegalUploadStagingPorts`
//! implementation. Staging mirrors the portal quarantine order (freeze
//! gates, scanner readiness, existing-draft read, quota, exclusive put,
//! one transaction writing draft set/link, uploaded intent, quarantined
//! source, pending scan, stored-original ledger and quarantine event),
//! then the synchronous scan attestation. Scan-stage failures map exactly
//! like the retained staff route: malware is 422
//! `LEGAL_UPLOAD_REJECTED`, every other refusal is 503
//! `LEGAL_SCAN_UNAVAILABLE`. The byte stores and scan port are injected
//! by composition; without a store for the actor's Holding staging fails
//! closed with the same 503.

use std::{collections::BTreeMap, sync::Arc};

use erpx_files_server::public::attachment_features::{
    ATTACHMENT_RESERVATION_MS, attachment_uploads_frozen, attachments_v2_read_only,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};

use crate::{
    adapters::native_r3_legal_portal::{
        PortalIdentifiers, PortalScanNow, PortalScanReadiness, PortalScanState,
        PortalStageByteStore, PortalStagePutOutcome, STAGE_DRAFT_LINK_SQL, STAGE_DRAFT_SET_SQL,
        STAGE_LINK_UPLOAD_SQL, STAGE_PENDING_SCAN_SQL, STAGE_QUARANTINE_EVENT_SQL,
        STAGE_QUARANTINED_SOURCE_SQL, STAGE_STORED_ORIGINAL_SQL, STAGE_UPLOADED_INTENT_SQL,
        STAGED_PENDING_STORAGE_SQL, STAGED_USED_STORAGE_SQL, STORAGE_ALLOWANCE_SQL,
        valid_upload_media,
    },
    application::legal_uploads::{LegalUploadStagingFuture, LegalUploadStagingPorts},
    domain::auxiliary::LegalAuxiliaryActor,
};

pub const STAFF_STAGED_SOURCE_SQL: &str = "SELECT a.object_key,a.checksum_sha256,a.media_type,a.bytes,s.expected_target_version,\n CASE WHEN a.owner_type='legal_item' AND a.owner_id=$1 AND a.purpose='legal_document' AND a.created_by=$2 AND a.object_key=$3 AND a.original_name=$4\n  AND i.id=$5 AND i.company_id=a.company_id AND i.owner_type=a.owner_type AND i.owner_id=a.owner_id AND i.purpose=a.purpose\n  AND i.created_by=a.created_by AND i.owner_version=s.expected_target_version AND i.final_key=a.object_key AND i.original_name=a.original_name\n  AND i.attachment_set_id=s.id AND i.attachment_link_id=l.id\n  AND l.id=$6 AND l.created_by=a.created_by AND l.attachment_id=a.id\n  AND s.id=$7 AND s.company_id=a.company_id AND s.target_type=a.owner_type AND s.target_id=a.owner_id\n  AND s.component_kind='record' AND s.component_ref=$8 AND s.purpose_key=a.purpose AND s.created_by=a.created_by\n THEN 1 ELSE 0 END scope_matches\n FROM attachments a LEFT JOIN upload_intents i ON i.id=a.upload_id\n LEFT JOIN attachment_links l ON l.id=i.attachment_link_id LEFT JOIN attachment_sets s ON s.id=l.set_id\n WHERE a.id=$9 AND a.company_id=$10";

const STAFF_POLICY_VERSION: i64 = 1;
const STAFF_POLICY_CLASSIFICATION: &str = "restricted";
const STAFF_RETENTION_POLICY_KEY: &str = "legal-managed";
const STAFF_REQUIRED_COUNT: i64 = 0;
const STAFF_MAX_FILES: i64 = 10;
const STAFF_MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

fn scan_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_SCAN_UNAVAILABLE",
        "The upload could not pass malware scanning.",
    )
}

fn stage_read_only() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENTS_READ_ONLY",
        "Attachment intake is disabled during rollback. Existing clean bound evidence remains readable.",
    )
}

fn stage_upload_frozen() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENT_UPLOAD_FREEZE",
        "File intake is briefly paused for storage reconciliation.",
    )
}

fn stage_idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This upload key was already used for another file.",
    )
}

fn stage_version_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "LEGAL_VERSION_CONFLICT",
        "The legal record changed after this upload was staged. Upload it again with a new key.",
    )
}

/// Staff readiness gate: scanner enabled+ready and preview ready, mapped
/// to the retained staff 503 (never the portal scanner code).
fn require_staff_scan_ready(readiness: PortalScanReadiness) -> Result<(), BusinessError> {
    if !readiness.scanner_enabled || !readiness.scanner_ready || !readiness.preview_ready {
        return Err(scan_unavailable());
    }
    Ok(())
}

/// Staff post-staging verdict: only `available` proceeds to `document.import`.
fn require_staff_scan_available(state: PortalScanState) -> Result<(), BusinessError> {
    match state {
        PortalScanState::Available => Ok(()),
        PortalScanState::MalwareRejected => Err(BusinessError::invalid(
            "LEGAL_UPLOAD_REJECTED",
            "The upload was rejected by malware scanning.",
        )),
        PortalScanState::Unavailable => Err(scan_unavailable()),
    }
}

fn storage_quota_refused(used: i64, pending: i64, bytes: i64, limit: Option<i64>) -> bool {
    let limit = i128::from(limit.unwrap_or(STAFF_MAX_SAFE_INTEGER));
    i128::from(used) + i128::from(pending) + i128::from(bytes) > limit
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct StaffScopeIds {
    item_id: String,
    actor_id: String,
    company_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    component_ref: String,
    object_key: String,
    name: String,
    upload_id: String,
    link_id: String,
    set_id: String,
    source_id: String,
}

impl StaffScopeIds {
    /// Deterministic staff ids derived from the command key, mirroring the
    /// portal derivation with the `legal` prefix instead of `legal-portal`.
    fn for_stage(
        actor: &LegalAuxiliaryActor,
        component_ref: &str,
        item_id: &str,
        name: &str,
        key: &str,
    ) -> Self {
        let upload_id = format!("attachment-upload-legal-{key}");
        Self {
            item_id: item_id.to_owned(),
            actor_id: actor.user_id.as_str().to_owned(),
            company_id: actor.company_id.as_str().to_owned(),
            branch_id: actor.branch_id.as_ref().map(|v| v.as_str().to_owned()),
            department_id: actor.department_id.as_ref().map(|v| v.as_str().to_owned()),
            component_ref: component_ref.to_owned(),
            object_key: format!(
                "legal/{}/{}/quarantine/{upload_id}/original",
                actor.company_id.as_str(),
                item_id
            ),
            name: name.to_owned(),
            link_id: format!("attachment-link-legal-{key}"),
            set_id: format!("attachment-set-legal-{key}"),
            source_id: format!("attachment-{upload_id}"),
            upload_id,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct StaffStagedRow {
    checksum_sha256: String,
    media_type: String,
    bytes: i64,
    expected_target_version: Option<i64>,
    scope_matches: i64,
}

fn staff_staged_row(row: &sqlx::postgres::PgRow) -> Result<StaffStagedRow, BusinessError> {
    Ok(StaffStagedRow {
        checksum_sha256: row
            .try_get("checksum_sha256")
            .map_err(|_| scan_unavailable())?,
        media_type: row.try_get("media_type").map_err(|_| scan_unavailable())?,
        bytes: row.try_get("bytes").map_err(|_| scan_unavailable())?,
        expected_target_version: row
            .try_get("expected_target_version")
            .map_err(|_| scan_unavailable())?,
        scope_matches: i64::from(
            row.try_get::<i32, _>("scope_matches")
                .map_err(|_| scan_unavailable())?,
        ),
    })
}

async fn staff_staged_source_on(
    connection: &mut PgConnection,
    scope: &StaffScopeIds,
) -> Result<Option<StaffStagedRow>, BusinessError> {
    let row = sqlx::query(STAFF_STAGED_SOURCE_SQL)
        .bind(scope.item_id.clone())
        .bind(scope.actor_id.clone())
        .bind(scope.object_key.clone())
        .bind(scope.name.clone())
        .bind(scope.upload_id.clone())
        .bind(scope.link_id.clone())
        .bind(scope.set_id.clone())
        .bind(scope.component_ref.clone())
        .bind(scope.source_id.clone())
        .bind(scope.company_id.clone())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| scan_unavailable())?;
    row.map(|r| staff_staged_row(&r)).transpose()
}

fn staff_staged_expected_version(
    row: &StaffStagedRow,
    checksum: &str,
    media_type: &str,
    byte_len: usize,
    item_version: i64,
) -> Result<i64, BusinessError> {
    let expected = row.expected_target_version;
    if row.checksum_sha256 != checksum
        || row.media_type != media_type
        || row.bytes != byte_len as i64
        || row.scope_matches != 1
        || expected.is_none_or(|version| {
            !(-STAFF_MAX_SAFE_INTEGER..=STAFF_MAX_SAFE_INTEGER).contains(&version)
        })
    {
        return Err(stage_idempotency_conflict());
    }
    let expected = expected.expect("safe-integer gate above");
    if expected != item_version {
        return Err(stage_version_conflict());
    }
    Ok(expected)
}

/// Composition-bound staff staging ports: per-Holding quarantine byte
/// stores keyed by Holding id, the scan attestation port, clock and
/// identifier minting. Dispatch is the verified actor's Holding.
pub struct PgLegalUploadStagingPorts {
    stores: BTreeMap<String, Arc<dyn PortalStageByteStore>>,
    scan: Arc<dyn PortalScanNow>,
    clock: Arc<dyn Clock + Send + Sync>,
    identifiers: Arc<dyn PortalIdentifiers>,
}

impl PgLegalUploadStagingPorts {
    pub fn for_holdings(
        entries: Vec<(String, Arc<dyn PortalStageByteStore>)>,
        scan: Arc<dyn PortalScanNow>,
        clock: Arc<dyn Clock + Send + Sync>,
        identifiers: Arc<dyn PortalIdentifiers>,
    ) -> Result<Self, BusinessError> {
        if entries.is_empty() {
            return Err(BusinessError::invalid(
                "LEGAL_UPLOAD_STAGING_INVALID",
                "Use exact distinct per-Holding legal upload stores.",
            ));
        }
        let mut stores = BTreeMap::new();
        for (holding_id, store) in entries {
            if holding_id.is_empty() || stores.insert(holding_id, store).is_some() {
                return Err(BusinessError::invalid(
                    "LEGAL_UPLOAD_STAGING_INVALID",
                    "Use exact distinct per-Holding legal upload stores.",
                ));
            }
        }
        Ok(Self {
            stores,
            scan,
            clock,
            identifiers,
        })
    }
}

impl LegalUploadStagingPorts for PgLegalUploadStagingPorts {
    #[allow(clippy::too_many_arguments)]
    fn stage<'a>(
        &'a self,
        pool: &'a DatabasePool,
        actor: &'a LegalAuxiliaryActor,
        component_ref: &'a str,
        item_id: &'a str,
        expected_version: i64,
        name: &'a str,
        media_type: &'a str,
        bytes: &'a [u8],
        key: &'a str,
    ) -> LegalUploadStagingFuture<'a> {
        let pool = pool.clone();
        let store = self.stores.get(actor.holding_id.as_str()).cloned();
        let scan = self.scan.clone();
        let clock = self.clock.clone();
        let identifiers = self.identifiers.clone();
        let scope = StaffScopeIds::for_stage(actor, component_ref, item_id, name, key);
        let holding_id = actor.holding_id.as_str().to_owned();
        let media_type = media_type.to_owned();
        let bytes = bytes.to_vec();
        Box::pin(async move {
            if attachments_v2_read_only() {
                return Err(stage_read_only());
            }
            if attachment_uploads_frozen() {
                return Err(stage_upload_frozen());
            }
            let readiness = scan.readiness().await.map_err(|_| scan_unavailable())?;
            require_staff_scan_ready(readiness)?;
            if !valid_upload_media(&media_type, &bytes) {
                return Err(BusinessError::invalid(
                    "LEGAL_UPLOAD_TYPE",
                    "The file contents do not match the selected type.",
                ));
            }
            let store = store.ok_or_else(scan_unavailable)?;
            let checksum = sha256_hex(&bytes);
            let byte_len = bytes.len();
            let existing = {
                let mut connection = pool.raw().acquire().await.map_err(|_| scan_unavailable())?;
                staff_staged_source_on(&mut connection, &scope).await?
            };
            if let Some(row) = &existing {
                staff_staged_expected_version(
                    row,
                    &checksum,
                    &media_type,
                    byte_len,
                    expected_version,
                )?;
                let state = scan
                    .scan_now(&holding_id, &scope.source_id)
                    .await
                    .map_err(|_| scan_unavailable())?;
                require_staff_scan_available(state)?;
                return Ok(scope.link_id.clone());
            }
            let used: i64 = sqlx::query_scalar(STAGED_USED_STORAGE_SQL)
                .bind(scope.company_id.clone())
                .fetch_one(pool.raw())
                .await
                .map_err(|_| scan_unavailable())?;
            let pending: i64 = sqlx::query_scalar(STAGED_PENDING_STORAGE_SQL)
                .bind(scope.company_id.clone())
                .bind(clock.now().get())
                .fetch_one(pool.raw())
                .await
                .map_err(|_| scan_unavailable())?;
            let allowance: Option<i64> = sqlx::query_scalar(STORAGE_ALLOWANCE_SQL)
                .bind(scope.company_id.clone())
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| scan_unavailable())?;
            if storage_quota_refused(used, pending, byte_len as i64, allowance) {
                return Err(BusinessError::invalid(
                    "STORAGE_QUOTA",
                    "Company file storage is full.",
                ));
            }
            match store
                .put_once(
                    &scope.object_key,
                    &bytes,
                    &media_type,
                    &checksum,
                    clock.now().get(),
                )
                .await
                .map_err(|_| scan_unavailable())?
            {
                PortalStagePutOutcome::Stored | PortalStagePutOutcome::AlreadyStored => {}
            }
            let now = clock.now().get();
            let expires_at = now
                .checked_add(ATTACHMENT_RESERVATION_MS)
                .ok_or_else(scan_unavailable)?;
            let tx_scope = scope.clone();
            let tx_checksum = checksum.clone();
            let tx_media_type = media_type.clone();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let scope = tx_scope.clone();
                        let checksum = tx_checksum.clone();
                        let media_type = tx_media_type.clone();
                        let identifiers = identifiers.clone();
                        Box::pin(async move {
                            let connection = &mut *connection;
                            if let Some(raced) = staff_staged_source_on(connection, &scope).await? {
                                staff_staged_expected_version(
                                    &raced,
                                    &checksum,
                                    &media_type,
                                    byte_len,
                                    expected_version,
                                )
                                .map_err(
                                    erpx_platform_runtime_server::public::postgres::PgTransactionError::Business,
                                )?;
                                return Ok(scope.link_id.clone());
                            }
                            let scan_id = format!("attachment-scan-{}", identifiers.next());
                            let storage_id = format!("attachment-storage-{}", identifiers.next());
                            let event_id = format!("attachment-event-{}", identifiers.next());
                            let audience = serde_json::json!({
                                "classification": STAFF_POLICY_CLASSIFICATION,
                                "policyVersion": STAFF_POLICY_VERSION,
                            })
                            .to_string();
                            sqlx::query(STAGE_DRAFT_SET_SQL)
                                .bind(scope.set_id.clone())
                                .bind(scope.company_id.clone())
                                .bind(scope.branch_id.clone())
                                .bind(scope.department_id.clone())
                                .bind("legal_item")
                                .bind(scope.item_id.clone())
                                .bind("record")
                                .bind(scope.component_ref.clone())
                                .bind("legal_document")
                                .bind(expected_version)
                                .bind(STAFF_POLICY_VERSION)
                                .bind(STAFF_POLICY_CLASSIFICATION)
                                .bind(audience)
                                .bind(STAFF_RETENTION_POLICY_KEY)
                                .bind(STAFF_REQUIRED_COUNT)
                                .bind(STAFF_MAX_FILES)
                                .bind(scope.actor_id.clone())
                                .bind(now)
                                .bind(now)
                                .execute(&mut *connection)
                                .await
                                .map_err(|_| scan_unavailable())?;
                            sqlx::query(STAGE_DRAFT_LINK_SQL)
                                .bind(scope.link_id.clone())
                                .bind(scope.set_id.clone())
                                .bind(scope.actor_id.clone())
                                .bind(now)
                                .bind(expires_at)
                                .execute(&mut *connection)
                                .await
                                .map_err(|_| scan_unavailable())?;
                            sqlx::query(STAGE_UPLOADED_INTENT_SQL)
                                .bind(scope.upload_id.clone())
                                .bind("legal_item")
                                .bind(scope.item_id.clone())
                                .bind("legal_document")
                                .bind(scope.name.clone())
                                .bind(media_type.clone())
                                .bind(byte_len as i64)
                                .bind(byte_len as i64)
                                .bind(checksum.clone())
                                .bind(scope.object_key.clone())
                                .bind(scope.object_key.clone())
                                .bind(scope.actor_id.clone())
                                .bind(expires_at)
                                .bind(now)
                                .bind(now)
                                .bind(expected_version)
                                .bind(scope.set_id.clone())
                                .bind(scope.link_id.clone())
                                .bind(scope.company_id.clone())
                                .bind(media_type.clone())
                                .bind(scope.object_key.clone())
                                .execute(&mut *connection)
                                .await
                                .map_err(|_| scan_unavailable())?;
                            sqlx::query(STAGE_QUARANTINED_SOURCE_SQL)
                                .bind(scope.source_id.clone())
                                .bind(scope.upload_id.clone())
                                .bind("legal_item")
                                .bind(scope.item_id.clone())
                                .bind("legal_document")
                                .bind(scope.object_key.clone())
                                .bind(scope.name.clone())
                                .bind(media_type.clone())
                                .bind(byte_len as i64)
                                .bind(checksum.clone())
                                .bind(scope.actor_id.clone())
                                .bind(now)
                                .bind(scope.company_id.clone())
                                .bind(media_type.clone())
                                .execute(&mut *connection)
                                .await
                                .map_err(|_| scan_unavailable())?;
                            sqlx::query(STAGE_LINK_UPLOAD_SQL)
                                .bind(scope.upload_id.clone())
                                .bind(scope.source_id.clone())
                                .bind(scope.link_id.clone())
                                .execute(&mut *connection)
                                .await
                                .map_err(|_| scan_unavailable())?;
                            sqlx::query(STAGE_PENDING_SCAN_SQL)
                                .bind(scan_id)
                                .bind(scope.source_id.clone())
                                .bind(now)
                                .execute(&mut *connection)
                                .await
                                .map_err(|_| scan_unavailable())?;
                            sqlx::query(STAGE_STORED_ORIGINAL_SQL)
                                .bind(storage_id)
                                .bind(scope.company_id.clone())
                                .bind(scope.source_id.clone())
                                .bind(scope.object_key.clone())
                                .bind(byte_len as i64)
                                .bind(now)
                                .execute(&mut *connection)
                                .await
                                .map_err(|_| scan_unavailable())?;
                            let details = serde_json::json!({
                                "checksum": checksum,
                                "bytes": byte_len,
                                "detectedMediaType": media_type,
                                "componentRef": scope.component_ref,
                            })
                            .to_string();
                            sqlx::query(STAGE_QUARANTINE_EVENT_SQL)
                                .bind(event_id)
                                .bind(scope.company_id.clone())
                                .bind(scope.source_id.clone())
                                .bind(scope.link_id.clone())
                                .bind(scope.set_id.clone())
                                .bind(scope.actor_id.clone())
                                .bind("file.quarantined")
                                .bind(details)
                                .bind(now)
                                .execute(&mut *connection)
                                .await
                                .map_err(|_| scan_unavailable())?;
                            Ok(scope.link_id.clone())
                        })
                    },
                )
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => scan_unavailable(),
                })?;
            let state = scan
                .scan_now(&holding_id, &scope.source_id)
                .await
                .map_err(|_| scan_unavailable())?;
            require_staff_scan_available(state)?;
            Ok(scope.link_id)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_legal_portal::{PortalFuture, PortalStagePutOutcome};
    use erpx_platform_shared_server::public::{
        AssignmentId, CompanyId, HoldingId, TimestampMillis, UserId,
    };

    struct FixedClock(i64);
    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(self.0)
        }
    }

    struct FixedIdentifiers;
    impl PortalIdentifiers for FixedIdentifiers {
        fn next(&self) -> String {
            "fixed-id".to_owned()
        }
    }

    struct FakeStore;
    impl PortalStageByteStore for FakeStore {
        fn put_once<'a>(
            &'a self,
            _key: &'a str,
            _bytes: &'a [u8],
            _media_type: &'a str,
            _checksum: &'a str,
            _now: i64,
        ) -> PortalFuture<'a, PortalStagePutOutcome> {
            Box::pin(async move { Ok(PortalStagePutOutcome::Stored) })
        }
    }

    struct FakeScan;
    impl PortalScanNow for FakeScan {
        fn readiness<'a>(&'a self) -> PortalFuture<'a, PortalScanReadiness> {
            Box::pin(async move {
                Ok(PortalScanReadiness {
                    scanner_enabled: true,
                    scanner_ready: true,
                    preview_ready: true,
                })
            })
        }
        fn scan_now<'a>(&'a self, _c: &'a str, _s: &'a str) -> PortalFuture<'a, PortalScanState> {
            Box::pin(async move { Ok(PortalScanState::Available) })
        }
    }

    fn actor() -> LegalAuxiliaryActor {
        LegalAuxiliaryActor {
            user_id: UserId::new("user-1").unwrap(),
            assignment_id: AssignmentId::new("assignment-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: None,
            department_id: None,
            role: "legal_manager".into(),
            permissions: vec!["legal.edit".into()],
        }
    }

    fn ready() -> PortalScanReadiness {
        PortalScanReadiness {
            scanner_enabled: true,
            scanner_ready: true,
            preview_ready: true,
        }
    }

    #[test]
    fn staff_readiness_maps_every_refusal_to_the_retained_503() {
        assert!(require_staff_scan_ready(ready()).is_ok());
        for readiness in [
            PortalScanReadiness {
                scanner_enabled: false,
                ..ready()
            },
            PortalScanReadiness {
                scanner_ready: false,
                ..ready()
            },
            PortalScanReadiness {
                preview_ready: false,
                ..ready()
            },
        ] {
            let error = require_staff_scan_ready(readiness).unwrap_err();
            assert_eq!(error.code, "LEGAL_SCAN_UNAVAILABLE");
            assert_eq!(error.kind, FailureKind::Unavailable);
            assert_eq!(error.message, "The upload could not pass malware scanning.");
        }
    }

    #[test]
    fn staff_verdict_maps_malware_to_422_and_unavailable_to_503() {
        assert!(require_staff_scan_available(PortalScanState::Available).is_ok());
        let rejected = require_staff_scan_available(PortalScanState::MalwareRejected).unwrap_err();
        assert_eq!(rejected.code, "LEGAL_UPLOAD_REJECTED");
        assert_eq!(rejected.kind, FailureKind::InvalidInput);
        let unavailable = require_staff_scan_available(PortalScanState::Unavailable).unwrap_err();
        assert_eq!(unavailable.code, "LEGAL_SCAN_UNAVAILABLE");
        assert_eq!(unavailable.kind, FailureKind::Unavailable);
    }

    #[test]
    fn quota_refuses_only_above_the_allowance() {
        assert!(storage_quota_refused(90, 5, 6, Some(100)));
        assert!(!storage_quota_refused(90, 5, 5, Some(100)));
        assert!(!storage_quota_refused(90, 5, 6, None));
    }

    fn staged_row() -> StaffStagedRow {
        StaffStagedRow {
            checksum_sha256: "sum-1".into(),
            media_type: "application/pdf".into(),
            bytes: 8,
            expected_target_version: Some(4),
            scope_matches: 1,
        }
    }

    #[test]
    fn staged_replay_gates_idempotency_then_version() {
        assert_eq!(
            staff_staged_expected_version(&staged_row(), "sum-1", "application/pdf", 8, 4).unwrap(),
            4
        );
        let version =
            staff_staged_expected_version(&staged_row(), "sum-1", "application/pdf", 8, 3)
                .unwrap_err();
        assert_eq!(version.code, "LEGAL_VERSION_CONFLICT");
        let checksum =
            staff_staged_expected_version(&staged_row(), "sum-2", "application/pdf", 8, 4)
                .unwrap_err();
        assert_eq!(checksum.code, "IDEMPOTENCY_CONFLICT");
        let mut scoped = staged_row();
        scoped.scope_matches = 0;
        let scope =
            staff_staged_expected_version(&scoped, "sum-1", "application/pdf", 8, 4).unwrap_err();
        assert_eq!(scope.code, "IDEMPOTENCY_CONFLICT");
    }

    #[test]
    fn scope_ids_are_deterministic_and_staff_shaped() {
        let scope =
            StaffScopeIds::for_stage(&actor(), "document:key-1", "item-1", "Doc.pdf", "key-1");
        assert_eq!(scope.upload_id, "attachment-upload-legal-key-1");
        assert_eq!(scope.link_id, "attachment-link-legal-key-1");
        assert_eq!(scope.set_id, "attachment-set-legal-key-1");
        assert_eq!(scope.source_id, "attachment-attachment-upload-legal-key-1");
        assert_eq!(
            scope.object_key,
            "legal/company-1/item-1/quarantine/attachment-upload-legal-key-1/original"
        );
        assert_eq!(scope.component_ref, "document:key-1");
    }

    #[test]
    fn staged_sql_scopes_staff_purpose_and_record_component() {
        assert!(STAFF_STAGED_SOURCE_SQL.contains("a.purpose='legal_document'"));
        assert!(STAFF_STAGED_SOURCE_SQL.contains("s.component_kind='record'"));
        assert!(STAFF_STAGED_SOURCE_SQL.contains("s.component_ref=$8"));
        assert!(STAFF_STAGED_SOURCE_SQL.contains("a.company_id=$10"));
        assert!(!STAFF_STAGED_SOURCE_SQL.contains("legal_portal_submission"));
    }

    #[test]
    fn empty_store_table_is_invalid() {
        let result = PgLegalUploadStagingPorts::for_holdings(
            Vec::new(),
            Arc::new(FakeScan),
            Arc::new(FixedClock(7)),
            Arc::new(FixedIdentifiers),
        );
        assert!(matches!(result, Err(e) if e.code == "LEGAL_UPLOAD_STAGING_INVALID"));
        let ok = PgLegalUploadStagingPorts::for_holdings(
            vec![(
                "holding-1".into(),
                Arc::new(FakeStore) as Arc<dyn PortalStageByteStore>,
            )],
            Arc::new(FakeScan),
            Arc::new(FixedClock(7)),
            Arc::new(FixedIdentifiers),
        );
        assert!(ok.is_ok());
    }
}
