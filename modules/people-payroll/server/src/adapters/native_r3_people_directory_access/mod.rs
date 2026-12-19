//! Native R3 owner slice for the directory-access writes served
//! by the retained Next people catch-all: invite, invitation
//! retry/revoke, grant and revoke (D23-D27). The axum owner
//! executes the retained Pg reads and invitation statements and
//! returns the exact `{data}` bodies; IAM grant/revoke, fresh
//! MFA, the token secret and review proposal are composition
//! ports (fail-closed by default). Composition mounts
//! `router_with_ports_external`; `router_with_ports` injects
//! test doubles.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    DirectoryFuture, DirectoryPorts, DirectoryReads, DirectoryStore, FailClosedFreshMfa,
    FailClosedGrant, FailClosedPropose, FailClosedRevoke, FailClosedToken, FreshMfaPort, GrantPort,
    HmacTokenPort, Invitation, ProposePort, RevokePort, TokenPort, grant_person, invite_person,
    retry_invitation, revoke_invitation, revoke_person,
};
pub use domain::{
    BUSINESS_ROLES, DirectoryActor, GrantInput, GrantRequest, PersonFact, assert_grant_scope,
    epoch_ms_of_date, parse_grant, parse_revoke_body, requested, valid_commit_key, valid_id,
    valid_iso_date, valid_slug,
};
pub use http::{DirectoryTarget, router, router_with_ports, router_with_ports_external};
pub use postgres::{
    ALL_STATEMENTS, PgDirectoryAccess, SQL_ASSIGNMENT_VERSION, SQL_EMAIL_EXISTS,
    SQL_INVITATION_INSERT, SQL_INVITATION_STATUS, SQL_PERSON, SQL_RECEIPT_READ, SQL_RETRY,
    SQL_SUPERSEDE,
};
