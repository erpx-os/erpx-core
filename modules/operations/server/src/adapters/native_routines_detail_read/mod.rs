//! Native routine-template detail read: owner-local SQL execution and axum
//! ingress for the `GET /routine-templates/{id}` path of the route family.

mod http;
mod postgres;

pub use http::{
    router, router_for_holdings, router_for_holdings_with_scope, router_with_scope,
    TemplateDetailTarget,
};
pub use postgres::{PgTemplateDetailRead, read_template_schedules};
pub use postgres::{DEFAULT_SCOPE, TEMPLATE_DETAIL_SQL, render_detail_sql};
