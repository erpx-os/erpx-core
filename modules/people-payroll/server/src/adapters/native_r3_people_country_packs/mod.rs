//! Native R3 owner slice for the `people/country-packs` routes served by
//! the retained Next people catch-all: the Company-scoped list read plus
//! the create (`POST`, 201) and transition (`POST`, 200) writes. The axum
//! owner executes the retained statements with sqlx and returns the exact
//! `{data}` bodies; no TypeScript SQL remains for these subpaths.
//!
//! Authority (holding target), purchased-package admission and the
//! retained route's transport stay with composition and the original
//! handler; this module owns the bounded read/write and its public
//! constructors. Composition mounts `router` (Pg reader+writer per pool);
//! `router_with_reader` fails POST closed, `router_with_ports` injects
//! test doubles.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    CountryPackFuture, CountryPackWriteStore, CountryPacksRead, CountryPacksWrite, FinishRequest,
    InsertPack, command_digest, create_country_pack, request_hash, transition_country_pack,
};
pub use domain::{
    CountryPackActor, CountryPackRow, CreateCountryPackInput, CreateCountryPackResult,
    PackReadRow, ReceiptRow, TransitionCountryPackInput, TransitionCountryPackResult,
    allowed_transition, command_key_required, conflict, invalid, parse_create_country_pack,
    parse_transition_country_pack, permission_required, recognized_pack, recognized_pack_strict,
    require_permission, unavailable, valid_command_key, valid_id, valid_slug, validation,
    write_unavailable,
};
pub use http::{CountryPacksTarget, MAX_BODY, router, router_with_ports, router_with_reader};
pub use postgres::{
    PgCountryPackWriteStore, PgCountryPacksRead, PgCountryPacksWrite, SQL_COUNTRY_PACKS,
    SQL_COUNTRY_PACK_GUARD, SQL_CREATE_COUNTRY_PACK, SQL_DECISION_EVIDENCE, SQL_HR_RECEIPT,
    SQL_LEGACY_RECEIPT, SQL_ORACLE_SHA256, SQL_READ_COUNTRY_PACK, SQL_UPDATE_COUNTRY_PACK,
};

#[cfg(test)]
mod tests {
    use super::domain::valid_id;

    #[test]
    fn owner_dto_and_bounds_are_pure() {
        assert!(valid_id("acme-co"));
        assert!(!valid_id("bad id"));
    }
}
