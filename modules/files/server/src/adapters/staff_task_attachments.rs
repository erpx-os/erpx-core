//! Files-owned Staff Work task attachment metadata read.
//!
//! The native Staff Work detail needs the current attachment metadata for a
//! `staff_task` owner. Bytes, storage, scan state and binding authority stay in
//! Files; this read only exposes the same bounded projection the retained
//! Operations detail used (`id`, `original_name`, `bytes`, `media_type`) over
//! the caller's retained unit.
use crate::adapters::attachment_features::require_attachment_uploads_not_frozen_binding;
use crate::adapters::business_evidence::lock_business_evidence_sources;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, RecordId};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const TASK_ATTACHMENT_LIMIT: usize = 500;
const EVIDENCE_BINDING_TYPE: &str = "record_document";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TaskAttachmentFact {
    pub id: String,
    pub original_name: String,
    pub bytes: i64,
    pub media_type: String,
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILES_TASK_ATTACHMENTS_UNAVAILABLE",
        "The Staff Work attachments are unavailable.",
    )
}

/// Current non-revoked `staff_task` attachment metadata for one Company.
/// Ordered by creation time then id, bounded to the retained detail page size.
pub async fn task_attachments(
    connection: &mut PgConnection,
    company_id: &str,
    owner_id: &str,
) -> Result<Vec<TaskAttachmentFact>, BusinessError> {
    let company = CompanyId::new(company_id)?;
    let owner = RecordId::new(owner_id)?;
    let rows = sqlx::query(
        "SELECT id,original_name,bytes,media_type FROM attachments \
         WHERE owner_type='staff_task' AND owner_id=$2 AND company_id=$1 \
         AND revoked_at IS NULL ORDER BY created_at,id LIMIT $3",
    )
    .bind(company.as_str())
    .bind(owner.as_str())
    .bind((TASK_ATTACHMENT_LIMIT + 1) as i64)
    .fetch_all(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    if rows.len() > TASK_ATTACHMENT_LIMIT {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "FILES_TASK_ATTACHMENTS_TOO_LARGE",
            "This task has too many attachments to display.",
        ));
    }
    rows.into_iter()
        .map(|row| {
            Ok(TaskAttachmentFact {
                id: row.try_get("id").map_err(|_| unavailable())?,
                original_name: row.try_get("original_name").map_err(|_| unavailable())?,
                bytes: row.try_get("bytes").map_err(|_| unavailable())?,
                media_type: row.try_get("media_type").map_err(|_| unavailable())?,
            })
        })
        .collect()
}

pub struct StaffTaskEvidenceBindingInput {
    pub company_id: String,
    pub actor_id: String,
    pub task_id: String,
    pub task_state: String,
    pub expected_version: i64,
    pub command_id: String,
    pub attachment_set_ids: Vec<String>,
    pub now: i64,
}

fn evidence_changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_BINDING_CHANGED",
        "The original file set changed. Reload the files and try again.",
    )
    .into()
}

fn evidence_invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::InvalidInput, code, message).into()
}

fn evidence_conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

fn evidence_missing() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_SET_NOT_FOUND",
        "File set not found.",
    )
    .into()
}

fn dedupe_evidence_selection(ids: &[String]) -> Result<Vec<String>, Error> {
    let mut out: Vec<String> = Vec::with_capacity(ids.len());
    for id in ids {
        if !out.contains(id) {
            out.push(id.clone());
        }
    }
    if out.is_empty() || out.len() > 20 {
        return Err(evidence_invalid(
            "ATTACHMENT_SETS_REQUIRED",
            "Choose one to twenty file sets.",
        ));
    }
    Ok(out)
}

fn evidence_context_matches(
    purpose: &str,
    kind: &str,
    component_ref: Option<&str>,
    task_state: &str,
) -> bool {
    purpose == "task_evidence"
        && kind == "action"
        && component_ref.is_some_and(|value| value.trim() == format!("task:{task_state}"))
}

fn evidence_bind_event_id(command_id: &str, set_id: &str) -> String {
    let hash = hex::encode(Sha256::digest(format!("{command_id}\0{set_id}").as_bytes()));
    format!("attachment-bind-{}", &hash[..32])
}

fn evidence_file_bytes(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, Error> {
    row.try_get::<i64, _>(column)
        .or_else(|_| row.try_get::<i32, _>(column).map(i64::from))
        .map_err(Error::from)
}

pub async fn bind_staff_task_evidence(
    connection: &mut PgConnection,
    request: &StaffTaskEvidenceBindingInput,
) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("FILES_TRANSACTION_REQUIRED").into());
    }
    let level: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?;
    if level != "serializable" {
        return Err(PersistenceError::new("FILES_SERIALIZABLE_REQUIRED").into());
    }
    let ids = dedupe_evidence_selection(&request.attachment_set_ids)?;
    require_attachment_uploads_not_frozen_binding()?;
    lock_business_evidence_sources(&mut *connection).await?;
    let rows = sqlx::query("SELECT id,target_type,target_id,purpose_key,component_kind,component_ref,state,expected_target_version,required_count FROM attachment_sets WHERE id = ANY($1) AND company_id=$2 FOR UPDATE")
        .bind(&ids)
        .bind(&request.company_id)
        .fetch_all(&mut *connection)
        .await?;
    if rows.len() != ids.len() {
        return Err(evidence_missing());
    }
    let mut manifest: Vec<serde_json::Value> = Vec::new();
    for id in &ids {
        let row = rows
            .iter()
            .find(|row| row.try_get::<String, _>("id").ok().as_ref() == Some(id))
            .ok_or_else(evidence_changed)?;
        let target_type: String = row.try_get("target_type")?;
        let target_id: String = row.try_get("target_id")?;
        let purpose: String = row.try_get("purpose_key")?;
        let kind: String = row.try_get("component_kind")?;
        let component_ref: Option<String> = row.try_get("component_ref")?;
        let state: String = row.try_get("state")?;
        let version: i64 = row.try_get("expected_target_version")?;
        let required: i64 = row.try_get("required_count")?;
        if target_type != "staff_task" || target_id != request.task_id {
            return Err(evidence_invalid(
                "ATTACHMENT_SET_TARGET",
                "A file set belongs to another record.",
            ));
        }
        if !evidence_context_matches(&purpose, &kind, component_ref.as_deref(), &request.task_state) {
            return Err(evidence_invalid(
                "ATTACHMENT_BINDING_CONTEXT",
                "Choose only files prepared for this exact domain action and component.",
            ));
        }
        if state != "draft" {
            return Err(evidence_conflict(
                "ATTACHMENT_SET_LOCKED",
                "A file set was already bound or closed.",
            ));
        }
        if version != request.expected_version {
            return Err(evidence_conflict(
                "ATTACHMENT_SET_STALE",
                "This task evidence set was prepared for a different task version.",
            ));
        }
        let links = sqlx::query("SELECT l.id,l.state,l.attachment_id,a.source_state,a.checksum_sha256,a.detected_media_type,a.media_type,a.bytes FROM attachment_links l LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=$2 WHERE l.set_id=$1 ORDER BY l.created_at,l.id")
            .bind(id)
            .bind(&request.company_id)
            .fetch_all(&mut *connection)
            .await?;
        if links.is_empty() {
            return Err(evidence_invalid(
                "ATTACHMENT_SET_EMPTY",
                "Bind at least one available file.",
            ));
        }
        if links.iter().any(|link| {
            link.try_get::<String, _>("state")
                .map(|value| value != "draft")
                .unwrap_or(true)
        }) {
            return Err(evidence_conflict(
                "ATTACHMENT_SET_LOCKED",
                "A file set was already bound or closed.",
            ));
        }
        let mut items: Vec<serde_json::Value> = Vec::with_capacity(links.len());
        for link in &links {
            let scan_pending = || {
                evidence_conflict(
                    "ATTACHMENT_SCAN_PENDING",
                    "Every active file must pass malware scanning before this action.",
                )
            };
            let source_state: Option<String> = link.try_get("source_state")?;
            if source_state.as_deref() != Some("available") {
                return Err(scan_pending());
            }
            let media_type: Option<String> = link
                .try_get::<Option<String>, _>("detected_media_type")?
                .or_else(|| {
                    link.try_get::<Option<String>, _>("media_type")
                        .ok()
                        .flatten()
                });
            let (Some(source_id), Some(checksum), Some(media_type)) = (
                link.try_get::<Option<String>, _>("attachment_id")?,
                link.try_get::<Option<String>, _>("checksum_sha256")?,
                media_type,
            ) else {
                return Err(scan_pending());
            };
            items.push(serde_json::json!({
                "linkId": link.try_get::<String, _>("id")?,
                "sourceId": source_id,
                "purposeKey": purpose,
                "checksumSha256": checksum,
                "mediaType": media_type,
                "bytes": evidence_file_bytes(link, "bytes")?,
            }));
        }
        if (links.len() as i64) < required {
            return Err(evidence_invalid(
                "ATTACHMENT_REQUIRED",
                "The reviewed file set does not meet its required count.",
            ));
        }
        for item in &items {
            let link_id = item["linkId"].as_str().ok_or_else(evidence_changed)?;
            let updated = sqlx::query("UPDATE attachment_links SET state='bound',bound_at=$1,binding_type=$2,binding_id=$3 WHERE id=$4 AND set_id=$5 AND state='draft'")
                .bind(request.now)
                .bind(EVIDENCE_BINDING_TYPE)
                .bind(&request.task_id)
                .bind(link_id)
                .bind(id)
                .execute(&mut *connection)
                .await?
                .rows_affected();
            if updated != 1 {
                return Err(evidence_changed());
            }
            manifest.push(item.clone());
        }
        let updated = sqlx::query("UPDATE attachment_sets SET state='bound',bound_at=$1,bound_command_id=$2,updated_at=$1 WHERE id=$3 AND company_id=$4 AND state='draft'")
            .bind(request.now)
            .bind(&request.command_id)
            .bind(id)
            .bind(&request.company_id)
            .execute(&mut *connection)
            .await?
            .rows_affected();
        if updated != 1 {
            return Err(evidence_changed());
        }
        sqlx::query("INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,'set.bound',$5,$6)")
            .bind(evidence_bind_event_id(&request.command_id, id))
            .bind(&request.company_id)
            .bind(id)
            .bind(&request.actor_id)
            .bind(
                serde_json::json!({
                    "bindingType": EVIDENCE_BINDING_TYPE,
                    "bindingId": request.task_id,
                    "manifest": manifest,
                })
                .to_string(),
            )
            .bind(request.now)
            .execute(&mut *connection)
            .await?;
    }
    let bound_sets: i64 = sqlx::query_scalar("SELECT count(*) FROM attachment_sets WHERE id=ANY($1) AND company_id=$2 AND state='bound' AND bound_command_id=$3 AND bound_at=$4")
        .bind(&ids)
        .bind(&request.company_id)
        .bind(&request.command_id)
        .bind(request.now)
        .fetch_one(&mut *connection)
        .await?;
    let bound_links: i64 = sqlx::query_scalar("SELECT count(*) FROM attachment_links WHERE set_id=ANY($1) AND state='bound' AND binding_type=$2 AND binding_id=$3")
        .bind(&ids)
        .bind(EVIDENCE_BINDING_TYPE)
        .bind(&request.task_id)
        .fetch_one(&mut *connection)
        .await?;
    if bound_sets != ids.len() as i64 || bound_links != manifest.len() as i64 {
        return Err(evidence_changed());
    }
    Ok(())
}
