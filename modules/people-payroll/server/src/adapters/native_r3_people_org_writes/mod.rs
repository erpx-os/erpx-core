//! Native R3 owner slice for the organization writes served by the
//! retained Next people catch-all: level leave default (D19) and
//! company-business acceptance submit/review/revoke (D20-D22).
//! The axum owner executes the retained statements with sqlx and
//! returns the exact `{data}` bodies; no TypeScript SQL remains
//! for these subpaths. Composition mounts `router` (Pg store per
//! pool); `router_with_ports` injects test doubles.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    LeaveCommit, OrgFuture, OrgPorts, OrgReads, OrgUnit, ReviewCommit, review_acceptance,
    revoke_acceptance, save_level_leave, submit_acceptance,
};
pub use domain::{
    AcceptanceChecks, AcceptanceRow, Check, DecisionInput, LeaveInput, OP_ACCEPT_REVIEW,
    OP_ACCEPT_REVOKE, OP_ACCEPT_SUBMIT, OP_LEAVE_SAVE, OrgActor, RevokeInput, SubmitInput,
    parse_decision, parse_leave, parse_revoke, parse_submit, read_checks, same_person,
    valid_commit_key, valid_id, valid_slug,
};
pub use http::{OrgTarget, router, router_with_ports};
pub use postgres::{
    ALL_STATEMENTS, PgOrgWrites, SQL_AUTHORITY, SQL_COMPANY, SQL_CURRENT, SQL_INCOMPLETE,
    SQL_LEAVE_TYPES, SQL_LEAVE_VERSION, SQL_LEVEL, SQL_LEVELS_COUNT, SQL_NOTIFY_RESULT,
    SQL_NOTIFY_REVIEWER, SQL_REPLAY,
};
