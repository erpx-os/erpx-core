//! Native routine-template list read: owner-local SQL execution and axum
//! ingress for the `GET /routine-templates` route family.

mod http;
mod postgres;

pub use http::{
    TemplateReadTarget, router, router_for_holdings, router_with_scope,
};
pub use postgres::PgTemplateRead;
pub use postgres::{TEMPLATE_LIST_SQL, render_list_sql, sql_oracle};
