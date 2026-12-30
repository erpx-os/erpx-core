use super::{GenericUploadPlan, GenericUploadReservation, unavailable};
use erpx_platform_shared_server::public::BusinessError;

pub fn plan_project_upload(
    reservation: &GenericUploadReservation<'_>,
) -> Option<Result<GenericUploadPlan, BusinessError>> {
    if reservation.owner_type == "project" {
        return Some(Err(unavailable(
            "NATIVE_PROJECT_FILES_REQUIRED",
            "Project files are served by the native project file service.",
        )));
    }
    None
}
