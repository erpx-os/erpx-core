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
SELECT operation,request_hash,result_json,record_id FROM command_receipts WHERE command_id=$1 AND actor_id=$2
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

fn same_authority(a: &DerivativeAuthority, b: &DerivativeAuthority) -> bool {
    a == b
}

fn payment_matches(current: Option<&str>, expense_id: &str) -> bool {
    current == Some(expense_id)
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

fn source_guards(
    company_id: &str,
    authority: &DerivativeAuthority,
) -> Option<Vec<(String, Vec<GuardBind>)>> {
    if authority.authority_args.len() != 7 {
        return None;
    }
    let mut authority_binds: Vec<GuardBind> = authority
        .authority_args
        .iter()
        .map(|arg| GuardBind::Text(arg.clone()))
        .collect();
    authority_binds.push(GuardBind::Text(authority.authority_snapshot.clone()));
    let mut guards = vec![
        (
            crate::adapters::document_derivative_authority_sql::expense_authority_condition(),
            authority_binds,
        ),
        (
            CLAIM_GUARD_CONDITION.to_owned(),
            vec![
                GuardBind::Text(authority.expense_id.clone()),
                GuardBind::Text(company_id.to_owned()),
                GuardBind::Text(authority.workflow_stage.clone()),
                GuardBind::Int(authority.version),
            ],
        ),
    ];
    if let Some(payment_version) = authority.payment_version {
        guards.push((
            PAYMENT_GUARD_CONDITION.to_owned(),
            vec![
                GuardBind::Text(authority.payment_id.clone()?),
                GuardBind::Text(company_id.to_owned()),
                GuardBind::Int(payment_version),
            ],
        ));
    }
    Some(guards)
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

    fn payment_expense<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _company_id: &'a str,
        _payment_id: &'a str,
    ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
        Box::pin(async move { Err(PgTransactionError::Business(unavailable())) })
    }

    fn replay_receipt<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a CommandActor,
        key: &'a str,
    ) -> PgWorkFuture<'a, Option<(String, String, Option<String>, Option<String>)>, BusinessError>
    {
        Box::pin(async move {
            let row: Option<(String, String, Option<String>, Option<String>)> =
                sqlx::query_as(RECEIPT_SQL)
                    .bind(key)
                    .bind(actor.user_id.as_str())
                    .fetch_optional(&mut *c)
                    .await
                    .map_err(|_| PgTransactionError::Business(unavailable()))?;
            if row.is_some() {
                return Ok(row);
            }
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
            Ok(None)
        })
    }

    fn record_receipt<'a>(
        &'a self,
        c: &'a mut PgConnection,
        user_id: &'a str,
        expense_id: &'a str,
        key: &'a str,
        fingerprint: &'a str,
        result_json: &'a str,
        authority_json: &'a str,
        now: i64,
    ) -> PgWorkFuture<'a, String, BusinessError> {
        Box::pin(async move {
            sqlx::query_scalar(RECEIPT_INSERT_SQL)
                .bind(key)
                .bind(DERIVATIVE_OPERATION)
                .bind(user_id)
                .bind(fingerprint)
                .bind(expense_id)
                .bind(result_json)
                .bind(now)
                .bind(authority_json)
                .fetch_one(&mut *c)
                .await
                .map_err(|_| PgTransactionError::Business(unavailable()))
        })
    }

    fn verify_source<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        authority: &'a DerivativeAuthority,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let guards = source_guards(company_id, authority)
                .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
            for (condition, binds) in &guards {
                if !eval_guard(c, condition, binds).await? {
                    return Err(source_changed().into());
                }
            }
            Ok(())
        })
    }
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
        self.authority.payment_expense(c, company_id, payment_id)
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
            let row = self.authority.replay_receipt(&mut *c, actor, key).await?;
            let Some((operation, request_hash, result_json, record_id)) = row else {
                return Ok(None);
            };
            if operation != DERIVATIVE_OPERATION || request_hash != fingerprint {
                return Err(PgTransactionError::Business(conflict()));
            }
            let record_id = record_id
                .filter(|value| !value.is_empty())
                .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
            let fresh = self
                .authority
                .prepare(c, actor, &record_id, None)
                .await?;
            if fresh.expense_id != record_id {
                return Err(PgTransactionError::Business(source_changed()));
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
            if let Some(payment_id) = authority.payment_id.as_deref() {
                let current = self
                    .authority
                    .payment_expense(&mut *c, company, payment_id)
                    .await?;
                if !payment_matches(current.as_deref(), &authority.expense_id) {
                    return Err(source_changed().into());
                }
            }
            let fresh = self
                .authority
                .prepare(
                    &mut *c,
                    actor,
                    &authority.expense_id,
                    authority.payment_id.as_deref(),
                )
                .await?;
            if !fresh.allowed || !same_authority(&fresh, authority) {
                return Err(source_changed().into());
            }
            let bytes = command.bytes.len() as i64;
            self.authority.verify_source(&mut *c, company, authority).await?;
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
            let stored = self
                .authority
                .record_receipt(
                    &mut *c,
                    actor.user_id.as_str(),
                    authority.expense_id.as_str(),
                    command.key,
                    fingerprint,
                    &result_json,
                    authority_json.as_str(),
                    now,
                )
                .await?;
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
    use std::sync::{Arc, Mutex};

    struct ScopedAuthority {
        company_id: String,
        payment_id: String,
        expense_id: String,
        calls: Arc<Mutex<Vec<(String, String)>>>,
    }

    impl ExpenseDerivativeAuthority for ScopedAuthority {
        fn prepare<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a CommandActor,
            expense_id: &'a str,
            payment_id: Option<&'a str>,
        ) -> PgWorkFuture<'a, DerivativeAuthority, BusinessError> {
            Box::pin(async move {
                Ok(DerivativeAuthority {
                    expense_id: expense_id.to_owned(),
                    version: 1,
                    allowed: true,
                    payment_id: payment_id.map(str::to_owned),
                    workflow_stage: "draft".into(),
                    payment_version: None,
                    evidence_raw: None,
                    evidence_variant: EvidenceVariant::V1,
                    authority_snapshot: "{}".into(),
                    authority_args: vec!["co-1".into(); 7],
                })
            })
        }

        fn payment_expense<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            company_id: &'a str,
            payment_id: &'a str,
        ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
            let calls = Arc::clone(&self.calls);
            let company_id = company_id.to_owned();
            let payment_id = payment_id.to_owned();
            let scoped_company = self.company_id.clone();
            let scoped_payment = self.payment_id.clone();
            let expense_id = self.expense_id.clone();
            Box::pin(async move {
                calls
                    .lock()
                    .unwrap()
                    .push((company_id.clone(), payment_id.clone()));
                Ok(if company_id == scoped_company && payment_id == scoped_payment {
                    Some(expense_id)
                } else {
                    None
                })
            })
        }
    }

    struct MinimalAuthority;

    impl ExpenseDerivativeAuthority for MinimalAuthority {
        fn prepare<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a CommandActor,
            expense_id: &'a str,
            payment_id: Option<&'a str>,
        ) -> PgWorkFuture<'a, DerivativeAuthority, BusinessError> {
            Box::pin(async move {
                Ok(DerivativeAuthority {
                    expense_id: expense_id.to_owned(),
                    version: 1,
                    allowed: true,
                    payment_id: payment_id.map(str::to_owned),
                    workflow_stage: "draft".into(),
                    payment_version: None,
                    evidence_raw: None,
                    evidence_variant: EvidenceVariant::V1,
                    authority_snapshot: "{}".into(),
                    authority_args: vec!["co-1".into(); 7],
                })
            })
        }
    }

    #[test]
    fn payment_lookup_injection_keeps_new_shape() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let ports = PgDocumentDerivativePorts::new(
            ScopedAuthority {
                company_id: "co-1".into(),
                payment_id: "payment-1".into(),
                expense_id: "claim-1".into(),
                calls: Arc::clone(&calls),
            },
            false,
            true,
        );
        assert!(!ports.read_only());
        assert!(ports.uploads_frozen());
        assert!(calls.lock().unwrap().is_empty());
    }

    #[test]
    fn payment_lookup_default_authority_keeps_new_shape() {
        let ports = PgDocumentDerivativePorts::new(MinimalAuthority, true, false);
        assert!(ports.read_only());
        assert!(!ports.uploads_frozen());
    }

    struct ReceiptAuthority {
        calls: Arc<Mutex<Vec<String>>>,
    }

    impl ExpenseDerivativeAuthority for ReceiptAuthority {
        fn prepare<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a CommandActor,
            expense_id: &'a str,
            payment_id: Option<&'a str>,
        ) -> PgWorkFuture<'a, DerivativeAuthority, BusinessError> {
            Box::pin(async move {
                Ok(DerivativeAuthority {
                    expense_id: expense_id.to_owned(),
                    version: 1,
                    allowed: true,
                    payment_id: payment_id.map(str::to_owned),
                    workflow_stage: "draft".into(),
                    payment_version: None,
                    evidence_raw: None,
                    evidence_variant: EvidenceVariant::V1,
                    authority_snapshot: "{}".into(),
                    authority_args: vec!["co-1".into(); 7],
                })
            })
        }

        fn replay_receipt<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a CommandActor,
            key: &'a str,
        ) -> PgWorkFuture<'a, Option<(String, String, Option<String>, Option<String>)>, BusinessError>
        {
            self.calls
                .lock()
                .unwrap()
                .push(format!("replay:{key}"));
            Box::pin(async move { Ok(None) })
        }

        fn record_receipt<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _user_id: &'a str,
            expense_id: &'a str,
            key: &'a str,
            fingerprint: &'a str,
            _result_json: &'a str,
            _authority_json: &'a str,
            _now: i64,
        ) -> PgWorkFuture<'a, String, BusinessError> {
            self.calls.lock().unwrap().push(format!(
                "record:{key}:{expense_id}:{fingerprint}"
            ));
            let fingerprint = fingerprint.to_owned();
            Box::pin(async move { Ok(fingerprint) })
        }
    }

    #[test]
    fn receipt_injection_keeps_new_shape() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let ports = PgDocumentDerivativePorts::new(
            ReceiptAuthority {
                calls: Arc::clone(&calls),
            },
            true,
            false,
        );
        assert!(ports.read_only());
        assert!(!ports.uploads_frozen());
        assert!(calls.lock().unwrap().is_empty());
    }

    #[test]
    fn receipt_sql_keeps_shared_ledger_shape() {
        assert!(RECEIPT_SQL.contains("FROM command_receipts"));
        assert!(RECEIPT_SQL.contains("command_id=$1"));
        assert!(RECEIPT_SQL.contains("actor_id=$2"));
        assert!(RECEIPT_INSERT_SQL.contains("INSERT INTO command_receipts"));
        assert!(RECEIPT_INSERT_SQL.contains("ON CONFLICT(command_id)"));
        for index in 1..=8 {
            assert!(RECEIPT_INSERT_SQL.contains(&format!("${index}")));
        }
    }

    fn auth() -> DerivativeAuthority {
        DerivativeAuthority {
            expense_id: "claim-1".into(),
            version: 1,
            allowed: true,
            payment_id: Some("payment-1".into()),
            workflow_stage: "payment".into(),
            payment_version: Some(2),
            evidence_raw: Some("[]".into()),
            evidence_variant: EvidenceVariant::V2Bound,
            authority_snapshot: "{}".into(),
            authority_args: vec!["co-1".into(); 7],
        }
    }

    #[test]
    fn same_authority_refuses_changed_source() {
        let given = auth();
        assert!(same_authority(&auth(), &given));
        let mut fresh = auth();
        fresh.version = 2;
        assert!(!same_authority(&fresh, &given));
        let mut fresh = auth();
        fresh.workflow_stage = "draft".into();
        assert!(!same_authority(&fresh, &given));
        let mut fresh = auth();
        fresh.payment_version = Some(3);
        assert!(!same_authority(&fresh, &given));
        let mut fresh = auth();
        fresh.evidence_raw = None;
        assert!(!same_authority(&fresh, &given));
        let mut fresh = auth();
        fresh.evidence_variant = EvidenceVariant::V1;
        assert!(!same_authority(&fresh, &given));
        let mut fresh = auth();
        fresh.authority_snapshot = "{\"changed\":true}".into();
        assert!(!same_authority(&fresh, &given));
        let mut fresh = auth();
        fresh.authority_args = vec!["co-2".into(); 7];
        assert!(!same_authority(&fresh, &given));
        let mut fresh = auth();
        fresh.payment_id = None;
        assert!(!same_authority(&fresh, &given));
        let mut fresh = auth();
        fresh.allowed = false;
        assert!(!same_authority(&fresh, &given));
    }

    #[test]
    fn payment_matches_refuses_foreign_and_repointed() {
        assert!(payment_matches(Some("claim-1"), "claim-1"));
        assert!(!payment_matches(None, "claim-1"));
        assert!(!payment_matches(Some("claim-2"), "claim-1"));
        assert!(!payment_matches(Some(""), "claim-1"));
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

    #[test]
    fn source_guards_keep_retained_bind_shape() {
        let guards = source_guards("co-1", &auth()).unwrap();
        assert_eq!(guards.len(), 3);
        assert_eq!(guards[0].1.len(), 8);
        assert_eq!(guards[0].0.matches('?').count(), 8);
        assert_eq!(guards[1].1.len(), 4);
        assert_eq!(guards[2].1.len(), 3);
        let mut no_payment = auth();
        no_payment.payment_version = None;
        no_payment.payment_id = None;
        assert_eq!(source_guards("co-1", &no_payment).unwrap().len(), 2);
        let mut short_args = auth();
        short_args.authority_args = vec!["co-1".into(); 6];
        assert!(source_guards("co-1", &short_args).is_none());
        let mut orphan_payment = auth();
        orphan_payment.payment_id = None;
        assert!(source_guards("co-1", &orphan_payment).is_none());
    }
}
