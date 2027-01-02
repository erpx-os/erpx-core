//! Public owner exports for the native bare uploads
//! (`POST /api/v1/holdings/{holdingSlug}/uploads`,
//! `PUT /api/v1/holdings/{holdingSlug}/uploads/{id}/content`) and
//! their composition bindings. The lead mounts `uploads_router` in
//! composition with `PgUploads` over `UploadsPorts` built from the
//! binding constructors below and adds the gateway entries; no
//! TypeScript route or shared config is changed by this module.
pub use crate::adapters::native_r3_uploads::{
    PeelLeg, PgUploads, Target, UnboundPeelDispatch, UnboundTaskAuthorization, UploadsAuthority,
    UploadsBackend, UploadsCompatBind, UploadsContext, UploadsFuture, UploadsPeelDispatch,
    CompleteUpload, UploadsPorts, UploadsTaskAuthorization, system_now_millis, uploads_router,
};
pub use crate::adapters::native_r3_uploads_bindings::{
    CompatBindFactory, CompatBindImpl, CompatReceiptScope, DelegatingPeelDispatch,
    DispatcherCreateSetAuthority, DispatcherGenericUploadAuthority, GenericUploadScannerImpl,
    HeaderUploadsAuthority, LocalGenericUploadQuarantineWriter, PeelLegService,
    StaticUploadsReadinessProbe, UnboundCompatBind, UnboundUploadsLeaveLock, UploadsActorResolver,
    UploadsDispatchActor, UploadsLeaveLock, UploadsReadinessProbe, UploadsSessionResolver,
    derive_upload_url_prefix,
};
