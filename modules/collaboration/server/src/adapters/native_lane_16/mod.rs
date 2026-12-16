//! Native migration lane 16 for collaboration: sent-notice facts.
//!
//! The TypeScript adapter no longer executes these four SELECTs. It transports
//! the complete native projection and fails closed when the owner route is
//! unavailable. Composition mounts `router` on the private native API.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    LaneReadFuture, PushReadRequest, PushSettingsQuery, PushSettingsQueryService, PushSettingsRead,
    PushSettingsService, ReadRequest, SentNoticeRead, SentNoticeService, configured_public_key,
};
pub use domain::{
    KIND_NOTICE_DELIVERY_COUNT, KIND_PUSH_ENDPOINT_OWNER, KIND_PUSH_PREFERENCES,
    KIND_PUSH_SESSION_COUNT, KIND_TASK_ORIGIN, PushReadKind, ReadKind, TaskOrigin,
    default_preferences, valid_identifier,
};
pub use http::{LaneTarget, router, router_for_holdings, router_with_reader};
pub use postgres::{
    PgPushSettingsRead, PgSentNoticeRead, SQL_NOTICE_DELIVERY_COUNT, SQL_PUSH_ENDPOINT_OWNER,
    SQL_PUSH_PREFERENCES, SQL_PUSH_SESSION_COUNT, SQL_TASK_ORIGIN, SQL_TASK_ORIGIN_SCOPED, hash,
    render_sql,
};
