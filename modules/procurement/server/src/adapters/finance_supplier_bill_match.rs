//! Finance-owned supplier-bill match source and lifecycle port.
//! Procurement supplies the exact reviewed match facts; Finance consumes them
//! in its own serializable unit and never writes Procurement tables directly.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProcurementSupplierBillMatchReceipt {
    pub fulfillment_id: String,
    pub captured_version: i64,
    pub current_version: i64,
    pub active: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProcurementSupplierBillMatch {
    pub match_id: String,
    pub match_version: i64,
    pub status: String,
    pub invoice_id: Option<String>,
    pub currency: String,
    pub chart_id: String,
    pub supplier_id: String,
    pub invoice_date: String,
    pub due_date: String,
    pub expected_subtotal_minor: i64,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub clearing_account_id: String,
    pub payable_account_id: String,
    pub tax_account_id: String,
    pub variance_account_id: Option<String>,
    pub quantity_matches: bool,
    pub fulfillment_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub receipts: Vec<ProcurementSupplierBillMatchReceipt>,
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROCUREMENT_SUPPLIER_BILL_MATCH_UNAVAILABLE",
        "The Procurement supplier-bill match source is unavailable.",
    )
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PROCUREMENT_SUPPLIER_BILL_MATCH_CHANGED",
        "The Procurement supplier-bill match changed. Refresh and review again.",
    )
}

/// Fence the Procurement match lifecycle before the first Finance read.
/// The caller's serializable unit retains these locks through its own commit.
pub async fn lock_procurement_bill_match_sources(
    c: &mut PgConnection,
) -> Result<(), BusinessError> {
    sqlx::query(
        "LOCK TABLE procurement_bill_matches,procurement_bill_match_receipts,\
         procurement_bill_match_events IN SHARE ROW EXCLUSIVE MODE",
    )
    .execute(c)
    .await
    .map_err(|_| unavailable())?;
    Ok(())
}

pub async fn load_procurement_supplier_bill_match(
    c: &mut PgConnection,
    company_id: &str,
    invoice_id: &str,
) -> Result<Option<ProcurementSupplierBillMatch>, BusinessError> {
    if company_id.is_empty() || invoice_id.is_empty() || invoice_id.chars().count() > 200 {
        return Err(unavailable());
    }
    let row = sqlx::query(
        "SELECT id,version,status,invoice_id,currency,chart_id,supplier_id,invoice_date,\
         due_date,expected_subtotal_minor,subtotal_minor,tax_minor,clearing_account_id,\
         payable_account_id,tax_account_id,variance_account_id,quantity_matches,fulfillment_id,\
         branch_id,department_id \
         FROM procurement_bill_matches \
         WHERE company_id=$1 AND invoice_id=$2 FOR UPDATE",
    )
    .bind(company_id)
    .bind(invoice_id)
    .fetch_optional(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    let Some(row) = row else {
        return Ok(None);
    };
    let match_id: String = row.try_get("id").map_err(|_| unavailable())?;
    let receipts = sqlx::query(
        "SELECT br.fulfillment_id,br.captured_version,br.active,f.version current_version \
         FROM procurement_bill_match_receipts br \
         JOIN commerce_fulfillments f ON f.id=br.fulfillment_id \
         WHERE br.match_id=$1 ORDER BY br.id",
    )
    .bind(&match_id)
    .fetch_all(&mut *c)
    .await
    .map_err(|_| unavailable())?
    .into_iter()
    .map(|receipt| {
        Ok(ProcurementSupplierBillMatchReceipt {
            fulfillment_id: receipt
                .try_get("fulfillment_id")
                .map_err(|_| unavailable())?,
            captured_version: receipt
                .try_get("captured_version")
                .map_err(|_| unavailable())?,
            current_version: receipt
                .try_get("current_version")
                .map_err(|_| unavailable())?,
            active: receipt.try_get("active").map_err(|_| unavailable())?,
        })
    })
    .collect::<Result<Vec<_>, BusinessError>>()?;
    Ok(Some(ProcurementSupplierBillMatch {
        match_id,
        match_version: row.try_get("version").map_err(|_| unavailable())?,
        status: row.try_get("status").map_err(|_| unavailable())?,
        invoice_id: row.try_get("invoice_id").map_err(|_| unavailable())?,
        currency: row.try_get("currency").map_err(|_| unavailable())?,
        chart_id: row.try_get("chart_id").map_err(|_| unavailable())?,
        supplier_id: row.try_get("supplier_id").map_err(|_| unavailable())?,
        invoice_date: row.try_get("invoice_date").map_err(|_| unavailable())?,
        due_date: row.try_get("due_date").map_err(|_| unavailable())?,
        expected_subtotal_minor: row
            .try_get("expected_subtotal_minor")
            .map_err(|_| unavailable())?,
        subtotal_minor: row.try_get("subtotal_minor").map_err(|_| unavailable())?,
        tax_minor: row.try_get("tax_minor").map_err(|_| unavailable())?,
        clearing_account_id: row
            .try_get("clearing_account_id")
            .map_err(|_| unavailable())?,
        payable_account_id: row
            .try_get("payable_account_id")
            .map_err(|_| unavailable())?,
        tax_account_id: row.try_get("tax_account_id").map_err(|_| unavailable())?,
        variance_account_id: row
            .try_get("variance_account_id")
            .map_err(|_| unavailable())?,
        quantity_matches: row.try_get("quantity_matches").map_err(|_| unavailable())?,
        fulfillment_id: row.try_get("fulfillment_id").map_err(|_| unavailable())?,
        branch_id: row.try_get("branch_id").map_err(|_| unavailable())?,
        department_id: row.try_get("department_id").map_err(|_| unavailable())?,
        receipts,
    }))
}

pub struct SupplierBillMatchPost<'a> {
    pub company_id: &'a str,
    pub match_id: &'a str,
    pub expected_version: i64,
    pub invoice_id: &'a str,
    pub actor_id: &'a str,
    pub command_id: &'a str,
    pub now: i64,
}

pub struct SupplierBillMatchReturn<'a> {
    pub company_id: &'a str,
    pub match_id: &'a str,
    pub expected_version: i64,
    pub invoice_id: &'a str,
    pub actor_id: &'a str,
    pub command_id: &'a str,
    pub now: i64,
    pub reason: &'a str,
}

/// Advance an invoiced match to posted after Finance posts its payable.
pub async fn stage_procurement_supplier_bill_match_post(
    c: &mut PgConnection,
    input: &SupplierBillMatchPost<'_>,
) -> Result<(), BusinessError> {
    let next = input.expected_version + 1;
    let updated = sqlx::query(
        "UPDATE procurement_bill_matches SET status='posted',version=version+1,updated_at=$1 \
         WHERE id=$2 AND company_id=$3 AND version=$4 AND status='invoiced' AND invoice_id=$5",
    )
    .bind(input.now)
    .bind(input.match_id)
    .bind(input.company_id)
    .bind(input.expected_version)
    .bind(input.invoice_id)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    if updated.rows_affected() != 1 {
        return Err(changed());
    }
    sqlx::query(
        "INSERT INTO procurement_bill_match_events(id,match_id,version,action,actor_id,reason,created_at) \
         VALUES($1,$2,$3,'posted',$4,$5,$6)",
    )
    .bind(format!("bill-event-{}", input.command_id))
    .bind(input.match_id)
    .bind(next)
    .bind(input.actor_id)
    .bind("Matched invoice and price variance posted to GL")
    .bind(input.now)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    Ok(())
}

/// Return a matched bill to Procurement after Finance voids its payable.
/// Receipt links are deactivated so the receipt can be matched again.
pub async fn stage_procurement_supplier_bill_match_return(
    c: &mut PgConnection,
    input: &SupplierBillMatchReturn<'_>,
) -> Result<(), BusinessError> {
    let next = input.expected_version + 1;
    let updated = sqlx::query(
        "UPDATE procurement_bill_matches SET status='returned',invoice_id=NULL,\
         version=version+1,updated_at=$1 \
         WHERE id=$2 AND company_id=$3 AND version=$4 AND invoice_id=$5 \
         AND status IN ('invoiced','posted')",
    )
    .bind(input.now)
    .bind(input.match_id)
    .bind(input.company_id)
    .bind(input.expected_version)
    .bind(input.invoice_id)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    if updated.rows_affected() != 1 {
        return Err(changed());
    }
    sqlx::query(
        "UPDATE procurement_bill_match_receipts SET active=FALSE \
         WHERE match_id=$1 AND active=TRUE",
    )
    .bind(input.match_id)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    sqlx::query(
        "INSERT INTO procurement_bill_match_events(id,match_id,version,action,actor_id,reason,created_at) \
         VALUES($1,$2,$3,'returned',$4,$5,$6)",
    )
    .bind(format!("bill-event-{}", input.command_id))
    .bind(input.match_id)
    .bind(next)
    .bind(input.actor_id)
    .bind(input.reason)
    .bind(input.now)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    Ok(())
}
