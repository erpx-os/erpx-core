//! Native Ecommerce checkout detail-link postgres adapter.
//!
//! The return statement is rebuilt byte-for-byte with positional binds;
//! the fulfillment statement adds the current Commerce fulfillment facts
//! for the checkout sales order beside the link snapshot columns. Both are
//! executed on the owner pool. `to_jsonb(source)` keeps every selected
//! column, including the Commerce alias columns on return links. No statement
//! or relation name is accepted from the wire.

use crate::checkout::adapters::native_detail_links::application::{DetailLinkFuture, DetailLinkRead};
use crate::checkout::adapters::native_detail_links::domain::{
    DetailLinkScope, DetailLinks, LinkRow, unavailable, validate_scope,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::{QueryBuilder, Row};

pub const FULFILLMENT_LINKS_SQL: &str = "SELECT l.*,f.number fulfillment_number,f.fulfillment_date fulfillment_date,f.version fulfillment_version,f.created_at fulfillment_created_at,f.completion_kind fulfillment_completion_kind,f.completion_note fulfillment_completion_note,f.evidence_note fulfillment_evidence_note FROM ecommerce_fulfillment_links l JOIN ecommerce_checkouts c ON c.id=l.checkout_id JOIN ecommerce_carts cart ON cart.id=c.cart_id LEFT JOIN commerce_fulfillments f ON f.id=l.fulfillment_id AND f.order_id=c.sales_order_id WHERE l.checkout_id=? AND cart.company_id=?";

/// Closed Commerce-owned return projection, inlined byte-for-byte at the join.
pub const COMMERCE_RETURNS_SQL: &str = "SELECT \"id\",\"company_id\",\"branch_id\",\"order_id\",\"fulfillment_id\",\"invoice_id\",\"kind\",\"number\",\"return_date\",\"reason\",\"status\",\"subtotal_minor\",\"tax_minor\",\"total_minor\",\"stock_journal_id\",\"credit_journal_id\",\"version\",\"requested_by\",\"approved_by\",\"created_at\",\"updated_at\",\"credited_minor\",\"refund_minor\",\"base_credit_minor\",\"base_credited_minor\",\"base_refund_minor\",\"fx_journal_id\",\"goods_fx_journal_id\" FROM commerce_returns";

pub const RETURN_LINKS_SQL: &str = "SELECT l.*,r.status current_return_status,r.version current_return_version FROM ecommerce_return_links l JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"order_id\",\"fulfillment_id\",\"invoice_id\",\"kind\",\"number\",\"return_date\",\"reason\",\"status\",\"subtotal_minor\",\"tax_minor\",\"total_minor\",\"stock_journal_id\",\"credit_journal_id\",\"version\",\"requested_by\",\"approved_by\",\"created_at\",\"updated_at\",\"credited_minor\",\"refund_minor\",\"base_credit_minor\",\"base_credited_minor\",\"base_refund_minor\",\"fx_journal_id\",\"goods_fx_journal_id\" FROM commerce_returns) r ON r.id=l.commerce_return_id JOIN ecommerce_checkouts c ON c.id=l.checkout_id JOIN ecommerce_carts cart ON cart.id=c.cart_id WHERE l.checkout_id=? AND cart.company_id=?";

pub struct PgDetailLinkRead {
    pool: DatabasePool,
}

impl PgDetailLinkRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

async fn fetch_rows(
    pool: DatabasePool,
    statement: &str,
    scope: &DetailLinkScope,
) -> Result<Vec<LinkRow>, BusinessError> {
    let mut parts = statement.split('?');
    let mut query = QueryBuilder::new("SELECT to_jsonb(source) FROM (");
    query.push(parts.next().unwrap_or(""));
    for (index, tail) in parts.enumerate() {
        if index == 0 {
            query.push_bind(scope.checkout_id.as_str());
        } else {
            query.push_bind(scope.company_id.as_str());
        }
        query.push(tail);
    }
    query.push(") source");
    let rows = query
        .build()
        .fetch_all(pool.raw())
        .await
        .map_err(|_| unavailable())?;
    rows.into_iter()
        .map(|row| {
            row.try_get::<Value, _>(0)
                .map(LinkRow)
                .map_err(|_| unavailable())
        })
        .collect::<Result<Vec<_>, _>>()
}

impl DetailLinkRead for PgDetailLinkRead {
    fn links<'a>(&'a self, scope: &'a DetailLinkScope) -> DetailLinkFuture<'a, DetailLinks> {
        let pool = self.pool.clone();
        let scope = scope.clone();
        Box::pin(async move {
            validate_scope(&scope)?;
            let fulfillment = fetch_rows(pool.clone(), FULFILLMENT_LINKS_SQL, &scope).await?;
            let returns = fetch_rows(pool, RETURN_LINKS_SQL, &scope).await?;
            Ok(DetailLinks {
                fulfillment,
                returns,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_statements_bind_checkout_then_company_and_stay_read_only() {
        assert_eq!(
            FULFILLMENT_LINKS_SQL,
            "SELECT l.*,f.number fulfillment_number,f.fulfillment_date fulfillment_date,f.version fulfillment_version,f.created_at fulfillment_created_at,f.completion_kind fulfillment_completion_kind,f.completion_note fulfillment_completion_note,f.evidence_note fulfillment_evidence_note FROM ecommerce_fulfillment_links l JOIN ecommerce_checkouts c ON c.id=l.checkout_id JOIN ecommerce_carts cart ON cart.id=c.cart_id LEFT JOIN commerce_fulfillments f ON f.id=l.fulfillment_id AND f.order_id=c.sales_order_id WHERE l.checkout_id=? AND cart.company_id=?"
        );
        assert_eq!(
            RETURN_LINKS_SQL,
            format!(
                "SELECT l.*,r.status current_return_status,r.version current_return_version FROM ecommerce_return_links l JOIN ({COMMERCE_RETURNS_SQL}) r ON r.id=l.commerce_return_id JOIN ecommerce_checkouts c ON c.id=l.checkout_id JOIN ecommerce_carts cart ON cart.id=c.cart_id WHERE l.checkout_id=? AND cart.company_id=?"
            )
        );
        for sql in [FULFILLMENT_LINKS_SQL, RETURN_LINKS_SQL] {
            assert_eq!(sql.matches('?').count(), 2);
            assert!(sql.contains("cart.company_id=?"));
            assert!(sql.starts_with("SELECT "));
            assert!(!sql.contains(';'));
            let upper = sql.to_uppercase();
            assert!(
                !upper.contains("INSERT")
                    && !upper.contains("UPDATE ")
                    && !upper.contains("DELETE")
                    && !upper.contains("FOR UPDATE")
                    && !upper.contains("FOR SHARE")
                    && !upper.contains("LOCK TABLE")
            );
        }
    }

    #[test]
    fn sqlx_builder_keeps_the_checkout_then_company_binds_in_order() {
        let mut parts = RETURN_LINKS_SQL.split('?');
        let mut query = QueryBuilder::new("SELECT to_jsonb(source) FROM (");
        query.push(parts.next().unwrap());
        for (index, tail) in parts.enumerate() {
            if index == 0 {
                query.push_bind("checkout-1");
            } else {
                query.push_bind("company-1");
            }
            query.push(tail);
        }
        query.push(") source");
        let rendered = query.into_sql();
        let rendered = rendered.as_str();
        assert_eq!(rendered.matches('$').count(), 2);
        assert!(rendered.contains("$1"));
        assert!(rendered.contains("$2"));
        assert!(rendered.contains("current_return_version"));
        assert!(!rendered.contains('?'));
    }
}
