//! Finance facts retained during a private Supplier Bill attachment read.
use super::supplier_bill::lock_supplier_bill_read_sources;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId};
use sqlx::PgConnection;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SupplierBillAttachmentSource {
    pub image: String,
    pub party_id: String,
    pub journal_id: Option<String>,
}

/// Read the exact scoped payable invoice image on the caller's serializable
/// connection. The caller must acquire all relevant source leases before the
/// first snapshot and apply the selected actor's authority separately.
pub async fn read_supplier_bill_attachment_source(
    connection: &mut PgConnection,
    company: &CompanyId,
    invoice_id: &str,
) -> Result<Option<SupplierBillAttachmentSource>, PgTransactionError<BusinessError>> {
    lock_supplier_bill_read_sources(connection).await?;
    let row: Option<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT to_jsonb(i)::text, i.party_id, i.journal_id \
         FROM public.finance_invoices i WHERE i.id=$1 AND i.company_id=$2 AND i.kind='payable'",
    )
    .bind(invoice_id)
    .bind(company.as_str())
    .fetch_optional(connection)
    .await?;
    Ok(row.map(
        |(image, party_id, journal_id)| SupplierBillAttachmentSource {
            image,
            party_id,
            journal_id,
        },
    ))
}

/// Opaque owner images used to detect Finance source changes during a file read.
#[derive(Clone, Eq, PartialEq)]
pub struct FinanceAttachmentSourceImage {
    documents: String,
    journals: String,
}

/// Capture the Finance records linked by selected invoice, party, and journal
/// identifiers. The caller supplies owner-derived identifiers and holds the
/// source leases for the duration of the read. These images do not grant access.
pub async fn read_finance_attachment_source_image(
    connection: &mut PgConnection,
    company: &CompanyId,
    party_ids: &[String],
    invoice_ids: &[String],
    journal_ids: &[String],
) -> Result<FinanceAttachmentSourceImage, PgTransactionError<BusinessError>> {
    lock_supplier_bill_read_sources(connection).await?;
    let (documents, mut linked_journals): (String, Vec<String>) = sqlx::query_as(
        "WITH invoices AS MATERIALIZED (
            SELECT i.* FROM finance_invoices i WHERE i.company_id=$1 AND i.id=ANY($2::text[])
        )
        SELECT jsonb_build_object(
            'parties', (SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id)
                        FROM finance_parties p WHERE p.company_id=$1 AND p.id=ANY($3::text[])),
            'invoices', (SELECT jsonb_agg(to_jsonb(i) ORDER BY i.id) FROM invoices i),
            'lines', (SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id)
                      FROM invoices i JOIN finance_invoice_line_versions l
                           ON l.invoice_id=i.id AND l.company_id=i.company_id),
            'payments', (SELECT jsonb_agg(jsonb_build_object('allocation',to_jsonb(a),'payment',to_jsonb(p))
                                         ORDER BY a.payment_id,a.invoice_id)
                         FROM invoices i JOIN finance_allocations a ON a.invoice_id=i.id AND a.company_id=i.company_id
                         LEFT JOIN finance_payments p ON p.id=a.payment_id AND p.company_id=i.company_id),
            'refunds', (SELECT jsonb_agg(jsonb_build_object(
                            'refund',to_jsonb(r),
                            'instructions',(SELECT jsonb_agg(to_jsonb(instruction) ORDER BY instruction.id)
                                            FROM finance_refund_instructions instruction
                                            WHERE instruction.obligation_id=r.id
                                            AND instruction.company_id=r.company_id)) ORDER BY r.id)
                        FROM finance_refund_obligations r
                        WHERE r.company_id=$1 AND r.invoice_id IN (SELECT id FROM invoices))
        )::text, ARRAY(SELECT journal_id FROM invoices WHERE journal_id IS NOT NULL)",
    )
    .bind(company.as_str())
    .bind(invoice_ids)
    .bind(party_ids)
    .fetch_one(&mut *connection)
    .await?;

    linked_journals.extend_from_slice(journal_ids);
    linked_journals.sort_unstable();
    linked_journals.dedup();
    let journals: String = sqlx::query_scalar(
        "WITH roots AS MATERIALIZED (
            SELECT j.* FROM finance_journals j WHERE j.company_id=$1 AND j.id=ANY($2::text[])
        ), journals AS MATERIALIZED (
            SELECT * FROM roots
            UNION
            SELECT secondary.* FROM roots j
            JOIN finance_book_postings p ON p.primary_journal_id=j.id AND p.company_id=j.company_id
            JOIN finance_journals secondary ON secondary.id=p.secondary_journal_id
                 AND secondary.company_id=j.company_id
        )
        SELECT jsonb_build_object(
            'journals', (SELECT jsonb_agg(to_jsonb(j) ORDER BY j.id) FROM journals j),
            'lines', (SELECT jsonb_agg(jsonb_build_object('line',to_jsonb(l),'account',to_jsonb(a))
                                      ORDER BY l.id)
                      FROM journals j JOIN finance_journal_lines l ON l.journal_id=j.id
                      LEFT JOIN finance_accounts a ON a.id=l.account_id AND a.company_id=j.company_id AND a.chart_id=j.chart_id),
            'books', (SELECT jsonb_agg(jsonb_build_object('posting',to_jsonb(p),'rule',to_jsonb(r))
                                      ORDER BY p.primary_journal_id,p.rule_id)
                      FROM roots j JOIN finance_book_postings p
                           ON p.primary_journal_id=j.id AND p.company_id=j.company_id
                      LEFT JOIN finance_book_rules r ON r.id=p.rule_id AND r.company_id=j.company_id)
        )::text",
    )
    .bind(company.as_str())
    .bind(linked_journals)
    .fetch_one(connection)
    .await?;

    Ok(FinanceAttachmentSourceImage {
        documents,
        journals,
    })
}
