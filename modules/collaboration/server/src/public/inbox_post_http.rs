//! Workplace Inbox write ingress and owner write port. Composition
//! mounts the write router and supplies the backend (actor resolution,
//! serializable unit, audience/visibility/field ports); the retained
//! TypeScript writers keep serving until the lead cuts over.

pub use crate::adapters::inbox_post_http::{
    InboxWriteBackend, InboxWriteFuture, InboxWriteKind, InboxWriteReply, InboxWriteRequest,
    InboxWriteState, InboxWriteTarget, change_state, inbox_write_router, send_notice,
};
pub use crate::adapters::inbox_write::{
    InboxAudienceDelegate, PgInboxWriteRepository, UnavailableInboxAudience,
};
pub use crate::application::inbox_write::{
    CandidateFacts, CommitNotice, InboxFieldStatePort, InboxVisibilityPort, InboxWriteError,
    InsertEvent, InsertNotice, StateChange,
    InboxWriteRepository, InboxWriteResult, NOTICE_SEND_OPERATION, change_inbox_state,
    send_notice as send_notice_for_actor,
};
pub use crate::domain::inbox_write::{
    Audience, AudienceKind, AudienceNode, InboxActor, InboxStateInput, InboxStateReceipt,
    NoticeInput, NoticeReceipt, STAFF_NOTIFICATION_SOURCE_TYPES, parse_notice_input,
    parse_state_input,
};
