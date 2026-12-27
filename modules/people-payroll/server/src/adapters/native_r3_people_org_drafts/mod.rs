//! Native R3 owner slice for the organization draft writes
//! served by the retained Next people catch-all
//! (`organizationDraftApi`: open, save/discard/rebase, preview,
//! submit, continue — D18). The axum owner executes the retained
//! draft statements with sqlx and returns the exact `{data}`
//! bodies; department relocation, GPO rules and legacy cancel
//! are composition ports. Composition mounts
//! `router_with_ports_external`; `router` fails those ports
//! closed; `router_with_ports` injects test doubles.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    CancelLegacyPort, DeptRow, DraftFuture, DraftPorts, DraftStore, FailClosedCancelLegacy,
    FailClosedGpo, FailClosedRelocation, GpoPort, GpoRule, GroupRow, OrgDataPort,
    RecommendationPort, RelocationPort, RelocationPreview, RequestRow, RuleFacts, SaveInput,
    SaveRow, StoredDraft, api, continue_draft, get_draft, open_draft, preview_draft, save_draft,
    submit_draft,
};
pub use domain::{
    AccessData, DraftActor, changed_people, empty_draft, hash_value, parse_definition,
    project_access, project_organization, reporting_issues, valid_id, valid_slug,
};
pub use http::{DraftTarget, router, router_with_ports, router_with_ports_external};
pub use postgres::{
    ALL_STATEMENTS, PgOrgDrafts, SQL_DRAFT_ACTIVE, SQL_DRAFT_BY_ID, SQL_OPEN, SQL_RECENT,
    SQL_REQUESTS, SQL_SAVE, SQL_SUBMIT, drain_organization_drafts,
};
