use crate::invoices::void::editable;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

pub(crate) struct Existing {
    pub(crate) kind: String,
    pub(crate) status: String,
    pub(crate) version: i64,
    pub(crate) source_type: Option<String>,
    pub(crate) line_mode: String,
}

pub(crate) fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

pub(crate) fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_SALES_INVOICE_UNAVAILABLE",
        "The sales invoice could not be prepared.",
    )
    .into()
}

pub(crate) async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FINANCE_OWNER_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("FINANCE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

pub(crate) async fn existing(
    c: &mut PgConnection,
    company: &str,
    id: &str,
) -> Result<Option<Existing>, Error> {
    let row = sqlx::query(
        "SELECT kind,status,version,source_type,line_mode \
         FROM finance_invoices WHERE id=$1 AND company_id=$2 FOR UPDATE",
    )
    .bind(id)
    .bind(company)
    .fetch_optional(&mut *c)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(Existing {
        kind: row.try_get("kind")?,
        status: row.try_get("status")?,
        version: row.try_get("version")?,
        source_type: row.try_get("source_type")?,
        line_mode: row.try_get("line_mode")?,
    }))
}

pub(crate) fn require_editable(existing: &Existing, expected_version: i64) -> Result<(), Error> {
    if !editable(&existing.status, existing.version, expected_version) {
        return Err(conflict(
            "VERSION_CONFLICT",
            "Refresh the standalone draft before editing it.",
        ));
    }
    Ok(())
}
