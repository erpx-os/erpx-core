//! Native R3 owner slice for `GET .../people/explorer-detail`.
//!
//! Selection resolution (person/company through People/Organization-owned
//! rows) executes with sqlx in `postgres`; the retained tab set, route
//! bounds, section visibility gates, pay-field stripping and the
//! pay-only person subset live in `domain`/`http`. The detail aggregate
//! is cross-owner
//! orchestration (organization overview, staff settings, lifecycle,
//! branding, authority, level history) and stays behind
//! `ExplorerDetailPort` for composition. No TypeScript SQL or fallback is
//! added, and the retained Next route is left in place for the lead.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{ExplorerDetailPort, ExplorerFuture, ExplorerSelectionRead, SelectionFacts};
pub use domain::{
    ExplorerActor, ExplorerTarget, SelectionKind, configuration_invalid, invalid_selection,
    item_not_found, not_found, people_explorer_tabs, tab_forbidden, unavailable, valid_change,
    valid_id, valid_slug,
};
pub use http::{ExplorerPorts, router, router_with_ports};
pub use postgres::{
    PgExplorerSelectionRead, SQL_EXPLORER_NODE, SQL_EXPLORER_NODE_ANY, SQL_EXPLORER_PERSON,
    SQL_EXPLORER_PERSON_ARCHIVED,
};

#[cfg(test)]
mod tests {
    use super::domain::valid_id;

    #[test]
    fn owner_slice_exports_pure_contracts() {
        assert!(valid_id("acme-co"));
        assert!(!valid_id("bad id"));
    }
}
