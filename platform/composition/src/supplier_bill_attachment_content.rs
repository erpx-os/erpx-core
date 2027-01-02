//! Signed Supplier Bill file delivery on the selected Holding transaction.
use crate::{
    field_attachment_link_routing::{WithdrawLinkRoute, inspect_withdraw_link_routing},
    files_object_store::HoldingOriginalStore,
    supplier_bill_attachment_history::{
        SupplierBillAttachmentHistory, require_supplier_bill_attachment_history,
    },
    supplier_bill_attachment_leases::lock_supplier_bill_attachment_company_grants,
    supplier_bill_attachment_sources::{
        SupplierBillAttachmentSources, read_supplier_bill_attachment_sources,
    },
};
use erpx_commercial_server::public::purchases::{CommercialCatalogue, PackageEnforcementMode};
use erpx_files_server::public::{
    attachment_content::{
        ContentVariant, MAX_CONTENT_BYTES, PrivateAttachmentReadSource,
        read_private_attachment_denial_audits, read_private_attachment_source,
    },
    attachment_http::AttachmentContentHttpReply,
    canonical_original::OriginalByteStore,
};
use erpx_identity_access_server::public::{
    effective_authority::AuthorizedWorkContext,
    selected_command_authority::require_selected_actor_current,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind, RecordId};
use sqlx::{PgConnection, Row};
use std::{collections::HashSet, sync::Arc};

type Error = PgTransactionError<BusinessError>;

pub(crate) fn decode_attachment_id(raw: &str) -> Result<RecordId, BusinessError> {
    let invalid =
        || BusinessError::invalid("ATTACHMENT_REQUEST_INVALID", "Review the file request.");
    let mut decoded = Vec::with_capacity(raw.len());
    let mut bytes = raw.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let encoded = [
                bytes.next().ok_or_else(invalid)?,
                bytes.next().ok_or_else(invalid)?,
            ];
            let mut byte = [0];
            hex::decode_to_slice(encoded, &mut byte).map_err(|_| invalid())?;
            decoded.push(byte[0]);
        } else {
            decoded.push(byte);
        }
    }
    RecordId::new(String::from_utf8(decoded).map_err(|_| invalid())?).map_err(|_| invalid())
}

#[cfg(test)]
#[test]
fn expected_attachment_id_is_decoded_exactly_once() {
    let expected = decode_attachment_id("%E0%B9%84%E0%B8%9F%E0%B8%A5%E0%B9%8C+%252F").unwrap();
    assert_eq!(expected.as_str(), "ไฟล์+%2F");
    for invalid in ["%", "%1", "%3x", "%00", "%FF"] {
        assert_eq!(
            decode_attachment_id(invalid).unwrap_err().code,
            "ATTACHMENT_REQUEST_INVALID"
        );
    }
}

#[derive(Clone)]
pub(crate) struct SupplierBillAttachmentContentConfiguration {
    pub(crate) store: Option<Arc<HoldingOriginalStore>>,
    pub(crate) catalogue: Arc<CommercialCatalogue>,
    pub(crate) mode: PackageEnforcementMode,
    pub(crate) scheduled_release: bool,
    pub(crate) read_only: bool,
}

struct FileVariant {
    key: Option<String>,
    bytes: Option<i64>,
    checksum: Option<String>,
    media_type: Option<String>,
}

pub(crate) struct LinkSource {
    link_state: String,
    creator: String,
    pub(crate) attachment_id: Option<String>,
    source_state: Option<String>,
    revoked_at: Option<i64>,
    destroyed_at: Option<i64>,
    filename: Option<String>,
    original: FileVariant,
    preview: FileVariant,
}

pub(crate) async fn read_link(
    connection: &mut PgConnection,
    company: &CompanyId,
    link_id: &str,
    target_type: &str,
) -> Result<Option<LinkSource>, Error> {
    let row = sqlx::query(
        "SELECT l.state AS link_state,l.created_by, \
         a.id AS attachment_id,a.source_state,a.revoked_at,a.destroyed_at,a.original_name, \
         a.object_key,a.bytes,a.checksum_sha256,a.media_type, \
         a.preview_object_key,a.preview_bytes,a.preview_checksum_sha256,a.preview_media_type \
         FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id \
         LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id \
         WHERE l.id=$1 AND s.company_id=$2 AND s.target_type=$3",
    )
    .bind(link_id)
    .bind(company.as_str())
    .bind(target_type)
    .fetch_optional(connection)
    .await?;
    row.map(|row| {
        Ok(LinkSource {
            link_state: row.try_get("link_state")?,
            creator: row.try_get("created_by")?,
            attachment_id: row.try_get("attachment_id")?,
            source_state: row.try_get("source_state")?,
            revoked_at: row.try_get("revoked_at")?,
            destroyed_at: row.try_get("destroyed_at")?,
            filename: row.try_get("original_name")?,
            original: FileVariant {
                key: row.try_get("object_key")?,
                bytes: row.try_get("bytes")?,
                checksum: row.try_get("checksum_sha256")?,
                media_type: row.try_get("media_type")?,
            },
            preview: FileVariant {
                key: row.try_get("preview_object_key")?,
                bytes: row.try_get("preview_bytes")?,
                checksum: row.try_get("preview_checksum_sha256")?,
                media_type: row.try_get("preview_media_type")?,
            },
        })
    })
    .transpose()
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "SUPPLIER_BILL_FILE_READ_CHANGED",
        "The actual payable invoice identity, original supplier or receipt, private evidence or selected authority changed during its read.",
    )
}

pub(crate) fn link_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_LINK_NOT_FOUND",
        "File link not found.",
    )
}

fn file_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILE_UNAVAILABLE",
        "The private file is temporarily unavailable.",
    )
}

pub(crate) fn visible_link(
    source: &LinkSource,
    current: &AuthorizedWorkContext,
    read_only: bool,
) -> Result<(), BusinessError> {
    if (read_only
        && (source.link_state != "bound" || source.source_state.as_deref() != Some("available")))
        || (source.link_state == "draft" && source.creator != current.user_id().as_str())
        || matches!(source.link_state.as_str(), "withdrawn" | "expired")
    {
        return Err(link_missing());
    }
    Ok(())
}

async fn authorize(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    company: &CompanyId,
    source: &PrivateAttachmentReadSource,
    owner: Option<&SupplierBillAttachmentSources>,
    config: &SupplierBillAttachmentContentConfiguration,
    now: erpx_platform_shared_server::public::TimestampMillis,
) -> Result<SupplierBillAttachmentHistory, Error> {
    if !matches!(
        (source.purpose_key.as_str(), source.component_kind.as_str()),
        ("invoice_document" | "tax_document", "record") | ("bill_match_support", "action")
    ) {
        return Err(BusinessError::invalid(
            "ATTACHMENT_POLICY_UNKNOWN",
            "This file purpose is not registered for the selected record and context.",
        )
        .into());
    }
    current.require_permission("finance.read").map_err(|_| {
        BusinessError::new(
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Your current assignment cannot access files for this record.",
        )
    })?;
    if owner.is_none() {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The file owner was not found in this Company.",
        )
        .into());
    }
    require_supplier_bill_attachment_history(
        connection,
        current.holding_id(),
        company,
        &source.target_id,
        &config.catalogue,
        config.mode,
        now,
    )
    .await
}

pub(crate) async fn read_bytes(
    store: Option<&HoldingOriginalStore>,
    source: &LinkSource,
    variant: ContentVariant,
) -> Result<AttachmentContentHttpReply, BusinessError> {
    if source.source_state.as_deref() != Some("available")
        || source.revoked_at.is_some()
        || source.destroyed_at.is_some()
    {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "ATTACHMENT_NOT_AVAILABLE",
            "The file is still quarantined or was rejected.",
        ));
    }
    let inline = variant == ContentVariant::Preview;
    let selected = if inline {
        &source.preview
    } else {
        &source.original
    };
    let key = selected.key.as_deref().ok_or_else(|| {
        BusinessError::new(
            FailureKind::NotFound,
            "ATTACHMENT_PREVIEW_NOT_FOUND",
            "A safe preview is not available.",
        )
    })?;
    let store = store.ok_or_else(file_unavailable)?;
    let size = selected
        .bytes
        .filter(|size| (1..=MAX_CONTENT_BYTES).contains(size))
        .ok_or_else(file_unavailable)? as usize;
    let checksum = selected.checksum.as_deref().ok_or_else(file_unavailable)?;
    let body = store
        .read_verified(key, size, checksum, MAX_CONTENT_BYTES as usize)
        .await
        .map_err(|_| file_unavailable())?;
    Ok(AttachmentContentHttpReply {
        media_type: selected.media_type.clone().ok_or_else(file_unavailable)?,
        filename: source.filename.clone().ok_or_else(file_unavailable)?,
        inline,
        body,
        checksum_sha256: checksum.to_owned(),
    })
}

/// Sanitized customer-preview eligibility for one passed-in link source:
/// the exact `RD_FILES_SUPPORT_PREVIEW` row gates (bound link, available,
/// unrevoked/undestroyed attachment, preview object present). Callers map
/// ineligibility to their own not-found code; this helper never errors.
pub(crate) fn customer_preview_eligible(source: &LinkSource) -> bool {
    source.link_state == "bound"
        && source.source_state.as_deref() == Some("available")
        && source.revoked_at.is_none()
        && source.destroyed_at.is_none()
        && source.preview.key.is_some()
}

pub(crate) fn customer_evidence_original_eligible(source: &LinkSource, user_id: &str) -> bool {
    !matches!(source.link_state.as_str(), "withdrawn" | "expired")
        && (source.link_state != "draft" || source.creator == user_id)
        && source.source_state.as_deref() == Some("available")
        && source.revoked_at.is_none()
        && source.destroyed_at.is_none()
        && source.original.key.is_some()
}

/// Verified preview-variant bytes for an already-eligible link source. The
/// wire filename is internal only (the customer preview frame emits a bare
/// `inline` disposition), so a missing stored original name falls back to
/// the attachment id instead of failing the read.
pub(crate) async fn read_customer_preview_bytes(
    store: Option<&HoldingOriginalStore>,
    source: &LinkSource,
) -> Result<AttachmentContentHttpReply, BusinessError> {
    let selected = &source.preview;
    let key = selected.key.as_deref().ok_or_else(file_unavailable)?;
    let store = store.ok_or_else(file_unavailable)?;
    let size = selected
        .bytes
        .filter(|size| (1..=MAX_CONTENT_BYTES).contains(size))
        .ok_or_else(file_unavailable)? as usize;
    let checksum = selected.checksum.as_deref().ok_or_else(file_unavailable)?;
    let body = store
        .read_verified(key, size, checksum, MAX_CONTENT_BYTES as usize)
        .await
        .map_err(|_| file_unavailable())?;
    Ok(AttachmentContentHttpReply {
        media_type: selected.media_type.clone().ok_or_else(file_unavailable)?,
        filename: source
            .filename
            .clone()
            .or_else(|| source.attachment_id.clone())
            .unwrap_or_else(|| "preview".to_owned()),
        inline: true,
        body,
        checksum_sha256: checksum.to_owned(),
    })
}

pub(crate) struct SupplierBillLinkRead<'a, C> {
    pub(crate) connection: &'a mut PgConnection,
    pub(crate) current: &'a AuthorizedWorkContext,
    pub(crate) company: &'a CompanyId,
    pub(crate) config: &'a SupplierBillAttachmentContentConfiguration,
    pub(crate) clock: &'a C,
    pub(crate) link_id: &'a str,
    pub(crate) variant: ContentVariant,
    pub(crate) expected_attachment: Option<&'a RecordId>,
}

/// Return selected business denials as values so their audited transaction
/// commits. Persistence failures and any changed source still roll it back.
pub(crate) async fn read_supplier_bill_link_content<C: Clock>(
    read: SupplierBillLinkRead<'_, C>,
) -> Result<Result<Option<AttachmentContentHttpReply>, BusinessError>, Error> {
    let SupplierBillLinkRead {
        connection,
        current,
        company,
        config,
        clock,
        link_id,
        variant,
        expected_attachment,
    } = read;
    let id = RecordId::new(link_id)?;
    lock_supplier_bill_attachment_company_grants(connection, company).await?;
    let Some(witness) = read_private_attachment_source(connection, company, &id)
        .await?
        .filter(|source| source.target_type == "supplier_bill")
    else {
        return Ok(Ok(None));
    };
    let routing = inspect_withdraw_link_routing(connection, company, link_id).await?;
    if routing.route() != WithdrawLinkRoute::Generic {
        return Err(changed().into());
    }
    let Some(source) = read_link(connection, company, link_id, "supplier_bill").await? else {
        return Err(changed().into());
    };
    if let Some(expected) = expected_attachment
        && source.attachment_id.as_deref() != Some(expected.as_str())
    {
        return Err(changed().into());
    }
    if source.attachment_id.is_none() {
        return Ok(Err(link_missing()));
    }
    let invoice = RecordId::new(witness.target_id.clone())?;
    let owner = read_supplier_bill_attachment_sources(connection, company, &invoice).await?;
    let result = async {
        visible_link(&source, current, config.read_only)?;
        let purchase = authorize(
            connection,
            current,
            company,
            &witness,
            owner.as_ref(),
            config,
            clock.now(),
        )
        .await?;
        let bytes = read_bytes(config.store.as_deref(), &source, variant).await?;
        Ok::<_, Error>((bytes, purchase))
    }
    .await;

    let (outcome, reason) = match &result {
        Ok(_) => ("allowed", None),
        Err(PgTransactionError::Business(error))
            if matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound)
                || matches!(error.code, "ATTACHMENT_NOT_AVAILABLE" | "FILE_UNAVAILABLE") =>
        {
            ("denied", Some(error.code))
        }
        _ => return result.map(|(bytes, _)| Ok(Some(bytes))),
    };
    let previous_denials = if reason.is_some() {
        read_private_attachment_denial_audits(connection, company, current.user_id(), &id)
            .await?
            .into_iter()
            .map(|audit| audit.id)
            .collect::<HashSet<_>>()
    } else {
        HashSet::new()
    };
    let audit_id = format!("attachment-access-{}", uuid::Uuid::new_v4());
    let audit_created_at = clock.now().get();
    sqlx::query(
        "INSERT INTO attachment_access_events \
         (id,company_id,attachment_id,link_id,actor_id,variant,outcome,reason,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(&audit_id)
    .bind(company.as_str())
    .bind(source.attachment_id.as_deref())
    .bind(link_id)
    .bind(current.user_id().as_str())
    .bind(variant.as_str())
    .bind(outcome)
    .bind(reason)
    .bind(audit_created_at)
    .execute(&mut *connection)
    .await?;

    for statement in [
        "SET CONSTRAINTS finance_book_projection IMMEDIATE",
        "SET CONSTRAINTS finance_book_projection DEFERRED",
        "SET CONSTRAINTS ALL IMMEDIATE",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(&mut *connection)
            .await?;
    }
    let now = clock.now();
    require_selected_actor_current(connection, current, now.get())
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(_) => BusinessError::new(
                FailureKind::Conflict,
                "ATTACHMENT_FILE_READ_CHANGED",
                "The private file routing, evidence or current authority changed while it was being read.",
            )
            .into(),
            error => error,
        })?;
    routing.require_current(connection).await?;
    if read_private_attachment_source(connection, company, &id)
        .await?
        .as_ref()
        != Some(&witness)
        || read_supplier_bill_attachment_sources(connection, company, &invoice).await? != owner
    {
        return Err(changed().into());
    }
    if let Ok((_, purchase)) = &result
        && authorize(
            connection,
            current,
            company,
            &witness,
            owner.as_ref(),
            config,
            now,
        )
        .await?
            != *purchase
    {
        return Err(changed().into());
    }
    if let Some(reason) = reason {
        let denials =
            read_private_attachment_denial_audits(connection, company, current.user_id(), &id)
                .await?;
        let mut added = denials
            .iter()
            .filter(|denial| !previous_denials.contains(&denial.id));
        if !added
            .next()
            .is_some_and(|denial| denial.id == audit_id && denial.reason.as_deref() == Some(reason))
            || added.next().is_some()
        {
            return Err(changed().into());
        }
    }
    let audit_retained: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM attachment_access_events WHERE id=$1 AND company_id=$2 \
         AND attachment_id=$3 AND link_id=$4 AND actor_id=$5 AND variant=$6 AND outcome=$7 \
         AND reason IS NOT DISTINCT FROM $8 AND created_at=$9)",
    )
    .bind(&audit_id)
    .bind(company.as_str())
    .bind(source.attachment_id.as_deref())
    .bind(link_id)
    .bind(current.user_id().as_str())
    .bind(variant.as_str())
    .bind(outcome)
    .bind(reason)
    .bind(audit_created_at)
    .fetch_one(connection)
    .await?;
    if !audit_retained {
        return Err(changed().into());
    }
    match result {
        Ok((bytes, _)) => Ok(Ok(Some(bytes))),
        Err(PgTransactionError::Business(error)) => Ok(Err(error)),
        Err(error) => Err(error),
    }
}
