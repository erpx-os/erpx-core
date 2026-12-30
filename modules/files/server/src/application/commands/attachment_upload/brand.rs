use super::{GenericUploadPlan, GenericUploadReservation, compatibility_context_changed};
use crate::domain::attachment_legacy_policy::{
    LegacyCompletion, is_brand_publication, legacy_attachment_policy, legacy_context_matches,
};
use erpx_platform_shared_server::public::BusinessError;

pub fn plan_brand_upload(
    reservation: &GenericUploadReservation<'_>,
) -> Option<Result<GenericUploadPlan, BusinessError>> {
    if !(reservation.compatibility_adapter
        && is_brand_publication(reservation.owner_type, reservation.component_kind))
    {
        return None;
    }
    let mapped = match legacy_attachment_policy(reservation.owner_type, reservation.purpose)
        .filter(|mapped| {
            legacy_context_matches(
                mapped,
                reservation.owner_type,
                reservation.purpose_key,
                reservation.component_kind,
                reservation.component_ref,
            )
        })
        .ok_or_else(compatibility_context_changed)
    {
        Ok(mapped) => mapped,
        Err(error) => return Some(Err(error)),
    };
    if mapped.completion == LegacyCompletion::BindImmediately {
        return Some(Ok(GenericUploadPlan::CompatibilityBind { policy: mapped }));
    }
    None
}
