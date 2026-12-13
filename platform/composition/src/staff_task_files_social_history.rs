//! DRAFT (R7T8W32, lead-owned — not applied): Staff Task Files consumer
//! for the included Project/PMS and Operations handover history gate.
//!
//! Chains, inside the caller's serializable Holding transaction, exactly
//! the caller gates documented in `staff_task_social_owner_history`:
//! source leases -> linked-post authority -> owner-history gate. Modes
//! stay caller-resolved from the environment switches, mirroring TS
//! `socialOwnerModes` (work-social-read-policy.ts line 54); the lead
//! resolves the three `PackageEnforcementMode` values beside the other
//! Staff Task Files env switches and passes them in.
//!
//! The paid-Social classifier / Staff Task record Work-policy task read
//! scope is intentionally NOT duplicated here: it already owns the task
//! row decision in `staff_task_record_origin_visible`. The lead
//! confirms this placement before applying; if the classifier must also
//! fence the post read, add it between steps 2 and 3 below.

use crate::staff_task_social_owner_history::{
    StaffTaskSocialOwnerHistoryModes, staff_task_social_owner_history_allows,
};
use crate::staff_task_social_post_authority::{
    lock_staff_task_social_post_sources, staff_task_social_post_authorized,
};
use erpx_commercial_server::public::purchases::CommercialCatalogue;
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, RecordId, TimestampMillis};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

/// Whether the Staff Task Files owner may read `post` history in the
/// selected Company. Denial is `Ok(false)`, never an
/// error, matching the two composed gates.
#[allow(clippy::too_many_arguments)]
pub async fn staff_task_files_social_history_allows(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    catalogue: &CommercialCatalogue,
    modes: StaffTaskSocialOwnerHistoryModes,
    scheduled_release: bool,
    post: &RecordId,
    now: TimestampMillis,
) -> Result<bool, Error> {
    lock_staff_task_social_post_sources(connection).await?;
    let company = current.selection().workspace().company_id.clone();
    let user = current.user_id().clone();
    let selected = current.selection().assignment().id.clone();
    if !staff_task_social_post_authorized(connection, &company, &user, &selected, post, now).await?
    {
        return Ok(false);
    }
    staff_task_social_owner_history_allows(
        connection,
        current,
        catalogue,
        modes,
        scheduled_release,
        post,
        now,
    )
    .await
}
