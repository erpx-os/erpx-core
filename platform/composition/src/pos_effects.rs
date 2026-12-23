//! Shared flush for the POS owner effects queued by the native POS command.
//!
//! The native POS command collects the exact Finance/Inventory facts it
//! decided on the owner transaction and hands them back through the owner
//! ports. The composition layer owns the assembly: it writes those queued
//! effects with the owning Rust owner on the same serializable Holding unit,
//! so the native HTTP route and the native Stripe `complete_sale` drain
//! worker produce byte-identical owner rows.
use erpx_finance_server::public::FinanceActor;
use erpx_finance_server::public::money_snapshot::{
    MoneySnapshotInput, lock_money_snapshot_sources, prepare_money_snapshot,
};
use erpx_finance_server::public::pos_journal::{
    PosInvoiceRecord, PosInvoiceLineRecord, PosJournalLine as FinancePosJournalLine, PosJournalPosting, PosReceiptRecord,
    insert_pos_invoice, insert_pos_receipt, insert_pos_refund_payment, post_pos_journal,
};
use erpx_finance_server::public::pos_sources::attach_pos_bank_payment;
use erpx_inventory_server::public::pos_consumption::{
    PosConsumptionPart as InventoryConsumptionPart, consume_pos_parts, return_pos_parts,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, Clock};
#[cfg(feature = "existing-business")]
use erpx_platform_shared_server::public::FailureKind;
use erpx_pos_server::public::commands::{
    PgPosCommandRepository, PosCommandRepository, PosConsumptionPart, PosInvoiceAllocationRequest,
    PosInvoiceRequest, PosJournalRequest, PosReceiptRequest, PosRefundPaymentRequest,
    PosReturnPart, PosSaleMoneyRequest,
};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

/// The exact owner effects the native POS command queued for this unit.
pub struct PosEffectFlush<'a> {
    pub journals: &'a [PosJournalRequest],
    pub receipts: &'a [PosReceiptRequest],
    pub invoices: &'a [PosInvoiceRequest],
    pub sale_documents: &'a [erpx_pos_server::public::commands::PosSaleDocumentRequest],
    pub refund_payments: &'a [PosRefundPaymentRequest],
    pub sale_money: &'a [PosSaleMoneyRequest],
    pub invoice_allocations: &'a [PosInvoiceAllocationRequest],
    pub bank_matches: &'a [(String, String)],
    pub consumption: &'a [PosConsumptionPart],
    pub returns: &'a [PosReturnPart],
}

impl<'a> PosEffectFlush<'a> {
    pub fn empty() -> Self {
        Self {
            journals: &[],
            receipts: &[],
            invoices: &[],
            sale_documents: &[],
            refund_payments: &[],
            sale_money: &[],
            invoice_allocations: &[],
            bank_matches: &[],
            consumption: &[],
            returns: &[],
        }
    }
}

/// Write every queued POS owner effect on the caller's open serializable
/// Holding unit. The Finance and Inventory owners revalidate their own
/// preconditions; a rejected effect fails the whole unit.
pub async fn flush_pos_effects<C: Clock + Sync>(
    connection: &mut PgConnection,
    clock: &C,
    actor: &FinanceActor,
    effects: PosEffectFlush<'_>,
) -> Result<(), Error> {
    for request in effects.sale_documents {
        require_settled_sale(connection, request).await?;
    }
    if !effects.consumption.is_empty() {
        consume_pos_parts(
            connection,
            &effects
                .consumption
                .iter()
                .map(|part| InventoryConsumptionPart {
                    fulfillment_id: part.fulfillment_id.clone(),
                    warehouse_id: part.warehouse_id.clone(),
                    product_id: part.product_id.clone(),
                    quantity_milli: part.quantity_milli,
                    expected_value_minor: part.expected_value_minor,
                })
                .collect::<Vec<_>>(),
        )
        .await?;
    }
    if !effects.returns.is_empty() {
        return_pos_parts(
            connection,
            &effects
                .returns
                .iter()
                .map(|part| InventoryConsumptionPart {
                    fulfillment_id: part.fulfillment_id.clone(),
                    warehouse_id: part.warehouse_id.clone(),
                    product_id: part.product_id.clone(),
                    quantity_milli: part.quantity_milli,
                    expected_value_minor: part.expected_value_minor,
                })
                .collect::<Vec<_>>(),
        )
        .await?;
    }
    for request in effects.journals {
        let posting = PosJournalPosting {
            journal_id: format!("journal-{}", request.source_key),
            actor: actor.clone(),
            chart_id: request.chart_id.clone(),
            currency: request.currency.clone(),
            business_date: request.business_date.clone(),
            memo: format!("POS {}", request.source_key),
            source_key: request.source_key.clone(),
            source_id: request.source_id.clone(),
            branch_id: request
                .branch_id
                .as_ref()
                .ok_or_else(|| {
                    erpx_platform_shared_server::public::BusinessError::new(
                        erpx_platform_shared_server::public::FailureKind::Unavailable,
                        "POS_FINANCE_BRANCH_REQUIRED",
                        "The current POS source branch is required.",
                    )
                })?
                .as_str()
                .to_owned(),
            lines: request
                .lines
                .iter()
                .map(|line| FinancePosJournalLine {
                    account_id: line.account_id.clone(),
                    debit_minor: line.debit,
                    credit_minor: line.credit,
                })
                .collect(),
        };
        post_pos_journal(connection, clock, &posting).await?;
    }
    for receipt in effects.receipts {
        let pos_payment_id = receipt.pos_payment_id.clone();
        let finance_payment_id = receipt.finance_payment_id.clone();
        insert_pos_receipt(
            connection,
            &PosReceiptRecord {
                finance_payment_id: receipt.finance_payment_id.clone(),
                company_id: receipt.company_id.as_str().to_owned(),
                party_id: receipt.party_id.clone(),
                payment_number: receipt.number.clone(),
                payment_date: receipt.payment_date.clone(),
                currency: receipt.currency.clone(),
                amount_minor: receipt.amount_minor,
                account_id: receipt.account_id.clone(),
                journal_id: receipt.journal_id.clone(),
                actor_id: receipt.actor_id.as_str().to_owned(),
                now: receipt.now.get(),
            },
        )
        .await?;
        PgPosCommandRepository::new(connection)
            .attach_finance_payment(&pos_payment_id, &finance_payment_id)
            .await?;
    }
    for invoice in effects.invoices {
        insert_pos_invoice(
            connection,
            &PosInvoiceRecord {
                lines:invoice.lines.iter().map(|l|PosInvoiceLineRecord{source_line_id:l.source_line_id.clone(),description:l.description.clone(),quantity_milli:l.quantity_milli,unit_price_minor:l.unit_price_minor,tax_bps:l.tax_bps,subtotal_minor:l.subtotal_minor,tax_minor:l.tax_minor,account_id:l.account_id.clone(),source_snapshot:l.source_snapshot.clone()}).collect(),
                invoice_id: invoice.invoice_id.clone(),
                company_id: invoice.company_id.as_str().to_owned(),
                party_id: invoice.party_id.clone(),
                number: invoice.number.clone(),
                invoice_date: invoice.invoice_date.clone(),
                currency: invoice.currency.clone(),
                subtotal_minor: invoice.subtotal_minor,
                tax_minor: invoice.tax_minor,
                total_minor: invoice.total_minor,
                receivable_account_id: invoice.receivable_account_id.clone(),
                revenue_account_id: invoice.revenue_account_id.clone(),
                tax_account_id: invoice.tax_account_id.clone(),
                journal_id: invoice.journal_id.clone(),
                source_id: invoice.sale_id.clone(),
                actor_id: invoice.actor_id.as_str().to_owned(),
                now: invoice.now.get(),
            },
        )
        .await?;
        PgPosCommandRepository::new(connection)
            .attach_invoice(&invoice.sale_id, &invoice.invoice_id)
            .await?;
    }
    for refund_payment in effects.refund_payments {
        insert_pos_refund_payment(
            connection,
            &PosReceiptRecord {
                finance_payment_id: refund_payment.finance_payment_id.clone(),
                company_id: refund_payment.company_id.as_str().to_owned(),
                party_id: refund_payment.party_id.clone(),
                payment_number: refund_payment.number.clone(),
                payment_date: refund_payment.payment_date.clone(),
                currency: refund_payment.currency.clone(),
                amount_minor: refund_payment.amount_minor,
                account_id: refund_payment.account_id.clone(),
                journal_id: refund_payment.journal_id.clone(),
                actor_id: refund_payment.actor_id.as_str().to_owned(),
                now: refund_payment.now.get(),
            },
        )
        .await?;
    }
    for (bank_transaction_id, finance_payment_id) in effects.bank_matches {
        attach_pos_bank_payment(connection, bank_transaction_id, finance_payment_id).await?;
    }
    for allocation in effects.invoice_allocations {
        for payment in &allocation.allocations {
            if payment.amount_minor <= 0 {
                continue;
            }
            sqlx::query("UPDATE finance_payments SET party_id=$1 WHERE id=$2")
                .bind(allocation.party_id.as_deref())
                .bind(&payment.finance_payment_id)
                .execute(&mut *connection)
                .await?;
            sqlx::query(
                "INSERT INTO finance_allocations(id,company_id,payment_id,invoice_id,amount_minor,created_by,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7)",
            )
            .bind(uuid::Uuid::new_v4().to_string())
            .bind(allocation.company_id.as_str())
            .bind(&payment.finance_payment_id)
            .bind(&allocation.invoice_id)
            .bind(payment.amount_minor)
            .bind(allocation.actor_id.as_str())
            .bind(allocation.now.get())
            .execute(&mut *connection)
            .await?;
        }
    }
    for request in effects.sale_money {
        // Finance owns the money utility fences. The snapshot unit refuses to
        // write without them, so take them on this same transaction.
        lock_money_snapshot_sources(connection).await?;
        let evidence = prepare_money_snapshot(
            connection,
            &request.company_id,
            MoneySnapshotInput {
                source_type: request.source_type.clone(),
                source_id: request.source_id.clone(),
                amount_kind: request.amount_kind.clone(),
                transaction_date: request.transaction_date.clone(),
                currency: request.currency.clone(),
                currency_scale: Some(request.currency_scale),
                amount_units: request.amount_units,
            },
            clock,
        )
        .await?;
        evidence.persist(connection).await?;
    }
    for request in effects.sale_documents {
        let customer = erpx_finance_server::public::pos_sources::read_pos_receipt_finance(
            connection,
            &erpx_finance_server::public::pos_sources::PosReceiptFinanceInput {
                company_id: request.company_id.as_str().to_owned(),
                sale_id: request.sale_id.clone(),
                invoice_id: request.invoice_id.clone(),
                party_id: request.party_id.clone(),
                currency: request.currency.clone(),
                invoice_date: request.invoice_date.clone(),
                subtotal_minor: request.subtotal_minor,
                tax_minor: request.tax_minor,
                total_minor: request.total_minor,
            },
        )
        .await?;
        PgPosCommandRepository::new(connection)
            .persist_sale_document(request, customer)
            .await?;
    }
    Ok(())
}

#[cfg(feature = "existing-business")]
fn require_sale_scope(
    company_id: &str,
    branch_id: &str,
    sale_id: &str,
) -> Result<(), BusinessError> {
    for value in [company_id, branch_id, sale_id] {
        if value.trim().is_empty() || value.trim() != value {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_SETTLED_SALE_INCOMPLETE",
                "settled sale scope is required",
            ));
        }
    }
    Ok(())
}

#[cfg(feature = "existing-business")]
pub(crate) async fn load_settled_sale(
    connection: &mut PgConnection,
    company_id: &erpx_platform_shared_server::public::CompanyId,
    branch_id: &str,
    sale_id: &str,
) -> Result<crate::pos_events::SettledSaleEvent, Error> {
    require_sale_scope(company_id.as_str(), branch_id, sale_id)?;
    let row = erpx_pos_server::public::read::lock_sale_for_effect(
        connection,
        company_id,
        branch_id,
        sale_id,
    )
    .await?;
    let event = settled_sale_event(&row, company_id, branch_id, sale_id)?;
    let reversed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM pos_room_charge_reversals WHERE sale_id=$1 AND company_id=$2)",
    )
    .bind(sale_id)
    .bind(company_id.as_str())
    .fetch_one(&mut *connection)
    .await?;
    if reversed {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "POS_SALE_NOT_SETTLED",
            "sale is not settled",
        )
        .into());
    }
    Ok(event)
}

#[cfg(feature = "existing-business")]
async fn require_settled_sale(
    connection: &mut PgConnection,
    request: &erpx_pos_server::public::commands::PosSaleDocumentRequest,
) -> Result<(), Error> {
    load_settled_sale(
        connection,
        &request.company_id,
        request.branch_id.as_str(),
        &request.sale_id,
    )
    .await?;
    Ok(())
}

#[cfg(not(feature = "existing-business"))]
async fn require_settled_sale(
    _connection: &mut PgConnection,
    _request: &erpx_pos_server::public::commands::PosSaleDocumentRequest,
) -> Result<(), Error> {
    Ok(())
}

#[cfg(feature = "existing-business")]
fn settled_sale_event(
    row: &erpx_pos_server::public::read::PosSaleRow,
    company_id: &erpx_platform_shared_server::public::CompanyId,
    branch_id: &str,
    sale_id: &str,
) -> Result<crate::pos_events::SettledSaleEvent, BusinessError> {
    if row.id != sale_id || row.branch_id != branch_id {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "POS_SETTLED_SALE_INCOMPLETE",
            "settled sale event is incomplete",
        ));
    }
    crate::pos_events::SettledSaleEvent::from_owner_row(row, company_id).map_err(|error| {
        let (code, message) = match error {
            crate::pos_events::SettledSaleError::NotSettled => {
                ("POS_SALE_NOT_SETTLED", "sale is not settled")
            }
            crate::pos_events::SettledSaleError::CompanyMismatch => (
                "POS_SETTLED_SALE_INCOMPLETE",
                "sale company does not match expected company",
            ),
            crate::pos_events::SettledSaleError::Incomplete(_) => (
                "POS_SETTLED_SALE_INCOMPLETE",
                "settled sale event is incomplete",
            ),
        };
        BusinessError::new(FailureKind::Unavailable, code, message)
    })
}

#[cfg(all(test, feature = "existing-business"))]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::CompanyId;

    fn row() -> erpx_pos_server::public::read::PosSaleRow {
        erpx_pos_server::public::read::PosSaleRow {
            id: "sale-1".into(),
            company_id: "c1".into(),
            branch_id: "b1".into(),
            register_id: "r1".into(),
            shift_id: "sh1".into(),
            number: "S-1".into(),
            business_date: "2026-12-22".into(),
            state: "completed".into(),
            currency: "THB".into(),
            party_id: None,
            subtotal_minor: 100,
            tax_minor: 7,
            discount_minor: 0,
            total_minor: 107,
            created_by: "u1".into(),
            created_at: 1,
            version: 3,
        }
    }

    #[test]
    fn settled_owner_row_yields_event() {
        let company = CompanyId::new("c1").expect("valid company");
        let event = settled_sale_event(&row(), &company, "b1", "sale-1").expect("settled");
        assert_eq!(event.key(), ("c1", "sale-1"));
        assert_eq!(event.total_minor, 107);
    }

    #[test]
    fn unsettled_and_foreign_rows_fail_the_unit() {
        let company = CompanyId::new("c1").expect("valid company");
        let mut sale = row();
        sale.state = "open".into();
        assert_eq!(
            settled_sale_event(&sale, &company, "b1", "sale-1")
                .unwrap_err()
                .code,
            "POS_SALE_NOT_SETTLED"
        );
        let mut sale = row();
        sale.state = "payment_pending".into();
        assert_eq!(
            settled_sale_event(&sale, &company, "b1", "sale-1")
                .unwrap_err()
                .code,
            "POS_SALE_NOT_SETTLED"
        );
        let mut sale = row();
        sale.state = "cancelled".into();
        assert_eq!(
            settled_sale_event(&sale, &company, "b1", "sale-1")
                .unwrap_err()
                .code,
            "POS_SALE_NOT_SETTLED"
        );
        let mut sale = row();
        sale.company_id = "c2".into();
        assert_eq!(
            settled_sale_event(&sale, &company, "b1", "sale-1")
                .unwrap_err()
                .code,
            "POS_SETTLED_SALE_INCOMPLETE"
        );
    }

    #[test]
    fn blank_sale_scope_is_rejected() {
        for (company, branch, sale) in [
            ("", "b1", "sale-1"),
            ("c1", "", "sale-1"),
            ("c1", "b1", ""),
            ("c1", " ", "sale-1"),
            ("c1", "b1", "  "),
        ] {
            assert_eq!(
                require_sale_scope(company, branch, sale)
                    .unwrap_err()
                    .code,
                "POS_SETTLED_SALE_INCOMPLETE",
                "{company}/{branch}/{sale}"
            );
        }
        assert!(require_sale_scope("c1", "b1", "sale-1").is_ok());
    }

    #[test]
    fn padded_sale_scope_is_rejected() {
        for (company, branch, sale) in [
            (" c1", "b1", "sale-1"),
            ("c1 ", "b1", "sale-1"),
            ("c1", " b1", "sale-1"),
            ("c1", "b1 ", "sale-1"),
            ("c1", "b1", " sale-1"),
            ("c1", "b1", "sale-1 "),
        ] {
            assert_eq!(
                require_sale_scope(company, branch, sale)
                    .unwrap_err()
                    .code,
                "POS_SETTLED_SALE_INCOMPLETE",
                "{company}/{branch}/{sale}"
            );
        }
    }

    #[test]
    fn foreign_branch_and_sale_fail_the_unit() {
        let company = CompanyId::new("c1").expect("valid company");
        let mut sale = row();
        sale.branch_id = "b2".into();
        assert_eq!(
            settled_sale_event(&sale, &company, "b1", "sale-1")
                .unwrap_err()
                .code,
            "POS_SETTLED_SALE_INCOMPLETE"
        );
        let mut sale = row();
        sale.id = "sale-2".into();
        assert_eq!(
            settled_sale_event(&sale, &company, "b1", "sale-1")
                .unwrap_err()
                .code,
            "POS_SETTLED_SALE_INCOMPLETE"
        );
    }
}
