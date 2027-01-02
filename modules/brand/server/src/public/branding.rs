//! Native Branding owner facade. Consumers import only these named exports;
//! no SQL relation or internal adapter path escapes the crate.
pub use crate::branding::attachment_witness::{
    BrandAttachmentReadWitness, lock_brand_attachment_witness_sources, read_brand_attachment_witness,
};
pub use crate::branding::postgres::{
    BrandAttachmentAccess, BrandAttachmentScope, BrandAttachmentTarget, BrandingError, PgBranding,
    read_brand_attachment_scope,
};
pub use crate::branding::use_cases::{
    BrandRecordKind, BrandingMutation, BrandingMutationAction, BrandingMutationCommon,
    BrandingPorts, BrandingPresentationPorts, MediaMutation, ProfileMutation, StorefrontMutation,
    attach_brand_media, list_brand_profiles,
    read_brand_profile_evidence, read_branding_workspace, read_storefront_app_brand,
    resolve_document_brand, resolve_record_branch, resolve_workspace_brand, update_brand_profile,
    update_storefront,
};
pub use crate::identity::use_cases::BrandActor;
pub use crate::branding::domain::{
    BrandMediaInput, BrandMediaUrls, BrandPresentationContext, BrandProfileEvidence, BrandScopeKind,
    BrandVariant, BrandingAttachment, BrandingBranch, BrandingProfile, BrandingProfiles,
    BrandingPublication, BrandingStorefront, BrandingWorkspace, DocumentBrand, DocumentMode,
    StorefrontAppBrand, UpdateProfileInput, UpdateStorefrontInput, WorkspaceBrand,
    brand_presentation, storefront_presentation, validate_brand_image_dimensions,
};
