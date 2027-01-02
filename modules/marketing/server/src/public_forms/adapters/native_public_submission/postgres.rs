//! PostgreSQL unit for the native anonymous public-form submission.
//!
//! Executes only on the caller's serializable connection (composition owns
//! the transaction and the same-unit purchase witness; this unit never
//! commits). Writes reuse the registered owner statements `marketing_stmt_1`
//! .. `marketing_stmt_4` from the retired TS writer. Reads are the exact
//! retired predicates: active form source, lane-40 public receipt (company
//! from the joined candidate), form-content row, the Files owner's approved
//! creative predicate, the Organization receiving-branch statement and the
//! campaign-exists point read. Cross-owner tables are read, never written.
use super::application::{Receipt, Request, StoredReceipt, Unit, UnitFuture, submit};
use super::domain::{self, Body, Form, Refs, consent_evidence, unavailable};
use crate::native::adapters::native_command_sql::statement;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{PgConnection, Row};

type E = BusinessError;

fn stmt(kind: &str) -> Result<&'static str, E> {
    statement(kind).map(|s| s.sql).ok_or_else(unavailable)
}

/// Active-form source read (retired `active-form-public`), plus status so
/// the application can re-derive the current approved revision in-unit.
const FORM_SQL: &str = "SELECT id::text AS id,company_id::text AS company_id,version::bigint AS version,status::text AS status,configuration_json::text AS configuration_json FROM marketing_assets WHERE id=$1 AND kind='form' AND status='active'";

/// Lane-40 public receipt: company comes from the joined candidate.
const RECEIPT_SQL: &str = "SELECT (jsonb_build_object('request_hash',receipt.request_hash,'candidate_id',receipt.candidate_id,'company_id',candidate.company_id))::text AS value FROM marketing_public_receipts receipt JOIN marketing_lead_candidates candidate ON candidate.id=receipt.candidate_id WHERE receipt.key=$2 AND candidate.company_id=$1";

const CONTENT_SQL: &str = "SELECT EXISTS(SELECT 1 FROM marketing_assets a WHERE a.id=$2 AND a.company_id=$1 AND a.version=$3 AND a.kind='content' AND a.status='active')";

/// Files owner's approved-creative predicate (`RD_FILES_MARKETING_CREATIVE`):
/// bound link/set/attachment, approved publication for the exact content asset.
const MEDIA_SQL: &str = "SELECT EXISTS(SELECT 1 FROM attachment_publications p JOIN attachment_links l ON l.id=p.source_link_id AND l.state='bound' JOIN attachment_sets s ON s.id=l.set_id AND s.company_id=p.company_id AND s.state='bound' JOIN attachments a ON a.id=l.attachment_id AND a.company_id=p.company_id AND a.source_state='available' WHERE p.id=$1 AND p.company_id=$2 AND p.state='approved' AND p.target_type='marketing_asset' AND p.target_id=$3 AND s.target_type=p.target_type AND s.target_id=p.target_id AND s.purpose_key='creative')";

/// Organization owner's receiving-branch statement (exact retired SQL).
const BRANCH_SQL: &str = "SELECT id::text AS id FROM organization_nodes WHERE company_id=$1 AND kind IN ('branch','headquarters') AND status='active' ORDER BY id LIMIT 1";

const CAMPAIGN_SQL: &str =
    "SELECT EXISTS(SELECT 1 FROM marketing_campaigns WHERE id=$1 AND company_id=$2)";

const CLEAR_SQL: &str = "DELETE FROM command_assertions WHERE command_id=$1";

pub struct PgUnit<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgUnit<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }
}

fn text(row: &sqlx::postgres::PgRow, key: &str) -> Result<String, E> {
    row.try_get::<Option<String>, _>(key)
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)
}

impl Unit for PgUnit<'_> {
    fn form<'a>(&'a mut self, form_id: &'a str) -> UnitFuture<'a, Option<Form>> {
        Box::pin(async move {
            let row = sqlx::query(FORM_SQL)
                .bind(form_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            row.map(|row| {
                Ok::<_, E>(Form {
                    id: text(&row, "id")?,
                    company_id: text(&row, "company_id")?,
                    version: row
                        .try_get::<Option<i64>, _>("version")
                        .map_err(|_| unavailable())?
                        .ok_or_else(unavailable)?,
                    status: text(&row, "status")?,
                    configuration_json: text(&row, "configuration_json")?,
                })
            })
            .transpose()
        })
    }

    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
        company_id: &'a str,
    ) -> UnitFuture<'a, Option<StoredReceipt>> {
        Box::pin(async move {
            let raw = sqlx::query_scalar::<_, String>(RECEIPT_SQL)
                .bind(company_id)
                .bind(key)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            raw.map(|raw| {
                let value: serde_json::Value =
                    serde_json::from_str(&raw).map_err(|_| unavailable())?;
                Ok::<_, E>(StoredReceipt {
                    request_hash: value
                        .get("request_hash")
                        .and_then(serde_json::Value::as_str)
                        .filter(|s| s.chars().count() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                        .ok_or_else(unavailable)?
                        .to_owned(),
                    candidate_id: value
                        .get("candidate_id")
                        .and_then(serde_json::Value::as_str)
                        .filter(|s| domain::valid_id(s))
                        .ok_or_else(unavailable)?
                        .to_owned(),
                })
            })
            .transpose()
        })
    }

    fn presentation_ready<'a>(
        &'a mut self,
        company_id: &'a str,
        refs: &'a Refs,
    ) -> UnitFuture<'a, bool> {
        Box::pin(async move {
            if let Some((asset_id, version)) = &refs.content {
                let ready = sqlx::query_scalar::<_, bool>(CONTENT_SQL)
                    .bind(company_id)
                    .bind(asset_id)
                    .bind(*version)
                    .fetch_one(&mut *self.connection)
                    .await
                    .map_err(|_| unavailable())?;
                if !ready {
                    return Ok(false);
                }
            }
            if let Some(publication) = &refs.media {
                let (asset_id, _) = refs.content.as_ref().ok_or_else(domain::not_ready)?;
                let ready = sqlx::query_scalar::<_, bool>(MEDIA_SQL)
                    .bind(publication)
                    .bind(company_id)
                    .bind(asset_id)
                    .fetch_one(&mut *self.connection)
                    .await
                    .map_err(|_| unavailable())?;
                if !ready {
                    return Ok(false);
                }
            }
            Ok(true)
        })
    }

    fn rate_count<'a>(&'a mut self, rate_key: &'a str, bucket: i64) -> UnitFuture<'a, i64> {
        Box::pin(async move {
            let count = sqlx::query_scalar::<_, i64>(stmt("marketing_stmt_1")?)
                .bind(rate_key)
                .bind(bucket)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(count)
        })
    }

    fn branch<'a>(&'a mut self, company_id: &'a str) -> UnitFuture<'a, Option<String>> {
        Box::pin(async move {
            sqlx::query_scalar::<_, String>(BRANCH_SQL)
                .bind(company_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())
        })
    }

    fn campaign_exists<'a>(
        &'a mut self,
        campaign_id: &'a str,
        company_id: &'a str,
    ) -> UnitFuture<'a, bool> {
        Box::pin(async move {
            sqlx::query_scalar::<_, bool>(CAMPAIGN_SQL)
                .bind(campaign_id)
                .bind(company_id)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())
        })
    }

    fn candidate_id<'a>(&'a mut self) -> UnitFuture<'a, String> {
        Box::pin(async move {
            let id = sqlx::query_scalar::<_, String>(
                "SELECT 'marketing-candidate-'||gen_random_uuid()::text",
            )
            .fetch_one(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
            Ok(id)
        })
    }

    fn insert_candidate<'a>(
        &'a mut self,
        id: &'a str,
        form: &'a Form,
        body: &'a Body,
        branch_id: &'a str,
        attribution: &'a str,
        now_ms: i64,
    ) -> UnitFuture<'a, ()> {
        Box::pin(async move {
            sqlx::query(stmt("marketing_stmt_2")?)
                .bind(id)
                .bind(&form.company_id)
                .bind(branch_id)
                .bind(None::<&str>)
                .bind(&form.id)
                .bind(form.version)
                .bind(&body.contact_name)
                .bind(&body.contact_detail)
                .bind(consent_evidence(now_ms))
                .bind(attribution)
                .bind(&body.brief)
                .bind(now_ms)
                .bind(now_ms)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }

    fn insert_engagement<'a>(
        &'a mut self,
        id: &'a str,
        form: &'a Form,
        now_ms: i64,
    ) -> UnitFuture<'a, ()> {
        Box::pin(async move {
            sqlx::query(stmt("marketing_stmt_3")?)
                .bind(format!("marketing-engagement-{id}"))
                .bind(id)
                .bind(format!(
                    "Form {} version {}; consent accepted",
                    form.id, form.version
                ))
                .bind(now_ms)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }

    fn retain_receipt<'a>(
        &'a mut self,
        key: &'a str,
        request_hash: &'a str,
        candidate_id: &'a str,
        now_ms: i64,
    ) -> UnitFuture<'a, ()> {
        Box::pin(async move {
            sqlx::query(stmt("marketing_stmt_4")?)
                .bind(key)
                .bind(request_hash)
                .bind(candidate_id)
                .bind(now_ms)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }

    fn clear_assertions<'a>(&'a mut self, key: &'a str) -> UnitFuture<'a, ()> {
        Box::pin(async move {
            sqlx::query(CLEAR_SQL)
                .bind(key)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }

    fn digest<'a>(&'a mut self, value: &'a str) -> UnitFuture<'a, String> {
        Box::pin(async move {
            sqlx::query_scalar::<_, String>("SELECT encode(sha256(convert_to($1,'UTF8')),'hex')")
                .bind(value)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())
        })
    }
}

/// Run the submission on a caller-owned connection. Composition wraps this
/// in its serializable Holding transaction with the purchase witness
/// (new-work admission before, replay/history admission on receipt replay,
/// revalidation after) mirroring the other Marketing commands.
pub async fn submit_on_connection(
    connection: &mut PgConnection,
    request: &Request,
    now_ms: i64,
) -> Result<Receipt, E> {
    submit(&mut PgUnit::new(connection), request, now_ms).await
}

/// Pool-backed owner backend for the HTTP router. The lead must compose the
/// purchase witness around `submit_on_connection` before mounting this in
/// production traffic; this backend alone performs no package admission.
#[derive(Clone)]
pub struct PgBackend {
    pool: DatabasePool,
}

impl PgBackend {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl super::http::Backend for PgBackend {
    fn submit<'a>(
        &'a self,
        request: super::http::SubmissionRequest<'a>,
    ) -> super::http::SubmissionFuture<'a> {
        Box::pin(async move {
            let application = Request {
                form_id: request.form_id.to_owned(),
                versioned: request.versioned,
                key: request.key.to_owned(),
                ip: request.ip.to_owned(),
                body: request.body.clone(),
            };
            let now_ms = request.now_ms;
            PgUnitOfWork::new(self.pool.clone())
                .run::<_, E, _>(TransactionOptions::default(), move |connection| {
                    let application = application.clone();
                    Box::pin(async move {
                        submit_on_connection(connection, &application, now_ms)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => unavailable(),
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered_write_statements_keep_retired_binds() {
        assert_eq!(statement("marketing_stmt_1").unwrap().bind_count, 2);
        assert_eq!(statement("marketing_stmt_2").unwrap().bind_count, 13);
        assert_eq!(statement("marketing_stmt_3").unwrap().bind_count, 4);
        assert_eq!(statement("marketing_stmt_4").unwrap().bind_count, 4);
        assert!(FORM_SQL.contains("kind='form'"));
        assert!(FORM_SQL.contains("status='active'"));
        assert!(RECEIPT_SQL.contains("candidate.company_id=$1"));
        assert!(MEDIA_SQL.contains("purpose_key='creative'"));
        assert!(BRANCH_SQL.contains("kind IN ('branch','headquarters')"));
    }
}
