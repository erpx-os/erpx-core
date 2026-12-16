//! Native R3 owner slice for the retained people catch-all write
//! `POST .../people/hire-handoffs[/consume]` (`consumeHireHandoff`).
//! The GET queue already lives in `native_r3_people_catchall_reads`;
//! this slice owns the consume write: talent source/receipt reads,
//! people-payroll group/matches/person reads, one-transaction
//! locks + guards 9-14 + person/engagement/compensation/money/
//! receipt inserts, and the workflow ledger. The finance money
//! snapshot plan and the retained Talent purchase boundary stay
//! composition ports (see `application`). No TypeScript SQL or
//! fallback is added.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    HireBoundaryPort, HireBoundaryWitness, HireConsumeReads, HireConsumeUnit, HireFuture,
    HireMoneyPort, HirePorts, consume,
};
pub use domain::{
    ConsumePlan, ConsumeResult, HireActor, HireInput, OPERATION, PayGroupRow, PersonRow, SourceRow,
    company_hr_scope_required, configuration_invalid, evaluate, invalid, parse_input,
    permission_required, request_hash, require_consume, source_digest, today_of, unavailable,
    valid_commit_key, valid_id, valid_slug,
};
pub use http::{HireConsumeTarget, router_with_money, router_with_ports};
pub use postgres::{
    ALL_STATEMENTS, GUARD9_SOURCE, GUARD10_NOT_CONSUMED, GUARD11_EMAIL, GUARD12_GROUP,
    GUARD13_PLACEMENT, GUARD14_PERSON, PgHireConsume, SQL_GROUP, SQL_INSERT_COMPENSATION,
    SQL_INSERT_ENGAGEMENT, SQL_INSERT_PERSON, SQL_LOCK_ADVISORY, SQL_LOCK_CANDIDATE, SQL_MATCHES,
    SQL_PERSON, SQL_RECEIPT, SQL_RECEIPT_INSERT, SQL_REPLAY, SQL_SOURCE,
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
