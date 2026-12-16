//! Opaque source observations for the signed Supplier Bill attachment read.
use erpx_commerce_server::public::{
    native_commerce_read_sql::supplier_bill_receipt_ids,
    supplier_bill_fulfillment_source::read_supplier_bill_fulfillment_source,
};
use erpx_finance_server::public::supplier_bill_attachment_source::{
    FinanceAttachmentSourceImage, SupplierBillAttachmentSource,
    read_finance_attachment_source_image, read_supplier_bill_attachment_source,
};
use erpx_inventory_server::public::native_command::read_commerce_attachment_stock_source_image;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, RecordId};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

#[derive(Eq, PartialEq)]
pub struct SupplierBillAttachmentSources {
    payable: SupplierBillAttachmentSource,
    finance: FinanceAttachmentSourceImage,
    receipts: Vec<(String, Option<FulfillmentSources>)>,
}

#[derive(Eq, PartialEq)]
struct FulfillmentSources {
    commerce: String,
    finance: FinanceAttachmentSourceImage,
    inventory: Option<String>,
}

/// Capture the exact shared source state for later equality checks. The caller
/// holds the Supplier Bill source leases before any snapshot and separately
/// authorizes the actor, file link and purchase. No source image leaves the unit.
pub async fn read_supplier_bill_attachment_sources(
    connection: &mut PgConnection,
    company: &CompanyId,
    invoice: &RecordId,
) -> Result<Option<SupplierBillAttachmentSources>, Error> {
    let Some(payable) =
        read_supplier_bill_attachment_source(connection, company, invoice.as_str()).await?
    else {
        return Ok(None);
    };
    let journals = payable.journal_id.as_slice();
    let finance = read_finance_attachment_source_image(
        connection,
        company,
        std::slice::from_ref(&payable.party_id),
        &[invoice.as_str().to_owned()],
        journals,
    )
    .await?;

    let receipt_ids = supplier_bill_receipt_ids(connection, company, invoice).await?;
    let mut receipts = Vec::with_capacity(receipt_ids.len());
    for id in receipt_ids {
        let receipt = RecordId::new(id.clone())?;
        let sources = read_fulfillment_sources(connection, company, &receipt).await?;
        receipts.push((id, sources));
    }
    Ok(Some(SupplierBillAttachmentSources {
        payable,
        finance,
        receipts,
    }))
}

async fn read_fulfillment_sources(
    connection: &mut PgConnection,
    company: &CompanyId,
    receipt: &RecordId,
) -> Result<Option<FulfillmentSources>, Error> {
    let Some(fulfillment) =
        read_supplier_bill_fulfillment_source(connection, company, receipt).await?
    else {
        return Ok(None);
    };
    let journals: Vec<String> = fulfillment.journal_ids.into_iter().flatten().collect();
    let finance = read_finance_attachment_source_image(
        connection,
        company,
        &[fulfillment.party_id],
        &fulfillment.invoice_ids,
        &journals,
    )
    .await?;
    let inventory = read_commerce_attachment_stock_source_image(
        connection,
        company,
        &fulfillment.order_line_ids,
        &fulfillment.fulfillment_line_ids,
        &fulfillment.lot_ids,
    )
    .await?;
    Ok(Some(FulfillmentSources {
        commerce: fulfillment.image,
        finance,
        inventory,
    }))
}
