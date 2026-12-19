//! PostgreSQL adapter for the bounded native document-page derivative command.
//!
//! Only Files-owned relations are read and written (`attachments`,
//! `attachment_derivatives`, `attachment_documents`,
//! `attachment_storage_ledger`, `command_receipts`). The owning expense
//! authority sits behind [`ExpenseDerivativeAuthority`] (in-crate
//! implementation: `document_derivative_authority`); this adapter never
//! grants preparation and never opens, commits or retries a transaction.
use crate::adapters::document_derivative_authority_sql::{
    CLAIM_GUARD_CONDITION, EVIDENCE_V1_GUARD_CONDITION, EVIDENCE_V2_BOUND_GUARD_CONDITION,
    EVIDENCE_V2_DRAFT_GUARD_CONDITION, PAYMENT_GUARD_CONDITION,
};
use crate::application::document_derivative::{CommitDerivative, DocumentDerivativePorts};
use crate::domain::document_derivative::{
    DERIVATIVE_OPERATION, DerivativeAuthority, DocumentDerivativeResult, DocumentPageSource,
    EvidenceVariant,
};
use crate::domain::files_wave1b::{
    FILES_GUARD_DOCUMENT_PAGE_COUNT, FILES_GUARD_DOCUMENT_STORAGE, guard_statement,
};
use erpx_platform_runtime_server::public::postgres::{
    PersistenceError, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::commands::CommandActor;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

const ATTACHMENT_SQL: &str = r#"
SELECT owner_type,owner_id,checksum_sha256,media_type
FROM attachments
WHERE id=$1 AND company_id=$2 AND revoked_at IS NULL AND source_state='available'
"#;

const RECEIPT_SQL: &str = r#"
SELECT operation,request_hash,result_json FROM command_receipts WHERE command_id=$1 AND actor_id=$2
"#;

const EXISTING_SQL: &str = r#"
SELECT id,page_number FROM attachment_derivatives
WHERE attachment_id=$1 AND company_id=$2 AND page_number=$3 AND original_checksum=$4
"#;

const RECEIPT_INSERT_SQL: &str = r#"
INSERT INTO command_receipts(
  command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json
) VALUES($1,$2,$3,$4,$5,$6,$7,$8)
ON CONFLICT(command_id) DO UPDATE SET command_id=excluded.command_id
RETURNING request_hash
"#;

const DOCUMENT_SQL: &str = r#"
INSERT INTO attachment_documents(attachment_id,company_id,original_checksum,page_count,created_at)
VALUES($1,$2,$3,$4,$5) ON CONFLICT(attachment_id) DO NOTHING
"#;

const DERIVATIVE_SQL: &str = r#"
INSERT INTO attachment_derivatives(
  id,attachment_id,company_id,page_number,object_key,checksum_sha256,
  original_checksum,bytes,created_by,created_at
) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT(id) DO NOTHING
"#;

const STORAGE_SQL: &str = r#"
INSERT INTO attachment_storage_ledger(
  id,company_id,attachment_id,variant,object_key,bytes,state,created_at
) VALUES($1,$2,$3,'derivative',$4,$5,'stored',$6) ON CONFLICT(id) DO NOTHING
"#;

/// Retained `people_payroll_rd_expense_payment_draft_expense_id`
/// (`document_derivative_authority_sql::PAYMENT_EXPENSE_ID_SQL`, pinned equal
/// by test after renumbering).
const PAYMENT_EXPENSE_SQL: &str =
    "SELECT expense_id FROM expense_payment_drafts WHERE id=$1 AND company_id=$2";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "DOCUMENT_DERIVATIVE_UNAVAILABLE",
        "The native document writer is unavailable.",
    )
}

fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to another request.",
    )
}

fn source_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "DOCUMENT_SOURCE_CHANGED",
        "The expense source changed. Reload before preparing pages.",
    )
}

/// One guard bind, in retained bind order.
enum GuardBind {
    Text(String),
    Int(i64),
    OptText(Option<String>),
}

/// Renumber `?` placeholders to `$1..$n` in bind order.
fn renumber(condition: &str) -> String {
    let mut out = String::with_capacity(condition.len() + 8);
    let mut index = 0usize;
    for ch in condition.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Evaluate one retained guard condition on the caller's unit. The retained
/// TypeScript staged these as `command_assertions` inserts whose trigger
/// rejected a false condition inside the committing batch; evaluating the
/// same condition here fails the unit closed before any effect is written.
async fn eval_guard(
    c: &mut PgConnection,
    condition: &str,
    binds: &[GuardBind],
) -> Result<bool, Error> {
    debug_assert_eq!(
        condition.matches('?').count(),
        binds.len(),
        "guard bind drift"
    );
    if condition.matches('?').count() != binds.len() {
        return Err(PgTransactionError::Business(unavailable()));
    }
    let sql = format!("SELECT ({})", renumber(condition));
    let mut query = sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        query = match bind {
            GuardBind::Text(value) => query.bind(value.clone()),
            GuardBind::Int(value) => query.bind(*value),
            GuardBind::OptText(value) => query.bind(value.clone()),
        };
    }
    query
        .fetch_one(&mut *c)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))
}

async fn require_serializable(c: &mut PgConnection) -> Result<(), Error> {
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

/// Composition supplies the current owning expense authority. It receives the
/// current actor plus the resolved expense/payment facts and returns the full
/// guard-ready authority image; it never mints a request-derived grant.
/// [`PgExpenseDerivativeAuthority`](crate::adapters::document_derivative_authority::PgExpenseDerivativeAuthority)
/// is the in-crate implementation mirroring the retained TypeScript ports.
pub trait ExpenseDerivativeAuthority: Send + Sync {
    fn prepare<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a CommandActor,
        expense_id: &'a str,
        payment_id: Option<&'a str>,
    ) -> PgWorkFuture<'a, DerivativeAuthority, BusinessError>;
}

#[derive(Clone)]
pub struct PgDocumentDerivativePorts<A> {
    authority: A,
    read_only: bool,
    uploads_frozen: bool,
}

impl<A: ExpenseDerivativeAuthority> PgDocumentDerivativePorts<A> {
    pub fn new(authority: A, read_only: bool, uploads_frozen: bool) -> Self {
        Self {
            authority,
            read_only,
            uploads_frozen,
        }
    }
}

impl<A: ExpenseDerivativeAuthority> DocumentDerivativePorts<PgConnection>
    for PgDocumentDerivativePorts<A>
{
    fn read_only(&self) -> bool {
        self.read_only
    }

    fn uploads_frozen(&self) -> bool {
        self.uploads_frozen
    }

    fn attachment<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        attachment_id: &'a str,
    ) -> PgWorkFuture<'a, Option<DocumentPageSource>, BusinessError> {
        Box::pin(async move {
            let row: Option<(String, String, String, String)> = sqlx::query_as(ATTACHMENT_SQL)
                .bind(attachment_id)
                .bind(company_id)
                .fetch_optional(&mut *c)
                .await
                .map_err(|_| PgTransactionError::Business(unavailable()))?;
            Ok(row.map(
                |(owner_type, owner_id, checksum_sha256, media_type)| DocumentPageSource {
                    owner_type,
                    owner_id,
                    checksum_sha256,
                    media_type,
                },
            ))
        })
    }

    fn payment_expense<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        payment_id: &'a str,
    ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
        Box::pin(async move {
            // Retained `people_payroll_rd_expense_payment_draft_expense_id`:
            // SELECT expense_id FROM expense_payment_drafts WHERE id=? AND company_id=?
            let row: Option<String> = sqlx::query_scalar(PAYMENT_EXPENSE_SQL)
                .bind(payment_id)
                .bind(company_id)
                .fetch_optional(&mut *c)
                .await
                .map_err(|_| PgTransactionError::Business(unavailable()))?;
            Ok(row)
        })
    }

    fn authority<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a CommandActor,
        expense_id: &'a str,
        payment_id: Option<&'a str>,
    ) -> PgWorkFuture<'a, DerivativeAuthority, BusinessError> {
        self.authority.prepare(c, actor, expense_id, payment_id)
    }

    fn replay<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a CommandActor,
        key: &'a str,
        fingerprint: &'a str,
    ) -> PgWorkFuture<'a, Option<DocumentDerivativeResult>, BusinessError> {
        Box::pin(async move {
            let row: Option<(String, String, Option<String>)> = sqlx::query_as(RECEIPT_SQL)
                .bind(key)
                .bind(actor.user_id.as_str())
                .fetch_optional(&mut *c)
                .await
                .map_err(|_| PgTransactionError::Business(unavailable()))?;
            let Some((operation, request_hash, result_json)) = row else {
                let foreign: Option<String> = sqlx::query_scalar(
                    "SELECT command_id FROM command_receipts WHERE command_id=$1",
                )
                .bind(key)
                .fetch_optional(&mut *c)
                .await
                .map_err(|_| PgTransactionError::Business(unavailable()))?;
                if foreign.is_some() {
                    return Err(PgTransactionError::Business(conflict()));
                }
                return Ok(None);
            };
            if operation != DERIVATIVE_OPERATION || request_hash != fingerprint {
                return Err(PgTransactionError::Business(conflict()));
            }
            let result_json =
                result_json.ok_or_else(|| PgTransactionError::Business(unavailable()))?;
            let value: serde_json::Value = serde_json::from_str(&result_json)
                .map_err(|_| PgTransactionError::Business(unavailable()))?;
            let id = value
                .get("id")
                .and_then(serde_json::Value::as_str)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
            let page = value
                .get("page")
                .and_then(serde_json::Value::as_u64)
                .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
            Ok(Some(DocumentDerivativeResult {
                id: id.to_owned(),
                page: page as u32,
            }))
        })
    }

    fn existing<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        attachment_id: &'a str,
        page: u32,
        original_checksum: &'a str,
    ) -> PgWorkFuture<'a, Option<DocumentDerivativeResult>, BusinessError> {
        Box::pin(async move {
            let row: Option<(String, i64)> = sqlx::query_as(EXISTING_SQL)
                .bind(attachment_id)
                .bind(company_id)
                .bind(page as i64)
                .bind(original_checksum)
                .fetch_optional(&mut *c)
                .await
                .map_err(|_| PgTransactionError::Business(unavailable()))?;
            Ok(row.map(|(id, page)| DocumentDerivativeResult {
                id,
                page: page as u32,
            }))
        })
    }

    fn commit<'a, 'b>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a CommandActor,
        authority: &'a DerivativeAuthority,
        call: CommitDerivative<'a, 'b>,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        let CommitDerivative {
            fingerprint,
            result,
            object_key,
            command,
            now,
        } = call;
        Box::pin(async move {
            require_serializable(c).await?;
            let company = actor.company_id.as_str();
            let bytes = command.bytes.len() as i64;
            // Retained guard order (native-files-commit effects):
            // authority snapshot, source guards (claim, payment, evidence),
            // page-count, storage — all before any written effect.
            if authority.authority_args.len() != 7 {
                return Err(PgTransactionError::Business(unavailable()));
            }
            let mut authority_binds: Vec<GuardBind> = authority
                .authority_args
                .iter()
                .map(|arg| GuardBind::Text(arg.clone()))
                .collect();
            authority_binds.push(GuardBind::Text(authority.authority_snapshot.clone()));
            let condition =
                crate::adapters::document_derivative_authority_sql::expense_authority_condition();
            if !eval_guard(c, &condition, &authority_binds).await? {
                return Err(source_changed().into());
            }
            let claim_ok = eval_guard(
                c,
                CLAIM_GUARD_CONDITION,
                &[
                    GuardBind::Text(authority.expense_id.clone()),
                    GuardBind::Text(company.to_owned()),
                    GuardBind::Text(authority.workflow_stage.clone()),
                    GuardBind::Int(authority.version),
                ],
            )
            .await?;
            if !claim_ok {
                return Err(source_changed().into());
            }
            if let Some(payment_version) = authority.payment_version {
                let payment_id = authority
                    .payment_id
                    .clone()
                    .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
                let payment_ok = eval_guard(
                    c,
                    PAYMENT_GUARD_CONDITION,
                    &[
                        GuardBind::Text(payment_id),
                        GuardBind::Text(company.to_owned()),
                        GuardBind::Int(payment_version),
                    ],
                )
                .await?;
                if !payment_ok {
                    return Err(source_changed().into());
                }
            }
            let (evidence_condition, mut evidence_binds) = match authority.evidence_variant {
                EvidenceVariant::V1 => (
                    EVIDENCE_V1_GUARD_CONDITION,
                    vec![
                        GuardBind::Text(company.to_owned()),
                        GuardBind::Text(authority.expense_id.clone()),
                        GuardBind::OptText(authority.payment_id.clone()),
                    ],
                ),
                EvidenceVariant::V2Bound => (
                    EVIDENCE_V2_BOUND_GUARD_CONDITION,
                    vec![
                        GuardBind::Text(authority.expense_id.clone()),
                        GuardBind::OptText(authority.payment_id.clone()),
                        GuardBind::Text(company.to_owned()),
                    ],
                ),
                EvidenceVariant::V2Draft => (
                    EVIDENCE_V2_DRAFT_GUARD_CONDITION,
                    vec![
                        GuardBind::Text(authority.expense_id.clone()),
                        GuardBind::OptText(authority.payment_id.clone()),
                        GuardBind::Text(company.to_owned()),
                    ],
                ),
            };
            evidence_binds.push(GuardBind::OptText(authority.evidence_raw.clone()));
            if !eval_guard(c, evidence_condition, &evidence_binds).await? {
                return Err(source_changed().into());
            }
            let page_count_guard = guard_statement(FILES_GUARD_DOCUMENT_PAGE_COUNT)
                .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
            let page_count_ok = eval_guard(
                c,
                page_count_guard.condition,
                &[
                    GuardBind::Text(command.attachment_id.to_owned()),
                    GuardBind::Text(company.to_owned()),
                    GuardBind::Text(command.original_checksum.to_owned()),
                    GuardBind::Int(command.page_count as i64),
                ],
            )
            .await?;
            if !page_count_ok {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "DOCUMENT_PAGE_COUNT_CHANGED",
                    "The document page count changed. Reload before preparing pages.",
                )
                .into());
            }
            let storage_guard = guard_statement(FILES_GUARD_DOCUMENT_STORAGE)
                .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
            let storage_ok = eval_guard(
                c,
                storage_guard.condition,
                &[
                    GuardBind::Text(company.to_owned()),
                    GuardBind::Text(company.to_owned()),
                    GuardBind::Int(bytes),
                    GuardBind::Text(company.to_owned()),
                ],
            )
            .await?;
            if !storage_ok {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "DOCUMENT_STORAGE_CAP",
                    "The holding storage cap would be exceeded by this page.",
                )
                .into());
            }
            let authority_json = actor
                .receipt_authority()
                .map_err(|_| PgTransactionError::Business(unavailable()))?;
            let result_json = serde_json::to_string(result)
                .map_err(|_| PgTransactionError::Business(unavailable()))?;
            let stored: String = sqlx::query_scalar(RECEIPT_INSERT_SQL)
                .bind(command.key)
                .bind(DERIVATIVE_OPERATION)
                .bind(actor.user_id.as_str())
                .bind(fingerprint)
                .bind(authority.expense_id.as_str())
                .bind(&result_json)
                .bind(now)
                .bind(authority_json.as_str())
                .fetch_one(&mut *c)
                .await
                .map_err(|_| PgTransactionError::Business(unavailable()))?;
            if stored != fingerprint {
                return Err(conflict().into());
            }
            let checksum = hex::encode(Sha256::digest(command.bytes));
            sqlx::query(DOCUMENT_SQL)
                .bind(command.attachment_id)
                .bind(actor.company_id.as_str())
                .bind(command.original_checksum)
                .bind(command.page_count as i64)
                .bind(now)
                .execute(&mut *c)
                .await
                .map_err(|_| PgTransactionError::Business(unavailable()))?;
            sqlx::query(DERIVATIVE_SQL)
                .bind(&result.id)
                .bind(command.attachment_id)
                .bind(actor.company_id.as_str())
                .bind(command.page as i64)
                .bind(object_key)
                .bind(&checksum)
                .bind(command.original_checksum)
                .bind(bytes)
                .bind(actor.user_id.as_str())
                .bind(now)
                .execute(&mut *c)
                .await
                .map_err(|_| PgTransactionError::Business(unavailable()))?;
            sqlx::query(STORAGE_SQL)
                .bind(format!("attachment-storage-derivative-{}", result.id))
                .bind(actor.company_id.as_str())
                .bind(command.attachment_id)
                .bind(object_key)
                .bind(bytes)
                .bind(now)
                .execute(&mut *c)
                .await
                .map_err(|_| PgTransactionError::Business(unavailable()))?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::document_derivative_authority_sql::PAYMENT_EXPENSE_ID_SQL;

    #[test]
    fn payment_expense_sql_matches_retained_plan() {
        assert_eq!(renumber(PAYMENT_EXPENSE_ID_SQL), PAYMENT_EXPENSE_SQL);
    }

    #[test]
    fn guard_conditions_keep_retained_bind_counts() {
        assert_eq!(CLAIM_GUARD_CONDITION.matches('?').count(), 4);
        assert_eq!(PAYMENT_GUARD_CONDITION.matches('?').count(), 3);
        assert_eq!(EVIDENCE_V1_GUARD_CONDITION.matches('?').count(), 4);
        assert_eq!(EVIDENCE_V2_BOUND_GUARD_CONDITION.matches('?').count(), 4);
        assert_eq!(EVIDENCE_V2_DRAFT_GUARD_CONDITION.matches('?').count(), 4);
        let condition =
            crate::adapters::document_derivative_authority_sql::expense_authority_condition();
        assert_eq!(condition.matches('?').count(), 8);
        assert!(condition.ends_with("=?::jsonb"));
        let page = guard_statement(FILES_GUARD_DOCUMENT_PAGE_COUNT).unwrap();
        assert_eq!(page.bind_count, 4);
        assert_eq!(page.condition.matches('?').count(), 4);
        assert!(page.condition.contains("company_id=?"));
        let storage = guard_statement(FILES_GUARD_DOCUMENT_STORAGE).unwrap();
        assert_eq!(storage.bind_count, 4);
        assert_eq!(storage.condition.matches('?').count(), 4);
        assert_eq!(renumber("a=? AND b=?"), "a=$1 AND b=$2");
    }
}
