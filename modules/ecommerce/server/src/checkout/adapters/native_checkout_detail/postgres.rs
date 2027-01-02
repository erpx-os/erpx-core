//! Native Ecommerce checkout-detail postgres adapter.
//!
//! The retired statement is the closed r3 plan
//! `ecommerceCheckoutDetailRead` (`RD_CHECKOUT_DETAIL`), bound from the
//! owner JSON contract. Its six positional binds are checkout, Company,
//! branch, branch, department, department in the retired order, with
//! `None` selectors becoming SQL NULL predicates. `to_jsonb(source)`
//! keeps every selected column. No statement or relation name is
//! accepted from the wire.

use crate::read_tail::adapters::ecommerce_read_tail_r3::{RD_CHECKOUT_DETAIL, plan};
use crate::checkout::adapters::native_checkout_detail::application::{
    CheckoutDetailFuture, CheckoutDetailRead,
};
use crate::checkout::adapters::native_checkout_detail::domain::{
    CheckoutDetailScope, CheckoutRow, unavailable, validate_scope,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::{QueryBuilder, Row};

/// The exact retired checkout-detail statement from the r3 contract.
pub fn checkout_detail_sql() -> &'static str {
    plan(RD_CHECKOUT_DETAIL)
        .expect("closed checkout detail plan")
        .sql
}

pub struct PgCheckoutDetailRead {
    pool: DatabasePool,
}

impl PgCheckoutDetailRead {
    pub async fn read_authorized(
        connection: &mut sqlx::PgConnection,
        scope: &CheckoutDetailScope,
    ) -> Result<Value, BusinessError> {
        validate_scope(scope)?;
        let mut query = detail_query(checkout_detail_sql(), scope);
        query.push(" WHERE EXISTS (SELECT 1 FROM commerce_orders o WHERE o.id=source.sales_order_id AND o.company_id=")
            .push_bind(scope.company_id.as_str())
            .push(" AND o.kind='sales' AND o.branch_id=source.branch_id AND o.department_id IS NOT DISTINCT FROM source.department_id)");
        let row = query.build().fetch_optional(&mut *connection).await
            .map_err(|_| unavailable())?
            .ok_or_else(super::domain::not_found)?;
        let value: Value = row.try_get(0).map_err(|_| unavailable())?;
        Ok(super::domain::project(&value, &scope.checkout_id)?.0)
    }

    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

/// Bind the retired statement with its six scope binds in order:
/// checkout, Company, branch, branch, department, department.
/// `?::text IS NULL` needs real NULLs, so the branch and department
/// selectors stay typed Options.
fn detail_query(statement: &str, scope: &CheckoutDetailScope) -> QueryBuilder<sqlx::Postgres> {
    let mut parts = statement.split('?');
    let mut query: QueryBuilder<sqlx::Postgres> =
        QueryBuilder::new("SELECT to_jsonb(source) FROM (");
    query.push(parts.next().unwrap_or(""));
    for (index, tail) in parts.enumerate() {
        if index == 0 {
            query.push_bind(scope.checkout_id.as_str());
        } else if index == 1 {
            query.push_bind(scope.company_id.as_str());
        } else if index <= 3 {
            query.push_bind(scope.branch_id.as_deref());
        } else {
            query.push_bind(scope.department_id.as_deref());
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
    scope: &CheckoutDetailScope,
) -> Result<Option<CheckoutRow>, BusinessError> {
    let row = detail_query(statement, scope)
        .build()
        .fetch_optional(pool.raw())
        .await
        .map_err(|_| unavailable())?;
    row.map(|row| row.try_get::<Value, _>(0).map(CheckoutRow))
        .transpose()
        .map_err(|_| unavailable())
}

impl CheckoutDetailRead for PgCheckoutDetailRead {
    fn checkout<'a>(
        &'a self,
        scope: &'a CheckoutDetailScope,
    ) -> CheckoutDetailFuture<'a, Option<CheckoutRow>> {
        let pool = self.pool.clone();
        let scope = scope.clone();
        Box::pin(async move {
            validate_scope(&scope)?;
            fetch_one(pool, checkout_detail_sql(), &scope).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statement_is_the_closed_r3_checkout_detail_plan() {
        let sql = checkout_detail_sql();
        assert_eq!(
            sql,
            crate::read_tail::adapters::ecommerce_read_tail_r3::ecommerce_read_tail_r3_sources()
                .ecommerce_checkout_detail_read
        );
        assert_eq!(sql.matches('?').count(), 6);
        assert!(sql.starts_with("SELECT x.*,c.channel_id,c.party_id,c.warehouse_id,c.branch_id,c.department_id,o.number,o.state order_state FROM ecommerce_checkouts x"));
        assert!(sql.ends_with(
            "WHERE x.id=? AND c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?)"
        ));
        let upper = sql.to_uppercase();
        assert!(!sql.contains(';'));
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
    fn sqlx_builder_keeps_the_six_scope_binds_in_order() {
        let scope = CheckoutDetailScope {
            checkout_id: "checkout-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: None,
        };
        let rendered = detail_query(checkout_detail_sql(), &scope).into_sql();
        let rendered = rendered.as_str();
        assert_eq!(rendered.matches('$').count(), 6);
        for placeholder in ["$1", "$2", "$3", "$4", "$5", "$6"] {
            assert!(rendered.contains(placeholder), "{placeholder}");
        }
        assert!(rendered.contains("order_state"));
        assert!(!rendered.contains('?'));
    }
}
