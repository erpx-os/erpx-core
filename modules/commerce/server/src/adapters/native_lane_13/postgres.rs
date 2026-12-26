//! sqlx execution for the native Commerce entrypoint read family.
//!
//! Each statement starts from the retired TypeScript text (only `?` binds are
//! translated to positional `$1`/`$2`). The Company predicate is bound by the
//! owner; no caller-supplied predicate or projection reaches this adapter.

use super::application::{
    BillingReadFuture, BillingTestRead, CommerceEntrypointRead, CommerceInvoiceRead,
    EntrypointReadFuture, InvoiceReadFuture,
};
use super::domain::{
    BillingEntry, BillingFacts, BillingTestReadKind, BillingTotals, CommandTarget,
    EntrypointFacts, EntrypointKind, InvoiceFacts, InvoiceReadKind, SalesLine,
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgUnitOfWork, TransactionOptions};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Row;

const ORDER_KIND_SQL: &str =
    "SELECT kind FROM commerce_orders WHERE id=$1 AND company_id=$2";
const ORDER_FACTS_SQL: &str =
    "SELECT kind,state FROM commerce_orders WHERE id=$1 AND company_id=$2";
const FULFILLMENT_KIND_SQL: &str = "SELECT o.kind FROM commerce_fulfillments f \
     JOIN commerce_orders o ON o.id=f.order_id WHERE f.id=$1 AND o.company_id=$2";
const INVOICE_KIND_SQL: &str = "SELECT o.kind FROM commerce_fulfillments f \
     JOIN commerce_orders o ON o.id=f.order_id WHERE f.invoice_id=$1 AND o.company_id=$2";
const RETURN_KIND_SQL: &str =
    "SELECT o.kind FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id \
     WHERE r.id=$1 AND o.company_id=$2";

/// Registered statement for a discriminator. Kept public so the contract test
/// can pin the rendered SQL/result oracle without a live database.
pub const fn statement_for(kind: EntrypointKind) -> &'static str {
    match kind {
        EntrypointKind::OrderKind => ORDER_KIND_SQL,
        EntrypointKind::OrderFacts => ORDER_FACTS_SQL,
        EntrypointKind::FulfillmentKind => FULFILLMENT_KIND_SQL,
        EntrypointKind::InvoiceKind => INVOICE_KIND_SQL,
        EntrypointKind::ReturnKind => RETURN_KIND_SQL,
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_ENTRYPOINT_READ_UNAVAILABLE",
        "The native Commerce entrypoint read service is unavailable.",
    )
}

/// Postgres-backed owner reader. `commerce_orders`, `commerce_fulfillments`,
/// `commerce_returns` and their identity joins are Commerce-owned tables; this
/// read grants no module, permission or cross-owner authority.
pub struct PgCommerceEntrypointRead {
    pool: DatabasePool,
}

impl PgCommerceEntrypointRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl CommerceEntrypointRead for PgCommerceEntrypointRead {
    fn read<'a>(
        &'a self,
        company: &'a str,
        kind: EntrypointKind,
        id: &'a str,
    ) -> EntrypointReadFuture<'a, Option<EntrypointFacts>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = company.to_owned();
        let id = id.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let id = id.clone();
                Box::pin(async move {
                    let sql = statement_for(kind);
                    let row = sqlx::query(sql)
                        .bind(id.as_str())
                        .bind(company.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    row.map(|row| {
                        let value = row.try_get::<String, _>("kind").map_err(|_| unavailable())?;
                        let state = if kind.carries_state() {
                            Some(row.try_get::<String, _>("state").map_err(|_| unavailable())?)
                        } else {
                            None
                        };
                        Ok(EntrypointFacts { kind: value, state })
                    })
                    .transpose()
                })
            })
            .await
            .map_err(|error| match error {
                erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(error) => error,
                erpx_platform_runtime_server::public::postgres::PgTransactionError::Persistence(_) => {
                    unavailable()
                }
            })
        })
    }
}

// ---- Invoice/delivery reads ---------------------------------------------
// Byte-identical to the retired TypeScript statements apart from `?` binds
// becoming positional `$1`/`$2`. The Company predicate stays an owner bind.

const DELIVERY_TARGET_SQL: &str = "SELECT f.order_id FROM commerce_fulfillments f \
     JOIN commerce_orders o ON o.id=f.order_id WHERE f.id=$1 AND o.company_id=$2";
const INVOICE_SALES_LINES_SQL: &str = "SELECT fl.id,fl.fulfillment_id,ol.description,\
     fl.quantity_milli,ol.price_minor,ol.tax_bps,fl.subtotal_minor,fl.tax_minor,\
     ol.item_type,ol.product_id,f.fulfillment_date completion_date \
     FROM commerce_fulfillment_lines fl JOIN commerce_fulfillments f ON f.id=fl.fulfillment_id \
     JOIN commerce_order_lines ol ON ol.id=fl.order_line_id JOIN commerce_orders o ON o.id=f.order_id \
     WHERE f.invoice_id=$1 AND o.company_id=$2 AND o.kind='sales' \
     ORDER BY f.created_at,f.id,ol.ordinal,fl.id";

pub const fn invoice_statement_for(kind: InvoiceReadKind) -> &'static str {
    match kind {
        InvoiceReadKind::DeliveryTarget => DELIVERY_TARGET_SQL,
        InvoiceReadKind::InvoiceSalesLines => INVOICE_SALES_LINES_SQL,
    }
}

pub struct PgCommerceInvoiceRead {
    pool: DatabasePool,
}

impl PgCommerceInvoiceRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

fn invoice_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_INVOICE_READ_UNAVAILABLE",
        "The native Commerce invoice read service is unavailable.",
    )
}

impl CommerceInvoiceRead for PgCommerceInvoiceRead {
    fn read<'a>(
        &'a self,
        company: &'a str,
        kind: InvoiceReadKind,
        id: &'a str,
    ) -> InvoiceReadFuture<'a, InvoiceFacts> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = company.to_owned();
        let id = id.to_owned();
        Box::pin(async move {
            let facts = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    let id = id.clone();
                    Box::pin(async move {
                        let sql = invoice_statement_for(kind);
                        match kind {
                            InvoiceReadKind::DeliveryTarget => {
                                let row = sqlx::query(sql)
                                    .bind(id.as_str())
                                    .bind(company.as_str())
                                    .fetch_optional(&mut *connection)
                                    .await
                                    .map_err(|_| invoice_unavailable())?;
                                let target = row
                                    .map(|row| {
                                        row.try_get::<String, _>("order_id")
                                            .map(|order_id| CommandTarget {
                                                kind: "order".to_owned(),
                                                id: order_id,
                                                action: "invoice".to_owned(),
                                            })
                                            .map_err(|_| invoice_unavailable())
                                    })
                                    .transpose()?;
                                Ok(InvoiceFacts::Target(target))
                            }
                            InvoiceReadKind::InvoiceSalesLines => {
                                let rows = sqlx::query(sql)
                                    .bind(id.as_str())
                                    .bind(company.as_str())
                                    .fetch_all(&mut *connection)
                                    .await
                                    .map_err(|_| invoice_unavailable())?;
                                let lines = rows
                                    .into_iter()
                                    .map(|row| {
                                        Ok(SalesLine {
                                            id: row.try_get("id").map_err(|_| invoice_unavailable())?,
                                            fulfillment_id: row.try_get("fulfillment_id").map_err(|_| invoice_unavailable())?,
                                            description: row.try_get("description").map_err(|_| invoice_unavailable())?,
                                            quantity_milli: row.try_get("quantity_milli").map_err(|_| invoice_unavailable())?,
                                            price_minor: row.try_get("price_minor").map_err(|_| invoice_unavailable())?,
                                            tax_bps: row.try_get("tax_bps").map_err(|_| invoice_unavailable())?,
                                            subtotal_minor: row.try_get("subtotal_minor").map_err(|_| invoice_unavailable())?,
                                            tax_minor: row.try_get("tax_minor").map_err(|_| invoice_unavailable())?,
                                            item_type: row.try_get("item_type").map_err(|_| invoice_unavailable())?,
                                            product_id: row.try_get("product_id").map_err(|_| invoice_unavailable())?,
                                            completion_date: row.try_get("completion_date").map_err(|_| invoice_unavailable())?,
                                        })
                                    })
                                    .collect::<Result<Vec<_>, BusinessError>>()?;
                                Ok(InvoiceFacts::Lines(lines))
                            }
                        }
                    })
                })
                .await
                .map_err(|error| match error {
                    erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(error) => error,
                    erpx_platform_runtime_server::public::postgres::PgTransactionError::Persistence(_) => {
                        invoice_unavailable()
                    }
                })?;
            Ok(facts)
        })
    }
}

const BILLING_ENTRY_SQL: &str = "SELECT e.entry_kind,e.amount_satang \
    FROM billing_test_finance_entries e JOIN billing_test_finance_documents d \
    ON d.stripe_invoice_id=e.stripe_invoice_id WHERE e.source_key=$1 AND d.company_id=$2";
const BILLING_TOTALS_SQL: &str = "SELECT \
    COALESCE(SUM(CASE WHEN e.entry_kind='issued' THEN e.amount_satang ELSE 0 END),0)::bigint issued,\
    COALESCE(SUM(CASE WHEN e.entry_kind='receipt' THEN e.amount_satang ELSE 0 END),0)::bigint received,\
    COALESCE(SUM(CASE WHEN e.entry_kind='void' THEN e.amount_satang ELSE 0 END),0)::bigint reversed,\
    COALESCE(SUM(CASE WHEN e.entry_kind='credit' THEN e.amount_satang WHEN e.entry_kind='credit_reversal' THEN -e.amount_satang ELSE 0 END),0)::bigint credited \
    FROM billing_test_finance_entries e JOIN billing_test_finance_documents d \
    ON d.stripe_invoice_id=e.stripe_invoice_id WHERE e.stripe_invoice_id=$1 AND d.company_id=$2";

pub const fn billing_statement_for(kind: BillingTestReadKind) -> &'static str {
    match kind {
        BillingTestReadKind::EntryBySourceKey => BILLING_ENTRY_SQL,
        BillingTestReadKind::EntryTotalsByStripe => BILLING_TOTALS_SQL,
    }
}

pub struct PgCommerceBillingTestRead {
    pool: DatabasePool,
}

impl PgCommerceBillingTestRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

fn billing_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_BILLING_TEST_READ_UNAVAILABLE",
        "The native Commerce billing test read service is unavailable.",
    )
}

impl BillingTestRead for PgCommerceBillingTestRead {
    fn read<'a>(
        &'a self,
        company: &'a str,
        kind: BillingTestReadKind,
        id: &'a str,
    ) -> BillingReadFuture<'a, BillingFacts> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = company.to_owned();
        let id = id.to_owned();
        Box::pin(async move {
            let facts = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    let id = id.clone();
                    Box::pin(async move {
                        let sql = billing_statement_for(kind);
                        match kind {
                            BillingTestReadKind::EntryBySourceKey => {
                                let row = sqlx::query(sql)
                                    .bind(id.as_str())
                                    .bind(company.as_str())
                                    .fetch_optional(&mut *connection)
                                    .await
                                    .map_err(|_| billing_unavailable())?;
                                let entry = row
                                    .map(|row| {
                                        Ok::<BillingEntry, BusinessError>(BillingEntry {
                                            entry_kind: row
                                                .try_get("entry_kind")
                                                .map_err(|_| billing_unavailable())?,
                                            amount_satang: row
                                                .try_get("amount_satang")
                                                .map_err(|_| billing_unavailable())?,
                                        })
                                    })
                                    .transpose()?;
                                Ok(BillingFacts::Entry(entry))
                            }
                            BillingTestReadKind::EntryTotalsByStripe => {
                                let row = sqlx::query(sql)
                                    .bind(id.as_str())
                                    .bind(company.as_str())
                                    .fetch_one(&mut *connection)
                                    .await
                                    .map_err(|_| billing_unavailable())?;
                                Ok(BillingFacts::Totals(BillingTotals {
                                    issued: row.try_get("issued").map_err(|_| billing_unavailable())?,
                                    received: row
                                        .try_get("received")
                                        .map_err(|_| billing_unavailable())?,
                                    reversed: row
                                        .try_get("reversed")
                                        .map_err(|_| billing_unavailable())?,
                                    credited: row
                                        .try_get("credited")
                                        .map_err(|_| billing_unavailable())?,
                                }))
                            }
                        }
                    })
                })
                .await
                .map_err(|error| match error {
                    erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(error) => error,
                    erpx_platform_runtime_server::public::postgres::PgTransactionError::Persistence(_) => {
                        billing_unavailable()
                    }
                })?;
            Ok(facts)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn sha(value: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(value.as_bytes());
        hasher.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn rendered_sql_oracle_is_stable() {
        let sql = [
            statement_for(EntrypointKind::OrderKind),
            statement_for(EntrypointKind::OrderFacts),
            statement_for(EntrypointKind::FulfillmentKind),
            statement_for(EntrypointKind::InvoiceKind),
            statement_for(EntrypointKind::ReturnKind),
        ];
        let joined = sql.join("\n");
        assert_eq!(
            sha(&joined),
            "b1dd9830f8cf1f007e2119df70f21ed6f53c7baa61d1b6ff15ad362376ee39b1"
        );
        for statement in sql {
            assert!(statement.starts_with("SELECT "));
            assert!(statement.contains("company_id=$2"));
            assert!(!statement.contains('?'));
            assert!(!statement.contains("FOR UPDATE"));
        }
    }

    #[test]
    fn state_column_is_selected_only_for_order_facts() {
        assert!(statement_for(EntrypointKind::OrderFacts).contains("kind,state"));
        for kind in [
            EntrypointKind::OrderKind,
            EntrypointKind::FulfillmentKind,
            EntrypointKind::InvoiceKind,
            EntrypointKind::ReturnKind,
        ] {
            assert!(!statement_for(kind).contains("state"));
        }
    }

    #[test]
    fn invoice_sql_oracle_is_stable() {
        let sql = [
            invoice_statement_for(InvoiceReadKind::DeliveryTarget),
            invoice_statement_for(InvoiceReadKind::InvoiceSalesLines),
        ];
        assert_eq!(
            sha(&sql.join("\n")),
            "a0b282e0aa679a4ec0ffb3c02242f6eb24615795195aeab352b7909133bf72bd"
        );
        for statement in sql {
            assert!(statement.starts_with("SELECT "));
            assert!(statement.contains("company_id=$2"));
            assert!(!statement.contains('?'));
            assert!(!statement.contains("FOR UPDATE"));
            assert!(!statement.contains("LOCK TABLE"));
        }
        assert!(invoice_statement_for(InvoiceReadKind::InvoiceSalesLines).contains("completion_date"));
    }

    #[test]
    fn billing_sql_oracle_is_stable_and_company_scoped() {
        let sql = [
            billing_statement_for(BillingTestReadKind::EntryBySourceKey),
            billing_statement_for(BillingTestReadKind::EntryTotalsByStripe),
        ];
        assert_eq!(
            sha(&sql.join("\n")),
            "3b4318d1864d7ed0a63cd7e8653afd0c660ab508eb3a7f5eeea2757edf5f8239"
        );
        for statement in sql {
            assert!(statement.starts_with("SELECT "));
            assert!(statement.contains("d.company_id=$2"));
            assert!(statement.contains("billing_test_finance_documents d"));
            assert!(!statement.contains('?'));
            assert!(!statement.contains("FOR UPDATE"));
            assert!(!statement.contains("LOCK TABLE"));
        }
        let totals = billing_statement_for(BillingTestReadKind::EntryTotalsByStripe);
        for alias in ["issued", "received", "reversed", "credited"] {
            assert!(totals.contains(alias));
        }
        assert!(billing_statement_for(BillingTestReadKind::EntryBySourceKey).contains("e.source_key=$1"));
    }
}
