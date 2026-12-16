//! Native R3 owner slice for `GET .../people/access[/tree|/entries|/
//! objects/{id}|/compare]`.
//!
//! The pure projections (subtree entries with cursor paging, object detail,
//! assignment comparison and metadata) and the `peopleAccessData`
//! visibility assembly live in `domain` and mirror the retained
//! `application/people-access.ts` functions. [`PgPeopleAccessDataPort`]
//! runs that assembly over the five port reads; composition supplies the
//! IAM overview and organization-node ports, while the people rows and
//! the pinned identity/hierarchy reads execute here. The `management`
//! subpath remains the native user-management service
//! (`GET .../iam/user-management`, identity-access owner): this router
//! does not serve it, and the lead's gateway rewrite
//! `/people/access/management=/iam/user-management` owns the alias after
//! cutover. No TypeScript SQL or fallback is added, and the retained Next
//! route is left in place for the lead.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    AccessFuture, PeopleAccessDataPort, PeopleAccessHierarchiesRead, PeopleAccessIdentitiesRead,
    PeopleAccessNodesRead, PeopleAccessOverviewRead, PeopleAccessPeopleRead,
    PgPeopleAccessDataPort, system_now_ms,
};
pub use domain::{
    AccessActor, AccessData, AccessTarget, PAGE_SIZE, access_comparison, access_detail,
    access_entries, access_metadata, assemble_access_data, configuration_invalid, descendants,
    entry_key, forbidden, invalid, missing, not_found, resource_not_found, unavailable, valid_id,
    valid_slug,
};
pub use http::{AccessPorts, router, router_with_ports, router_without_base};
pub use postgres::{
    PgPeopleAccessHierarchiesRead, PgPeopleAccessIdentitiesRead, PgPeopleAccessPeopleRead,
    SQL_PEOPLE_ACCESS_HIERARCHIES, SQL_PEOPLE_ACCESS_IDENTITIES, SQL_PEOPLE_ACCESS_PEOPLE,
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
