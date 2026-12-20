//! Native owner port for the verified-customer portal binding scope, the
//! attachment binding facts, the Files withdraw proof and the purchase gate.
//!
//! The PostgreSQL adapter executes the registered owner reads on the caller's
//! unit; the HTTP router is the mount point composition binds for the portal
//! binding route family. The retained TypeScript handlers
//! (`portal-access.ts`, `attachments-portal-facts.ts`,
//! `attachment-withdraw-proof.ts`, `portal-read-purchases.ts`,
//! `portal-release-gate.ts`) stay in place until composition binds this port;
//! no Next route is removed here.
pub use crate::adapters::portal_binding_backend::{
    PgPortalBindingActors, PgPortalBindingSources, PortalBindingActor, PortalBindingActorPort,
    PortalBindingHttpBackend, PortalBindingSourceBox, PortalBindingSourceFactory,
};
pub use crate::adapters::portal_binding_http::{
    CUSTOMER_PORTAL_BINDING_FACTS_PATH, CUSTOMER_PORTAL_BINDING_PATH,
    CUSTOMER_PORTAL_WITHDRAW_PROOF_PATH, PortalBindingBackend, PortalBindingCommand,
    PortalBindingHttpFuture, PortalBindingReply, PortalBindingRequest, PortalBindingTarget,
    portal_binding_router,
};
pub use crate::adapters::portal_binding_postgres::PgPortalBinding;
pub use crate::application::portal_binding::{
    PortalBindingFuture, PortalBindingSource, customer_portal_purchase_allowed,
    portal_attachment_withdraw_proof, portal_binding_version_current, portal_release_allowed,
    read_portal_binding_facts, read_portal_binding_scope,
};
pub use crate::domain::portal_binding::{
    BindingFactsQuery, BindingScopeQuery, PortalAttachmentWithdrawProof, PortalBindingFacts,
    PortalBindingScope, PortalPurchaseMode, PortalPurchasePurpose, WithdrawActor, WithdrawLink,
};
