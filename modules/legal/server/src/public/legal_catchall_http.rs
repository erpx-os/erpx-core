//! Native Legal catch-all POST dispatch contract.
//!
//! Composition mounts `legal_catchall_router` at the exact retained public
//! path `POST /api/v1/holdings/{holding_slug}/legal`, supplying each family
//! service it already builds for the family's private `/…/commands` route
//! (records, operations, features, governance, law-corpus, references,
//! signing, trust, retention). The dispatcher selects the family by the
//! JSON `action` field in retained-route order and fails closed with
//! `LEGAL_UNAVAILABLE` for any family it was not supplied.
pub use crate::adapters::legal_catchall_http::{
    CATCHALL_BODY_LIMIT, LegalCatchallFamily, LegalCatchallHttpService, RECORDS_ACTIONS,
    legal_catchall_router, select_family,
};
