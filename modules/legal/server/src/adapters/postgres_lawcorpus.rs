//! PostgreSQL adapter for the native Legal law-corpus commands.
//!
//! One caller-supplied serializable Holding transaction. The adapter takes
//! the retained item guards (advisory locks, preparation-only for Company
//! law work, settings enabled, no executing/completed destruction, visible
//! item at the expected version), re-checks each staged corpus guard, and
//! writes receipt, audit, outbox, item version advance and event in that
//! same unit. Statement and guard SQL mirror the retained collaboration
//! statement kinds and frozen guard plans exactly.
use crate::application::lawcorpus::{
    LawApplicabilityRow, LawCorpusError, LawCorpusFuture, LawDocumentRow, LawItemRow, LawReviewRow,
    LegalLawCorpusPorts, execute_lawcorpus_command,
};
use crate::domain::{
    auxiliary::LegalAuxiliaryActor, legal_lawcorpus::LawChunk, legal_records::sha256_hex,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, FailureKind, IdentifierSource, RecordId,
};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

pub struct PgLegalLawCorpus<'c> {
    connection: &'c mut PgConnection,
    item_id: Option<String>,
}

impl<'c> PgLegalLawCorpus<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self {
            connection,
            item_id: None,
        }
    }

    pub fn connection(&mut self) -> &mut PgConnection {
        self.connection
    }

    async fn ready(&mut self) -> Result<(), LawCorpusError> {
        require_transaction(self.connection).await
    }
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn guard_failed() -> LawCorpusError {
    conflict(
        "LEGAL_VERSION_CONFLICT",
        "The Legal record changed. Refresh before saving.",
    )
    .into()
}

fn short_hash(value: &str) -> String {
    sha256_hex(value.as_bytes())[..32].to_owned()
}

async fn require_transaction(connection: &mut PgConnection) -> Result<(), LawCorpusError> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("LEGAL_OWNER_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("LEGAL_SERIALIZABLE_TRANSACTION_REQUIRED").into());
    }
    Ok(())
}

async fn company_lock_sql(
    connection: &mut PgConnection,
    company: &str,
) -> Result<(), LawCorpusError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("legal:{company}"))
        .execute(connection)
        .await?;
    Ok(())
}

impl LegalLawCorpusPorts for PgLegalLawCorpus<'_> {
    fn replay<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        _raw: &'a Value,
    ) -> LawCorpusFuture<'a, Option<Value>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT operation,actor_id,record_id,request_hash,authority_json,result_json \
                 FROM command_receipts WHERE command_id=$1 FOR UPDATE",
            )
            .bind(key.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else { return Ok(None) };
            if !crate::adapters::postgres_operations::receipt_matches(
                &row,
                actor,
                request_hash,
                operation,
                aggregate,
            ) {
                return Err(conflict(
                    "IDEMPOTENCY_CONFLICT",
                    "This command key belongs to a different request.",
                )
                .into());
            }
            let raw: Option<String> = row.try_get("result_json")?;
            raw.and_then(|value| serde_json::from_str(&value).ok())
                .map(Some)
                .ok_or_else(|| {
                    conflict(
                        "IDEMPOTENCY_CONFLICT",
                        "The retained result is unavailable.",
                    )
                    .into()
                })
        })
    }

    fn item<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
    ) -> LawCorpusFuture<'a, Option<LawItemRow>> {
        Box::pin(async move {
            self.ready().await?;
            let sql = format!(
                "SELECT i.state,i.kind,i.version::bigint version FROM legal_items i \
                 WHERE i.id=$5 AND {}",
                crate::domain::auxiliary::visibility_for(actor, "i")
            );
            let row = sqlx::query(AssertSqlSafe(sql.as_str()))
                .bind(actor.company_id.as_str())
                .bind(actor.branch_id.as_ref().map(|value| value.as_str()))
                .bind(actor.department_id.as_ref().map(|value| value.as_str()))
                .bind(actor.user_id.as_str())
                .bind(id)
                .fetch_optional(&mut *self.connection)
                .await?;
            let Some(row) = row else { return Ok(None) };
            Ok(Some(LawItemRow {
                kind: row.try_get("kind")?,
                state: row.try_get("state")?,
                version: row.try_get("version")?,
            }))
        })
    }

    fn guard_changes<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        item_id: &'a str,
        expected_version: i64,
        edit: bool,
        preparation: bool,
    ) -> LawCorpusFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            // Retained guard order: files advisory, company advisory, then
            // the preparation-only guard for Company law work by a manager
            // (the PMS production-feature guard is composition-owned and
            // not replicated here), destruction, settings, visible-current.
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('legal-files',0))")
                .execute(&mut *self.connection)
                .await?;
            company_lock_sql(self.connection, actor.company_id.as_str()).await?;
            if preparation && actor.company_scoped() && actor.can("legal.manage") {
                let prepared = sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT 1 FROM legal_items WHERE id=$1 \
                     AND kind IN ('rule','template'))",
                )
                .bind(item_id)
                .fetch_one(&mut *self.connection)
                .await?;
                if !prepared {
                    return Err(guard_failed());
                }
            }
            let destroyed = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_destructions WHERE item_id=$1 \
                 AND state IN ('executing','completed'))",
            )
            .bind(item_id)
            .fetch_one(&mut *self.connection)
            .await?;
            if destroyed {
                return Err(guard_failed());
            }
            let enabled = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_settings WHERE company_id=$1 AND enabled=true)",
            )
            .bind(actor.company_id.as_str())
            .fetch_one(&mut *self.connection)
            .await?;
            if !enabled {
                return Err(conflict(
                    "LEGAL_DISABLED",
                    "Legal is read-only until enabled for this Company.",
                )
                .into());
            }
            let edit_sql = if edit {
                " AND EXISTS(SELECT 1 FROM legal_members em WHERE em.item_id=i.id AND em.user_id=$7)"
            } else {
                ""
            };
            let sql = format!(
                "SELECT EXISTS(SELECT 1 FROM legal_items i WHERE i.id=$5 AND i.version=$6 \
                 AND {}{edit_sql})",
                crate::domain::auxiliary::visibility_for(actor, "i")
            );
            let mut query = sqlx::query(AssertSqlSafe(sql.as_str()))
                .bind(actor.company_id.as_str())
                .bind(actor.branch_id.as_ref().map(|value| value.as_str()))
                .bind(actor.department_id.as_ref().map(|value| value.as_str()))
                .bind(actor.user_id.as_str())
                .bind(item_id)
                .bind(i32::try_from(expected_version).unwrap_or(i32::MAX));
            if edit {
                query = query.bind(actor.user_id.as_str());
            }
            let visible: bool = query.fetch_one(&mut *self.connection).await?.try_get(0)?;
            if !visible {
                return Err(guard_failed());
            }
            self.item_id = Some(item_id.to_owned());
            Ok(())
        })
    }

    fn source_document<'a>(
        &'a mut self,
        document_id: &'a str,
    ) -> LawCorpusFuture<'a, Option<LawDocumentRow>> {
        Box::pin(async move {
            self.ready().await?;
            let Some(item_id) = self.item_id.clone() else {
                return Ok(None);
            };
            let row = sqlx::query(
                "SELECT id,item_id,checksum,media_type,attachment_link_id,object_key \
                 FROM legal_documents WHERE id=$1 AND item_id=$2",
            )
            .bind(document_id)
            .bind(item_id.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else { return Ok(None) };
            let document = LawDocumentRow {
                id: row.try_get("id")?,
                item_id: row.try_get("item_id")?,
                checksum: row.try_get("checksum")?,
                media_type: row.try_get("media_type")?,
                attachment_link_id: row.try_get("attachment_link_id")?,
                object_key: row.try_get("object_key")?,
            };
            // Retained document-access failures: disposed content stays
            // gone (410 in TypeScript; Conflict here), executing
            // destruction freezes reads.
            let disposed = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_disposals WHERE document_id=$1)",
            )
            .bind(document_id)
            .fetch_one(&mut *self.connection)
            .await?;
            if disposed {
                return Err(conflict(
                    "LEGAL_DOCUMENT_DISPOSED",
                    "Document content was destroyed under an approved retention policy. Metadata and destruction evidence remain.",
                )
                .into());
            }
            let destroying = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_destructions WHERE item_id=$1 \
                 AND state='executing')",
            )
            .bind(document.item_id.as_str())
            .fetch_one(&mut *self.connection)
            .await?;
            if destroying {
                return Err(conflict(
                    "LEGAL_RETENTION_FROZEN",
                    "Document retention is in progress. Review or resume the preserved manifest before reading content.",
                )
                .into());
            }
            Ok(Some(document))
        })
    }

    fn clean_source_link<'a>(
        &'a mut self,
        attachment_link_id: Option<&'a str>,
        company: &'a str,
        checksum: &'a str,
    ) -> LawCorpusFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            // Files-owner `RD_LEGAL_CORPUS_SOURCE_LINK` fact, verbatim.
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM attachment_links l \
                 JOIN attachments f ON f.id=l.attachment_id \
                 WHERE l.id=$1 AND l.state='bound' AND f.company_id=$2 \
                 AND f.source_state='available' AND f.revoked_at IS NULL \
                 AND f.checksum_sha256=$3)",
            )
            .bind(attachment_link_id)
            .bind(company)
            .bind(checksum)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(LawCorpusError::from)
        })
    }

    fn corpus_source_guard<'a>(
        &'a mut self,
        document_id: &'a str,
        item_id: &'a str,
        company: &'a str,
        checksum: &'a str,
    ) -> LawCorpusFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            // Frozen `legal_guard_corpus_source_clean` condition.
            let clean = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_documents d \
                 JOIN legal_items i ON i.id=d.item_id \
                 WHERE d.id=$1 AND d.item_id=$2 AND i.company_id=$3 AND d.checksum=$4 \
                 AND NOT EXISTS(SELECT 1 FROM legal_disposals x WHERE x.document_id=d.id) \
                 AND (d.object_key IS NULL OR EXISTS(SELECT 1 FROM attachment_links l \
                   JOIN attachments f ON f.id=l.attachment_id \
                   WHERE l.id=d.attachment_link_id AND l.state='bound' \
                   AND f.company_id=i.company_id AND f.source_state='available' \
                   AND f.revoked_at IS NULL AND f.checksum_sha256=d.checksum)))",
            )
            .bind(document_id)
            .bind(item_id)
            .bind(company)
            .bind(checksum)
            .fetch_one(&mut *self.connection)
            .await?;
            if clean { Ok(()) } else { Err(guard_failed()) }
        })
    }

    fn inspection_result<'a>(
        &'a mut self,
        inspection_id: &'a str,
        document_id: &'a str,
    ) -> LawCorpusFuture<'a, Option<String>> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query_scalar::<_, String>(
                "SELECT result_json::text FROM legal_document_inspections \
                 WHERE id=$1 AND document_id=$2 AND kind='ocr'",
            )
            .bind(inspection_id)
            .bind(document_id)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(LawCorpusError::from)
        })
    }

    fn register_source<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a str,
        item_id: &'a str,
        title: &'a str,
        source_url: &'a str,
        now: i64,
    ) -> LawCorpusFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO legal_law_sources(id,company_id,rule_id,title,source_url,created_by,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7)",
            )
            .bind(key)
            .bind(actor.company_id.as_str())
            .bind(item_id)
            .bind(title)
            .bind(source_url)
            .bind(actor.user_id.as_str())
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn registered_source<'a>(
        &'a mut self,
        source_id: &'a str,
        item_id: &'a str,
        company: &'a str,
    ) -> LawCorpusFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_law_sources \
                 WHERE id=$1 AND rule_id=$2 AND company_id=$3 AND state='active')",
            )
            .bind(source_id)
            .bind(item_id)
            .bind(company)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(LawCorpusError::from)
        })
    }

    fn pending_check<'a>(
        &'a mut self,
        check_id: &'a str,
        source_id: &'a str,
        company: &'a str,
        checksum: &'a str,
    ) -> LawCorpusFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_law_source_checks \
                 WHERE id=$1 AND source_id=$2 AND company_id=$3 \
                 AND state='pending_review' AND checksum=$4 \
                 AND candidate_revision_id IS NULL)",
            )
            .bind(check_id)
            .bind(source_id)
            .bind(company)
            .bind(checksum)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(LawCorpusError::from)
        })
    }

    fn law_source_guard<'a>(
        &'a mut self,
        source_id: &'a str,
        company: &'a str,
        item_id: &'a str,
    ) -> LawCorpusFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let current = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_law_sources \
                 WHERE id=$1 AND company_id=$2 AND rule_id=$3 AND state='active')",
            )
            .bind(source_id)
            .bind(company)
            .bind(item_id)
            .fetch_one(&mut *self.connection)
            .await?;
            if current { Ok(()) } else { Err(guard_failed()) }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn import_revision<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a str,
        item_id: &'a str,
        source_id: &'a str,
        document_id: &'a str,
        checksum: &'a str,
        label: &'a str,
        published_on: &'a str,
        effective_from: &'a str,
        effective_until: Option<&'a str>,
        method: &'a str,
        inspection_id: Option<&'a str>,
        now: i64,
    ) -> LawCorpusFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO legal_law_revisions(id,company_id,rule_id,source_id,document_id,document_checksum, \
                 revision_label,published_on,effective_from,effective_until,extraction_method,inspection_id,created_by,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)",
            )
            .bind(key)
            .bind(actor.company_id.as_str())
            .bind(item_id)
            .bind(source_id)
            .bind(document_id)
            .bind(checksum)
            .bind(label)
            .bind(published_on)
            .bind(effective_from)
            .bind(effective_until)
            .bind(method)
            .bind(inspection_id)
            .bind(actor.user_id.as_str())
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_chunk<'a>(
        &'a mut self,
        chunk_id: &'a str,
        company: &'a str,
        item_id: &'a str,
        document_id: &'a str,
        checksum: &'a str,
        revision_id: Option<&'a str>,
        review_id: Option<&'a str>,
        chunk: &'a LawChunk,
        text_checksum: &'a str,
    ) -> LawCorpusFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO legal_source_chunks(id,company_id,item_id,document_id,document_checksum, \
                 revision_id,text_review_id,page,page_mapping,section,text,text_checksum) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
            )
            .bind(chunk_id)
            .bind(company)
            .bind(item_id)
            .bind(document_id)
            .bind(checksum)
            .bind(revision_id)
            .bind(review_id)
            .bind(i32::try_from(chunk.page).unwrap_or(i32::MAX))
            .bind(chunk.page_mapping)
            .bind(chunk.section.as_str())
            .bind(chunk.text.as_str())
            .bind(text_checksum)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn source_check_guard<'a>(
        &'a mut self,
        check_id: &'a str,
        checksum: &'a str,
    ) -> LawCorpusFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let current = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_law_source_checks \
                 WHERE id=$1 AND state='pending_review' AND checksum=$2 \
                 AND candidate_revision_id IS NULL)",
            )
            .bind(check_id)
            .bind(checksum)
            .fetch_one(&mut *self.connection)
            .await?;
            if current { Ok(()) } else { Err(guard_failed()) }
        })
    }

    fn bind_source_check<'a>(
        &'a mut self,
        key: &'a str,
        check_id: &'a str,
    ) -> LawCorpusFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("UPDATE legal_law_source_checks SET candidate_revision_id=$1 WHERE id=$2")
                .bind(key)
                .bind(check_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn import_document_text<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a str,
        item_id: &'a str,
        document_id: &'a str,
        checksum: &'a str,
        method: &'a str,
        inspection_id: Option<&'a str>,
        now: i64,
    ) -> LawCorpusFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO legal_text_reviews(id,company_id,item_id,document_id,document_checksum, \
                 extraction_method,inspection_id,created_by,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
            )
            .bind(key)
            .bind(actor.company_id.as_str())
            .bind(item_id)
            .bind(document_id)
            .bind(checksum)
            .bind(method)
            .bind(inspection_id)
            .bind(actor.user_id.as_str())
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn approved_revision<'a>(
        &'a mut self,
        revision_id: &'a str,
        item_id: &'a str,
        company: &'a str,
    ) -> LawCorpusFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_law_revisions \
                 WHERE id=$1 AND rule_id=$2 AND company_id=$3 AND state='approved')",
            )
            .bind(revision_id)
            .bind(item_id)
            .bind(company)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(LawCorpusError::from)
        })
    }

    fn law_revision_guard<'a>(
        &'a mut self,
        revision_id: &'a str,
        item_id: &'a str,
    ) -> LawCorpusFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let current = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_law_revisions \
                 WHERE id=$1 AND rule_id=$2 AND state='approved')",
            )
            .bind(revision_id)
            .bind(item_id)
            .fetch_one(&mut *self.connection)
            .await?;
            if current { Ok(()) } else { Err(guard_failed()) }
        })
    }

    fn propose_applicability<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a str,
        item_id: &'a str,
        revision_id: &'a str,
        applies: bool,
        basis: &'a str,
        now: i64,
    ) -> LawCorpusFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO legal_law_applicability(id,company_id,rule_id,revision_id,applies,basis,created_by,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
            )
            .bind(key)
            .bind(actor.company_id.as_str())
            .bind(item_id)
            .bind(revision_id)
            .bind(applies)
            .bind(basis)
            .bind(actor.user_id.as_str())
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn applicability_row<'a>(
        &'a mut self,
        applicability_id: &'a str,
        item_id: &'a str,
        company: &'a str,
    ) -> LawCorpusFuture<'a, Option<LawApplicabilityRow>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT id,version::bigint version,state,created_by \
                 FROM legal_law_applicability \
                 WHERE id=$1 AND rule_id=$2 AND company_id=$3",
            )
            .bind(applicability_id)
            .bind(item_id)
            .bind(company)
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else { return Ok(None) };
            Ok(Some(LawApplicabilityRow {
                id: row.try_get("id")?,
                version: row.try_get("version")?,
                state: row.try_get("state")?,
                created_by: row.try_get("created_by")?,
            }))
        })
    }

    fn applicability_guard<'a>(
        &'a mut self,
        applicability_id: &'a str,
        version: i64,
        actor_user: &'a str,
        _company: &'a str,
    ) -> LawCorpusFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            // Frozen `legal_guard_law_applicability_current` condition.
            let current = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_law_applicability \
                 WHERE id=$1 AND version=$2 AND state='pending' \
                 AND NOT iam_same_person(created_by,$3,company_id))",
            )
            .bind(applicability_id)
            .bind(i32::try_from(version).unwrap_or(i32::MAX))
            .bind(actor_user)
            .fetch_one(&mut *self.connection)
            .await?;
            if current { Ok(()) } else { Err(guard_failed()) }
        })
    }

    fn approve_applicability<'a>(
        &'a mut self,
        applicability_id: &'a str,
        version: i64,
        actor_user: &'a str,
        now: i64,
    ) -> LawCorpusFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let updated = sqlx::query(
                "UPDATE legal_law_applicability \
                 SET state='approved',reviewed_by=$1,reviewed_at=$2,version=version+1 \
                 WHERE id=$3 AND version=$4 AND state='pending'",
            )
            .bind(actor_user)
            .bind(now)
            .bind(applicability_id)
            .bind(i32::try_from(version).unwrap_or(i32::MAX))
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            if updated != 1 {
                return Err(
                    conflict("LEGAL_VERSION_CONFLICT", "Applicability changed. Refresh.").into(),
                );
            }
            Ok(())
        })
    }

    fn review_row<'a>(
        &'a mut self,
        law: bool,
        review_id: &'a str,
        item_id: &'a str,
        company: &'a str,
    ) -> LawCorpusFuture<'a, Option<LawReviewRow>> {
        Box::pin(async move {
            self.ready().await?;
            let sql = if law {
                "SELECT id,version::bigint version,state,created_by,document_id,document_checksum \
                 FROM legal_law_revisions WHERE id=$1 AND rule_id=$2 AND company_id=$3"
            } else {
                "SELECT id,version::bigint version,state,created_by,document_id,document_checksum \
                 FROM legal_text_reviews WHERE id=$1 AND item_id=$2 AND company_id=$3"
            };
            let row = sqlx::query(sql)
                .bind(review_id)
                .bind(item_id)
                .bind(company)
                .fetch_optional(&mut *self.connection)
                .await?;
            let Some(row) = row else { return Ok(None) };
            Ok(Some(LawReviewRow {
                id: row.try_get("id")?,
                version: row.try_get("version")?,
                state: row.try_get("state")?,
                created_by: row.try_get("created_by")?,
                document_id: row.try_get("document_id")?,
                document_checksum: row.try_get("document_checksum")?,
            }))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn review_guard<'a>(
        &'a mut self,
        law: bool,
        retiring: bool,
        review_id: &'a str,
        version: i64,
        state: &'a str,
        actor_user: Option<&'a str>,
        _company: &'a str,
    ) -> LawCorpusFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            // Frozen current/retiring review guard conditions.
            let table = if law {
                "legal_law_revisions"
            } else {
                "legal_text_reviews"
            };
            let current = if retiring {
                let sql = format!(
                    "SELECT EXISTS(SELECT 1 FROM {table} \
                     WHERE id=$1 AND version=$2 AND state=$3)"
                );
                sqlx::query_scalar::<_, bool>(AssertSqlSafe(sql.as_str()))
                    .bind(review_id)
                    .bind(i32::try_from(version).unwrap_or(i32::MAX))
                    .bind(state)
                    .fetch_one(&mut *self.connection)
                    .await?
            } else {
                let sql = format!(
                    "SELECT EXISTS(SELECT 1 FROM {table} \
                     WHERE id=$1 AND version=$2 AND state=$3 \
                     AND NOT iam_same_person(created_by,$4,company_id))"
                );
                sqlx::query_scalar::<_, bool>(AssertSqlSafe(sql.as_str()))
                    .bind(review_id)
                    .bind(i32::try_from(version).unwrap_or(i32::MAX))
                    .bind(state)
                    .bind(actor_user.unwrap_or_default())
                    .fetch_one(&mut *self.connection)
                    .await?
            };
            if current { Ok(()) } else { Err(guard_failed()) }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn decide_review<'a>(
        &'a mut self,
        law: bool,
        state: &'a str,
        actor_user: &'a str,
        now: i64,
        reason: &'a str,
        review_id: &'a str,
        version: i64,
        expected_state: &'a str,
    ) -> LawCorpusFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            // Frozen `legal_write_*_review_update` statements, with the
            // version/state compare folded in as the CAS.
            let sql = if law {
                "UPDATE legal_law_revisions \
                 SET state=$1,reviewed_by=$2,reviewed_at=$3,review_reason=$4,version=version+1 \
                 WHERE id=$5 AND version=$6 AND state=$7"
            } else {
                "UPDATE legal_text_reviews \
                 SET state=$1,reviewed_by=$2,reviewed_at=$3,review_reason=$4,version=version+1 \
                 WHERE id=$5 AND version=$6 AND state=$7"
            };
            let updated = sqlx::query(sql)
                .bind(state)
                .bind(actor_user)
                .bind(now)
                .bind(reason)
                .bind(review_id)
                .bind(i32::try_from(version).unwrap_or(i32::MAX))
                .bind(expected_state)
                .execute(&mut *self.connection)
                .await?
                .rows_affected();
            if updated != 1 {
                return Err(conflict(
                    "LEGAL_VERSION_CONFLICT",
                    "The source review changed. Refresh.",
                )
                .into());
            }
            Ok(())
        })
    }

    fn review_source_check<'a>(&'a mut self, revision_id: &'a str) -> LawCorpusFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "UPDATE legal_law_source_checks SET state='reviewed' \
                 WHERE candidate_revision_id=$1 AND state='pending_review'",
            )
            .bind(revision_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn commit<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        version: i64,
        expected_version: i64,
        event_id: &'a str,
        note: &'a str,
        result: Value,
        now: i64,
    ) -> LawCorpusFuture<'a, Value> {
        Box::pin(async move {
            self.ready().await?;
            let authority = serde_json::to_string(&json!({
                "companyId": actor.company_id.as_str(),
                "branchId": actor.branch_id.as_ref().map(|value| value.as_str()),
                "departmentId": actor.department_id.as_ref().map(|value| value.as_str()),
                "role": actor.role,
                "userId": actor.user_id.as_str(),
                "assignmentId": actor.assignment_id.as_str(),
            }))
            .map_err(|_| {
                conflict(
                    "LEGAL_RECEIPT_UNAVAILABLE",
                    "The Legal command receipt is unavailable.",
                )
            })?;
            let inserted = sqlx::query(
                "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT (command_id) DO NOTHING",
            )
            .bind(key.as_str())
            .bind(operation)
            .bind(actor.user_id.as_str())
            .bind(request_hash)
            .bind(aggregate)
            .bind(result.to_string())
            .bind(now)
            .bind(&authority)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            if inserted != 1 {
                return Err(conflict(
                    "IDEMPOTENCY_CONFLICT",
                    "This command key belongs to a different request.",
                )
                .into());
            }
            sqlx::query(
                "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
                 VALUES($1,$2,$3,$4,$5,'legal',$6,$7,$5,$8,$9)",
            )
            .bind(format!("legal-audit-{}", short_hash(key.as_str())))
            .bind(key.as_str())
            .bind(actor.user_id.as_str())
            .bind(actor.assignment_id.as_str())
            .bind(operation)
            .bind(aggregate)
            .bind(version)
            .bind(now)
            .bind(&authority)
            .execute(&mut *self.connection)
            .await?;
            let payload = serde_json::to_string(&json!({
                "id": aggregate,
                "version": version,
                "companyId": actor.company_id.as_str(),
                "branchId": actor.branch_id.as_ref().map(|value| value.as_str()),
                "departmentId": actor.department_id.as_ref().map(|value| value.as_str()),
                "result": result,
            }))
            .map_err(|_| {
                conflict(
                    "LEGAL_RECEIPT_UNAVAILABLE",
                    "The Legal command outbox is unavailable.",
                )
            })?;
            sqlx::query(
                "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
                 VALUES($1,$2,$3,'legal',$4,$5,$6,$7)",
            )
            .bind(format!("legal-outbox-{}", short_hash(key.as_str())))
            .bind(key.as_str())
            .bind(operation)
            .bind(aggregate)
            .bind(version)
            .bind(payload)
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            let updated = sqlx::query(
                "UPDATE legal_items SET version=version+1,updated_at=$3 \
                 WHERE id=$1 AND version=$2",
            )
            .bind(aggregate)
            .bind(i32::try_from(expected_version).unwrap_or(i32::MAX))
            .bind(now)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            if updated != 1 {
                return Err(conflict(
                    "LEGAL_VERSION_CONFLICT",
                    "The Legal record changed. Refresh before saving.",
                )
                .into());
            }
            sqlx::query(
                "INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7)",
            )
            .bind(event_id)
            .bind(aggregate)
            .bind(operation)
            .bind(actor.user_id.as_str())
            .bind(note)
            .bind(i32::try_from(version).unwrap_or(i32::MAX))
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            Ok(result)
        })
    }
}

/// Composition entry point: one serializable Holding transaction, replay
/// first, then the owner rules, receipt/audit/outbox and persisted effects.
pub async fn execute_lawcorpus(
    pool: &DatabasePool,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    now: i64,
) -> Result<Value, LawCorpusError> {
    let pool = pool.clone();
    let actor = actor.clone();
    let key = key.clone();
    let request_hash = request_hash.to_owned();
    let raw = raw.clone();
    PgUnitOfWork::new(pool)
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let key = key.clone();
            let request_hash = request_hash.clone();
            let raw = raw.clone();
            Box::pin(async move {
                let mut ports = PgLegalLawCorpus::new(connection);
                let mut identifiers = CommandIdentifiers {
                    seed: format!("{}:{now}", key.as_str()),
                    counter: 0,
                };
                execute_lawcorpus_command(
                    &mut ports,
                    &actor,
                    &key,
                    &request_hash,
                    &raw,
                    &mut identifiers,
                    now,
                )
                .await
            })
        })
        .await
}

struct CommandIdentifiers {
    seed: String,
    counter: u64,
}

impl IdentifierSource for CommandIdentifiers {
    fn next(&mut self) -> RecordId {
        self.counter += 1;
        let digest = sha256_hex(format!("{}:{}", self.seed, self.counter).as_bytes());
        RecordId::new(format!("legal-event-{}", &digest[..40]))
            .unwrap_or_else(|_| unreachable!("derived identifier is valid"))
    }
}

/// Capture-free construction helper for composition. The connection must
/// already be inside the caller's serializable Legal/Holding transaction.
pub fn legal_lawcorpus(connection: &mut PgConnection) -> PgLegalLawCorpus<'_> {
    PgLegalLawCorpus::new(connection)
}

/// Map an owner error for the transport.
pub fn legal_lawcorpus_business_error(error: LawCorpusError) -> BusinessError {
    match error {
        erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(error) => {
            error
        }
        erpx_platform_runtime_server::public::postgres::PgTransactionError::Persistence(_) => {
            BusinessError::new(
                FailureKind::Unavailable,
                "LEGAL_UNAVAILABLE",
                "The Legal service is unavailable.",
            )
        }
    }
}
