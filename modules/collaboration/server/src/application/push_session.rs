//! Push POST/DELETE sequencing on one caller-owned owner unit.
//!
//! Composition supplies the current actor (Company/user/session), the
//! configured/sealing port and the serializable unit. This module never
//! opens or commits a transaction and never invents an actor. Statement
//! order and error precedence match the retired TS `createWebPushApplication`
//! for `registerPush`, `removePushDevice`, `removePushSession` and the
//! current-session cleanup.
use crate::domain::push_session::{
    PushSubscriptionInput, endpoint_hash_js, origin_forbidden, push_disabled,
    push_origin_forbidden, require_session_id, unauthenticated, validate_push_subscription,
};
use crate::domain::web_push_codec::{JsString, RawJson};
use erpx_platform_shared_server::public::BusinessError;
use serde::Serialize;
use std::future::Future;

/// Composition-supplied current work actor. `session_id` is the selected
/// work-role session; `None`/empty fails with `PUSH_CONTEXT_REQUIRED` except
/// where the retired TS checked configuration first (device removal).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PushActor {
    pub company_id: String,
    pub user_id: String,
    pub session_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EndpointOwner {
    pub id: String,
    pub user_id: String,
    pub session_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredSubscription {
    pub id: String,
    pub company_id: String,
    pub user_id: String,
    pub session_id: String,
    pub origin: String,
    pub inbox_path: String,
    pub endpoint_hash: String,
    pub sealed_subscription: String,
    pub now: i64,
}

/// Configuration/sealing port supplied by composition (env-derived VAPID and
/// data key). `seal` must produce the Node AES-256-GCM envelope the native
/// provider opens; it is never called when unconfigured.
pub trait PushSessionPorts: Send + Sync {
    fn configured<'a>(&'a self) -> impl Future<Output = bool> + Send + 'a;
    fn allowed_origin<'a>(&'a self, origin: &'a str) -> impl Future<Output = bool> + Send + 'a;
    fn seal<'a>(
        &'a self,
        subscription: &'a PushSubscriptionInput,
    ) -> impl Future<Output = Result<String, BusinessError>> + Send + 'a;
}

/// Owner rows on the caller-owned unit. Every failure must roll back the unit.
pub trait PushSessionUnit: Send {
    type Error: From<BusinessError> + Send;
    fn endpoint_owner(
        &mut self,
        company_id: &str,
        endpoint_hash: &str,
    ) -> impl Future<Output = Result<Option<EndpointOwner>, Self::Error>> + Send;
    fn remove_previous_jobs(
        &mut self,
        subscription_id: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
    fn remove_previous_subscription(
        &mut self,
        subscription_id: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
    /// `push_disable_owner`: disable preferences only when no device remains.
    fn disable_owner(
        &mut self,
        now: i64,
        company_id: &str,
        user_id: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
    fn enable_preferences(
        &mut self,
        company_id: &str,
        user_id: &str,
        now: i64,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
    fn store_subscription(
        &mut self,
        stored: &StoredSubscription,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
    fn remove_endpoint(
        &mut self,
        company_id: &str,
        user_id: &str,
        session_id: &str,
        endpoint_hash: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
    fn remove_session_devices(
        &mut self,
        company_id: &str,
        user_id: &str,
        session_id: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
    fn subscription_table_exists(
        &mut self,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;
    /// Delete every subscription for user+session across Companies;
    /// returns the distinct Company ids that lost a device.
    fn revoke_session_devices(
        &mut self,
        user_id: &str,
        session_id: &str,
    ) -> impl Future<Output = Result<Vec<String>, Self::Error>> + Send;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct RegisterPushReceipt {
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct RemovePushReceipt {
    pub removed: bool,
}

/// TS `savePushPreferences` receipt (`{saved:true}`). The save itself lives
/// in `adapters::web_push_preferences`; it retains the stored `enabled`
/// flag and replaces only the category/quiet fields.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct SavePushPreferencesReceipt {
    pub saved: bool,
}

fn bad_actor<E: From<BusinessError>>(error: BusinessError) -> E {
    E::from(error)
}

/// `registerPush`: disabled (503) before origin (403), validation (422)
/// before session context (403), then previous-owner eviction, enable, store.
pub struct RegisterPush<'a> {
    pub actor: &'a PushActor,
    pub origin: &'a str,
    pub inbox_path: &'a str,
    pub raw: &'a RawJson,
    pub now: i64,
    pub new_id: &'a str,
}

pub async fn register_push<U: PushSessionUnit, P: PushSessionPorts>(
    unit: &mut U,
    ports: &P,
    register: RegisterPush<'_>,
) -> Result<RegisterPushReceipt, U::Error> {
    let RegisterPush {
        actor,
        origin,
        inbox_path,
        raw,
        now,
        new_id,
    } = register;
    if !ports.configured().await {
        return Err(bad_actor::<U::Error>(push_disabled()));
    }
    if !ports.allowed_origin(origin).await {
        return Err(bad_actor::<U::Error>(push_origin_forbidden()));
    }
    let input = validate_push_subscription(raw).map_err(U::Error::from)?;
    let session_id = require_session_id(actor.session_id.as_deref()).map_err(U::Error::from)?;
    let hash = endpoint_hash_js(&input.endpoint);
    // A browser's single endpoint cannot keep queued work for a previous owner.
    if let Some(previous) = unit.endpoint_owner(&actor.company_id, &hash).await?
        && (previous.user_id != actor.user_id || previous.session_id != session_id) {
            unit.remove_previous_jobs(&previous.id).await?;
            unit.remove_previous_subscription(&previous.id).await?;
            if previous.user_id != actor.user_id {
                unit.disable_owner(now, &actor.company_id, &previous.user_id)
                    .await?;
            }
        }
    unit.enable_preferences(&actor.company_id, &actor.user_id, now)
        .await?;
    let sealed = ports.seal(&input).await.map_err(U::Error::from)?;
    unit.store_subscription(&StoredSubscription {
        id: new_id.to_owned(),
        company_id: actor.company_id.clone(),
        user_id: actor.user_id.clone(),
        session_id: session_id.to_owned(),
        origin: origin.to_owned(),
        inbox_path: inbox_path.to_owned(),
        endpoint_hash: hash,
        sealed_subscription: sealed,
        now,
    })
    .await?;
    Ok(RegisterPushReceipt { enabled: true })
}

/// `removePushDevice`: unconfigured returns removed without touching state or
/// requiring a session (retired TS order).
pub async fn remove_push_device<U: PushSessionUnit, P: PushSessionPorts>(
    unit: &mut U,
    ports: &P,
    actor: &PushActor,
    endpoint: Option<&JsString>,
    now: i64,
) -> Result<RemovePushReceipt, U::Error> {
    if !ports.configured().await {
        return Ok(RemovePushReceipt { removed: true });
    }
    let session_id = require_session_id(actor.session_id.as_deref()).map_err(U::Error::from)?;
    match endpoint {
        Some(endpoint) => {
            unit.remove_endpoint(
                &actor.company_id,
                &actor.user_id,
                session_id,
                &endpoint_hash_js(endpoint),
            )
            .await?;
        }
        None => {
            unit.remove_session_devices(&actor.company_id, &actor.user_id, session_id)
                .await?;
        }
    }
    unit.disable_owner(now, &actor.company_id, &actor.user_id)
        .await?;
    Ok(RemovePushReceipt { removed: true })
}

/// `removePushSession`: cross-Company revoke for one account session, then
/// disable each affected owner that has no remaining device. A missing
/// subscription table is a no-op success.
pub async fn remove_push_session<U: PushSessionUnit>(
    unit: &mut U,
    user_id: &str,
    session_id: &str,
    now: i64,
) -> Result<RemovePushReceipt, U::Error> {
    if !unit.subscription_table_exists().await? {
        return Ok(RemovePushReceipt { removed: true });
    }
    let companies = unit.revoke_session_devices(user_id, session_id).await?;
    let mut seen: Vec<&str> = Vec::new();
    for company_id in &companies {
        if !seen.contains(&company_id.as_str()) {
            seen.push(company_id);
            unit.disable_owner(now, company_id, user_id).await?;
        }
    }
    Ok(RemovePushReceipt { removed: true })
}

/// Current-session cleanup (`createCurrentPushSessionCleanup`): origin
/// mismatch (403) before unauthenticated (401). Session resolution and the
/// Holding binding stay with composition; `holding_company_id` is the
/// already-resolved Holding written by the unit, kept for parity with the TS
/// port shape and not re-derived here.
pub async fn remove_current_push_session<U: PushSessionUnit>(
    unit: &mut U,
    origin: Option<&str>,
    expected_origin: &str,
    session: Option<(&str, &str)>,
    now: i64,
) -> Result<RemovePushReceipt, U::Error> {
    if origin != Some(expected_origin) {
        return Err(U::Error::from(origin_forbidden()));
    }
    let Some((user_id, session_id)) = session.filter(|(u, s)| !u.is_empty() && !s.is_empty())
    else {
        return Err(U::Error::from(unauthenticated()));
    };
    remove_push_session(unit, user_id, session_id, now).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::push_session::validate_push_subscription;
    use serde_json::json;
    use std::cell::RefCell;

    struct Ports {
        configured: bool,
        allowed: bool,
    }
    impl crate::application::push_session::PushSessionPorts for Ports {
        async fn configured(&self) -> bool {
            self.configured
        }
        async fn allowed_origin(&self, _origin: &str) -> bool {
            self.allowed
        }
        async fn seal(&self, sub: &PushSubscriptionInput) -> Result<String, BusinessError> {
            Ok(format!("sealed:{}", sub.endpoint.len()))
        }
    }

    #[derive(Default)]
    struct Fake {
        calls: RefCell<Vec<String>>,
        owner: Option<EndpointOwner>,
        table: bool,
        companies: Vec<String>,
    }
    impl Fake {
        fn record(&self, call: String) {
            self.calls.borrow_mut().push(call);
        }
        fn calls(&self) -> Vec<String> {
            self.calls.borrow().clone()
        }
    }
    impl crate::application::push_session::PushSessionUnit for Fake {
        type Error = BusinessError;
        async fn endpoint_owner(
            &mut self,
            company: &str,
            hash: &str,
        ) -> Result<Option<EndpointOwner>, BusinessError> {
            self.record(format!("owner:{company}:{hash:.8}"));
            Ok(self.owner.clone())
        }
        async fn remove_previous_jobs(&mut self, id: &str) -> Result<(), BusinessError> {
            self.record(format!("jobs:{id}"));
            Ok(())
        }
        async fn remove_previous_subscription(&mut self, id: &str) -> Result<(), BusinessError> {
            self.record(format!("prev-sub:{id}"));
            Ok(())
        }
        async fn disable_owner(
            &mut self,
            now: i64,
            company: &str,
            user: &str,
        ) -> Result<(), BusinessError> {
            self.record(format!("disable:{now}:{company}:{user}"));
            Ok(())
        }
        async fn enable_preferences(
            &mut self,
            company: &str,
            user: &str,
            now: i64,
        ) -> Result<(), BusinessError> {
            self.record(format!("enable:{company}:{user}:{now}"));
            Ok(())
        }
        async fn store_subscription(
            &mut self,
            s: &StoredSubscription,
        ) -> Result<(), BusinessError> {
            self.record(format!(
                "store:{}:{}:{}:{}:{}",
                s.id,
                s.user_id,
                s.session_id,
                s.endpoint_hash.len(),
                s.sealed_subscription
            ));
            Ok(())
        }
        async fn remove_endpoint(
            &mut self,
            company: &str,
            user: &str,
            session: &str,
            hash: &str,
        ) -> Result<(), BusinessError> {
            self.record(format!("rm-endpoint:{company}:{user}:{session}:{hash:.8}"));
            Ok(())
        }
        async fn remove_session_devices(
            &mut self,
            company: &str,
            user: &str,
            session: &str,
        ) -> Result<(), BusinessError> {
            self.record(format!("rm-session:{company}:{user}:{session}"));
            Ok(())
        }
        async fn subscription_table_exists(&mut self) -> Result<bool, BusinessError> {
            self.record("table".into());
            Ok(self.table)
        }
        async fn revoke_session_devices(
            &mut self,
            user: &str,
            session: &str,
        ) -> Result<Vec<String>, BusinessError> {
            self.record(format!("revoke:{user}:{session}"));
            Ok(self.companies.clone())
        }
    }

    fn actor() -> PushActor {
        PushActor {
            company_id: "company-1".into(),
            user_id: "user-1".into(),
            session_id: Some("session-1".into()),
        }
    }
    fn raw() -> RawJson {
        RawJson::from_value(&json!({
            "endpoint": "https://fcm.googleapis.com/fcm/send/test-token",
            "keys": {
                "p256dh": format!("{}AQE", "AQEB".repeat(21)),
                "auth": format!("{}Ag", "AgIC".repeat(5))
            }
        }))
    }
    fn ports() -> Ports {
        Ports {
            configured: true,
            allowed: true,
        }
    }

    #[tokio::test]
    async fn register_stores_for_new_endpoint() {
        let mut fake = Fake::default();
        let receipt = register_push(
            &mut fake,
            &ports(),
            RegisterPush {
                actor: &actor(),
                origin: "https://work.example.test",
                inbox_path: "/holdings/test/inbox?tab=updates",
                raw: &raw(),
                now: 10,
                new_id: "sub-1",
            },
        )
        .await
        .unwrap();
        assert!(receipt.enabled);
        let calls = fake.calls();
        assert!(calls[0].starts_with("owner:company-1:"), "{calls:?}");
        assert_eq!(calls[1], "enable:company-1:user-1:10");
        assert_eq!(calls[2], "store:sub-1:user-1:session-1:64:sealed:46");
    }

    #[tokio::test]
    async fn register_preserves_lone_surrogate_endpoint_units() {
        struct CapturingSeal {
            units: std::sync::Mutex<Vec<u16>>,
        }
        impl crate::application::push_session::PushSessionPorts for CapturingSeal {
            async fn configured(&self) -> bool {
                true
            }
            async fn allowed_origin(&self, _origin: &str) -> bool {
                true
            }
            async fn seal(&self, sub: &PushSubscriptionInput) -> Result<String, BusinessError> {
                *self.units.lock().unwrap() = sub.endpoint.units().to_vec();
                Ok("sealed".into())
            }
        }
        let seal = CapturingSeal {
            units: std::sync::Mutex::new(Vec::new()),
        };
        let raw = RawJson::parse_str(&format!(
            r#"{{"endpoint":"https://fcm.googleapis.com/fcm/send/\ud801","keys":{{"p256dh":"{}","auth":"{}"}}}}"#,
            format!("{}AQE", "AQEB".repeat(21)),
            format!("{}Ag", "AgIC".repeat(5))
        ))
        .unwrap();
        let mut fake = Fake::default();
        register_push(
            &mut fake,
            &seal,
            RegisterPush {
                actor: &actor(),
                origin: "https://work.example.test",
                inbox_path: "/inbox",
                raw: &raw,
                now: 10,
                new_id: "sub-1",
            },
        )
        .await
        .unwrap();
        assert_eq!(seal.units.lock().unwrap().last(), Some(&0xD801));
        // The owner lookup used the Node replacement hash of the endpoint.
        let expected = crate::domain::push_session::endpoint_hash(
            "https://fcm.googleapis.com/fcm/send/\u{FFFD}",
        );
        assert!(fake.calls()[0].starts_with(&format!("owner:company-1:{:.8}", &expected)));
    }

    #[tokio::test]
    async fn register_evicts_previous_other_user_and_disables_them() {
        let mut fake = Fake {
            owner: Some(EndpointOwner {
                id: "old-sub".into(),
                user_id: "user-2".into(),
                session_id: "session-2".into(),
            }),
            ..Default::default()
        };
        register_push(
            &mut fake,
            &ports(),
            RegisterPush {
                actor: &actor(),
                origin: "https://work.example.test",
                inbox_path: "/inbox",
                raw: &raw(),
                now: 10,
                new_id: "sub-1",
            },
        )
        .await
        .unwrap();
        assert_eq!(
            fake.calls()[1..4],
            [
                "jobs:old-sub",
                "prev-sub:old-sub",
                "disable:10:company-1:user-2"
            ]
        );
    }

    #[tokio::test]
    async fn register_same_owner_other_session_evicts_without_disable() {
        let mut fake = Fake {
            owner: Some(EndpointOwner {
                id: "old-sub".into(),
                user_id: "user-1".into(),
                session_id: "session-2".into(),
            }),
            ..Default::default()
        };
        register_push(
            &mut fake,
            &ports(),
            RegisterPush {
                actor: &actor(),
                origin: "https://work.example.test",
                inbox_path: "/inbox",
                raw: &raw(),
                now: 10,
                new_id: "sub-1",
            },
        )
        .await
        .unwrap();
        let calls = fake.calls();
        assert!(calls.contains(&"jobs:old-sub".to_owned()));
        assert!(!calls.iter().any(|c| c.starts_with("disable:")));
    }

    #[tokio::test]
    async fn register_same_user_same_session_keeps_row() {
        let mut fake = Fake {
            owner: Some(EndpointOwner {
                id: "old-sub".into(),
                user_id: "user-1".into(),
                session_id: "session-1".into(),
            }),
            ..Default::default()
        };
        register_push(
            &mut fake,
            &ports(),
            RegisterPush {
                actor: &actor(),
                origin: "https://work.example.test",
                inbox_path: "/inbox",
                raw: &raw(),
                now: 10,
                new_id: "sub-1",
            },
        )
        .await
        .unwrap();
        assert!(!fake.calls().iter().any(|c| c.starts_with("jobs:")));
    }

    #[tokio::test]
    async fn register_error_precedence_disabled_then_origin_then_validation_then_session() {
        let mut fake = Fake::default();
        let error = register_push(
            &mut fake,
            &Ports {
                configured: false,
                allowed: false,
            },
            RegisterPush {
                actor: &actor(),
                origin: "https://evil.test",
                inbox_path: "/inbox",
                raw: &RawJson::Obj(vec![]),
                now: 10,
                new_id: "sub-1",
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PUSH_DISABLED");

        let error = register_push(
            &mut fake,
            &Ports {
                configured: true,
                allowed: false,
            },
            RegisterPush {
                actor: &actor(),
                origin: "https://evil.test",
                inbox_path: "/inbox",
                raw: &RawJson::Obj(vec![]),
                now: 10,
                new_id: "sub-1",
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PUSH_ORIGIN_FORBIDDEN");

        let error = register_push(
            &mut fake,
            &ports(),
            RegisterPush {
                actor: &PushActor {
                    session_id: None,
                    ..actor()
                },
                origin: "https://work.example.test",
                inbox_path: "/inbox",
                raw: &RawJson::Obj(vec![]),
                now: 10,
                new_id: "sub-1",
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");

        let error = register_push(
            &mut fake,
            &ports(),
            RegisterPush {
                actor: &PushActor {
                    session_id: None,
                    ..actor()
                },
                origin: "https://work.example.test",
                inbox_path: "/inbox",
                raw: &raw(),
                now: 10,
                new_id: "sub-1",
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PUSH_CONTEXT_REQUIRED");
        assert!(fake.calls().is_empty());
        // Domain validation is exercised through the same fixture.
        assert!(validate_push_subscription(&raw()).is_ok());
    }

    #[tokio::test]
    async fn remove_device_endpoint_session_and_disabled_paths() {
        let mut fake = Fake::default();
        let receipt = remove_push_device(
            &mut fake,
            &ports(),
            &actor(),
            Some(&JsString::from_text(
                "https://fcm.googleapis.com/fcm/send/test-token",
            )),
            20,
        )
        .await
        .unwrap();
        assert!(receipt.removed);
        let calls = fake.calls();
        assert!(
            calls[0].starts_with("rm-endpoint:company-1:user-1:session-1:"),
            "{calls:?}"
        );
        assert_eq!(calls[1], "disable:20:company-1:user-1");

        let mut fake = Fake::default();
        remove_push_device(&mut fake, &ports(), &actor(), None, 20)
            .await
            .unwrap();
        assert_eq!(fake.calls()[0], "rm-session:company-1:user-1:session-1");

        // Unconfigured: no session required, no rows touched.
        let mut fake = Fake::default();
        let receipt = remove_push_device(
            &mut fake,
            &Ports {
                configured: false,
                allowed: true,
            },
            &PushActor {
                session_id: None,
                ..actor()
            },
            None,
            20,
        )
        .await
        .unwrap();
        assert!(receipt.removed);
        assert!(fake.calls().is_empty());

        // Configured without session: context error before any removal.
        let mut fake = Fake::default();
        let error = remove_push_device(
            &mut fake,
            &ports(),
            &PushActor {
                session_id: None,
                ..actor()
            },
            None,
            20,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PUSH_CONTEXT_REQUIRED");
        assert!(fake.calls().is_empty());
    }

    #[tokio::test]
    async fn remove_session_missing_table_noops_and_revokes_distinct_companies() {
        let mut fake = Fake::default();
        let receipt = remove_push_session(&mut fake, "user-1", "session-1", 30)
            .await
            .unwrap();
        assert!(receipt.removed);
        assert_eq!(fake.calls(), ["table"]);

        let mut fake = Fake {
            table: true,
            companies: vec!["company-1".into(), "company-2".into(), "company-1".into()],
            ..Default::default()
        };
        remove_push_session(&mut fake, "user-1", "session-1", 30)
            .await
            .unwrap();
        assert_eq!(
            fake.calls(),
            [
                "table",
                "revoke:user-1:session-1",
                "disable:30:company-1:user-1",
                "disable:30:company-2:user-1"
            ]
        );
    }

    #[tokio::test]
    async fn current_session_checks_origin_before_auth() {
        let mut fake = Fake {
            table: true,
            ..Default::default()
        };
        let error = remove_current_push_session(
            &mut fake,
            Some("https://evil.test"),
            "https://work.test",
            None,
            40,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ORIGIN_FORBIDDEN");
        let error = remove_current_push_session(
            &mut fake,
            Some("https://work.test"),
            "https://work.test",
            None,
            40,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "UNAUTHENTICATED");
        let receipt = remove_current_push_session(
            &mut fake,
            Some("https://work.test"),
            "https://work.test",
            Some(("user-1", "session-1")),
            40,
        )
        .await
        .unwrap();
        assert!(receipt.removed);
        assert!(fake.calls().contains(&"revoke:user-1:session-1".to_owned()));
    }
}
