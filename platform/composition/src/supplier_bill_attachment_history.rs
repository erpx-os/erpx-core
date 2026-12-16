//! Purchase admission for the selected Finance payable attachment owner.
use erpx_commerce_server::public::native_commerce_read_sql::supplier_bill_receipt_ids;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageDecisionCode, PackageEnforcementMode,
    PgReadOnlyCompanyPurchaseReader, PurchaseRequest, bind_purchase_read_sources,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, HoldingId, RecordId, TimestampMillis,
};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

const ACCOUNTING: &str = "finance.accounting";
const POS: &str = "finance.pos-posting";
const HOTEL: &str = "finance.hotel-posting";
const INVENTORY: &str = "finance.inventory-valuation";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SupplierBillAttachmentHistory {
    Accounting,
    InventoryValuation,
}

/// Apply the historical Supplier Bill attachment purchase policy on the
/// caller's serializable connection. The caller verifies the exact payable
/// invoice and selected Finance authority and acquires the Commercial, POS,
/// PMS and Commerce source leases before the first snapshot.
pub async fn require_supplier_bill_attachment_history(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    invoice_id: &str,
    catalogue: &CommercialCatalogue,
    mode: PackageEnforcementMode,
    now: TimestampMillis,
) -> Result<SupplierBillAttachmentHistory, PgTransactionError<BusinessError>> {
    if mode == PackageEnforcementMode::Disabled {
        return Ok(SupplierBillAttachmentHistory::Accounting);
    }

    let locks = bind_purchase_read_sources(connection).await?;
    let purchase = PgReadOnlyCompanyPurchaseReader::new(
        holding.clone(),
        company.clone(),
        connection,
        catalogue,
        &locks,
    )
    .inspect(
        &PurchaseRequest {
            capabilities: [ACCOUNTING, POS, HOTEL, INVENTORY]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            purpose: CapabilityPurpose::History,
            mode,
        },
        now,
    )
    .await?;
    let accounting = purchase
        .access
        .iter()
        .find(|access| access.capability == ACCOUNTING)
        .ok_or_else(|| PersistenceError::new("SUPPLIER_BILL_ACCOUNTING_DECISION_REQUIRED"))?;
    if accounting.decision.code == PackageDecisionCode::Granted {
        return Ok(SupplierBillAttachmentHistory::Accounting);
    }
    let granted = |capability: &str| {
        purchase.access.iter().any(|access| {
            access.capability == capability && access.decision.code == PackageDecisionCode::Granted
        })
    };

    // Finance's invoice history resolver chooses POS and Hotel first. The
    // attachment policy does not accept either as a substitute for Accounting.
    // Sales and Service invoice predicates require receivable invoices.
    let pos = granted(POS) && pos_invoice(connection, company, invoice_id).await?;
    let hotel = !pos && granted(HOTEL) && hotel_invoice(connection, company, invoice_id).await?;
    if !pos && !hotel && granted(INVENTORY) {
        let invoice_id = RecordId::new(invoice_id.to_owned())?;
        if !supplier_bill_receipt_ids(connection, company, &invoice_id)
            .await?
            .is_empty()
        {
            return Ok(SupplierBillAttachmentHistory::InventoryValuation);
        }
    }

    if !accounting.allowed_by_mode {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            accounting.decision.code.as_code(),
            "This package does not permit the requested work.",
        )
        .into());
    }
    Ok(SupplierBillAttachmentHistory::Accounting)
}

async fn pos_invoice(
    connection: &mut PgConnection,
    company: &CompanyId,
    invoice_id: &str,
) -> Result<bool, Error> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM public.pos_sales WHERE company_id=$1 AND invoice_id=$2)",
    )
    .bind(company.as_str())
    .bind(invoice_id)
    .fetch_one(connection)
    .await?)
}

async fn hotel_invoice(
    connection: &mut PgConnection,
    company: &CompanyId,
    invoice_id: &str,
) -> Result<bool, Error> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM public.pms_documents d \
         JOIN public.pms_properties p ON p.id=d.property_id \
         WHERE p.company_id=$1 AND d.finance_id=$2 AND d.kind='invoice')",
    )
    .bind(company.as_str())
    .bind(invoice_id)
    .fetch_one(connection)
    .await?)
}
