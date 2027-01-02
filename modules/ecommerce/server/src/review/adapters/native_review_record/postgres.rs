//! Native Ecommerce review-record postgres adapter.
//!
//! The retired statements are the closed r3 plans
//! `ecommerceChannelReviewRead` (`RD_CHANNEL_REVIEW`) and
//! `ecommerceListingReviewRead` (`RD_LISTING_REVIEW`), bound from the
//! owner JSON contract. Their two positional binds are record id then
//! Company, in the retired order. `to_jsonb(source)` keeps every
//! selected column. No statement or relation name is accepted from
//! the wire; the closed kind discriminator picks the plan.

use crate::read_tail::adapters::ecommerce_read_tail_r3::{RD_CHANNEL_REVIEW, RD_LISTING_REVIEW, plan};
use crate::review::adapters::native_review_record::application::{ReviewRecordFuture, ReviewRecordRead};
use crate::review::adapters::native_review_record::domain::{
    ReviewKind, ReviewRecordScope, ReviewRow, unavailable, validate_scope,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::{QueryBuilder, Row};

/// The exact retired review statement from the r3 contract for one kind.
pub fn review_record_sql(kind: ReviewKind) -> &'static str {
    let plan_kind = match kind {
        ReviewKind::Channel => RD_CHANNEL_REVIEW,
        ReviewKind::Listing => RD_LISTING_REVIEW,
    };
    plan(plan_kind).expect("closed review record plan").sql
}

pub struct PgReviewRecordRead {
    pool: DatabasePool,
}

impl PgReviewRecordRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

/// Bind the retired statement with its two scope binds in order:
/// record id, Company.
fn record_query(statement: &str, scope: &ReviewRecordScope) -> QueryBuilder<sqlx::Postgres> {
    let mut parts = statement.split('?');
    let mut query: QueryBuilder<sqlx::Postgres> =
        QueryBuilder::new("SELECT to_jsonb(source) FROM (");
    query.push(parts.next().unwrap_or(""));
    for (index, tail) in parts.enumerate() {
        if index == 0 {
            query.push_bind(scope.record_id.as_str());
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
    scope: &ReviewRecordScope,
) -> Result<Option<ReviewRow>, BusinessError> {
    let row = record_query(statement, scope)
        .build()
        .fetch_optional(pool.raw())
        .await
        .map_err(|_| unavailable())?;
    row.map(|row| row.try_get::<Value, _>(0).map(ReviewRow))
        .transpose()
        .map_err(|_| unavailable())
}

impl ReviewRecordRead for PgReviewRecordRead {
    fn record<'a>(
        &'a self,
        scope: &'a ReviewRecordScope,
    ) -> ReviewRecordFuture<'a, Option<ReviewRow>> {
        let pool = self.pool.clone();
        let scope = scope.clone();
        Box::pin(async move {
            validate_scope(&scope)?;
            fetch_one(pool, review_record_sql(scope.kind), &scope).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_are_the_closed_r3_review_plans() {
        let sources = crate::read_tail::adapters::ecommerce_read_tail_r3::ecommerce_read_tail_r3_sources();
        // The channel-review frame keeps its retired double space byte-for-byte.
        assert_eq!(
            review_record_sql(ReviewKind::Channel),
            "SELECT x.* FROM ecommerce_channels x  WHERE x.id=? AND x.company_id=?"
        );
        assert_eq!(
            review_record_sql(ReviewKind::Channel),
            sources.ecommerce_channel_review_read
        );
        assert_eq!(
            review_record_sql(ReviewKind::Listing),
            "SELECT x.*,c.company_id FROM ecommerce_listings x JOIN ecommerce_channels c ON c.id=x.channel_id WHERE x.id=? AND c.company_id=?"
        );
        assert_eq!(
            review_record_sql(ReviewKind::Listing),
            sources.ecommerce_listing_review_read
        );
        for kind in [ReviewKind::Channel, ReviewKind::Listing] {
            let sql = review_record_sql(kind);
            assert_eq!(sql.matches('?').count(), 2, "{}", kind.as_str());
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
    fn sqlx_builder_keeps_the_two_scope_binds_in_order() {
        for kind in [ReviewKind::Channel, ReviewKind::Listing] {
            let scope = ReviewRecordScope {
                kind,
                record_id: "record-1".to_owned(),
                company_id: "company-1".to_owned(),
            };
            let rendered = record_query(review_record_sql(kind), &scope).into_sql();
            let rendered = rendered.as_str();
            assert_eq!(rendered.matches('$').count(), 2, "{}", kind.as_str());
            for placeholder in ["$1", "$2"] {
                assert!(rendered.contains(placeholder), "{placeholder}");
            }
            assert!(!rendered.contains('?'));
        }
    }
}
