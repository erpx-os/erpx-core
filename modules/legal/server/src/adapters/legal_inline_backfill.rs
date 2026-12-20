//! Inline-only legal document attachment backfill. Seeded and legacy
//! documents can carry their bytes only in `legal_documents.body`
//! (`object_key` and `attachment_link_id` both NULL); the specialized
//! backfill read requires `object_key IS NOT NULL`, so those rows never
//! reach the Files migration. This owner operation stages the inline
//! body as a scanned-clean bound `legal_document` attachment and links
//! it onto the existing document under the same guarded update the
//! collaboration backfill statement uses (`attachment_link_id IS NULL`
//! and `attachment_source_id IS NULL`). Scanner readiness and verdicts
//! fail closed exactly like staff upload staging: not-ready is 503
//! `LEGAL_SCAN_UNAVAILABLE`, malware is 422 `LEGAL_UPLOAD_REJECTED`
//! with a compensating unlink, and an unavailable scan leaves a
//! quarantined linked source a retry resumes.

use std::sync::Arc;

use erpx_files_server::public::attachment_features::ATTACHMENT_RESERVATION_MS;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use sha2::{Digest, Sha256};
use sqlx::Row;

use crate::adapters::native_r3_legal_portal::{
    PortalIdentifiers, PortalScanNow, PortalScanState, PortalStageByteStore, PortalStagePutOutcome,
    STAGE_LINK_UPLOAD_SQL, STAGE_PENDING_SCAN_SQL, STAGE_QUARANTINE_EVENT_SQL,
    STAGE_QUARANTINED_SOURCE_SQL, STAGE_STORED_ORIGINAL_SQL, STAGE_UPLOADED_INTENT_SQL,
};

pub const INLINE_DOCUMENT_SQL: &str = "SELECT d.id,d.item_id,i.company_id,i.branch_id,i.department_id,i.version::bigint item_version,d.name,d.media_type,d.checksum,d.bytes::bigint bytes,d.body,d.object_key,d.attachment_link_id,d.attachment_source_id,d.created_by FROM legal_documents d JOIN legal_items i ON i.id=d.item_id WHERE d.id=$1 AND i.company_id=$2";
pub const INLINE_BOUND_SET_SQL: &str = "INSERT INTO attachment_sets(id,company_id,branch_id,department_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,retention_policy_key,required_count,max_files,state,created_by,created_at,updated_at,bound_at,bound_command_id) VALUES($1,$2,$3,$4,'legal_item',$5,'record',$6,'legal_document',$7,1,'restricted',$8,'legal-managed',0,10,'bound',$9,$10,$11,$12,$13)";
pub const INLINE_BOUND_LINK_SQL: &str = "INSERT INTO attachment_links(id,set_id,state,created_by,created_at,expires_at,bound_at,binding_type,binding_id) VALUES($1,$2,'bound',$3,$4,$5,$6,'legal_document',$7)";
pub const INLINE_LINK_DOCUMENT_SQL: &str = "UPDATE legal_documents SET attachment_link_id=$1,attachment_source_id=$2,object_key=$3 WHERE id=$4 AND attachment_link_id IS NULL AND attachment_source_id IS NULL AND object_key IS NULL";
pub const INLINE_UNLINK_DOCUMENT_SQL: &str = "UPDATE legal_documents SET attachment_link_id=NULL,attachment_source_id=NULL,object_key=NULL WHERE id=$1 AND attachment_link_id=$2";

fn scan_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_SCAN_UNAVAILABLE",
        "The upload could not pass malware scanning.",
    )
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InlineBackfillEligibility {
    Ready,
    AlreadyLinked,
    NotInline,
    EmptyBody,
    ChecksumMismatch,
}

/// Pure eligibility over one document row's facts, in refusal order:
/// already linked, stored-object rows (the existing backfill's domain),
/// empty inline bodies, then checksum/size integrity of the inline bytes.
pub fn inline_backfill_eligibility(
    attachment_link_id: Option<&str>,
    object_key: Option<&str>,
    body: &[u8],
    checksum: &str,
    bytes: i64,
) -> InlineBackfillEligibility {
    if attachment_link_id.is_some() {
        return InlineBackfillEligibility::AlreadyLinked;
    }
    if object_key.is_some() {
        return InlineBackfillEligibility::NotInline;
    }
    if body.is_empty() {
        return InlineBackfillEligibility::EmptyBody;
    }
    if sha256_hex(body) != checksum || body.len() as i64 != bytes {
        return InlineBackfillEligibility::ChecksumMismatch;
    }
    InlineBackfillEligibility::Ready
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InlineBackfillIds {
    pub upload_id: String,
    pub link_id: String,
    pub set_id: String,
    pub source_id: String,
    pub object_key: String,
    pub command_id: String,
}

/// Deterministic backfill identities derived from the document id, so a
/// retry after a partial attempt resumes the same rows.
pub fn inline_backfill_ids(
    document_id: &str,
    company_id: &str,
    item_id: &str,
) -> InlineBackfillIds {
    let upload_id = format!("attachment-upload-legal-backfill-{document_id}");
    let source_id = format!("attachment-{upload_id}");
    InlineBackfillIds {
        object_key: format!("legal/{company_id}/{item_id}/backfill/{source_id}/original"),
        upload_id: upload_id.clone(),
        link_id: format!("attachment-link-legal-backfill-{document_id}"),
        set_id: format!("attachment-set-legal-backfill-{document_id}"),
        source_id,
        command_id: format!("legal-backfill-{document_id}"),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InlineBackfillOutcome {
    pub link_id: String,
    pub source_id: String,
    pub object_key: String,
    pub already_linked: bool,
}

struct InlineDocumentRow {
    item_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    item_version: i64,
    name: String,
    media_type: String,
    checksum: String,
    bytes: i64,
    body: String,
    object_key: Option<String>,
    attachment_link_id: Option<String>,
    attachment_source_id: Option<String>,
    created_by: String,
}

fn inline_row(row: &sqlx::postgres::PgRow) -> Result<InlineDocumentRow, BusinessError> {
    Ok(InlineDocumentRow {
        item_id: row.try_get("item_id").map_err(|_| scan_unavailable())?,
        branch_id: row.try_get("branch_id").map_err(|_| scan_unavailable())?,
        department_id: row
            .try_get("department_id")
            .map_err(|_| scan_unavailable())?,
        item_version: row
            .try_get("item_version")
            .map_err(|_| scan_unavailable())?,
        name: row.try_get("name").map_err(|_| scan_unavailable())?,
        media_type: row.try_get("media_type").map_err(|_| scan_unavailable())?,
        checksum: row.try_get("checksum").map_err(|_| scan_unavailable())?,
        bytes: row.try_get("bytes").map_err(|_| scan_unavailable())?,
        body: row.try_get("body").map_err(|_| scan_unavailable())?,
        object_key: row.try_get("object_key").map_err(|_| scan_unavailable())?,
        attachment_link_id: row
            .try_get("attachment_link_id")
            .map_err(|_| scan_unavailable())?,
        attachment_source_id: row
            .try_get("attachment_source_id")
            .map_err(|_| scan_unavailable())?,
        created_by: row.try_get("created_by").map_err(|_| scan_unavailable())?,
    })
}

/// Per-Holding inline backfill owner: one quarantine byte store, the scan
/// attestation port, clock and identifier minting for one Holding.
pub struct PgInlineDocumentBackfill {
    holding_id: String,
    store: Arc<dyn PortalStageByteStore>,
    scan: Arc<dyn PortalScanNow>,
    clock: Arc<dyn Clock + Send + Sync>,
    identifiers: Arc<dyn PortalIdentifiers>,
}

impl PgInlineDocumentBackfill {
    pub fn new(
        holding_id: String,
        store: Arc<dyn PortalStageByteStore>,
        scan: Arc<dyn PortalScanNow>,
        clock: Arc<dyn Clock + Send + Sync>,
        identifiers: Arc<dyn PortalIdentifiers>,
    ) -> Self {
        Self {
            holding_id,
            store,
            scan,
            clock,
            identifiers,
        }
    }

    async fn unlink(&self, pool: &DatabasePool, document_id: &str, link_id: &str) {
        let _ = sqlx::query(INLINE_UNLINK_DOCUMENT_SQL)
            .bind(document_id)
            .bind(link_id)
            .execute(pool.raw())
            .await;
    }

    async fn settle(
        &self,
        pool: &DatabasePool,
        document_id: &str,
        ids: &InlineBackfillIds,
    ) -> Result<(), BusinessError> {
        match self.scan.scan_now(&self.holding_id, &ids.source_id).await {
            Ok(PortalScanState::Available) => Ok(()),
            Ok(PortalScanState::MalwareRejected) => {
                self.unlink(pool, document_id, &ids.link_id).await;
                Err(BusinessError::invalid(
                    "LEGAL_UPLOAD_REJECTED",
                    "The upload was rejected by malware scanning.",
                ))
            }
            Ok(PortalScanState::Unavailable) | Err(_) => Err(scan_unavailable()),
        }
    }

    /// Attach the inline body of one document as a bound, scanned-clean
    /// `legal_document` attachment. Idempotent: an already-linked row
    /// returns its outcome (resuming the scan when the link is this
    /// backfill's own deterministic link).
    pub async fn backfill(
        &self,
        pool: &DatabasePool,
        document_id: &str,
        company_id: &str,
    ) -> Result<InlineBackfillOutcome, BusinessError> {
        let row = sqlx::query(INLINE_DOCUMENT_SQL)
            .bind(document_id)
            .bind(company_id)
            .fetch_optional(pool.raw())
            .await
            .map_err(|_| scan_unavailable())?
            .map(|r| inline_row(&r))
            .transpose()?
            .ok_or_else(|| {
                BusinessError::new(
                    FailureKind::NotFound,
                    "LEGAL_NOT_FOUND",
                    "Legal document unavailable.",
                )
            })?;
        let ids = inline_backfill_ids(document_id, company_id, &row.item_id);
        match inline_backfill_eligibility(
            row.attachment_link_id.as_deref(),
            row.object_key.as_deref(),
            row.body.as_bytes(),
            &row.checksum,
            row.bytes,
        ) {
            InlineBackfillEligibility::AlreadyLinked => {
                let outcome = InlineBackfillOutcome {
                    link_id: row.attachment_link_id.clone().unwrap_or_default(),
                    source_id: row.attachment_source_id.clone().unwrap_or_default(),
                    object_key: row.object_key.clone().unwrap_or_default(),
                    already_linked: true,
                };
                if outcome.link_id == ids.link_id {
                    self.settle(pool, document_id, &ids).await?;
                }
                return Ok(outcome);
            }
            InlineBackfillEligibility::NotInline => {
                return Err(BusinessError::invalid(
                    "LEGAL_INLINE_BACKFILL_INELIGIBLE",
                    "Only inline-only legal documents can be backfilled.",
                ));
            }
            InlineBackfillEligibility::EmptyBody => {
                return Err(BusinessError::invalid(
                    "LEGAL_INLINE_BACKFILL_INELIGIBLE",
                    "The inline document body is empty.",
                ));
            }
            InlineBackfillEligibility::ChecksumMismatch => {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "LEGAL_INTEGRITY",
                    "The inline document bytes do not match the stored checksum.",
                ));
            }
            InlineBackfillEligibility::Ready => {}
        }
        let readiness = self
            .scan
            .readiness()
            .await
            .map_err(|_| scan_unavailable())?;
        if !readiness.scanner_enabled || !readiness.scanner_ready || !readiness.preview_ready {
            return Err(scan_unavailable());
        }
        let body = row.body.as_bytes();
        match self
            .store
            .put_once(
                &ids.object_key,
                body,
                &row.media_type,
                &row.checksum,
                self.clock.now().get(),
            )
            .await
            .map_err(|_| scan_unavailable())?
        {
            PortalStagePutOutcome::Stored | PortalStagePutOutcome::AlreadyStored => {}
        }
        let now = self.clock.now().get();
        let expires_at = now
            .checked_add(ATTACHMENT_RESERVATION_MS)
            .ok_or_else(scan_unavailable)?;
        let tx_ids = ids.clone();
        let tx_row = InlineDocumentRow {
            item_id: row.item_id.clone(),
            branch_id: row.branch_id.clone(),
            department_id: row.department_id.clone(),
            item_version: row.item_version,
            name: row.name.clone(),
            media_type: row.media_type.clone(),
            checksum: row.checksum.clone(),
            bytes: row.bytes,
            body: String::new(),
            object_key: None,
            attachment_link_id: None,
            attachment_source_id: None,
            created_by: row.created_by.clone(),
        };
        let identifiers = self.identifiers.clone();
        let document_id_owned = document_id.to_owned();
        let company_owned = company_id.to_owned();
        let staged = PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let ids = tx_ids.clone();
                let row = InlineDocumentRow {
                    item_id: tx_row.item_id.clone(),
                    branch_id: tx_row.branch_id.clone(),
                    department_id: tx_row.department_id.clone(),
                    item_version: tx_row.item_version,
                    name: tx_row.name.clone(),
                    media_type: tx_row.media_type.clone(),
                    checksum: tx_row.checksum.clone(),
                    bytes: tx_row.bytes,
                    body: String::new(),
                    object_key: None,
                    attachment_link_id: None,
                    attachment_source_id: None,
                    created_by: tx_row.created_by.clone(),
                };
                let identifiers = identifiers.clone();
                let document_id = document_id_owned.clone();
                let company_id = company_owned.clone();
                Box::pin(async move {
                    let connection = &mut *connection;
                    let audience = serde_json::json!({
                        "classification": "restricted",
                        "policyVersion": 1,
                    })
                    .to_string();
                    sqlx::query(INLINE_BOUND_SET_SQL)
                        .bind(&ids.set_id)
                        .bind(&company_id)
                        .bind(&row.branch_id)
                        .bind(&row.department_id)
                        .bind(&row.item_id)
                        .bind(&document_id)
                        .bind(row.item_version)
                        .bind(audience)
                        .bind(&row.created_by)
                        .bind(now)
                        .bind(now)
                        .bind(now)
                        .bind(&ids.command_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| scan_unavailable())?;
                    sqlx::query(INLINE_BOUND_LINK_SQL)
                        .bind(&ids.link_id)
                        .bind(&ids.set_id)
                        .bind(&row.created_by)
                        .bind(now)
                        .bind(expires_at)
                        .bind(now)
                        .bind(&document_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| scan_unavailable())?;
                    sqlx::query(STAGE_UPLOADED_INTENT_SQL)
                        .bind(&ids.upload_id)
                        .bind("legal_item")
                        .bind(&row.item_id)
                        .bind("legal_document")
                        .bind(&row.name)
                        .bind(&row.media_type)
                        .bind(row.bytes)
                        .bind(row.bytes)
                        .bind(&row.checksum)
                        .bind(&ids.object_key)
                        .bind(&ids.object_key)
                        .bind(&row.created_by)
                        .bind(expires_at)
                        .bind(now)
                        .bind(now)
                        .bind(row.item_version)
                        .bind(&ids.set_id)
                        .bind(&ids.link_id)
                        .bind(&company_id)
                        .bind(&row.media_type)
                        .bind(&ids.object_key)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| scan_unavailable())?;
                    sqlx::query(STAGE_QUARANTINED_SOURCE_SQL)
                        .bind(&ids.source_id)
                        .bind(&ids.upload_id)
                        .bind("legal_item")
                        .bind(&row.item_id)
                        .bind("legal_document")
                        .bind(&ids.object_key)
                        .bind(&row.name)
                        .bind(&row.media_type)
                        .bind(row.bytes)
                        .bind(&row.checksum)
                        .bind(&row.created_by)
                        .bind(now)
                        .bind(&company_id)
                        .bind(&row.media_type)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| scan_unavailable())?;
                    sqlx::query(STAGE_LINK_UPLOAD_SQL)
                        .bind(&ids.upload_id)
                        .bind(&ids.source_id)
                        .bind(&ids.link_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| scan_unavailable())?;
                    let scan_id = format!("attachment-scan-{}", identifiers.next());
                    sqlx::query(STAGE_PENDING_SCAN_SQL)
                        .bind(scan_id)
                        .bind(&ids.source_id)
                        .bind(now)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| scan_unavailable())?;
                    let storage_id = format!("attachment-storage-{}", identifiers.next());
                    sqlx::query(STAGE_STORED_ORIGINAL_SQL)
                        .bind(storage_id)
                        .bind(&company_id)
                        .bind(&ids.source_id)
                        .bind(&ids.object_key)
                        .bind(row.bytes)
                        .bind(now)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| scan_unavailable())?;
                    let event_id = format!("attachment-event-{}", identifiers.next());
                    let details = serde_json::json!({
                        "bindingType": "legal_document",
                        "bindingId": document_id,
                        "links": [{
                            "linkId": ids.link_id,
                            "sourceId": ids.source_id,
                            "purposeKey": "legal_document",
                            "checksumSha256": row.checksum,
                            "mediaType": row.media_type,
                            "bytes": row.bytes,
                        }],
                    })
                    .to_string();
                    sqlx::query(STAGE_QUARANTINE_EVENT_SQL)
                        .bind(event_id)
                        .bind(&company_id)
                        .bind(&ids.source_id)
                        .bind(&ids.link_id)
                        .bind(&ids.set_id)
                        .bind(&row.created_by)
                        .bind("set.bound")
                        .bind(details)
                        .bind(now)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| scan_unavailable())?;
                    let linked = sqlx::query(INLINE_LINK_DOCUMENT_SQL)
                        .bind(&ids.link_id)
                        .bind(&ids.source_id)
                        .bind(&ids.object_key)
                        .bind(&document_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| scan_unavailable())?
                        .rows_affected();
                    if linked != 1 {
                        return Err(PgTransactionError::Business(BusinessError::new(
                            FailureKind::Conflict,
                            "LEGAL_INLINE_BACKFILL_CONFLICT",
                            "The document changed during backfill. Reload and retry.",
                        )));
                    }
                    Ok(())
                })
            })
            .await;
        let staged_business = match &staged {
            Err(PgTransactionError::Business(error)) => Some(error.clone()),
            _ => None,
        };
        if staged.is_err() {
            let current = sqlx::query(INLINE_DOCUMENT_SQL)
                .bind(document_id)
                .bind(company_id)
                .fetch_optional(pool.raw())
                .await
                .ok()
                .flatten()
                .and_then(|r| inline_row(&r).ok());
            if let Some(current) = current {
                if current.attachment_link_id.as_deref() == Some(ids.link_id.as_str()) {
                    self.settle(pool, document_id, &ids).await?;
                    return Ok(InlineBackfillOutcome {
                        link_id: ids.link_id.clone(),
                        source_id: ids.source_id.clone(),
                        object_key: ids.object_key.clone(),
                        already_linked: true,
                    });
                }
            }
            return Err(staged_business.unwrap_or_else(scan_unavailable));
        }
        self.settle(pool, document_id, &ids).await?;
        Ok(InlineBackfillOutcome {
            link_id: ids.link_id,
            source_id: ids.source_id,
            object_key: ids.object_key,
            already_linked: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body_checksum(body: &[u8]) -> String {
        sha256_hex(body)
    }

    #[test]
    fn eligibility_refuses_in_linked_stored_empty_checksum_order() {
        let body = b"fictional draft";
        let checksum = body_checksum(body);
        let bytes = body.len() as i64;
        assert_eq!(
            inline_backfill_eligibility(Some("link-1"), Some("key-1"), body, &checksum, bytes),
            InlineBackfillEligibility::AlreadyLinked
        );
        assert_eq!(
            inline_backfill_eligibility(None, Some("key-1"), body, &checksum, bytes),
            InlineBackfillEligibility::NotInline
        );
        assert_eq!(
            inline_backfill_eligibility(None, None, b"", &body_checksum(b""), 0),
            InlineBackfillEligibility::EmptyBody
        );
        assert_eq!(
            inline_backfill_eligibility(None, None, body, "deadbeef", bytes),
            InlineBackfillEligibility::ChecksumMismatch
        );
        assert_eq!(
            inline_backfill_eligibility(None, None, body, &checksum, bytes + 1),
            InlineBackfillEligibility::ChecksumMismatch
        );
        assert_eq!(
            inline_backfill_eligibility(None, None, body, &checksum, bytes),
            InlineBackfillEligibility::Ready
        );
    }

    #[test]
    fn backfill_ids_are_deterministic_and_document_scoped() {
        let ids = inline_backfill_ids("doc-1", "company-1", "item-1");
        assert_eq!(ids.upload_id, "attachment-upload-legal-backfill-doc-1");
        assert_eq!(
            ids.source_id,
            "attachment-attachment-upload-legal-backfill-doc-1"
        );
        assert_eq!(ids.link_id, "attachment-link-legal-backfill-doc-1");
        assert_eq!(ids.set_id, "attachment-set-legal-backfill-doc-1");
        assert_eq!(ids.command_id, "legal-backfill-doc-1");
        assert_eq!(
            ids.object_key,
            "legal/company-1/item-1/backfill/attachment-attachment-upload-legal-backfill-doc-1/original"
        );
        assert_eq!(ids, inline_backfill_ids("doc-1", "company-1", "item-1"));
    }

    #[test]
    fn backfill_sql_keeps_guarded_link_and_fk_safe_bound_link() {
        assert!(INLINE_LINK_DOCUMENT_SQL.contains("attachment_link_id IS NULL"));
        assert!(INLINE_LINK_DOCUMENT_SQL.contains("attachment_source_id IS NULL"));
        assert!(INLINE_LINK_DOCUMENT_SQL.contains("object_key IS NULL"));
        assert!(INLINE_UNLINK_DOCUMENT_SQL.contains("attachment_link_id=$2"));
        assert!(INLINE_BOUND_LINK_SQL.contains("'bound'"));
        assert!(INLINE_BOUND_LINK_SQL.contains("'legal_document',$7"));
        assert!(!INLINE_BOUND_LINK_SQL.contains("attachment_id"));
        assert!(INLINE_BOUND_SET_SQL.contains("'bound'"));
        assert!(INLINE_DOCUMENT_SQL.contains("JOIN legal_items"));
        assert!(INLINE_DOCUMENT_SQL.contains("i.company_id=$2"));
    }
}
