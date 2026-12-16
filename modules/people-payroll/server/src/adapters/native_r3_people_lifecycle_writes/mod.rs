//! Native R3 owner slice for the retained people lifecycle
//! writes `saveLifecycleSettings`, `createRehireEngagement` and
//! `cancelLifecycle`
//! (`POST .../people/lifecycle/settings|rehire`,
//! `POST .../people/lifecycle/{placements,cases}/{id}/cancel`).
//! Owner reads, one-transaction staged commits (settings guards +
//! upsert, org-snapshot guard + rehire writes, open-case guard +
//! cancel effects incl. Identity-Access revoke/fail statements) and
//! the workflow ledger live here; the Organization graph snapshot
//! stays a composition port. The wider lifecycle family (preview/
//! save case, packages, reviews, placement batch, task completion)
//! remains TS-only. No TypeScript SQL or fallback is added.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    LifecycleFuture, LifecyclePorts, LifecycleReads, LifecycleUnit, OrgGraphGuardPort, cancel_case,
    create_rehire, save_settings,
};
pub use domain::{
    CancelResult, CaseRow, LifecycleActor, OldEngagementRow, PositionRow, RehireInput, RehirePlan,
    RehireResult, SettingsInput, SettingsResult, configuration_invalid,
    definition_person_engagement, evaluate_cancel, evaluate_rehire, invalid,
    parse_expected_version, parse_rehire, parse_settings, permission_required, rehire_input_json,
    request_hash, require_people_manage, require_settings, settings_input_json, unavailable,
    valid_commit_key, valid_id, valid_iso_date, valid_slug,
};
pub use http::{LifecycleTarget, router_with_org_guard, router_with_ports};
pub use postgres::{
    ALL_STATEMENTS, GUARD_IT_ASSIGNEE, GUARD_NEW_ENGAGEMENT, GUARD_OPEN_CASE, GUARD_ORG_GRAPH,
    GUARD_SETTINGS_VERSION, PgLifecycleWrites, SQL_CANCEL_CASE, SQL_CANCEL_CUTOFF,
    SQL_CANCEL_FAIL_REVIEW, SQL_CANCEL_REVOKE, SQL_CANCEL_TASKS, SQL_CASE, SQL_ENGAGEMENT_SCOPE,
    SQL_OLD, SQL_POSITION, SQL_REHIRE_INSERT, SQL_REHIRE_PERSON, SQL_REPLAY, SQL_SETTINGS_REASSIGN,
    SQL_SETTINGS_UPSERT,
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
