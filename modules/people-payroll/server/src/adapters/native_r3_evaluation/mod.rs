//! Native R3 owner slice for `GET|POST .../people/evaluation[...]`, all
//! twelve mounted subpaths of the retained route.
//!
//! Definition, assessment, evidence, history and salary-draft reads are
//! People-owned SQL executed with sqlx in `postgres`. The workspace
//! aggregate (employees, wages, positions, levels, purchase controls),
//! attachment files, the AI queue/status port and the purchase-cast
//! command engine are cross-owner orchestration retained behind explicit
//! ports; they are not reimplemented or stubbed here. No TypeScript SQL or
//! fallback is added, and the retained Next route is left in place.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    EvaluationAiPort, EvaluationCommandPort, EvaluationFuture, EvaluationRead,
    EvaluationWorkspacePort,
};
pub use domain::{
    EvaluationActor, EvaluationCommandKind, EvaluationTarget, MAX_BODY, MAX_KEY,
    assessment_not_found, command_not_found, configuration_invalid, endpoint_not_found,
    evidence_not_found, invalid, not_found, origin_forbidden, unavailable, valid_id, valid_origin,
    valid_slug,
};
pub use http::{EvaluationPorts, router, router_with_ports};
pub use postgres::{
    PgEvaluationRead, SQL_EVALUATION_ASSESSMENT_ROW, SQL_EVALUATION_ASSESSMENTS,
    SQL_EVALUATION_DEFINITIONS, SQL_EVALUATION_DETAIL_EVIDENCE, SQL_EVALUATION_DETAIL_HISTORY,
    SQL_EVALUATION_DETAIL_SALARY, SQL_EVALUATION_EVIDENCE_BY_ID,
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
