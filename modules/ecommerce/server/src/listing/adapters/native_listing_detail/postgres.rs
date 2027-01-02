//! Native Ecommerce listing-detail postgres adapter.
//!
//! The retired statement is the closed r3 plan `ecommerceListingRead`
//! (`RD_LISTING`), bound from the owner JSON contract. Its two positional
//! binds are listing id then Company, in the retired order. `to_jsonb(source)`
//! keeps every selected column, including the `channel_status` alias. No
//! statement or relation name is accepted from the wire.

use crate::read_tail::adapters::ecommerce_read_tail_r3::{RD_LISTING, plan};
use crate::listing::adapters::native_listing_detail::application::{ListingDetailFuture, ListingDetailRead};
use crate::listing::adapters::native_listing_detail::domain::{
    ListingDetailScope, ListingRow, unavailable, validate_scope,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::{QueryBuilder, Row};

/// The exact retired listing-read statement from the r3 contract.
pub fn listing_detail_sql() -> &'static str {
    plan(RD_LISTING).expect("closed listing detail plan").sql
}

pub struct PgListingDetailRead {
    pool: DatabasePool,
}

impl PgListingDetailRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

/// Bind the retired statement with its two scope binds in order:
/// listing id, Company.
fn listing_query(statement: &str, scope: &ListingDetailScope) -> QueryBuilder<sqlx::Postgres> {
    let mut parts = statement.split('?');
    let mut query: QueryBuilder<sqlx::Postgres> =
        QueryBuilder::new("SELECT to_jsonb(source) FROM (");
    query.push(parts.next().unwrap_or(""));
    for (index, tail) in parts.enumerate() {
        if index == 0 {
            query.push_bind(scope.listing_id.as_str());
        } else {
            query.push_bind(scope.company_id.as_str());
        }
        query.push(tail);
    }
    query.push(") source");
    query
}

/// Execute the retired owner statement and keep the full row as JSON.
/// The statement text is never taken from the request.
async fn fetch_one(
    pool: DatabasePool,
    statement: &'static str,
    scope: &ListingDetailScope,
) -> Result<Option<ListingRow>, BusinessError> {
    let row = listing_query(statement, scope)
        .build()
        .fetch_optional(pool.raw())
        .await
        .map_err(|_| unavailable())?;
    row.map(|row| row.try_get::<Value, _>(0).map(ListingRow))
        .transpose()
        .map_err(|_| unavailable())
}

impl ListingDetailRead for PgListingDetailRead {
    fn listing<'a>(
        &'a self,
        scope: &'a ListingDetailScope,
    ) -> ListingDetailFuture<'a, Option<ListingRow>> {
        let pool = self.pool.clone();
        let scope = scope.clone();
        Box::pin(async move {
            validate_scope(&scope)?;
            fetch_one(pool, listing_detail_sql(), &scope).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statement_is_the_closed_r3_listing_plan() {
        let sql = listing_detail_sql();
        assert_eq!(
            sql,
            "SELECT l.*,c.company_id,c.status channel_status FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=?"
        );
        assert_eq!(
            sql,
            crate::read_tail::adapters::ecommerce_read_tail_r3::ecommerce_read_tail_r3_sources()
                .ecommerce_listing_read
        );
        assert_eq!(sql.matches('?').count(), 2);
        assert!(sql.starts_with(
            "SELECT l.*,c.company_id,c.status channel_status FROM ecommerce_listings l"
        ));
        assert!(sql.ends_with("WHERE l.id=? AND c.company_id=?"));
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

    #[test]
    fn sqlx_builder_keeps_the_two_scope_binds_in_order() {
        let scope = ListingDetailScope {
            listing_id: "listing-1".to_owned(),
            company_id: "company-1".to_owned(),
        };
        let rendered = listing_query(listing_detail_sql(), &scope).into_sql();
        let rendered = rendered.as_str();
        assert_eq!(rendered.matches('$').count(), 2);
        for placeholder in ["$1", "$2"] {
            assert!(rendered.contains(placeholder), "{placeholder}");
        }
        assert!(rendered.contains("channel_status"));
        assert!(!rendered.contains('?'));
    }
}
