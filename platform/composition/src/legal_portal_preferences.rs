//! Legal portal quick-access preferences. The verified Portal actor and
//! context key arrive from composition (`PortalAuthority`); this store only
//! delegates to the Work Projection quick-access owner on the caller's
//! transaction connection (`PgPortalPreferences` owns that transaction and
//! its session re-assertions). Pins are selectors only.
use erpx_legal_server::public::native_r3_legal_portal::{
    PortalFuture, PortalPreferenceStore, PortalSaveInput, QUICK_ACCESS_SURFACE,
    QuickAccessPreferenceWire,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_work_projection_server::public::quick_access_preferences::{
    SaveQuickAccessInput, read_quick_access, save_quick_access,
};
use sqlx::PgConnection;

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "LEGAL_PORTAL_PREFERENCES_PERSISTENCE",
            "Your Legal portal shortcuts could not be saved.",
        ),
    }
}

fn wire(pinned_ids: Option<Vec<String>>, version: i64) -> QuickAccessPreferenceWire {
    QuickAccessPreferenceWire {
        pinned_ids,
        version,
    }
}

/// Work Projection quick-access store executed inside `PgPortalPreferences`'
/// Control transaction; no Control pool, clock, or preference SQL here.
pub struct LegalPortalPreferences;

impl PortalPreferenceStore for LegalPortalPreferences {
    fn read<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        user_id: &'a str,
        context_key: &'a str,
    ) -> PortalFuture<'a, QuickAccessPreferenceWire> {
        Box::pin(async move {
            let saved = read_quick_access(
                connection,
                user_id,
                QUICK_ACCESS_SURFACE,
                context_key,
            )
            .await
            .map_err(business)?;
            Ok(wire(saved.pinned_ids, saved.version))
        })
    }

    fn save<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        input: &'a PortalSaveInput,
        now: i64,
    ) -> PortalFuture<'a, QuickAccessPreferenceWire> {
        Box::pin(async move {
            let input = SaveQuickAccessInput {
                user_id: input.user_id.clone(),
                surface: input.surface.clone(),
                context_key: input.context_key.clone(),
                pinned_ids: input.pinned_ids.clone(),
                expected_version: input.expected_version,
                available_ids: input.available_ids.clone(),
                request_key: input.request_key.clone(),
            };
            let saved = save_quick_access(connection, &input, now)
                .await
                .map_err(business)?;
            Ok(wire(saved.pinned_ids, saved.version))
        })
    }
}
