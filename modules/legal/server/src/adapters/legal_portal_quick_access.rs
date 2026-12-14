//! Backend adapter for the native legal-portal quick-access slice.
//!
//! The standalone exact-path slice reuses the established native Legal
//! portal backend (`native_r3_legal_portal`) instead of duplicating its
//! share-list SELECT or its `PgPortalPreferences` save transaction:
//! composition hands the same verified authority, share source and
//! preference owner to [`NativeLegalPortalQuickAccess`], and this adapter
//! only converts the two wire/input shapes field by field. The share-pin
//! derivation (`share:{id}`) and the session re-assertions therefore stay
//! single-sourced in the native portal owner.
use crate::adapters::native_r3_legal_portal::domain::{
    PortalShareWire, QuickAccessPreferenceWire as NativePreferenceWire,
};
use crate::adapters::native_r3_legal_portal::{
    PortalActor as NativeActor, PortalAuthority, PortalPreferences as NativePreferences,
    PortalSaveInput as NativeSaveInput, PortalSource, PortalVerified as NativeVerified,
    PortalVerifyRequest as NativeVerifyRequest,
};
use crate::application::legal_portal_quick_access::{
    LegalPortalQuickAccessActor, LegalPortalQuickAccessAuthority, LegalPortalQuickAccessFuture,
    LegalPortalQuickAccessPreferences, LegalPortalQuickAccessSaveInput,
    LegalPortalQuickAccessSource, LegalPortalQuickAccessVerified,
    LegalPortalQuickAccessVerifyRequest,
};
use crate::domain::legal_portal_quick_access::QuickAccessPreferenceWire;
use std::sync::Arc;

fn wire(native: NativePreferenceWire) -> QuickAccessPreferenceWire {
    QuickAccessPreferenceWire {
        pinned_ids: native.pinned_ids,
        version: native.version,
    }
}

fn native_actor(actor: &LegalPortalQuickAccessActor) -> NativeActor {
    NativeActor {
        user_id: actor.user_id.clone(),
        email: actor.email.clone(),
        session_id: actor.session_id.clone(),
    }
}

fn verified(native: NativeVerified) -> LegalPortalQuickAccessVerified {
    LegalPortalQuickAccessVerified {
        actor: LegalPortalQuickAccessActor {
            user_id: native.actor.user_id,
            email: native.actor.email,
            session_id: native.actor.session_id,
        },
        context_key: native.context_key,
        audience: native.audience,
        environment: native.environment,
    }
}

fn native_save_input(input: &LegalPortalQuickAccessSaveInput) -> NativeSaveInput {
    NativeSaveInput {
        user_id: input.user_id.clone(),
        session_id: input.session_id.clone(),
        email: input.email.clone(),
        audience: input.audience.clone(),
        environment: input.environment.clone(),
        surface: input.surface.clone(),
        context_key: input.context_key.clone(),
        pinned_ids: input.pinned_ids.clone(),
        expected_version: input.expected_version,
        available_ids: input.available_ids.clone(),
        request_key: input.request_key.clone(),
    }
}

/// The established native Legal portal backend behind the standalone
/// quick-access ports. Composition constructs it from the same objects it
/// already mounts on the bounded portal router (verified authority, share
/// source, `PgPortalPreferences`).
pub struct NativeLegalPortalQuickAccess {
    authority: Arc<dyn PortalAuthority>,
    source: Arc<dyn PortalSource>,
    preferences: Arc<dyn NativePreferences>,
}

impl NativeLegalPortalQuickAccess {
    pub fn new(
        authority: Arc<dyn PortalAuthority>,
        source: Arc<dyn PortalSource>,
        preferences: Arc<dyn NativePreferences>,
    ) -> Self {
        Self {
            authority,
            source,
            preferences,
        }
    }
}

impl LegalPortalQuickAccessAuthority for NativeLegalPortalQuickAccess {
    fn verify<'a>(
        &'a self,
        request: LegalPortalQuickAccessVerifyRequest<'a>,
    ) -> LegalPortalQuickAccessFuture<'a, LegalPortalQuickAccessVerified> {
        Box::pin(async move {
            let native = self
                .authority
                .verify(NativeVerifyRequest {
                    host: request.host,
                    holding_slug: request.holding_slug,
                    headers: request.headers,
                })
                .await?;
            Ok(verified(native))
        })
    }
}

impl LegalPortalQuickAccessSource for NativeLegalPortalQuickAccess {
    fn shares<'a>(
        &'a self,
        actor: &'a LegalPortalQuickAccessActor,
        context_key: &'a str,
        predicate: &'a str,
    ) -> LegalPortalQuickAccessFuture<'a, Vec<PortalShareWire>> {
        let actor = native_actor(actor);
        Box::pin(async move { self.source.shares(&actor, context_key, predicate).await })
    }
}

impl LegalPortalQuickAccessPreferences for NativeLegalPortalQuickAccess {
    fn read<'a>(
        &'a self,
        user_id: &'a str,
        context_key: &'a str,
    ) -> LegalPortalQuickAccessFuture<'a, QuickAccessPreferenceWire> {
        Box::pin(async move { Ok(wire(self.preferences.read(user_id, context_key).await?)) })
    }

    fn save<'a>(
        &'a self,
        input: &'a LegalPortalQuickAccessSaveInput,
    ) -> LegalPortalQuickAccessFuture<'a, QuickAccessPreferenceWire> {
        let native = native_save_input(input);
        Box::pin(async move { Ok(wire(self.preferences.save(&native).await?)) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_legal_portal::{PortalFuture, PortalVerifyRequest};
    use erpx_platform_runtime_server::public::http_support::HeaderMap;
    use std::sync::Mutex;

    struct Authority;
    impl PortalAuthority for Authority {
        fn verify<'a>(&'a self, _: PortalVerifyRequest<'a>) -> PortalFuture<'a, NativeVerified> {
            Box::pin(async move {
                Ok(NativeVerified {
                    actor: NativeActor {
                        user_id: "u1".into(),
                        email: "reader@example.test".into(),
                        session_id: "s1".into(),
                    },
                    context_key: "holding-1".into(),
                    audience: Some("holding:development:h001:legal.example.test".into()),
                    environment: Some("development".into()),
                })
            })
        }
    }

    struct Source;
    impl PortalSource for Source {
        fn shares<'a>(
            &'a self,
            actor: &'a NativeActor,
            context_key: &'a str,
            predicate: &'a str,
        ) -> PortalFuture<'a, Vec<PortalShareWire>> {
            Box::pin(async move {
                assert_eq!(actor.user_id, "u1");
                assert_eq!((context_key, predicate), ("holding-1", "TRUE"));
                Ok(vec![PortalShareWire {
                    id: "s1".into(),
                    document_id: "d1".into(),
                    expires_at: 9,
                    user_id: None,
                    name: "Name".into(),
                    version: 1,
                    checksum: "sum".into(),
                }])
            })
        }
    }

    #[derive(Default)]
    struct Preferences {
        saved: Mutex<Vec<NativeSaveInput>>,
    }
    impl NativePreferences for Preferences {
        fn read<'a>(&'a self, _: &'a str, _: &'a str) -> PortalFuture<'a, NativePreferenceWire> {
            Box::pin(async move {
                Ok(NativePreferenceWire {
                    pinned_ids: None,
                    version: 2,
                })
            })
        }
        fn save<'a>(
            &'a self,
            input: &'a NativeSaveInput,
        ) -> PortalFuture<'a, NativePreferenceWire> {
            Box::pin(async move {
                self.saved.lock().unwrap().push(input.clone());
                Ok(NativePreferenceWire {
                    pinned_ids: input.pinned_ids.clone(),
                    version: input.expected_version + 1,
                })
            })
        }
    }

    fn save_input() -> LegalPortalQuickAccessSaveInput {
        LegalPortalQuickAccessSaveInput {
            user_id: "u1".into(),
            session_id: "s1".into(),
            email: "reader@example.test".into(),
            audience: Some("holding:development:h001:legal.example.test".into()),
            environment: Some("development".into()),
            surface: "legal_portal".into(),
            context_key: "holding-1".into(),
            pinned_ids: Some(vec!["share:s1".into()]),
            expected_version: 3,
            available_ids: vec!["share:s1".into()],
            request_key: "cmd-1".into(),
        }
    }

    #[tokio::test]
    async fn backend_converts_actor_verified_and_save_input_field_by_field() {
        let preferences = Arc::new(Preferences::default());
        let native_prefs: Arc<dyn NativePreferences> = preferences.clone();
        let backend =
            NativeLegalPortalQuickAccess::new(Arc::new(Authority), Arc::new(Source), native_prefs);
        let headers = HeaderMap::new();
        let verified = backend
            .verify(LegalPortalQuickAccessVerifyRequest {
                host: "legal.example.test",
                holding_slug: "acme",
                headers: &headers,
            })
            .await
            .unwrap();
        assert_eq!(verified.actor.user_id, "u1");
        assert_eq!(verified.context_key, "holding-1");
        assert_eq!(
            verified.audience.as_deref(),
            Some("holding:development:h001:legal.example.test")
        );
        let shares = backend
            .shares(&verified.actor, &verified.context_key, "TRUE")
            .await
            .unwrap();
        assert_eq!(shares[0].pin_id(), "share:s1");
        let wire = backend.save(&save_input()).await.unwrap();
        assert_eq!(wire.pinned_ids, Some(vec!["share:s1".to_owned()]));
        assert_eq!(wire.version, 4);
        let saved = preferences.saved.lock().unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].session_id, "s1");
        assert_eq!(saved[0].email, "reader@example.test");
        assert_eq!(saved[0].environment.as_deref(), Some("development"));
        assert_eq!(saved[0].available_ids, vec!["share:s1".to_owned()]);
        assert_eq!(saved[0].request_key, "cmd-1");
        let read = backend.read("u1", "holding-1").await.unwrap();
        assert_eq!(read.version, 2);
    }
}
