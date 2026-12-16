//! Native R3 owner slice for the `GET .../people/country-packs` read served by
//! the retained Next people catch-all. The axum owner executes the Company-
//! scoped country-pack statement with sqlx and returns the exact `{data}` body;
//! no TypeScript SQL remains for this bounded subpath.
//!
//! Authority (holding target), purchased-package admission and the retained
//! route's transport stay with composition and the original handler; this
//! module owns only the bounded options read and its public constructors.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{CountryPackActor, CountryPackFuture, CountryPacksRead, CREATE_OPERATION, transition_operation};
pub use domain::{CountryPackRow, CreateCountryPackInput, CreatedCountryPack, TransitionCountryPackInput, TransitionedCountryPack, invalid, pack_changed, pack_not_found, parse_create_input, parse_transition_input, recognized_thai_pack, self_review_forbidden, unavailable, valid_id, valid_slug, write_unavailable, RecognizedThaiPack, THAI_ADAPTER_ID, THAI_PACK_VERSION, THAI_SOURCE_DIGEST};
pub use http::{CountryPackWriteFuture, CountryPackWriteKind, CountryPackWriteRequest, CountryPackWriteResponse, CountryPackWritesBackend, CountryPackWritesTarget, CountryPacksTarget, country_pack_writes_router, router, router_with_reader};
pub use postgres::{country_pack_receipt_prior, create_country_pack, transition_country_pack, PgCountryPacksRead, SQL_COUNTRY_PACKS, SQL_DECISION_EVIDENCE_INSERT, SQL_GUARD_COUNTRY_PACK_STATUS, SQL_INSERT_COUNTRY_PACK, SQL_ORACLE_SHA256, SQL_READ_TRANSITION_PACK, SQL_TRANSITION_COUNTRY_PACK};

#[cfg(test)]
mod tests {
    use super::domain::valid_id;

    #[test]
    fn owner_dto_and_bounds_are_pure() {
        assert!(valid_id("acme-co"));
        assert!(!valid_id("bad id"));
    }
}
