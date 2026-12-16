//! PostgreSQL preference transaction for the native customer-portal
//! quick-access slice.
//!
//! Owner-side mirror of the legal precedent `PgPortalPreferences::save`
//! (`modules/legal/server/src/adapters/native_r3_legal_portal/postgres.rs:882-938`):
//! `save` locks `session`, `sso_session_bindings` and both quick-access
//! preference tables, re-asserts the verified session authority before and
//! after the write with fresh clock reads, and flushes deferred constraints
//! with `SET CONSTRAINTS ALL IMMEDIATE` between the two assertions. The
//! preference SQL itself stays with the existing Work Projection owner,
//! supplied by composition as a [`PortalQuickAccessPreferenceStore`] and
//! executed on this transaction's connection; pins are selectors only.
use crate::application::portal_quick_access::{
    PortalQuickAccessFuture, PortalQuickAccessPreferences, PortalQuickAccessSaveInput, unavailable,
};
use crate::domain::portal_quick_access::QuickAccessPreferenceWire;
use erpx_identity_access_server::public::private_session_preferences::{
    SessionPreferenceActor, assert_session_preference_authority,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock};
use sqlx::PgConnection;
use std::sync::Arc;

/// The existing quick-access preference SQL, executed on the caller's
/// transaction connection. Composition supplies this store (the Work
/// Projection owner); this crate owns the transaction and its session
/// re-assertions, never the preference statements.
pub trait PortalQuickAccessPreferenceStore: Send + Sync {
    fn read<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        user_id: &'a str,
        context_key: &'a str,
    ) -> PortalQuickAccessFuture<'a, QuickAccessPreferenceWire>;
    fn save<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        input: &'a PortalQuickAccessSaveInput,
        now: i64,
    ) -> PortalQuickAccessFuture<'a, QuickAccessPreferenceWire>;
}

fn preferences_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// The verified-recipient session authority for one portal save, judged by
/// the identity-access owner inside the save transaction (fresh `now` per
/// assertion, exactly like the sibling session-preference transaction).
fn preference_actor(input: &PortalQuickAccessSaveInput) -> SessionPreferenceActor {
    SessionPreferenceActor {
        user_id: input.user_id.clone(),
        session_id: input.session_id.clone(),
        audience: input.audience.clone(),
        environment: input.environment.clone(),
        verified_recipient: true,
        email: Some(input.email.clone()),
    }
}

/// Control-pool `PortalQuickAccessPreferences` over the composition-supplied
/// store.
///
/// `save` enforces the deferred session-expiry sequence of the sibling
/// session-preference transaction: lock the session/binding/preference
/// tables, re-assert authority, write through the store,
/// `SET CONSTRAINTS ALL IMMEDIATE`, then re-assert with a fresh clock
/// read — expiry or a verification withdrawal landing in between rolls
/// the preference and its receipt back with `SESSION_REVOKED`.
pub struct PgPortalQuickAccessPreferences {
    control: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    store: Arc<dyn PortalQuickAccessPreferenceStore>,
}

impl PgPortalQuickAccessPreferences {
    pub fn new(
        control: DatabasePool,
        clock: Arc<dyn Clock + Send + Sync>,
        store: Arc<dyn PortalQuickAccessPreferenceStore>,
    ) -> Self {
        Self {
            control,
            clock,
            store,
        }
    }
}

impl PortalQuickAccessPreferences for PgPortalQuickAccessPreferences {
    fn read<'a>(
        &'a self,
        user_id: &'a str,
        context_key: &'a str,
    ) -> PortalQuickAccessFuture<'a, QuickAccessPreferenceWire> {
        let control = self.control.clone();
        let store = self.store.clone();
        let user_id = user_id.to_owned();
        let context_key = context_key.to_owned();
        Box::pin(async move {
            PgUnitOfWork::new(control)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let store = store.clone();
                    let user_id = user_id.clone();
                    let context_key = context_key.clone();
                    Box::pin(async move {
                        store
                            .read(&mut *connection, &user_id, &context_key)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(preferences_business)
        })
    }

    fn save<'a>(
        &'a self,
        input: &'a PortalQuickAccessSaveInput,
    ) -> PortalQuickAccessFuture<'a, QuickAccessPreferenceWire> {
        let control = self.control.clone();
        let clock = self.clock.clone();
        let store = self.store.clone();
        let input = input.clone();
        Box::pin(async move {
            let now = clock.now().get();
            PgUnitOfWork::new(control)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let clock = clock.clone();
                    let store = store.clone();
                    let input = input.clone();
                    Box::pin(async move {
                        let actor = preference_actor(&input);
                        for statement in [
                            "SET LOCAL lock_timeout='5s'",
                            "LOCK TABLE session IN EXCLUSIVE MODE",
                            "LOCK TABLE sso_session_bindings IN SHARE MODE",
                            "LOCK TABLE quick_access_preferences,quick_access_preference_receipts IN SHARE ROW EXCLUSIVE MODE",
                        ] {
                            sqlx::query(statement)
                                .execute(&mut *connection)
                                .await
                                .map_err(|_| unavailable())?;
                        }
                        assert_session_preference_authority(
                            &mut *connection,
                            &actor,
                            clock.now().get(),
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                        let saved = store
                            .save(&mut *connection, &input, now)
                            .await
                            .map_err(PgTransactionError::Business)?;
                        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        assert_session_preference_authority(
                            &mut *connection,
                            &actor,
                            clock.now().get(),
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                        Ok(saved)
                    })
                })
                .await
                .map_err(preferences_business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn save_input() -> PortalQuickAccessSaveInput {
        PortalQuickAccessSaveInput {
            user_id: "user-1".into(),
            session_id: "session-1".into(),
            email: "reader@example.test".into(),
            audience: Some("holding:development:h001:acme.example.test".into()),
            environment: Some("development".into()),
            surface: "customer_portal".into(),
            context_key: "binding-1".into(),
            pinned_ids: None,
            expected_version: 0,
            available_ids: Vec::new(),
            request_key: "key-1".into(),
        }
    }

    #[test]
    fn preference_actor_carries_the_verified_recipient_authority() {
        let actor = preference_actor(&save_input());
        assert!(actor.verified_recipient);
        assert_eq!(actor.user_id, "user-1");
        assert_eq!(actor.session_id, "session-1");
        assert_eq!(actor.email.as_deref(), Some("reader@example.test"));
        assert_eq!(
            actor.audience.as_deref(),
            Some("holding:development:h001:acme.example.test")
        );
        assert_eq!(actor.environment.as_deref(), Some("development"));
    }

    #[test]
    fn save_reasserts_around_the_deferred_flush() {
        let source = include_str!("portal_quick_access.rs");
        let start = source
            .find("impl PortalQuickAccessPreferences for PgPortalQuickAccessPreferences")
            .expect("preferences impl");
        let end = source[start..]
            .find("#[cfg(test)]")
            .map(|index| start + index)
            .expect("preferences impl end");
        let unit = &source[start..end];
        let at = |needle: &str| unit.find(needle).expect(needle);
        let asserts: Vec<usize> = unit
            .match_indices(concat!("assert_session_preference_authority", "("))
            .map(|(index, _)| index)
            .collect();
        // The two in-transaction assertions (the import carries no call paren).
        assert_eq!(asserts.len(), 2, "{asserts:?}");
        let timeout = at("SET LOCAL lock_timeout='5s'");
        let lock = at("LOCK TABLE session IN EXCLUSIVE MODE");
        let bindings = at("LOCK TABLE sso_session_bindings IN SHARE MODE");
        let tables = at(
            "LOCK TABLE quick_access_preferences,quick_access_preference_receipts IN SHARE ROW EXCLUSIVE MODE",
        );
        let save = at(".save(&mut *connection, &input, now)");
        let flush = at("sqlx::query(\"SET CONSTRAINTS ALL IMMEDIATE\")");
        assert!(
            timeout < lock && lock < bindings && bindings < tables,
            "lock order"
        );
        assert!(tables < asserts[0] && asserts[0] < save, "first re-assert");
        assert!(save < flush && flush < asserts[1], "deferred re-assert");
    }
}
