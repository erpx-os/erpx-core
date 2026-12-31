use super::sales_invoice_create::{authority_json, fingerprint, receipt, SalesInvoiceCommandActor};
use super::sales_invoice_shared::{
    conflict, existing, require_editable, serializable, unavailable,
};
use crate::invoices::void::{
    owns, replay, scoped, voided, Replay, SalesInvoiceVoidInput, SalesInvoiceVoidResult,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

pub async fn void_sales_invoice(
    c: &mut PgConnection,
    actor: &SalesInvoiceCommandActor,
    command: &CommandKey,
    id: &str,
    input: &SalesInvoiceVoidInput,
    now: i64,
) -> Result<Option<SalesInvoiceVoidResult>, Error> {
    serializable(c).await?;
    if !scoped(
        input.expected_version,
        &actor.company_id,
        &actor.user_id,
        &actor.assignment_id,
        actor.branch_id.is_some(),
        actor.department_id.is_some(),
    ) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "COMPANY_SCOPE_REQUIRED",
            "Use a Company Finance assignment to void a sales invoice.",
        )
        .into());
    }
    let Some(existing) = existing(c, &actor.company_id, id).await? else {
        return Ok(None);
    };
    if !owns(&existing.kind, existing.source_type.as_deref()) {
        return Ok(None);
    }
    let input_json = serde_json::to_string(input).map_err(|_| unavailable())?;
    let operation = "finance.invoice.void";
    let request_hash = fingerprint(actor, operation, id, &input_json);
    let authority = authority_json(actor);
    let saved = sqlx::query(
        "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1 FOR UPDATE",
    )
    .bind(command.as_str())
    .fetch_optional(&mut *c)
    .await?;
    if let Some(row) = saved {
        let saved_hash: String = row.try_get("request_hash")?;
        let raw: Option<String> = row.try_get("result_json")?;
        return match replay(&saved_hash, &request_hash, raw.as_deref()) {
            Replay::Saved(result) => Ok(Some(result)),
            Replay::Conflict => Err(conflict(
                "IDEMPOTENCY_CONFLICT",
                "This command key belongs to a different request.",
            )),
            Replay::Unavailable => Err(unavailable()),
        };
    }
    require_editable(&existing, input.expected_version)?;
    let outcome = voided(id, input.expected_version);
    let revision = outcome.version;
    let updated = sqlx::query(
        "UPDATE finance_invoices SET status='voided',outstanding_minor=0,version=$1,updated_at=$2 \
         WHERE id=$3 AND company_id=$4 AND status='draft' AND version=$5 AND source_type='standalone'",
    )
    .bind(revision)
    .bind(now)
    .bind(id)
    .bind(&actor.company_id)
    .bind(input.expected_version)
    .execute(&mut *c)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(conflict(
            "VERSION_CONFLICT",
            "Refresh the standalone draft before voiding it.",
        ));
    }
    receipt(
        c,
        actor,
        &authority,
        command.as_str(),
        operation,
        &request_hash,
        id,
        &serde_json::to_value(&outcome).map_err(|_| unavailable())?,
        revision,
        now,
    )
    .await?;
    Ok(Some(outcome))
}
