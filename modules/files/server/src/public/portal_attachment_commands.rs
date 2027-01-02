//! Public Files-side production port for customer-portal attachment commands.
//!
//! The customer-360 router backend expects its own
//! `PortalAttachmentCommands` trait (`erpx-customer-360-server` public
//! `customer_portal_attachments_http`). Files cannot depend on that crate
//! and it cannot depend on Files, so composition binds the two with a
//! field-copy adapter satisfying that trait by delegating here:
//!
//! ```text
//! struct PortalCommandsAdapter(pub PgPortalAttachmentCommands<A, W>);
//! impl PortalAttachmentCommands /* customer-360 */ for PortalCommandsAdapter {
//!   // each method: fields copied 1:1 between the customer-360 work/body
//!   // types and the Files types below, then
//!   self.0.<method>(work, ...).await
//! }
//! PgCustomerPortalAttachmentsBackend::new_with_header_session(repository, files)
//!   .with_commands(Arc::new(PortalCommandsAdapter(pg_commands)))
//! ```
//!
//! `PgPortalAttachmentCommands::new(pool, authority, writer, holding_id,
//! environment)` is per Holding: `authority` is composition's dispatcher
//! binding (see `PortalAttachmentAuthority`), `writer` is the Holding
//! quarantine writer (`LocalPortalAttachmentQuarantineWriter` for a local
//! store, or a FileStore-backed `onlyIf etagDoesNotMatch "*"` writer).
pub use crate::adapters::portal_attachment_authority::{
    AttachmentIntakeProbe, DelegatedCurrentAssignmentFacts, DelegatedCurrentAssignmentPort,
    DelegatedDispatcherPorts, DelegatedPortalAttachmentAuthority, DelegatedPortalBindingFacts,
    DelegatedPortalBindingPort, PgCurrentAssignmentFacts, PgPortalAttachmentAuthority,
    PgPortalAuthority, PgPortalBindingFacts, PortalDispatcherPorts, PortalPurchaseMode,
    PooledCurrentAssignmentFacts, PooledPortalAttachmentAuthority, PooledPortalBindingFacts,
    UnavailableFacts, unavailable_intake_probe,
};
pub use crate::adapters::portal_attachment_commands::{
    LocalPortalAttachmentQuarantineWriter, PgPortalAttachmentCommands,
};
pub use crate::application::portal_attachment_commands::{
    CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE_CODE, PORTAL_COMPONENT_KIND,
    PORTAL_PURPOSE_KEY, PORTAL_TARGET_TYPE, PortalAttachmentAuthority,
    PortalAttachmentCommands, PortalAttachmentCommandsFuture, PortalAttachmentPutOutcome,
    PortalAttachmentQuarantineWriter, PortalAttachmentTargetFacts, PortalAttachmentWorkActor,
    PortalCreateSetBody, PortalReserveFileBody, PortalWithdrawFacts,
    UnavailablePortalAttachmentCommands, reserve_reply, upload_preflight, upload_reply,
    valid_create_set_body, valid_reserve_file_body, valid_work_actor,
};
