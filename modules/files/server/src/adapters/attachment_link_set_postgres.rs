//! PostgreSQL adapter for the generic attachment links-by-set read.
//!
//! Only Files-owned relations are read (`attachment_sets`, `attachment_links`,
//! `attachments`, `upload_intents`). The owning record's authority is supplied
//! by composition on the caller's connection; this adapter never reads
//! another owner's table and never opens, commits or retries a transaction.
use crate::adapters::attachment_link_set_use_cases::{LinkSetPorts, LinkSetTargetFacts};
use crate::adapters::attachment_read_use_cases::AttachmentTargetAuthority;
use crate::adapters::native_r3_link_set::{LINKS_BY_SET_SQL, LinkRow, MAX_LINKS, MAX_RESPONSE_BYTES};
use crate::domain::attachment_read::{AttachmentReader, AttachmentTarget, AttachmentTargetScope};
use erpx_platform_runtime_server::public::postgres::{
    PersistenceError, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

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

/// Exact Company-scoped set facts for authorization and draft visibility.
/// `$1` = set id, `$2` = company id.
pub const SET_TARGET_SQL: &str = r#"
SELECT s.target_type, s.target_id, s.purpose_key, s.component_kind, s.state, s.created_by
FROM attachment_sets s
WHERE s.id=$1 AND s.company_id=$2
"#;

fn invalid_projection() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENT_READ_INVALID",
        "The file metadata could not be read safely.",
    )
}

/// Parse the bounded links image. `None` means the serialized image exceeded
/// the byte bound in SQL, so it must never be mistaken for an empty set.
pub fn parse_links(value: Option<serde_json::Value>) -> Result<Vec<LinkRow>, BusinessError> {
    let value = value.ok_or_else(invalid_projection)?;
    let rows = serde_json::from_value::<Vec<LinkRow>>(value).map_err(|_| invalid_projection())?;
    if rows.len() > MAX_LINKS {
        return Err(invalid_projection());
    }
    Ok(rows)
}

/// Files SQL ports over the composition-owned target authority. The authority
/// is borrowed for one caller's transaction, exactly as the list read builds
/// its authority from the verified work context.
pub struct LinkSetPostgres<'a> {
    authority: &'a dyn AttachmentTargetAuthority,
}

impl<'a> LinkSetPostgres<'a> {
    pub fn new(authority: &'a dyn AttachmentTargetAuthority) -> Self {
        Self { authority }
    }
}

impl LinkSetPorts for LinkSetPostgres<'_> {
    fn authorize_target<'b>(
        &'b self,
        c: &'b mut PgConnection,
        reader: &'b AttachmentReader,
        target: &'b AttachmentTarget<'b>,
    ) -> PgWorkFuture<'b, AttachmentTargetScope, BusinessError> {
        self.authority.authorize_read(c, reader, target)
    }

    fn read_target<'b>(
        &'b self,
        c: &'b mut PgConnection,
        company_id: &'b str,
        set_id: &'b str,
    ) -> PgWorkFuture<'b, Option<LinkSetTargetFacts>, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            type TargetRow = (String, String, String, String, String, String);
            let row: Option<TargetRow> = sqlx::query_as(SET_TARGET_SQL)
                    .bind(set_id)
                    .bind(company_id)
                    .fetch_optional(c)
                    .await?;
            Ok(row.map(
                |(target_type, target_id, purpose_key, component_kind, state, created_by)| {
                    LinkSetTargetFacts {
                        target_type,
                        target_id,
                        purpose_key,
                        component_kind,
                        state,
                        created_by,
                    }
                },
            ))
        })
    }

    fn list_links<'b>(
        &'b self,
        c: &'b mut PgConnection,
        company_id: &'b str,
        set_id: &'b str,
    ) -> PgWorkFuture<'b, Vec<LinkRow>, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            let value: Option<serde_json::Value> = sqlx::query_scalar(LINKS_BY_SET_SQL)
                .bind(set_id)
                .bind(company_id)
                .bind(MAX_RESPONSE_BYTES as i64)
                .bind((MAX_LINKS + 1) as i64)
                .fetch_one(&mut *c)
                .await?;
            parse_links(value).map_err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business)
        })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;

    struct Deny;

    impl AttachmentTargetAuthority for Deny {
        fn authorize_read<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _reader: &'a AttachmentReader,
            _target: &'a AttachmentTarget<'a>,
        ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "ATTACHMENT_OWNER_UNAVAILABLE",
                    "File evidence ownership is unavailable.",
                )
                .into())
            })
        }
    }

    fn code(error: &PgTransactionError<BusinessError>) -> &str {
        match error {
            PgTransactionError::Persistence(error) => &error.code,
            PgTransactionError::Business(_) => "BUSINESS",
        }
    }

    fn value() -> serde_json::Value {
        serde_json::json!([{
            "id": "l1",
            "sourceId": "src-l1",
            "filename": "a.pdf",
            "mediaType": "application/pdf",
            "bytes": 10,
            "sourceState": "available",
            "linkState": "bound",
            "caption": null,
            "previewAvailable": false,
            "createdAt": 1,
            "expiresAt": 2,
            "boundAt": 1
        }])
    }

    #[test]
    fn parses_exact_link_rows() {
        let rows = parse_links(Some(value())).expect("rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "l1");
        assert_eq!(rows[0].source_id.as_deref(), Some("src-l1"));
        assert!(parse_links(Some(serde_json::json!([])))
            .expect("empty")
            .is_empty());
    }

    #[test]
    fn fails_closed_on_oversized_malformed_and_over_limit_images() {
        assert_eq!(parse_links(None).unwrap_err().code, "ATTACHMENT_READ_INVALID");
        assert_eq!(
            parse_links(Some(serde_json::json!([{"id": 1}])))
                .unwrap_err()
                .code,
            "ATTACHMENT_READ_INVALID"
        );
        let template = value()[0].clone();
        let big: Vec<serde_json::Value> = (0..MAX_LINKS + 1)
            .map(|i| {
                let mut one = template.clone();
                one["id"] = serde_json::json!(format!("l{i}"));
                one
            })
            .collect();
        assert_eq!(
            parse_links(Some(serde_json::Value::Array(big)))
                .unwrap_err()
                .code,
            "ATTACHMENT_READ_INVALID"
        );
    }

    #[tokio::test]
    async fn target_and_links_require_the_serializable_unit() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(1, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            sqlx::raw_sql(sqlx::AssertSqlSafe(
                "CREATE TABLE attachment_sets(id text PRIMARY KEY,company_id text,target_type text,target_id text,purpose_key text,component_kind text,state text,created_by text)",
            ))
            .execute(&mut *connection)
            .await
            .unwrap();
            let ports = LinkSetPostgres::new(&Deny);
            let txless = ports
                .read_target(&mut connection, "co-1", "set-1")
                .await
                .unwrap_err();
            assert_eq!(code(&txless), "FILES_TRANSACTION_REQUIRED");
            let txless_links = ports
                .list_links(&mut connection, "co-1", "set-1")
                .await
                .unwrap_err();
            assert_eq!(code(&txless_links), "FILES_TRANSACTION_REQUIRED");
            let mut tx = connection.begin().await.unwrap();
            let read_committed = ports
                .read_target(&mut *tx, "co-1", "set-1")
                .await
                .unwrap_err();
            assert_eq!(code(&read_committed), "FILES_SERIALIZABLE_REQUIRED");
            tx.rollback().await.unwrap();
            let mut tx = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            assert_eq!(
                ports.read_target(&mut *tx, "co-1", "set-1").await.unwrap(),
                None
            );
            tx.commit().await.unwrap();
        })
        .await;
    }

    #[test]
    fn target_sql_is_exact_company_scoped() {
        assert!(SET_TARGET_SQL.contains("s.id=$1 AND s.company_id=$2"));
        assert!(SET_TARGET_SQL.contains("FROM attachment_sets s"));
        assert!(LINKS_BY_SET_SQL.contains("s.company_id=$2"));
    }
}
