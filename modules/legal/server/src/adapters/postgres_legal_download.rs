//! PostgreSQL execution for the Legal document download.
//!
//! The source read is the native records-export visibility query with its
//! binds in repository order, extended with the canonical link columns and
//! the destroyed / retention-in-progress flags in the same snapshot (the
//! retained `documentAccess` refusals). The access-event insert is the
//! records-export statement verbatim, including its derived identifier, so
//! holding downloads and private exports audit identically.
use crate::application::legal_download::{
    LegalDownloadError, LegalDownloadFuture, LegalDownloadPorts,
};
use crate::domain::legal_download::LegalDownloadSource;
use crate::domain::legal_records::{LegalRecordsActor, derived_id};
use sqlx::{PgConnection, Row};

/// Visible-source statement: the records-export query extended with the
/// canonical link columns and retention flags. Binds stay `(id, company,
/// branch, department, user, role)` at `$1..$6`.
const DOWNLOAD_SOURCE_SQL: &str = "SELECT d.id,d.item_id,d.version::bigint version,d.name,d.media_type,d.checksum,d.bytes,d.body,d.created_by,d.created_at,d.locked,d.object_key,d.attachment_link_id,d.attachment_source_id,EXISTS(SELECT 1 FROM legal_disposals x WHERE x.document_id=d.id) disposed,EXISTS(SELECT 1 FROM legal_destructions x WHERE x.item_id=i.id AND x.state='executing') destroying \
     FROM legal_documents d JOIN legal_items i ON i.id=d.item_id \
     WHERE d.id=$1 AND i.company_id=$2 \
       AND ($3::text IS NULL OR i.branch_id=$3) \
       AND ($4::text IS NULL OR i.department_id=$4) \
       AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.id AND lm.user_id=$5)) \
       AND ($6::text<>'legal_requester' OR (i.kind='request' AND i.created_by=$5))";

/// The records-export access-event statement, verbatim.
const RECORD_EXPORT_SQL: &str = "INSERT INTO legal_access_events(id,item_id,document_id,actor_id,action,created_at) \
     VALUES($1,$2,$3,$4,$5,$6)";

/// Transaction-bound download ports on one Holding connection.
pub struct PgLegalDownload<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgLegalDownload<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    /// The transaction connection, for composition ports that continue on
    /// the same unit after the source read (canonical-original bytes).
    pub fn connection_mut(&mut self) -> &mut PgConnection {
        self.connection
    }
}

impl LegalDownloadPorts for PgLegalDownload<'_> {
    fn source<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
        id: &'a str,
    ) -> LegalDownloadFuture<'a, Option<LegalDownloadSource>> {
        Box::pin(async move {
            let row = sqlx::query(DOWNLOAD_SOURCE_SQL)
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
                    Ok::<_, LegalDownloadError>(LegalDownloadSource {
                        id: row.try_get("id")?,
                        item_id: row.try_get("item_id")?,
                        name: row.try_get("name")?,
                        media_type: row.try_get("media_type")?,
                        checksum: row.try_get("checksum")?,
                        bytes: row.try_get("bytes")?,
                        body: row.try_get("body")?,
                        object_key: row.try_get("object_key")?,
                        attachment_link_id: row.try_get("attachment_link_id")?,
                        attachment_source_id: row.try_get("attachment_source_id")?,
                        disposed: row.try_get("disposed")?,
                        destroying: row.try_get("destroying")?,
                    })
                })
                .transpose()
        })
    }

    fn record_export<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
        source: &'a LegalDownloadSource,
        format: Option<&'a str>,
        now: i64,
    ) -> LegalDownloadFuture<'a, ()> {
        Box::pin(async move {
            let action = format!("document.export.{}", format.unwrap_or("original"));
            let event_id = derived_id(
                "legal-export",
                &format!(
                    "{}:{}:{}:{}",
                    source.id,
                    actor.user_id.as_str(),
                    now,
                    format.unwrap_or("original")
                ),
            );
            sqlx::query(RECORD_EXPORT_SQL)
                .bind(event_id)
                .bind(&source.item_id)
                .bind(&source.id)
                .bind(actor.user_id.as_str())
                .bind(action)
                .bind(now)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{DOWNLOAD_SOURCE_SQL, RECORD_EXPORT_SQL};

    #[test]
    fn download_keeps_the_retained_export_statement_shape() {
        assert_eq!(
            RECORD_EXPORT_SQL,
            "INSERT INTO legal_access_events(id,item_id,document_id,actor_id,action,created_at) VALUES($1,$2,$3,$4,$5,$6)"
        );
        for bind in ["$1", "$2", "$3", "$4", "$5", "$6"] {
            assert!(DOWNLOAD_SOURCE_SQL.contains(bind), "missing {bind}");
        }
        assert!(DOWNLOAD_SOURCE_SQL.contains("d.attachment_link_id"));
        assert!(DOWNLOAD_SOURCE_SQL.contains("legal_disposals"));
        assert!(DOWNLOAD_SOURCE_SQL.contains("x.state='executing'"));
    }
}
