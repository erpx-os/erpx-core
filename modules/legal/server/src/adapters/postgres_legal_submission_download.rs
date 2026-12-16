//! PostgreSQL execution for the Legal external-submission download.
//!
//! The source read is the retained `legal_rd_document_submission` row
//! narrowed to explicit columns and visibility-joined to the share's item
//! in the same snapshot. The enabled re-check is the retained
//! `legal_rd_settings_enabled` EXISTS fact. The download access-event
//! insert keeps the retained column order with a NULL document id.
use crate::application::legal_submission_download::{
    LegalSubmissionDownloadError, LegalSubmissionDownloadFuture, LegalSubmissionDownloadPorts,
};
use crate::domain::legal_records::{LegalRecordsActor, derived_id};
use crate::domain::legal_submission_download::{
    LegalSubmissionDownloadSource, submission_disabled,
};
use sqlx::{PgConnection, Row};

/// Visible-source statement: binds stay `(id, company, branch, department,
/// user, role)` at `$1..$6`, as in the document download source.
const SUBMISSION_SOURCE_SQL: &str = "SELECT u.id,s.item_id,u.checksum,u.name,u.media_type,u.bytes,u.attachment_link_id,u.attachment_source_id \
     FROM legal_external_uploads u JOIN legal_shares s ON s.id=u.share_id \
     JOIN legal_items i ON i.id=s.item_id \
     WHERE u.id=$1 AND i.company_id=$2 \
       AND ($3::text IS NULL OR i.branch_id=$3) \
       AND ($4::text IS NULL OR i.department_id=$4) \
       AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.id AND lm.user_id=$5)) \
       AND ($6::text<>'legal_requester' OR (i.kind='request' AND i.created_by=$5))";

/// The retained `legal_rd_settings_enabled` fact.
const COMPANY_ENABLED_SQL: &str =
    "SELECT EXISTS(SELECT 1 FROM legal_settings WHERE company_id=$1 AND enabled=true)";

/// The submission-read access-event statement (document_id NULL).
const RECORD_SUBMISSION_READ_SQL: &str = "INSERT INTO legal_access_events(id,item_id,document_id,actor_id,action,created_at) \
     VALUES($1,$2,NULL,$3,'external-submission.download',$4)";

/// Transaction-bound submission ports on one Holding connection.
pub struct PgLegalSubmissionDownload<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgLegalSubmissionDownload<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    /// The transaction connection, for composition ports that continue on
    /// the same unit after the source read (canonical-original bytes).
    pub fn connection_mut(&mut self) -> &mut PgConnection {
        self.connection
    }
}

impl LegalSubmissionDownloadPorts for PgLegalSubmissionDownload<'_> {
    fn source<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
        id: &'a str,
    ) -> LegalSubmissionDownloadFuture<'a, Option<LegalSubmissionDownloadSource>> {
        Box::pin(async move {
            let row = sqlx::query(SUBMISSION_SOURCE_SQL)
                .bind(id)
                .bind(actor.company_id.as_str())
                .bind(actor.branch_id.as_ref().map(|value| value.as_str()))
                .bind(actor.department_id.as_ref().map(|value| value.as_str()))
                .bind(actor.user_id.as_str())
                .bind(actor.role.as_str())
                .fetch_optional(&mut *self.connection)
                .await?;
            row.as_ref()
                .map(|row| {
                    Ok::<_, LegalSubmissionDownloadError>(LegalSubmissionDownloadSource {
                        id: row.try_get("id")?,
                        item_id: row.try_get("item_id")?,
                        name: row.try_get("name")?,
                        media_type: row.try_get("media_type")?,
                        checksum: row.try_get("checksum")?,
                        bytes: row.try_get("bytes")?,
                        attachment_link_id: row.try_get("attachment_link_id")?,
                        attachment_source_id: row.try_get("attachment_source_id")?,
                    })
                })
                .transpose()
        })
    }

    fn require_enabled<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
    ) -> LegalSubmissionDownloadFuture<'a, ()> {
        Box::pin(async move {
            let enabled = sqlx::query_scalar::<_, bool>(COMPANY_ENABLED_SQL)
                .bind(actor.company_id.as_str())
                .fetch_one(&mut *self.connection)
                .await?;
            if enabled {
                Ok(())
            } else {
                Err(submission_disabled().into())
            }
        })
    }

    fn record_submission_read<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
        source: &'a LegalSubmissionDownloadSource,
        now: i64,
    ) -> LegalSubmissionDownloadFuture<'a, ()> {
        Box::pin(async move {
            let event_id = derived_id(
                "legal-external-submission-download",
                &format!("{}:{}:{}", source.id, actor.user_id.as_str(), now),
            );
            sqlx::query(RECORD_SUBMISSION_READ_SQL)
                .bind(event_id)
                .bind(&source.item_id)
                .bind(actor.user_id.as_str())
                .bind(now)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{COMPANY_ENABLED_SQL, RECORD_SUBMISSION_READ_SQL, SUBMISSION_SOURCE_SQL};

    #[test]
    fn submission_keeps_the_retained_statement_shapes() {
        assert_eq!(
            RECORD_SUBMISSION_READ_SQL,
            "INSERT INTO legal_access_events(id,item_id,document_id,actor_id,action,created_at) \
     VALUES($1,$2,NULL,$3,'external-submission.download',$4)"
        );
        for bind in ["$1", "$2", "$3", "$4", "$5", "$6"] {
            assert!(SUBMISSION_SOURCE_SQL.contains(bind), "missing {bind}");
        }
        assert!(SUBMISSION_SOURCE_SQL.contains("legal_external_uploads u"));
        assert!(SUBMISSION_SOURCE_SQL.contains("JOIN legal_shares s ON s.id=u.share_id"));
        assert!(COMPANY_ENABLED_SQL.contains("legal_settings"));
    }
}
