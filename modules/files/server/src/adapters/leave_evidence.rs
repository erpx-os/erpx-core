//! Files-owned leave evidence binder: freezes the exact draft sets of
//! one `leave_request` decision inside the caller's serializable unit
//! (retained TS `prepareAttachmentBinding` for the leave contract:
//! target `leave_request`, binding `leave_approval`, contexts
//! `medical_certificate` / `leave_supporting_photo` x `record`/`action`
//! with ref `leave-evidence:<purpose>`, `bindingId` the Workflow
//! approval instance). It never commits and never opens a transaction.
//!
//! Per-set `bind` re-authorization (current approver) is proven by the
//! people-payroll owner adapter before delegation; this binder owns
//! only the Files freeze: company/target/context/draft/historical
//! version checks, link empty/scan/required checks, conditional
//! `draft -> bound` updates and the cumulative-manifest `set.bound`
//! events (TS event id `attachment-bind-<sha256(command\0set)[..32]>`).
//! Guards execute inline CHECK-then-UPDATE in the same unit, so a
//! failure anywhere freezes nothing (first failing set in selection
//! order wins). No V2/compatibility read gate here (native precedent):
//! legacy inclusion is the owner manifest read's verdict. The
//! `ATTACHMENT_REQUIRED` message is the static native literal (the TS
//! per-purpose wording needs a dynamic message `BusinessError` cannot
//! carry).
use crate::adapters::attachment_features::require_attachment_uploads_not_frozen_binding;
use crate::adapters::business_evidence::lock_business_evidence_sources;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const TARGET_TYPE: &str = "leave_request";
const BINDING_TYPE: &str = "leave_approval";
const PURPOSES: [&str; 2] = ["medical_certificate", "leave_supporting_photo"];

/// Flattened leave bind facts (composition converts the people-payroll
/// `LeaveEvidenceBinding` mirror 1:1; no new crate edge either way).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LeaveEvidenceBindingInput {
    pub company_id: String,
    pub actor_id: String,
    pub target_id: String,
    pub expected_version: i64,
    pub command_id: String,
    pub binding_id: String,
    pub attachment_set_ids: Vec<String>,
    pub now: i64,
}

fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_BINDING_CHANGED",
        "The original file set changed. Reload the files and try again.",
    )
    .into()
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::InvalidInput, code, message).into()
}

fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

fn missing() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_SET_NOT_FOUND",
        "File set not found.",
    )
    .into()
}

/// Deduped 1-20 selection, first-seen order (TS `prepareAttachmentBinding`
/// entry; the owner adapter enforces the same rule before delegation).
fn dedupe_selection(ids: &[String]) -> Result<Vec<String>, Error> {
    let mut out: Vec<String> = Vec::with_capacity(ids.len());
    for id in ids {
        if !out.contains(id) {
            out.push(id.clone());
        }
    }
    if out.is_empty() || out.len() > 20 {
        return Err(invalid(
            "ATTACHMENT_SETS_REQUIRED",
            "Choose one to twenty file sets.",
        ));
    }
    Ok(out)
}

/// Exact leave context: purpose x {record, action} with ref
/// `leave-evidence:<purpose>` (kind/purpose exact, ref trimmed-equal,
/// mirroring TS `bindingContextMatches`).
fn leave_context_matches(purpose: &str, kind: &str, component_ref: Option<&str>) -> bool {
    PURPOSES.contains(&purpose)
        && matches!(kind, "record" | "action")
        && component_ref.is_some_and(|value| value.trim() == format!("leave-evidence:{purpose}"))
}

/// TS `set.bound` event id for one set.
fn bind_event_id(command_id: &str, set_id: &str) -> String {
    let hash = hex::encode(Sha256::digest(format!("{command_id}\0{set_id}").as_bytes()));
    format!("attachment-bind-{}", &hash[..32])
}

fn file_bytes(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, Error> {
    row.try_get::<i64, _>(column)
        .or_else(|_| row.try_get::<i32, _>(column).map(i64::from))
        .map_err(Error::from)
}

/// Freeze every selected draft set of the leave target. The caller
/// unit must already be serializable (the composed leave command unit
/// always is); the Files bundle lock is taken before the first read.
pub async fn bind_leave_evidence(
    connection: &mut PgConnection,
    request: &LeaveEvidenceBindingInput,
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
    let ids = dedupe_selection(&request.attachment_set_ids)?;
    require_attachment_uploads_not_frozen_binding()?;
    lock_business_evidence_sources(&mut *connection).await?;

    let rows = sqlx::query(
        "SELECT id,target_type,target_id,purpose_key,component_kind,component_ref,state,\
         expected_target_version,required_count \
         FROM attachment_sets WHERE id = ANY($1) AND company_id=$2 FOR UPDATE",
    )
    .bind(&ids)
    .bind(&request.company_id)
    .fetch_all(&mut *connection)
    .await?;
    if rows.len() != ids.len() {
        return Err(missing());
    }

    let mut manifest: Vec<serde_json::Value> = Vec::new();
    for id in &ids {
        let row = rows
            .iter()
            .find(|row| row.try_get::<String, _>("id").ok().as_ref() == Some(id))
            .ok_or_else(changed)?;
        let target_type: String = row.try_get("target_type")?;
        let target_id: String = row.try_get("target_id")?;
        let purpose: String = row.try_get("purpose_key")?;
        let kind: String = row.try_get("component_kind")?;
        let component_ref: Option<String> = row.try_get("component_ref")?;
        let state: String = row.try_get("state")?;
        let version: i64 = row.try_get("expected_target_version")?;
        let required: i64 = row.try_get("required_count")?;
        if target_type != TARGET_TYPE || target_id != request.target_id {
            return Err(invalid(
                "ATTACHMENT_SET_TARGET",
                "A file set belongs to another record.",
            ));
        }
        if !leave_context_matches(&purpose, &kind, component_ref.as_deref()) {
            return Err(invalid(
                "ATTACHMENT_BINDING_CONTEXT",
                "Choose only files prepared for this exact domain action and component.",
            ));
        }
        if state != "draft" {
            return Err(conflict(
                "ATTACHMENT_SET_LOCKED",
                "A file set was already bound or closed.",
            ));
        }
        // Historical leave rule (TS only): refuse only a set authorized
        // against a newer request version; older-or-equal binds.
        if version > request.expected_version {
            return Err(conflict(
                "ATTACHMENT_SET_STALE",
                "This Leave file set was authorized against a newer request version.",
            ));
        }
        let links = sqlx::query(
            "SELECT l.id,l.state,l.attachment_id,a.source_state,a.checksum_sha256,\
             a.detected_media_type,a.media_type,a.bytes \
             FROM attachment_links l \
             LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=$2 \
             WHERE l.set_id=$1 ORDER BY l.created_at,l.id",
        )
        .bind(id)
        .bind(&request.company_id)
        .fetch_all(&mut *connection)
        .await?;
        if links.is_empty() {
            return Err(invalid(
                "ATTACHMENT_SET_EMPTY",
                "Bind at least one available file.",
            ));
        }
        if links.iter().any(|link| {
            link.try_get::<String, _>("state")
                .map(|value| value != "draft")
                .unwrap_or(true)
        }) {
            return Err(conflict(
                "ATTACHMENT_SET_LOCKED",
                "A file set was already bound or closed.",
            ));
        }
        let mut items: Vec<serde_json::Value> = Vec::with_capacity(links.len());
        for link in &links {
            let scan_pending = || {
                conflict(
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
                "bytes": file_bytes(link, "bytes")?,
            }));
        }
        if (links.len() as i64) < required {
            return Err(invalid(
                "ATTACHMENT_REQUIRED",
                "The reviewed file set does not meet its required count.",
            ));
        }
        for item in &items {
            let link_id = item["linkId"].as_str().ok_or_else(changed)?;
            let updated = sqlx::query(
                "UPDATE attachment_links SET state='bound',bound_at=$1,\
                 binding_type=$2,binding_id=$3 \
                 WHERE id=$4 AND set_id=$5 AND state='draft'",
            )
            .bind(request.now)
            .bind(BINDING_TYPE)
            .bind(&request.binding_id)
            .bind(link_id)
            .bind(id)
            .execute(&mut *connection)
            .await?
            .rows_affected();
            if updated != 1 {
                return Err(changed());
            }
            manifest.push(item.clone());
        }
        let updated = sqlx::query(
            "UPDATE attachment_sets SET state='bound',bound_at=$1,\
             bound_command_id=$2,updated_at=$1 \
             WHERE id=$3 AND company_id=$4 AND state='draft'",
        )
        .bind(request.now)
        .bind(&request.command_id)
        .bind(id)
        .bind(&request.company_id)
        .execute(&mut *connection)
        .await?
        .rows_affected();
        if updated != 1 {
            return Err(changed());
        }
        // TS snapshots the cumulative manifest into each set's event.
        sqlx::query(
            "INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,\
             details_json,created_at) VALUES($1,$2,$3,$4,'set.bound',$5,$6)",
        )
        .bind(bind_event_id(&request.command_id, id))
        .bind(&request.company_id)
        .bind(id)
        .bind(&request.actor_id)
        .bind(
            serde_json::json!({
                "bindingType": BINDING_TYPE,
                "bindingId": request.binding_id,
                "manifest": manifest,
            })
            .to_string(),
        )
        .bind(request.now)
        .execute(&mut *connection)
        .await?;
    }

    // Witness re-read: exact bound sets/links under this command.
    let bound_sets: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM attachment_sets WHERE id=ANY($1) AND company_id=$2 \
         AND state='bound' AND bound_command_id=$3 AND bound_at=$4",
    )
    .bind(&ids)
    .bind(&request.company_id)
    .bind(&request.command_id)
    .bind(request.now)
    .fetch_one(&mut *connection)
    .await?;
    let bound_links: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM attachment_links WHERE set_id=ANY($1) \
         AND state='bound' AND binding_type=$2 AND binding_id=$3",
    )
    .bind(&ids)
    .bind(BINDING_TYPE)
    .bind(&request.binding_id)
    .fetch_one(&mut *connection)
    .await?;
    if bound_sets != ids.len() as i64 || bound_links != manifest.len() as i64 {
        return Err(changed());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn selection_dedupes_first_seen_and_bounds_1_to_20() {
        assert_eq!(
            dedupe_selection(&ids(&["a", "b", "a", "c", "b"])).unwrap(),
            ids(&["a", "b", "c"])
        );
        for rejected in [ids(&[]), (0..21).map(|n| format!("s{n}")).collect()] {
            let error = dedupe_selection(&rejected).err().unwrap();
            let PgTransactionError::Business(error) = error else {
                panic!("selection failure must be business");
            };
            assert_eq!(error.code, "ATTACHMENT_SETS_REQUIRED");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        let twenty: Vec<String> = (0..20).map(|n| format!("s{n}")).collect();
        assert_eq!(dedupe_selection(&twenty).unwrap().len(), 20);
    }

    #[test]
    fn contexts_are_exactly_the_four_leave_contexts() {
        for purpose in PURPOSES {
            for kind in ["record", "action"] {
                assert!(leave_context_matches(
                    purpose,
                    kind,
                    Some(&format!("leave-evidence:{purpose}"))
                ));
            }
            assert!(!leave_context_matches(
                purpose,
                "line",
                Some(&format!("leave-evidence:{purpose}"))
            ));
            assert!(!leave_context_matches(purpose, "record", None));
            assert!(!leave_context_matches(
                purpose,
                "record",
                Some("leave-evidence:other")
            ));
            assert!(!leave_context_matches(
                "other_purpose",
                "record",
                Some("leave-evidence:other_purpose")
            ));
        }
    }

    #[test]
    fn event_id_is_ts_hash_shape() {
        let first = bind_event_id("cmd-1", "set-1");
        assert_eq!(first, bind_event_id("cmd-1", "set-1"));
        assert_ne!(first, bind_event_id("cmd-1", "set-2"));
        assert_ne!(first, bind_event_id("cmd-2", "set-1"));
        let hash = first.strip_prefix("attachment-bind-").unwrap();
        assert_eq!(hash.len(), 32);
        assert!(hash.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }
}
