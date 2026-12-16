//! Commerce's order and fulfillment facts for a retained Supplier Bill file read.
use erpx_platform_shared_server::public::{CompanyId, RecordId};
use sqlx::{PgConnection, Row};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SupplierBillFulfillmentSource {
    pub image: String,
    pub order_id: String,
    pub party_id: String,
    pub invoice_ids: Vec<String>,
    pub journal_ids: Vec<Option<String>>,
    pub order_line_ids: Vec<String>,
    pub fulfillment_line_ids: Vec<String>,
    pub lot_ids: Vec<String>,
}

/// Read the exact original Commerce fulfillment observation. The caller
/// supplies a receipt selected by the payable invoice's Purchase FK and
/// retains all source leases on this connection.
pub async fn read_supplier_bill_fulfillment_source(
    connection: &mut PgConnection,
    company: &CompanyId,
    fulfillment: &RecordId,
) -> Result<Option<SupplierBillFulfillmentSource>, sqlx::Error> {
    let row = sqlx::query(FULFILLMENT_SOURCE)
        .bind(fulfillment.as_str())
        .bind(company.as_str())
        .fetch_optional(connection)
        .await?;
    row.map(|row| {
        Ok(SupplierBillFulfillmentSource {
            image: row.try_get("image")?,
            order_id: row.try_get("order_id")?,
            party_id: row.try_get("party_id")?,
            invoice_ids: row.try_get("invoice_ids")?,
            journal_ids: row.try_get("journal_ids")?,
            order_line_ids: row.try_get("order_line_ids")?,
            fulfillment_line_ids: row.try_get("fulfillment_line_ids")?,
            lot_ids: row.try_get("lot_ids")?,
        })
    })
    .transpose()
}

const FULFILLMENT_SOURCE: &str = r#"
SELECT jsonb_build_object(
    'order', to_jsonb(o),
    'warehouse', to_jsonb(w),
    'lines', (
        SELECT jsonb_agg(jsonb_build_object('line', to_jsonb(l), 'product', to_jsonb(p)) ORDER BY l.id)
        FROM commerce_order_lines l
        LEFT JOIN commerce_products p ON p.id=l.product_id AND p.company_id=o.company_id
        WHERE l.order_id=o.id
    ),
    'fulfillments', (
        SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text)
        FROM commerce_fulfillments child WHERE child.order_id=o.id
    ),
    'fulfillmentLines', (
        SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text)
        FROM commerce_fulfillment_lines child
        WHERE EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)
    ),
    'evidence', (
        SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text)
        FROM commerce_fulfillment_evidence child
        WHERE EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)
    ),
    'valuations', (
        SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text)
        FROM commerce_goods_valuations child
        WHERE child.company_id=o.company_id
            AND EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)
    ),
    'returns', (
        SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text)
        FROM commerce_returns child WHERE child.order_id=o.id AND child.company_id=o.company_id
    ),
    'returnLines', (
        SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text)
        FROM commerce_return_lines child
        WHERE EXISTS(SELECT 1 FROM commerce_returns r WHERE r.id=child.return_id AND r.order_id=o.id AND r.company_id=o.company_id)
    ),
    'returnLots', (
        SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text)
        FROM commerce_return_lot_allocations child
        WHERE EXISTS(
            SELECT 1 FROM commerce_return_lines l
            JOIN commerce_returns r ON r.id=l.return_id AND r.order_id=o.id AND r.company_id=o.company_id
            WHERE l.id=child.return_line_id
        )
    ),
    'returnMoves', (
        SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text)
        FROM commerce_return_stock_moves child
        WHERE EXISTS(SELECT 1 FROM commerce_returns r WHERE r.id=child.return_id AND r.order_id=o.id AND r.company_id=o.company_id)
    ),
    'invoiceCarrying', (
        SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text)
        FROM commerce_invoice_goods_carrying child
        WHERE child.company_id=o.company_id
            AND EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.invoice_id=child.invoice_id AND f.order_id=o.id)
    ),
    'stock', (
        SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text)
        FROM commerce_stock child
        WHERE child.warehouse_id=o.warehouse_id
            AND EXISTS(SELECT 1 FROM commerce_order_lines l WHERE l.order_id=o.id AND l.product_id=child.product_id)
    )
)::text AS image,
o.id AS order_id,
o.party_id,
ARRAY(
    SELECT invoice_id FROM commerce_fulfillments WHERE order_id=o.id AND invoice_id IS NOT NULL
    UNION SELECT invoice_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id
) AS invoice_ids,
ARRAY(
    SELECT journal_id FROM commerce_fulfillments WHERE order_id=o.id AND journal_id IS NOT NULL
    UNION SELECT stock_journal_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id
    UNION SELECT credit_journal_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id
    UNION SELECT goods_fx_journal_id FROM commerce_returns WHERE order_id=o.id AND company_id=o.company_id
) AS journal_ids,
ARRAY(SELECT id FROM commerce_order_lines WHERE order_id=o.id) AS order_line_ids,
ARRAY(
    SELECT l.id FROM commerce_fulfillment_lines l
    JOIN commerce_fulfillments f ON f.id=l.fulfillment_id WHERE f.order_id=o.id
) AS fulfillment_line_ids,
ARRAY(
    SELECT a.lot_id FROM commerce_return_lot_allocations a
    JOIN commerce_return_lines l ON l.id=a.return_line_id
    JOIN commerce_returns r ON r.id=l.return_id AND r.order_id=o.id AND r.company_id=o.company_id
) AS lot_ids
FROM commerce_orders o
JOIN commerce_fulfillments selected ON selected.order_id=o.id
LEFT JOIN commerce_warehouses w ON w.id=o.warehouse_id AND w.company_id=o.company_id
WHERE selected.id=$1 AND o.company_id=$2
"#;
