//! Native R3 owner slice for `GET .../people/access[/tree|/entries|/
//! objects/{id}|/compare]`.
//!
//! The pure projections (subtree entries with cursor paging, object detail,
//! assignment comparison and metadata) live in `domain` and mirror the
//! retained `application/people-access.ts` functions. The visibility
//! assembly behind them needs the IAM overview, organization nodes,
//! directory identities and hierarchy snapshots; that stays a composition
//! port (`PeopleAccessDataPort`), with the People-owned people rows read
//! by [`PgPeopleAccessPeopleRead`]. The `management` subpath remains the
//! native user-management service and is not mounted here. No TypeScript
//! SQL or fallback is added, and the retained Next route is left in place
//! for the lead.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{AccessFuture, PeopleAccessDataPort, PeopleAccessPeopleRead};
pub use domain::{
    AccessActor, AccessData, AccessTarget, PAGE_SIZE, access_comparison, access_detail,
    access_entries, access_metadata, configuration_invalid, descendants, entry_key, invalid,
    missing, not_found, unavailable, valid_id, valid_slug,
};
pub use http::{AccessPorts, router, router_with_ports};
pub use postgres::{PgPeopleAccessPeopleRead, SQL_PEOPLE_ACCESS_PEOPLE};

#[cfg(test)]
mod tests {
    use super::domain::valid_id;

    #[test]
    fn owner_slice_exports_pure_contracts() {
        assert!(valid_id("acme-co"));
        assert!(!valid_id("bad id"));
    }
}
