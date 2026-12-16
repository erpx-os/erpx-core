//! Files-owned calendar clearance evidence binder (OC613, packet
//! OC604 §1.3): freezes the exact draft sets of one
//! `people_clearance_task` completion inside the caller's
//! serializable unit (retained TS `prepareAttachmentBinding` for the
//! clearance contract: target `people_clearance_task`, binding
//! `retirement_clearance_completion`, context `clearance_evidence`
//! x `action` with ref the clearance type, `bindingId` the task id).
//! Mirrors the leave evidence binder in this crate: inline
//! CHECK-then-UPDATE guards, conditional `draft -> bound` updates
//! and cumulative-manifest `set.bound` events. It never commits and
//! never opens a transaction, and mints no command receipt (the
//! calendar receipt commits in the caller's `finish_command`).
use crate::adapters::attachment_features::require_attachment_uploads_not_frozen_binding;
use crate::adapters::business_evidence::lock_business_evidence_sources;
use erpx_collaboration_server::public::calendar_http::{
    CalendarActor, CalendarTaskPortFuture, CalendarTaskView, ClearanceAttachmentBinder,
    command_unavailable,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const TARGET_TYPE: &str = "people_clearance_task";
const BINDING_TYPE: &str = "retirement_clearance_completion";
const PURPOSE: &str = "clearance_evidence";

/// Flattened clearance bind facts (composition converts the calendar
/// task view 1:1; no new crate edge either way).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClearanceEvidenceBindingInput {
    pub company_id: String,
    pub actor_id: String,
    pub target_id: String,
    pub expected_version: i64,
    pub command_id: String,
    pub binding_id: String,
    pub attachment_set_ids: Vec<String>,
    pub clearance_type: String,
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

/// Deduped 1-20 selection, first-seen order (mirrors the leave binder).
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

/// Exact clearance context: purpose x `action` with ref trimmed-equal
/// to the clearance type (mirrors `leave_context_matches`).
fn clearance_context_matches(
    purpose: &str,
    kind: &str,
    component_ref: Option<&str>,
    clearance_type: &str,
) -> bool {
    purpose == PURPOSE
        && kind == "action"
        && component_ref.is_some_and(|value| value.trim() == clearance_type)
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

/// Freeze every selected draft set of the clearance task. The caller
/// unit must already be serializable; the Files bundle lock is taken
/// before the first read.
pub async fn bind_clearance_evidence(
    connection: &mut PgConnection,
    request: &ClearanceEvidenceBindingInput,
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
        if !clearance_context_matches(
            &purpose,
            &kind,
            component_ref.as_deref(),
            &request.clearance_type,
        ) {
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
        // Leave-binder rule (packet §1.3 mirrors that body): refuse
        // only a set authorized against a newer task version.
        if version > request.expected_version {
            return Err(conflict(
                "ATTACHMENT_SET_STALE",
                "This file set was authorized against a newer task version.",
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

/// Collaboration [`ClearanceAttachmentBinder`] implementation:
/// converts the calendar actor/task view 1:1 into
/// [`ClearanceEvidenceBindingInput`] and delegates to
/// [`bind_clearance_evidence`]. Business errors pass through;
/// persistence failures map to the calendar fail-closed code (the
/// port returns `BusinessError`, unlike the leave binder's
/// `PgTransactionError` edge). Composition binds this type.
#[derive(Clone, Copy, Debug, Default)]
pub struct FilesClearanceAttachmentBinder;

impl ClearanceAttachmentBinder for FilesClearanceAttachmentBinder {
    fn bind_clearance_attachments<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a CalendarActor,
        task: &'a CalendarTaskView,
        attachment_set_ids: &'a [String],
        command_id: &'a str,
        now: i64,
    ) -> CalendarTaskPortFuture<'a, ()> {
        Box::pin(async move {
            let clearance_type = task
                .clearance_type
                .as_deref()
                .ok_or_else(command_unavailable)?
                .to_owned();
            let input = ClearanceEvidenceBindingInput {
                company_id: actor.company_id.clone(),
                actor_id: actor.user_id.clone(),
                target_id: task.id.clone(),
                expected_version: task.version,
                command_id: command_id.to_owned(),
                binding_id: task.id.clone(),
                attachment_set_ids: attachment_set_ids.to_vec(),
                clearance_type,
                now,
            };
            bind_clearance_evidence(connection, &input)
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(business) => business,
                    PgTransactionError::Persistence(_) => command_unavailable(),
                })
        })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    fn input(set_ids: Vec<String>, clearance_type: &str) -> ClearanceEvidenceBindingInput {
        ClearanceEvidenceBindingInput {
            company_id: "company-1".into(),
            actor_id: "owner-1".into(),
            target_id: "task-9".into(),
            expected_version: 4,
            command_id: "cmd-1".into(),
            binding_id: "task-9".into(),
            attachment_set_ids: set_ids,
            clearance_type: clearance_type.into(),
            now: 100,
        }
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
    fn context_is_exactly_the_clearance_action_context() {
        assert!(clearance_context_matches(
            "clearance_evidence",
            "action",
            Some("hr"),
            "hr"
        ));
        assert!(clearance_context_matches(
            "clearance_evidence",
            "action",
            Some(" hr "),
            "hr"
        ));
        assert!(!clearance_context_matches(
            "clearance_evidence",
            "record",
            Some("hr"),
            "hr"
        ));
        assert!(!clearance_context_matches(
            "clearance_evidence",
            "action",
            Some("payroll"),
            "hr"
        ));
        assert!(!clearance_context_matches(
            "clearance_evidence",
            "action",
            None,
            "hr"
        ));
        assert!(!clearance_context_matches(
            "leave_supporting_photo",
            "action",
            Some("hr"),
            "hr"
        ));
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

    /// PG-gated binder exercise on a minimal schema. Early-returns
    /// when `ERPX_TEST_ADMIN_URL` is unset (env-unset unit runs).
    #[tokio::test]
    async fn pg_gated_binder_freezes_draft_set_and_rejects_wrong_context() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(1, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            sqlx::raw_sql(sqlx::AssertSqlSafe(
                "CREATE TABLE attachments(id text PRIMARY KEY,company_id text,source_state text,checksum_sha256 text,detected_media_type text,media_type text,bytes bigint);\
                 CREATE TABLE upload_intents(id text PRIMARY KEY);\
                 CREATE TABLE attachment_sets(id text PRIMARY KEY,company_id text,target_type text,target_id text,purpose_key text,component_kind text,component_ref text,state text,expected_target_version bigint,required_count bigint,bound_at bigint,bound_command_id text,updated_at bigint);\
                 CREATE TABLE attachment_links(id text PRIMARY KEY,set_id text,state text,attachment_id text,bound_at bigint,binding_type text,binding_id text,created_at bigint);\
                 CREATE TABLE attachment_events(id text PRIMARY KEY,company_id text,set_id text,actor_id text,action text,details_json text,created_at bigint);\
                 INSERT INTO attachments VALUES('att-1','company-1','available','abc123','text/plain','text/plain',12);\
                 INSERT INTO attachment_sets VALUES('set-1','company-1','people_clearance_task','task-9','clearance_evidence','action','hr','draft',4,1,NULL,NULL,0);\
                 INSERT INTO attachment_sets VALUES('set-2','company-1','people_clearance_task','task-9','clearance_evidence','action','payroll','draft',4,1,NULL,NULL,0);\
                 INSERT INTO attachment_links VALUES('link-1','set-1','draft','att-1',NULL,NULL,NULL,1);\
                 INSERT INTO attachment_links VALUES('link-2','set-2','draft','att-1',NULL,NULL,NULL,1)",
            ))
            .execute(&mut *connection)
            .await
            .unwrap();

            // Wrong context ref rejects and freezes nothing.
            let mut tx = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let error = bind_clearance_evidence(&mut *tx, &input(ids(&["set-2"]), "hr"))
                .await
                .unwrap_err();
            let PgTransactionError::Business(error) = error else {
                panic!("context failure must be business: {error:?}");
            };
            assert_eq!(error.code, "ATTACHMENT_BINDING_CONTEXT");
            tx.rollback().await.unwrap();

            // Exact context binds draft -> bound with its event.
            let mut tx = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            bind_clearance_evidence(&mut *tx, &input(ids(&["set-1"]), "hr"))
                .await
                .unwrap();
            tx.commit().await.unwrap();
            let state: String =
                sqlx::query_scalar("SELECT state FROM attachment_sets WHERE id='set-1'")
                    .fetch_one(&mut *connection)
                    .await
                    .unwrap();
            assert_eq!(state, "bound");
            let events: i64 =
                sqlx::query_scalar("SELECT count(*) FROM attachment_events WHERE set_id='set-1'")
                    .fetch_one(&mut *connection)
                    .await
                    .unwrap();
            assert_eq!(events, 1);
        })
        .await;
    }
}
