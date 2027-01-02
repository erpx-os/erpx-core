//! PostgreSQL adapter for the generic attachment link reuse.
//!
//! Files-owned relations only (`attachment_sets`, `attachment_links`,
//! `attachment_events`, `attachments`), with the exact retained native
//! statements: `RD_FILES_SET_BY_ID`, `RD_FILES_LINK_SOURCE_STATE`,
//! `RD_FILES_SET_BY_ID_FOR_UPDATE`, `RD_FILES_LINK_CAPTION`,
//! `RD_FILES_LINK_BY_ATTACHMENT`, `RD_FILES_DRAFT_LINK_COUNT`,
//! `RD_FILES_ADVISORY`, `SR_018`, `SR_019` (catalogued in
//! `domain/files_wave1b.rs`). Owning-record read/write authority and the
//! Leave lock are composition ports supplied through
//! [`AttachmentLinkAuthority`]; this adapter never opens, commits or
//! retries a transaction and refuses to run outside the caller's
//! serializable unit.
use crate::adapters::attachment_link_use_cases::{
    AttachmentLinkPorts, InsertLinkFacts, ReuseEvent,
};
use crate::domain::attachment_link::{LinkTargetSetRow, PriorLinkRow, SourceLinkRow};
use crate::domain::attachment_read::{AttachmentReader, AttachmentTarget, AttachmentTargetScope};
use erpx_platform_runtime_server::public::postgres::{
    PersistenceError, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Composition-owned authority for the reuse: owning-record read/write
/// authorization and the Leave row lock. The composition root binds the
/// current owner ports here; Files never reads another owner's table.
pub trait AttachmentLinkAuthority: Send + Sync {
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
    purpose_key,expected_target_version,classification,audience_json,max_files,state";

fn set_row(row: &sqlx::postgres::PgRow) -> Result<LinkTargetSetRow, Error> {
    Ok(LinkTargetSetRow {
        id: row.try_get("id")?,
        company_id: row.try_get("company_id")?,
        target_type: row.try_get("target_type")?,
        target_id: row.try_get("target_id")?,
        component_kind: row.try_get("component_kind")?,
        component_ref: row.try_get("component_ref")?,
        purpose_key: row.try_get("purpose_key")?,
        expected_target_version: row.try_get("expected_target_version")?,
        classification: row.try_get("classification")?,
        audience_json: row.try_get("audience_json")?,
        max_files: row.try_get("max_files")?,
        state: row.try_get("state")?,
    })
}

/// Files-owned PostgreSQL implementation of the link ports.
#[derive(Clone)]
pub struct PostgresAttachmentLink<A> {
    authority: A,
}
impl<A> PostgresAttachmentLink<A> {
    pub fn new(authority: A) -> Self {
        Self { authority }
    }
    pub fn authority(&self) -> &A {
        &self.authority
    }
}

impl<A: AttachmentLinkAuthority> AttachmentLinkPorts<PgConnection> for PostgresAttachmentLink<A> {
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
    ) -> PgWorkFuture<'a, Option<LinkTargetSetRow>, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // RD_FILES_SET_BY_ID (plus the persisted audience the audit embeds)
            let sql = format!("SELECT {SET_COLUMNS} FROM attachment_sets WHERE id=$1 AND company_id=$2");
            let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(id)
                .bind(company_id)
                .fetch_optional(&mut *c)
                .await?;
            row.as_ref().map(set_row).transpose()
        })
    }

    fn read_source_link<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        source_link_id: &'a str,
    ) -> PgWorkFuture<'a, Option<SourceLinkRow>, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // RD_FILES_LINK_SOURCE_STATE
            let row = sqlx::query(
                "SELECT l.state,l.attachment_id,s.company_id,s.target_type,s.target_id,\
                 s.component_kind,s.purpose_key,s.classification,s.audience_json,\
                 a.source_state,a.media_type,a.bytes \
                 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id \
                 JOIN attachments a ON a.id=l.attachment_id \
                 WHERE l.id=$1 AND s.company_id=$2 AND a.company_id=s.company_id",
            )
            .bind(source_link_id)
            .bind(company_id)
            .fetch_optional(&mut *c)
            .await?;
            match row {
                Some(row) => Ok(Some(SourceLinkRow {
                    company_id: row.try_get("company_id")?,
                    target_type: row.try_get("target_type")?,
                    target_id: row.try_get("target_id")?,
                    component_kind: row.try_get("component_kind")?,
                    purpose_key: row.try_get("purpose_key")?,
                    classification: row.try_get("classification")?,
                    audience_json: row.try_get("audience_json")?,
                    state: row.try_get("state")?,
                    attachment_id: row.try_get("attachment_id")?,
                    source_state: row.try_get("source_state")?,
                    media_type: row.try_get("media_type")?,
                    bytes: row.try_get("bytes")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn read_set_for_update<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        id: &'a str,
    ) -> PgWorkFuture<'a, Option<LinkTargetSetRow>, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // RD_FILES_SET_BY_ID_FOR_UPDATE
            let sql = format!(
                "SELECT {SET_COLUMNS} FROM attachment_sets WHERE id=$1 AND company_id=$2 FOR UPDATE"
            );
            let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(id)
                .bind(company_id)
                .fetch_optional(&mut *c)
                .await?;
            row.as_ref().map(set_row).transpose()
        })
    }

    fn read_prior_link<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        id: &'a str,
    ) -> PgWorkFuture<'a, Option<PriorLinkRow>, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // RD_FILES_LINK_CAPTION
            let row = sqlx::query(
                "SELECT l.set_id,l.attachment_id,l.caption FROM attachment_links l \
                 JOIN attachment_sets s ON s.id=l.set_id WHERE l.id=$1 AND s.company_id=$2",
            )
            .bind(id)
            .bind(company_id)
            .fetch_optional(&mut *c)
            .await?;
            match row {
                Some(row) => Ok(Some(PriorLinkRow {
                    set_id: row.try_get("set_id")?,
                    attachment_id: row.try_get("attachment_id")?,
                    caption: row.try_get("caption")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn read_link_by_attachment<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        set_id: &'a str,
        attachment_id: &'a str,
    ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // RD_FILES_LINK_BY_ATTACHMENT
            let row: Option<String> = sqlx::query_scalar(
                "SELECT l.id FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id \
                 WHERE l.set_id=$1 AND l.attachment_id=$2 AND s.company_id=$3 \
                 AND l.state IN ('draft','bound')",
            )
            .bind(set_id)
            .bind(attachment_id)
            .bind(company_id)
            .fetch_optional(&mut *c)
            .await?;
            Ok(row)
        })
    }

    fn draft_link_count<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        set_id: &'a str,
    ) -> PgWorkFuture<'a, i64, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // RD_FILES_DRAFT_LINK_COUNT
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id \
                 WHERE l.set_id=$1 AND s.company_id=$2 AND l.state IN ('draft','bound')",
            )
            .bind(set_id)
            .bind(company_id)
            .fetch_one(&mut *c)
            .await?;
            Ok(count)
        })
    }

    fn insert_link<'a>(
        &'a self,
        c: &'a mut PgConnection,
        facts: &'a InsertLinkFacts<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            let pair: Option<(String, String, Option<String>)> = sqlx::query_as(
                "SELECT s.company_id,s.state,a.company_id FROM attachment_sets s \
                 JOIN attachments a ON a.id=$2 WHERE s.id=$1",
            )
            .bind(facts.set_id)
            .bind(facts.attachment_id)
            .fetch_optional(&mut *c)
            .await?;
            let (set_company, set_state, attachment_company) = match pair {
                Some(pair) => pair,
                None => {
                    return Err(BusinessError::new(
                        erpx_platform_shared_server::public::FailureKind::Conflict,
                        "ATTACHMENT_SET_LOCKED",
                        "The target file set changed while it was being reviewed.",
                    )
                    .into());
                }
            };
            if attachment_company.as_deref() != Some(set_company.as_str()) {
                return Err(BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::Forbidden,
                    "ATTACHMENT_CROSS_COMPANY",
                    "Files cannot cross Companies.",
                )
                .into());
            }
            if set_state != "draft" {
                return Err(BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::Conflict,
                    "ATTACHMENT_SET_LOCKED",
                    "The target file set is closed.",
                )
                .into());
            }
            // SR_018
            let written = sqlx::query(
                "INSERT INTO attachment_links(id,set_id,attachment_id,caption,state,created_by,created_at,expires_at) \
                 VALUES($1,$2,$3,$4,'draft',$5,$6,$7)",
            )
            .bind(facts.id)
            .bind(facts.set_id)
            .bind(facts.attachment_id)
            .bind(facts.caption)
            .bind(facts.user_id)
            .bind(facts.now)
            .bind(facts.expires_at)
            .execute(&mut *c)
            .await?;
            if written.rows_affected() != 1 {
                return Err(BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::Conflict,
                    "ATTACHMENT_SET_LOCKED",
                    "The target file set changed while it was being reviewed.",
                )
                .into());
            }
            Ok(())
        })
    }

    fn insert_reuse_event<'a>(
        &'a self,
        c: &'a mut PgConnection,
        call: ReuseEvent<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        let ReuseEvent {
            event_id,
            company_id,
            attachment_id,
            link_id,
            set_id,
            user_id,
            details_json,
            now,
        } = call;
        Box::pin(async move {
            serializable_unit(c).await?;
            // SR_019
            let written = sqlx::query(
                "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,action,details_json,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
            )
            .bind(event_id)
            .bind(company_id)
            .bind(attachment_id)
            .bind(link_id)
            .bind(set_id)
            .bind(user_id)
            .bind("link.reused")
            .bind(details_json)
            .bind(now)
            .execute(&mut *c)
            .await?;
            if written.rows_affected() != 1 {
                return Err(BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::Conflict,
                    "ATTACHMENT_SET_LOCKED",
                    "The target file set changed while it was being reviewed.",
                )
                .into());
            }
            Ok(())
        })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::attachment_link_use_cases::InsertLinkFacts;

    struct Deny;

    fn denied<T: Send + 'static>() -> PgWorkFuture<'static, T, BusinessError> {
        Box::pin(async {
            Err(PgTransactionError::Business(BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::Unavailable,
                "ATTACHMENT_OWNER_UNAVAILABLE",
                "File evidence ownership is unavailable.",
            )))
        })
    }

    impl AttachmentLinkAuthority for Deny {
        fn authorize_read<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _reader: &'a AttachmentReader,
            _target: &'a AttachmentTarget<'a>,
        ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
            denied()
        }

        fn authorize_write<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _reader: &'a AttachmentReader,
            _target: &'a AttachmentTarget<'a>,
        ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
            denied()
        }

        fn lock_leave_mutation<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _reader: &'a AttachmentReader,
            _target: &'a AttachmentTarget<'a>,
            _expected_target_version: i64,
        ) -> PgWorkFuture<'a, Option<AttachmentTargetScope>, BusinessError> {
            denied()
        }
    }

    fn facts<'a>(id: &'a str, attachment_id: &'a str) -> InsertLinkFacts<'a> {
        InsertLinkFacts {
            id,
            set_id: "set-1",
            attachment_id,
            caption: None,
            user_id: "user-1",
            now: 10,
            expires_at: 20,
        }
    }

    fn set_facts<'a>(id: &'a str, set_id: &'a str, attachment_id: &'a str) -> InsertLinkFacts<'a> {
        InsertLinkFacts {
            set_id,
            ..facts(id, attachment_id)
        }
    }

    #[tokio::test]
    async fn insert_link_rejects_cross_company_attachment() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(1, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            sqlx::raw_sql(sqlx::AssertSqlSafe(
                "CREATE TABLE attachment_sets(id text PRIMARY KEY,company_id text,state text);\
                 CREATE TABLE attachments(id text PRIMARY KEY,company_id text);\
                 CREATE TABLE attachment_links(id text PRIMARY KEY,set_id text,attachment_id text,caption text,state text,created_by text,created_at bigint,expires_at bigint);\
                 INSERT INTO attachment_sets VALUES('set-1','company-1','draft');\
                 INSERT INTO attachment_sets VALUES('set-2','company-1','bound');\
                 INSERT INTO attachments VALUES('att-1','company-2');\
                 INSERT INTO attachments VALUES('att-2','company-1')",
            ))
            .execute(&mut *connection)
            .await
            .unwrap();
            let ports = PostgresAttachmentLink::new(Deny);
            let mut tx = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let error = ports
                .insert_link(&mut *tx, &facts("link-x", "att-1"))
                .await
                .unwrap_err();
            let PgTransactionError::Business(error) = error else {
                panic!("business refusal expected");
            };
            assert_eq!(error.code, "ATTACHMENT_CROSS_COMPANY");
            tx.rollback().await.unwrap();
            let mut tx = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let error = ports
                .insert_link(&mut *tx, &set_facts("link-bound", "set-2", "att-2"))
                .await
                .unwrap_err();
            let PgTransactionError::Business(error) = error else {
                panic!("business refusal expected");
            };
            assert_eq!(error.code, "ATTACHMENT_SET_LOCKED");
            tx.rollback().await.unwrap();
            let mut tx = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            ports
                .insert_link(&mut *tx, &facts("link-ok", "att-2"))
                .await
                .unwrap();
            tx.commit().await.unwrap();
            let count: i64 =
                sqlx::query_scalar("SELECT count(*) FROM attachment_links WHERE id='link-ok'")
                    .fetch_one(&mut *connection)
                    .await
                    .unwrap();
            assert_eq!(count, 1);
            let count: i64 =
                sqlx::query_scalar("SELECT count(*) FROM attachment_links WHERE id='link-x'")
                    .fetch_one(&mut *connection)
                    .await
                    .unwrap();
            assert_eq!(count, 0);
        })
        .await;
    }
}
