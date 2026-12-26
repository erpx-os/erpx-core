//! PostgreSQL adapter for the bounded native Files attachment content read.
//!
//! Only Files-owned relations are read (`attachment_links`, `attachment_sets`,
//! `attachments`) and only the Files-owned access audit is written. The owning
//! record authority is a composition port; this adapter never grants access and
//! never opens, commits or retries a transaction.
use crate::adapters::attachment_content_use_cases::{
    AttachmentContentAccess, AttachmentContentPorts,
};
use crate::domain::attachment_content::ContentFacts;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, UserId,
};
use sqlx::{PgConnection, Row};

const CONTENT_SQL: &str = r#"
SELECT l.id,l.set_id,s.company_id,s.target_type,s.target_id,s.purpose_key,s.component_kind,
       l.created_by,l.state link_state,l.attachment_id source_id,a.id source_row_id,a.source_state,
       a.scanned_at,a.scanner_definition_at,a.revoked_at,a.destroyed_at,
       a.original_name,a.media_type,a.bytes,a.checksum_sha256,a.object_key,
       a.preview_object_key,a.preview_bytes,a.preview_checksum_sha256,a.preview_media_type
FROM attachment_links l
JOIN attachment_sets s ON s.id=l.set_id
LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id
WHERE l.id=$1 AND s.company_id=$2
"#;

const CANONICAL_LINKS_SQL: &str = r#"
SELECT l.id
FROM attachment_links l
JOIN attachment_sets s ON s.id=l.set_id
JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id
WHERE l.attachment_id=$1 AND s.company_id=$2 AND l.state IN ('draft','bound')
ORDER BY CASE l.state WHEN 'bound' THEN 0 ELSE 1 END,l.created_at
"#;

const ACCESS_EVENT_SQL: &str = r#"
INSERT INTO attachment_access_events(
  id,company_id,attachment_id,link_id,actor_id,variant,outcome,reason,created_at
) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)
"#;

const PRIVATE_SOURCE_SQL: &str = r#"
SELECT s.id set_id,s.target_type,s.target_id,s.purpose_key,s.component_kind,s.component_ref,
       l.attachment_id source_id,a.id source_row_id,
       jsonb_build_object('link',to_jsonb(l),'set',to_jsonb(s),'source',to_jsonb(a),
          'intent',to_jsonb(u),'scans',(SELECT jsonb_agg(to_jsonb(scan) ORDER BY scan.id)
              FROM attachment_scan_attempts scan WHERE scan.attachment_id=a.id))::text witness
FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id
LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id
LEFT JOIN upload_intents u ON u.id=coalesce(l.upload_intent_id,a.upload_id)
     AND u.company_id=s.company_id
WHERE l.id=$1 AND s.company_id=$2
"#;

fn owned(link: Option<&str>, joined: Option<&str>) -> bool {
    match (link, joined) {
        (None, None) => true,
        (Some(l), Some(a)) => l == a,
        _ => false,
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENT_CONTENT_UNAVAILABLE",
        "The native file reader is unavailable.",
    )
}

/// Composition supplies the current owning-record authority. It receives only
/// Files-owned facts and returns no request-derived grant.
pub trait AttachmentContentAuthority: Send + Sync {
    fn authorize<'a>(
        &'a self,
        c: &'a mut PgConnection,
        facts: &'a ContentFacts,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

pub struct PgContentPorts<A> {
    authority: A,
}

impl<A: AttachmentContentAuthority> PgContentPorts<A> {
    pub fn new(authority: A) -> Self {
        Self { authority }
    }
}

impl<A: AttachmentContentAuthority> AttachmentContentPorts<PgConnection> for PgContentPorts<A> {
    fn canonical_links<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        attachment_id: &'a str,
    ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
        Box::pin(async move {
            Ok(sqlx::query_scalar(CANONICAL_LINKS_SQL)
                .bind(attachment_id)
                .bind(company_id)
                .fetch_all(c)
                .await?)
        })
    }

    fn authorize<'a>(
        &'a self,
        c: &'a mut PgConnection,
        facts: &'a ContentFacts,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        self.authority.authorize(c, facts)
    }

    fn load<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        link_id: &'a str,
    ) -> PgWorkFuture<'a, Option<ContentFacts>, BusinessError> {
        Box::pin(async move {
            let row = sqlx::query(CONTENT_SQL)
                .bind(link_id)
                .bind(company_id)
                .fetch_optional(&mut *c)
                .await
                .map_err(|_| unavailable())?;
            let Some(row) = row else {
                return Ok(None);
            };
            let source_id: Option<String> = row.get("source_id");
            let joined_id: Option<String> = row.get("source_row_id");
            if !owned(source_id.as_deref(), joined_id.as_deref()) {
                return Ok(None);
            }
            Ok(Some(ContentFacts {
                link_id: row.get("id"),
                set_id: row.get("set_id"),
                company_id: row.get("company_id"),
                target_type: row.get("target_type"),
                target_id: row.get("target_id"),
                purpose_key: row.get("purpose_key"),
                component_kind: row.get("component_kind"),
                created_by: row.get("created_by"),
                link_state: row.get("link_state"),
                source_id,
                source_state: row.get("source_state"),
                scanned_at: row.get("scanned_at"),
                scanner_definition_at: row.get("scanner_definition_at"),
                revoked_at: row.get("revoked_at"),
                destroyed_at: row.get("destroyed_at"),
                original_name: row.get("original_name"),
                media_type: row.get("media_type"),
                bytes: row.get("bytes"),
                checksum_sha256: row.get("checksum_sha256"),
                object_key: row.get("object_key"),
                preview_object_key: row.get("preview_object_key"),
                preview_bytes: row.get("preview_bytes"),
                preview_checksum_sha256: row.get("preview_checksum_sha256"),
                preview_media_type: row.get("preview_media_type"),
            }))
        })
    }

    fn record_access<'a>(
        &'a self,
        c: &'a mut PgConnection,
        facts: &'a ContentFacts,
        user_id: &'a str,
        variant: &'static str,
        outcome: AttachmentContentAccess<'a>,
        now: i64,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let Some(attachment_id) = facts.source_id.as_deref() else {
                return Ok(());
            };
            let (outcome, reason) = match outcome {
                AttachmentContentAccess::Allowed => ("allowed", None),
                AttachmentContentAccess::Denied(reason) => ("denied", Some(reason)),
            };
            sqlx::query(ACCESS_EVENT_SQL)
                .bind(format!("attachment-access-{}", uuid::Uuid::new_v4()))
                .bind(facts.company_id.as_str())
                .bind(attachment_id)
                .bind(facts.link_id.as_str())
                .bind(user_id)
                .bind(variant)
                .bind(outcome)
                .bind(reason)
                .bind(now)
                .execute(&mut *c)
                .await?;
            Ok(())
        })
    }
}

#[derive(Eq, PartialEq)]
pub struct PrivateAttachmentReadSource {
    pub set_id: String,
    pub target_type: String,
    pub target_id: String,
    pub purpose_key: String,
    pub component_kind: String,
    pub component_ref: Option<String>,
    witness: String,
}

/// Observe private Files route, storage and scan state inside the unit whose
/// caller acquired the Files source leases. The opaque image stays in Rust.
pub async fn read_private_attachment_source(
    connection: &mut PgConnection,
    company: &CompanyId,
    link_id: &RecordId,
) -> Result<Option<PrivateAttachmentReadSource>, PgTransactionError<BusinessError>> {
    let row = sqlx::query(PRIVATE_SOURCE_SQL)
        .bind(link_id.as_str())
        .bind(company.as_str())
        .fetch_optional(connection)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let source_id: Option<String> = row.get("source_id");
    let joined_id: Option<String> = row.get("source_row_id");
    if !owned(source_id.as_deref(), joined_id.as_deref()) {
        return Ok(None);
    }
    Ok(Some(PrivateAttachmentReadSource {
        set_id: row.try_get("set_id")?,
        target_type: row.try_get("target_type")?,
        target_id: row.try_get("target_id")?,
        purpose_key: row.try_get("purpose_key")?,
        component_kind: row.try_get("component_kind")?,
        component_ref: row.try_get("component_ref")?,
        witness: row.try_get("witness")?,
    }))
}

#[derive(Eq, PartialEq)]
pub struct PrivateAttachmentDenialAudit {
    pub id: String,
    pub reason: Option<String>,
    witness: String,
}

/// Return only denial records for the actor and current linked attachment, to
/// verify the audit written during this same transaction before committing it.
pub async fn read_private_attachment_denial_audits(
    connection: &mut PgConnection,
    company: &CompanyId,
    actor: &UserId,
    link_id: &RecordId,
) -> Result<Vec<PrivateAttachmentDenialAudit>, PgTransactionError<BusinessError>> {
    let rows = sqlx::query(
        "SELECT event.id,event.reason,to_jsonb(event)::text witness
         FROM attachment_access_events event
         JOIN attachment_links link ON link.id=event.link_id AND link.attachment_id=event.attachment_id
         JOIN attachment_sets native_set ON native_set.id=link.set_id AND native_set.company_id=event.company_id
         WHERE event.company_id=$1 AND event.actor_id=$2 AND event.link_id=$3
           AND event.outcome='denied' AND event.variant IN ('original','preview')
         ORDER BY event.id",
    )
    .bind(company.as_str())
    .bind(actor.as_str())
    .bind(link_id.as_str())
    .fetch_all(connection)
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(PrivateAttachmentDenialAudit {
                id: row.try_get("id")?,
                reason: row.try_get("reason")?,
                witness: row.try_get("witness")?,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_link_source_without_owned_row() {
        assert!(owned(None, None));
        assert!(owned(Some("a-1"), Some("a-1")));
        assert!(!owned(Some("a-1"), None));
        assert!(!owned(None, Some("a-1")));
        assert!(!owned(Some("a-1"), Some("a-2")));
    }

    #[test]
    fn sql_scopes_source_to_set_company() {
        assert!(CONTENT_SQL.contains("a.id source_row_id"));
        assert!(CONTENT_SQL.contains("a.company_id=s.company_id"));
        assert!(CANONICAL_LINKS_SQL.contains(
            "JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id"
        ));
        assert!(PRIVATE_SOURCE_SQL.contains("l.attachment_id source_id"));
        assert!(PRIVATE_SOURCE_SQL.contains("a.id source_row_id"));
        assert!(PRIVATE_SOURCE_SQL.contains(
            "a.id=l.attachment_id AND a.company_id=s.company_id"
        ));
    }
}
