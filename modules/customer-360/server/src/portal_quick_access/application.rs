//! SQL-free ports and handlers for the native customer-portal quick-access
//! slice (`GET,POST /api/customer-portal/{holdingSlug}/quick-access`).
//!
//! The verified customer actor, the Holding binding id (`context_key`) and
//! the portal items are composition facts; this owner never mints a session.
//! Pins are selectors only: available ids are read from the same portal
//! items the customer sees and handed to the existing quick-access save
//! owner unchanged, exactly like the retired TS transport.
use crate::portal_quick_access::domain::{
    BODY_LIMIT, PortalItemWire, QUICK_ACCESS_SURFACE, QuickAccessBody, QuickAccessHeaders,
    QuickAccessPreferenceWire, valid_body, valid_key, valid_reply, valid_slug,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{future::Future, pin::Pin};

pub type PortalQuickAccessFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}
fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn key_required() -> BusinessError {
    invalid("COMMAND_KEY_REQUIRED", "A command key is required.")
}
fn invalid_json() -> BusinessError {
    invalid("INVALID_JSON", "Invalid JSON.")
}
fn invalid_shortcuts() -> BusinessError {
    invalid("INVALID_SHORTCUTS", "Choose up to six unique shortcuts.")
}
pub(crate) fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SESSION_PREFERENCE_UNAVAILABLE",
        "Your personal shortcuts could not be saved.",
    )
}

/// The actor verified by the external customer-portal sign-in. `email` is
/// lowercased and `email_verified` was checked before this value was created.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalQuickAccessActor {
    pub user_id: String,
    pub email: String,
    pub session_id: String,
}

/// Binding-scoped facts supplied by composition after session verification.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalQuickAccessVerified {
    pub actor: PortalQuickAccessActor,
    pub context_key: String,
    /// Host-derived SSO audience and policy environment, carried unchanged
    /// into the save transaction so its re-assertion judges the same session
    /// the authority verified. `None` audience retains the no-binding rule.
    pub audience: Option<String>,
    pub environment: Option<String>,
}

pub struct PortalQuickAccessVerifyRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a QuickAccessHeaders,
}

pub trait PortalQuickAccessAuthority: Send + Sync {
    fn verify<'a>(
        &'a self,
        request: PortalQuickAccessVerifyRequest<'a>,
    ) -> PortalQuickAccessFuture<'a, PortalQuickAccessVerified>;
}

/// The verified portal items (`nativeCustomerPortalItems` in the retired TS):
/// the same projection the customer sees, scoped by the verified actor and
/// the Holding binding id. Composition runs it on that Holding's database.
pub trait PortalQuickAccessSource: Send + Sync {
    fn items<'a>(
        &'a self,
        actor: &'a PortalQuickAccessActor,
        context_key: &'a str,
    ) -> PortalQuickAccessFuture<'a, Vec<PortalItemWire>>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalQuickAccessSaveInput {
    pub user_id: String,
    pub session_id: String,
    pub email: String,
    pub audience: Option<String>,
    pub environment: Option<String>,
    pub surface: String,
    pub context_key: String,
    pub pinned_ids: Option<Vec<String>>,
    pub expected_version: i64,
    pub available_ids: Vec<String>,
    pub request_key: String,
}

/// The existing quick-access preference owner. Composition supplies its
/// reader/writer; no preference SQL is duplicated here.
pub trait PortalQuickAccessPreferences: Send + Sync {
    fn read<'a>(
        &'a self,
        user_id: &'a str,
        context_key: &'a str,
    ) -> PortalQuickAccessFuture<'a, QuickAccessPreferenceWire>;
    fn save<'a>(
        &'a self,
        input: &'a PortalQuickAccessSaveInput,
    ) -> PortalQuickAccessFuture<'a, QuickAccessPreferenceWire>;
}

pub struct PortalQuickAccessReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a QuickAccessHeaders,
}

pub struct PortalQuickAccessSaveRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a QuickAccessHeaders,
    pub body: &'a [u8],
    pub key: &'a str,
}

/// Both keys are required and unknown fields are rejected. Serde treats a
/// missing `Option` as `None`, so key presence is checked explicitly first.
fn parse_body(bytes: &[u8]) -> Result<QuickAccessBody, BusinessError> {
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| invalid_json())?;
    let object = value.as_object().ok_or_else(invalid_json)?;
    if !object.contains_key("pinnedIds") || !object.contains_key("expectedVersion") {
        return Err(invalid_json());
    }
    serde_json::from_value(value).map_err(|_| invalid_json())
}

async fn verified<A: PortalQuickAccessAuthority + ?Sized>(
    authority: &A,
    request: &PortalQuickAccessReadRequest<'_>,
) -> Result<PortalQuickAccessVerified, BusinessError> {
    if !valid_slug(request.holding_slug) {
        return Err(not_found());
    }
    let verified = authority
        .verify(PortalQuickAccessVerifyRequest {
            host: request.host,
            holding_slug: request.holding_slug,
            headers: request.headers,
        })
        .await?;
    if verified.actor.user_id.is_empty()
        || verified.actor.email.is_empty()
        || verified.actor.session_id.is_empty()
        || verified.context_key.is_empty()
    {
        return Err(unavailable());
    }
    Ok(verified)
}

fn checked(wire: QuickAccessPreferenceWire) -> Result<QuickAccessPreferenceWire, BusinessError> {
    if valid_reply(&wire) {
        Ok(wire)
    } else {
        Err(unavailable())
    }
}

/// `GET /api/customer-portal/{holdingSlug}/quick-access`.
pub async fn portal_quick_access_get<
    A: PortalQuickAccessAuthority + ?Sized,
    P: PortalQuickAccessPreferences + ?Sized,
>(
    authority: &A,
    preferences: &P,
    request: PortalQuickAccessReadRequest<'_>,
) -> Result<QuickAccessPreferenceWire, BusinessError> {
    let verified = verified(authority, &request).await?;
    checked(
        preferences
            .read(&verified.actor.user_id, &verified.context_key)
            .await?,
    )
}

/// `POST /api/customer-portal/{holdingSlug}/quick-access`.
pub async fn portal_quick_access_post<
    A: PortalQuickAccessAuthority + ?Sized,
    S: PortalQuickAccessSource + ?Sized,
    P: PortalQuickAccessPreferences + ?Sized,
>(
    authority: &A,
    source: &S,
    preferences: &P,
    request: PortalQuickAccessSaveRequest<'_>,
) -> Result<QuickAccessPreferenceWire, BusinessError> {
    if !valid_key(request.key) {
        return Err(key_required());
    }
    if request.body.len() > BODY_LIMIT {
        return Err(invalid(
            "INPUT_TOO_LARGE",
            "Shorten the content before saving.",
        ));
    }
    let body = parse_body(request.body)?;
    if !valid_body(&body) {
        return Err(invalid_shortcuts());
    }
    let verified = verified(
        authority,
        &PortalQuickAccessReadRequest {
            host: request.host,
            holding_slug: request.holding_slug,
            headers: request.headers,
        },
    )
    .await?;
    let items = source.items(&verified.actor, &verified.context_key).await?;
    let input = PortalQuickAccessSaveInput {
        user_id: verified.actor.user_id.clone(),
        session_id: verified.actor.session_id.clone(),
        email: verified.actor.email.clone(),
        audience: verified.audience.clone(),
        environment: verified.environment.clone(),
        surface: QUICK_ACCESS_SURFACE.to_owned(),
        context_key: verified.context_key,
        pinned_ids: body.pinned_ids,
        expected_version: body.expected_version,
        available_ids: items.iter().map(PortalItemWire::pin_id).collect(),
        request_key: request.key.to_owned(),
    };
    checked(preferences.save(&input).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::portal_quick_access::domain::PortalItemWire;
    use std::sync::Mutex;

    struct Authority;
    impl PortalQuickAccessAuthority for Authority {
        fn verify<'a>(
            &'a self,
            _: PortalQuickAccessVerifyRequest<'a>,
        ) -> PortalQuickAccessFuture<'a, PortalQuickAccessVerified> {
            Box::pin(async move {
                Ok(PortalQuickAccessVerified {
                    actor: PortalQuickAccessActor {
                        user_id: "u1".into(),
                        email: "reader@example.test".into(),
                        session_id: "s1".into(),
                    },
                    context_key: "binding-1".into(),
                    audience: None,
                    environment: None,
                })
            })
        }
    }

    struct Source;
    impl PortalQuickAccessSource for Source {
        fn items<'a>(
            &'a self,
            _: &'a PortalQuickAccessActor,
            context_key: &'a str,
        ) -> PortalQuickAccessFuture<'a, Vec<PortalItemWire>> {
            Box::pin(async move {
                assert_eq!(context_key, "binding-1");
                Ok(vec![PortalItemWire {
                    binding_id: "b-9".into(),
                    ..PortalItemWire::default()
                }])
            })
        }
    }

    #[derive(Default)]
    struct Preferences {
        saved: Mutex<Vec<PortalQuickAccessSaveInput>>,
        reply_pins: Option<Vec<String>>,
    }
    impl PortalQuickAccessPreferences for Preferences {
        fn read<'a>(
            &'a self,
            user_id: &'a str,
            context_key: &'a str,
        ) -> PortalQuickAccessFuture<'a, QuickAccessPreferenceWire> {
            Box::pin(async move {
                assert_eq!((user_id, context_key), ("u1", "binding-1"));
                Ok(QuickAccessPreferenceWire {
                    pinned_ids: None,
                    version: 0,
                })
            })
        }
        fn save<'a>(
            &'a self,
            input: &'a PortalQuickAccessSaveInput,
        ) -> PortalQuickAccessFuture<'a, QuickAccessPreferenceWire> {
            Box::pin(async move {
                self.saved.lock().unwrap().push(input.clone());
                Ok(QuickAccessPreferenceWire {
                    pinned_ids: self.reply_pins.clone(),
                    version: 1,
                })
            })
        }
    }

    fn headers() -> QuickAccessHeaders {
        QuickAccessHeaders::default()
    }

    #[tokio::test]
    async fn post_derives_available_pins_and_hands_them_to_the_store() {
        let preferences = Preferences {
            reply_pins: Some(vec!["order:b-9".into()]),
            ..Preferences::default()
        };
        let wire = portal_quick_access_post(
            &Authority,
            &Source,
            &preferences,
            PortalQuickAccessSaveRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers(),
                body: br#"{"pinnedIds":["order:b-9"],"expectedVersion":0}"#,
                key: "cmd-1",
            },
        )
        .await
        .unwrap();
        assert_eq!(wire.version, 1);
        let saved = preferences.saved.lock().unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].surface, "customer_portal");
        assert_eq!(saved[0].context_key, "binding-1");
        assert_eq!(saved[0].available_ids, vec!["order:b-9".to_owned()]);
        assert_eq!(saved[0].request_key, "cmd-1");
    }

    #[tokio::test]
    async fn post_rejects_key_body_and_bad_reply_before_the_store() {
        let preferences = Preferences::default();
        let hdrs = headers();
        fn request<'a>(
            hdrs: &'a QuickAccessHeaders,
            body: &'a [u8],
            key: &'a str,
        ) -> PortalQuickAccessSaveRequest<'a> {
            PortalQuickAccessSaveRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: hdrs,
                body,
                key,
            }
        }
        let missing_key = portal_quick_access_post(
            &Authority,
            &Source,
            &preferences,
            request(&hdrs, br#"{"pinnedIds":null,"expectedVersion":0}"#, ""),
        )
        .await;
        assert_eq!(missing_key.unwrap_err().code, "COMMAND_KEY_REQUIRED");
        let missing_field = portal_quick_access_post(
            &Authority,
            &Source,
            &preferences,
            request(&hdrs, br#"{"pinnedIds":null}"#, "cmd-1"),
        )
        .await;
        assert_eq!(missing_field.unwrap_err().code, "INVALID_JSON");
        let duplicates = portal_quick_access_post(
            &Authority,
            &Source,
            &preferences,
            request(
                &hdrs,
                br#"{"pinnedIds":["order:a","order:a"],"expectedVersion":0}"#,
                "cmd-1",
            ),
        )
        .await;
        assert_eq!(duplicates.unwrap_err().code, "INVALID_SHORTCUTS");
        assert!(preferences.saved.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn get_reads_the_verified_binding_preference() {
        let preferences = Preferences::default();
        let wire = portal_quick_access_get(
            &Authority,
            &preferences,
            PortalQuickAccessReadRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers(),
            },
        )
        .await
        .unwrap();
        assert_eq!(wire.pinned_ids, None);
        assert_eq!(wire.version, 0);
    }
}
