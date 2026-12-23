//! PostgreSQL adapter for the generic attachment-set create.
//!
//! Files-owned relations only (`attachment_sets`, `attachment_events`,
//! `attachment_links`, `attachments`, `upload_intents`), with the exact
//! retained native statements: `RD_FILES_SET_BY_ID`, `RD_FILES_SET_ALIAS`,
//! `RD_FILES_DRAFT_SET`, `RD_FILES_COMPAT_SET_CREATED`,
//! `RD_FILES_SET_LINK_ROWS`, `RD_FILES_SANITIZATION_ATTESTED`,
//! `RD_FILES_ADVISORY`, `SR_001`, `SR_002`, `SR_003` (catalogued in
//! `domain/files_wave1b.rs`). Owning-record read/write authority, intake
//! readiness and the Leave lock are composition ports supplied through
//! [`AttachmentCreateSetAuthority`]; this adapter never opens, commits or
//! retries a transaction and refuses to run outside the caller's
//! serializable unit.
use crate::adapters::attachment_create_set_use_cases::{
    AttachmentIntakeReadiness, AttachmentSetCreatePorts, DraftSetFacts, InsertSetFacts,
};
use crate::domain::attachment_create_set::{AttachmentLinkRow, AttachmentSetRow};
use crate::domain::attachment_read::{AttachmentReader, AttachmentTarget, AttachmentTargetScope};
use erpx_platform_runtime_server::public::postgres::{
    PersistenceError, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Composition-owned authority for the create: owning-record read/write
/// authorization, the Leave row lock, and scanner/preview readiness. The
/// composition root binds the current owner ports here; Files never reads
/// another owner's table through this adapter.
pub trait AttachmentCreateSetAuthority: Send + Sync {
    fn authorize_read<'a>(
        &'a self,
        c: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError>;

    fn authorize_write<'a>(
        &'a self,
        c: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError>;

    fn lock_leave_mutation<'a>(
        &'a self,
        c: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
        expected_target_version: i64,
    ) -> PgWorkFuture<'a, Option<AttachmentTargetScope>, BusinessError>;

    fn intake_readiness<'a>(
        &'a self,
        v2_enabled_effective: bool,
    ) -> PgWorkFuture<'a, AttachmentIntakeReadiness, BusinessError>;
}

async fn serializable_unit(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FILES_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("FILES_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

const SET_COLUMNS: &str = "id,company_id,target_type,target_id,component_kind,component_ref,\
    purpose_key,expected_target_version,policy_version,classification,required_count,max_files,\
    state,created_at,updated_at";

const INSERT_CREATED_EVENT_SQL: &str = "INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at) \
    SELECT $1,$2,s.id,$3,'set.created',$4,$5 FROM attachment_sets s WHERE s.id=$6 AND s.company_id=$2";

fn one_row(rows: u64) -> Result<(), Error> {
    if rows != 1 {
        return Err(BusinessError::new(
            erpx_platform_shared_server::public::FailureKind::Conflict,
            "ATTACHMENT_SET_CHANGED",
            "The original file set changed. Refresh before retrying.",
        )
        .into());
    }
    Ok(())
}

fn set_row(row: &sqlx::postgres::PgRow) -> Result<AttachmentSetRow, Error> {
    Ok(AttachmentSetRow {
        id: row.try_get("id")?,
        company_id: row.try_get("company_id")?,
        target_type: row.try_get("target_type")?,
        target_id: row.try_get("target_id")?,
        component_kind: row.try_get("component_kind")?,
        component_ref: row.try_get("component_ref")?,
        purpose_key: row.try_get("purpose_key")?,
        expected_target_version: row.try_get("expected_target_version")?,
        policy_version: row.try_get("policy_version")?,
        classification: row.try_get("classification")?,
        required_count: row.try_get("required_count")?,
        max_files: row.try_get("max_files")?,
        state: row.try_get("state")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

/// Files-owned PostgreSQL implementation of the create ports.
#[derive(Clone)]
pub struct PostgresAttachmentCreateSet<A> {
    authority: A,
}
impl<A> PostgresAttachmentCreateSet<A> {
    pub fn new(authority: A) -> Self {
        Self { authority }
    }
    pub fn authority(&self) -> &A {
        &self.authority
    }
}

impl<A: AttachmentCreateSetAuthority> AttachmentSetCreatePorts<PgConnection>
    for PostgresAttachmentCreateSet<A>
{
    fn authorize_read<'a>(
        &'a self,
        c: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
        self.authority.authorize_read(c, reader, target)
    }

    fn authorize_write<'a>(
        &'a self,
        c: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
        self.authority.authorize_write(c, reader, target)
    }

    fn lock_leave_mutation<'a>(
        &'a self,
        c: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
        expected_target_version: i64,
    ) -> PgWorkFuture<'a, Option<AttachmentTargetScope>, BusinessError> {
        self.authority
            .lock_leave_mutation(c, reader, target, expected_target_version)
    }

    fn intake_readiness<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        v2_enabled_effective: bool,
    ) -> PgWorkFuture<'a, AttachmentIntakeReadiness, BusinessError> {
        self.authority.intake_readiness(v2_enabled_effective)
    }

    fn advisory_lock<'a>(
        &'a self,
        c: &'a mut PgConnection,
        key: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // RD_FILES_ADVISORY
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(key)
                .execute(&mut *c)
                .await?;
            Ok(())
        })
    }

    fn read_set_by_id<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        id: &'a str,
    ) -> PgWorkFuture<'a, Option<AttachmentSetRow>, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // RD_FILES_SET_BY_ID
            let sql =
                format!("SELECT {SET_COLUMNS} FROM attachment_sets WHERE id=$1 AND company_id=$2");
            let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(id)
                .bind(company_id)
                .fetch_optional(&mut *c)
                .await?;
            row.as_ref().map(set_row).transpose()
        })
    }

    fn read_set_alias<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        user_id: &'a str,
        id: &'a str,
    ) -> PgWorkFuture<'a, Option<AttachmentSetRow>, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // RD_FILES_SET_ALIAS: the `set.reused` receipt naming the
            // requested stable id, joined to its source draft set.
            let sql = "SELECT source.id,source.company_id,source.target_type,source.target_id,\
                 source.component_kind,source.component_ref,source.purpose_key,\
                 source.expected_target_version,source.policy_version,source.classification,\
                 source.required_count,source.max_files,source.state,source.created_at,\
                 source.updated_at FROM attachment_events receipt \
                 JOIN attachment_sets source ON source.id=receipt.set_id \
                 AND source.company_id=receipt.company_id AND source.created_by=receipt.actor_id \
                 WHERE receipt.id=$1 AND receipt.company_id=$2 AND receipt.actor_id=$3 \
                 AND receipt.action='set.reused' \
                 AND receipt.details_json::jsonb->>'requestedSetId'=$4".to_string();
            let alias_id = format!("set-alias-{id}");
            let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(&alias_id)
                .bind(company_id)
                .bind(user_id)
                .bind(id)
                .fetch_optional(&mut *c)
                .await?;
            row.as_ref().map(set_row).transpose()
        })
    }

    fn read_draft_set<'a>(
        &'a self,
        c: &'a mut PgConnection,
        facts: &'a DraftSetFacts<'a>,
    ) -> PgWorkFuture<'a, Option<AttachmentSetRow>, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // RD_FILES_DRAFT_SET
            let sql = "SELECT candidate.id,candidate.company_id,candidate.target_type,\
                 candidate.target_id,candidate.component_kind,candidate.component_ref,\
                 candidate.purpose_key,candidate.expected_target_version,\
                 candidate.policy_version,candidate.classification,candidate.required_count,\
                 candidate.max_files,candidate.state,candidate.created_at,candidate.updated_at \
                 FROM attachment_sets candidate WHERE candidate.company_id=$1 \
                 AND candidate.target_type=$2 AND candidate.target_id=$3 \
                 AND candidate.component_kind=$4 AND COALESCE(candidate.component_ref,'')=COALESCE($5,'') \
                 AND candidate.purpose_key=$6 AND candidate.expected_target_version=$7 \
                 AND candidate.created_by=$8 AND candidate.state='draft' \
                 AND EXISTS(SELECT 1 FROM attachment_events event WHERE set_id=candidate.id \
                 AND event.company_id=candidate.company_id AND event.action='set.created' \
                 AND COALESCE((event.details_json::jsonb->>'compatibilityAdapter')::boolean,false)=$9)".to_string();
            let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(facts.company_id)
                .bind(facts.target_type)
                .bind(facts.target_id)
                .bind(facts.component_kind)
                .bind(facts.component_ref)
                .bind(facts.purpose_key)
                .bind(facts.expected_target_version)
                .bind(facts.user_id)
                .bind(facts.compatibility_adapter)
                .fetch_optional(&mut *c)
                .await?;
            row.as_ref().map(set_row).transpose()
        })
    }

    fn has_compatibility_created<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        set_id: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // RD_FILES_COMPAT_SET_CREATED
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM attachment_events WHERE set_id=$1 AND company_id=$2 \
                 AND action='set.created' \
                 AND COALESCE((details_json::jsonb->>'compatibilityAdapter')::boolean,false)=true)",
            )
            .bind(set_id)
            .bind(company_id)
            .fetch_one(&mut *c)
            .await?;
            Ok(exists)
        })
    }

    fn insert_set<'a>(
        &'a self,
        c: &'a mut PgConnection,
        facts: &'a InsertSetFacts<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // SR_002
            let written = sqlx::query(
                "INSERT INTO attachment_sets(id,company_id,branch_id,department_id,target_type,\
                 target_id,component_kind,component_ref,purpose_key,expected_target_version,\
                 policy_version,classification,audience_json,retention_policy_key,\
                 retention_policy_version,retain_until,destruction_mode,required_count,max_files,\
                 state,created_by,created_at,updated_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,'draft',$20,$21,$22)",
            )
            .bind(facts.id)
            .bind(facts.company_id)
            .bind(facts.branch_id)
            .bind(facts.department_id)
            .bind(facts.target_type)
            .bind(facts.target_id)
            .bind(facts.component_kind)
            .bind(facts.component_ref)
            .bind(facts.purpose_key)
            .bind(facts.expected_target_version)
            .bind(facts.policy_version)
            .bind(facts.classification)
            .bind(facts.audience_json)
            .bind(facts.retention_key)
            .bind(facts.retention_version)
            .bind(facts.retain_until)
            .bind(facts.destruction_mode)
            .bind(facts.required_count)
            .bind(facts.max_files)
            .bind(facts.user_id)
            .bind(facts.now)
            .bind(facts.now)
            .execute(&mut *c)
            .await?;
            one_row(written.rows_affected())
        })
    }

    fn insert_created_event<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        set_id: &'a str,
        user_id: &'a str,
        details_json: &'a str,
        now: i64,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // SR_003; the event id is `attachment-event-` + a fresh UUID,
            // as retained `identifiers.next()` produced.
            let event_id = format!("attachment-event-{}", uuid::Uuid::new_v4());
            let written = sqlx::query(INSERT_CREATED_EVENT_SQL)
                .bind(&event_id)
                .bind(company_id)
                .bind(user_id)
                .bind(details_json)
                .bind(now)
                .bind(set_id)
                .execute(&mut *c)
                .await?;
            one_row(written.rows_affected())
        })
    }

    fn insert_alias<'a>(
        &'a self,
        c: &'a mut PgConnection,
        requested_id: &'a str,
        user_id: &'a str,
        set_id: &'a str,
        company_id: &'a str,
        now: i64,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // SR_001. Zero rows (the draft was bound meanwhile) is not an
            // adapter error here: retained code re-reads the alias and
            // rejects with ATTACHMENT_SET_CHANGED in the use case.
            let alias_id = format!("set-alias-{requested_id}");
            sqlx::query(
                "INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at) \
                 SELECT $1,company_id,id,$2,'set.reused',jsonb_build_object('requestedSetId',$3::text)::text,$4 \
                 FROM attachment_sets WHERE id=$5 AND company_id=$6 AND created_by=$7 AND state='draft'",
            )
            .bind(&alias_id)
            .bind(user_id)
            .bind(requested_id)
            .bind(now)
            .bind(set_id)
            .bind(company_id)
            .bind(user_id)
            .execute(&mut *c)
            .await?;
            Ok(())
        })
    }

    fn read_links<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        set_id: &'a str,
    ) -> PgWorkFuture<'a, Vec<AttachmentLinkRow>, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // RD_FILES_SET_LINK_ROWS
            let rows = sqlx::query(
                "SELECT l.id,l.attachment_id,l.caption,l.state,l.created_at,l.expires_at,l.bound_at,\
                 a.original_name,a.media_type,a.bytes,a.source_state,a.preview_object_key,\
                 u.original_name AS intent_original_name,u.media_type AS intent_media_type,\
                 u.declared_bytes FROM attachment_links l \
                 JOIN attachment_sets s ON s.id=l.set_id \
                 LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id \
                 LEFT JOIN upload_intents u ON u.id=l.upload_intent_id AND u.company_id=s.company_id \
                 WHERE l.set_id=$1 AND s.company_id=$2 \
                 AND (l.attachment_id IS NULL OR a.id IS NOT NULL) \
                 AND (l.upload_intent_id IS NULL OR u.id IS NOT NULL) \
                 ORDER BY l.created_at,l.id",
            )
            .bind(set_id)
            .bind(company_id)
            .fetch_all(&mut *c)
            .await?;
            let mut links = Vec::with_capacity(rows.len());
            for row in &rows {
                links.push(AttachmentLinkRow {
                    id: row.try_get("id")?,
                    attachment_id: row.try_get("attachment_id")?,
                    caption: row.try_get("caption")?,
                    state: row.try_get("state")?,
                    created_at: row.try_get("created_at")?,
                    expires_at: row.try_get("expires_at")?,
                    bound_at: row.try_get("bound_at")?,
                    original_name: row.try_get("original_name")?,
                    intent_original_name: row.try_get("intent_original_name")?,
                    media_type: row.try_get("media_type")?,
                    intent_media_type: row.try_get("intent_media_type")?,
                    bytes: row.try_get("bytes")?,
                    declared_bytes: row.try_get("declared_bytes")?,
                    source_state: row.try_get("source_state")?,
                    preview_object_key: row.try_get("preview_object_key")?,
                });
            }
            Ok(links)
        })
    }

    fn sanitization_attested<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        set_id: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // RD_FILES_SANITIZATION_ATTESTED
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM attachment_events attested \
                 WHERE attested.set_id=$1 AND attested.company_id=$2 \
                 AND attested.action='sanitization.attested' \
                 AND attested.created_at>=COALESCE((SELECT max(changed.created_at) \
                 FROM attachment_events changed WHERE changed.set_id=attested.set_id \
                 AND changed.action IN ('file.reserved','link.reused','link.withdrawn')),0))",
            )
            .bind(set_id)
            .bind(company_id)
            .fetch_one(&mut *c)
            .await?;
            Ok(exists)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn created_event_insert_requires_set_in_same_company() {
        assert!(
            INSERT_CREATED_EVENT_SQL
                .contains("SELECT $1,$2,s.id,$3,'set.created',$4,$5")
        );
        assert!(
            INSERT_CREATED_EVENT_SQL
                .contains("FROM attachment_sets s WHERE s.id=$6 AND s.company_id=$2")
        );
    }

    #[test]
    fn row_count_guard_rejects_zero_and_multi() {
        assert!(one_row(1).is_ok());
        for rows in [0, 2] {
            match one_row(rows) {
                Err(Error::Business(error)) => {
                    assert_eq!(error.code, "ATTACHMENT_SET_CHANGED")
                }
                _ => panic!("expected ATTACHMENT_SET_CHANGED business error"),
            }
        }
    }
}
