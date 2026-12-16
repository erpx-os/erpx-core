//! PMS-front attachment executor (S6): `frontPmsAttachmentRequest`
//! owner-local port over the typed facts reads and the backend seam.
//! Composition's front `pms_attachment` adapter maps
//! `FrontAttachmentRequest`/`FrontActorFacts` onto
//! [`execute_pms_front_attachment`] and the returned reply onto
//! `FrontRawReply` 1:1.
pub use crate::adapters::pms_front_attachment::{
    PgPmsFrontFacts, PmsFrontActor, PmsFrontAttachmentBackend, PmsFrontContext, PmsFrontCreateSet,
    PmsFrontFacts, PmsFrontPageContext, PmsFrontReply, PmsFrontRequest, PmsFrontReserveFile,
    execute_pms_front_attachment,
};
