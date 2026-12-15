//! SQL-free ports and handlers for the native legal-portal quick-access
//! slice (`GET,POST /api/legal-portal/{holdingSlug}/quick-access`).
//!
//! The verified portal actor, the Holding binding id (`context_key`) and
//! the share list are composition facts; this owner never mints a session.
//! Pins are selectors only: available ids are read from the same share
//! list the recipient sees (purchase predicate applied) and handed to the
//! existing quick-access save owner unchanged, exactly like the retired
//! TS bridge. Replies are re-validated fail-closed before they leave,
//! exactly like the retired bridge's `preference()` shape pin.
use crate::adapters::native_r3_legal_portal::domain::{PortalShareWire, valid_predicate};
use crate::domain::legal_portal_quick_access::{
    BODY_LIMIT, QUICK_ACCESS_SURFACE, QuickAccessBody, QuickAccessPreferenceWire, valid_body,
    valid_key, valid_reply, valid_slug,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{future::Future, pin::Pin};

pub type LegalPortalQuickAccessFuture<'a, T> =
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
        "LEGAL_PORTAL_UNAVAILABLE",
        "The native Legal portal is unavailable.",
    )
}

/// The actor verified by the external Legal portal sign-in. `email` is
/// lowercased and `email_verified` was checked before this value was created.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalPortalQuickAccessActor {
    pub user_id: String,
    pub email: String,
    pub session_id: String,
}

/// Binding-scoped facts supplied by composition after session verification.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalPortalQuickAccessVerified {
    pub actor: LegalPortalQuickAccessActor,
    pub context_key: String,
    /// Host-derived SSO audience and policy environment, carried unchanged
    /// into the save transaction so its re-assertion judges the same session
    /// the authority verified. `None` audience retains the no-binding rule.
    pub audience: Option<String>,
    pub environment: Option<String>,
}

pub struct LegalPortalQuickAccessVerifyRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub trait LegalPortalQuickAccessAuthority: Send + Sync {
    fn verify<'a>(
        &'a self,
        request: LegalPortalQuickAccessVerifyRequest<'a>,
    ) -> LegalPortalQuickAccessFuture<'a, LegalPortalQuickAccessVerified>;
}

/// The verified share list (the retired portal list read): the same
/// projection the recipient sees, scoped by the verified actor, the Holding
/// binding id and the purchase predicate. Composition runs it on that
/// Holding's own database.
pub trait LegalPortalQuickAccessSource: Send + Sync {
    fn shares<'a>(
        &'a self,
        actor: &'a LegalPortalQuickAccessActor,
        context_key: &'a str,
        predicate: &'a str,
    ) -> LegalPortalQuickAccessFuture<'a, Vec<PortalShareWire>>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalPortalQuickAccessSaveInput {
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
pub trait LegalPortalQuickAccessPreferences: Send + Sync {
    fn read<'a>(
        &'a self,
        user_id: &'a str,
        context_key: &'a str,
    ) -> LegalPortalQuickAccessFuture<'a, QuickAccessPreferenceWire>;
    fn save<'a>(
        &'a self,
        input: &'a LegalPortalQuickAccessSaveInput,
    ) -> LegalPortalQuickAccessFuture<'a, QuickAccessPreferenceWire>;
}

pub struct LegalPortalQuickAccessReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct LegalPortalQuickAccessSaveRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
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

async fn verified<A: LegalPortalQuickAccessAuthority + ?Sized>(
    authority: &A,
    request: &LegalPortalQuickAccessReadRequest<'_>,
) -> Result<LegalPortalQuickAccessVerified, BusinessError> {
    if !valid_slug(request.holding_slug) {
        return Err(not_found());
    }
    let verified = authority
        .verify(LegalPortalQuickAccessVerifyRequest {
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

/// `GET /api/legal-portal/{holdingSlug}/quick-access`.
pub async fn legal_portal_quick_access_get<
    A: LegalPortalQuickAccessAuthority + ?Sized,
    P: LegalPortalQuickAccessPreferences + ?Sized,
>(
    authority: &A,
    preferences: &P,
    request: LegalPortalQuickAccessReadRequest<'_>,
) -> Result<QuickAccessPreferenceWire, BusinessError> {
    let verified = verified(authority, &request).await?;
    checked(
        preferences
            .read(&verified.actor.user_id, &verified.context_key)
            .await?,
    )
}

/// `POST /api/legal-portal/{holdingSlug}/quick-access`.
pub async fn legal_portal_quick_access_post<
    A: LegalPortalQuickAccessAuthority + ?Sized,
    S: LegalPortalQuickAccessSource + ?Sized,
    P: LegalPortalQuickAccessPreferences + ?Sized,
>(
    authority: &A,
    source: &S,
    preferences: &P,
    predicate: &str,
    request: LegalPortalQuickAccessSaveRequest<'_>,
) -> Result<QuickAccessPreferenceWire, BusinessError> {
    if !valid_predicate(predicate) {
        return Err(unavailable());
    }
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
        &LegalPortalQuickAccessReadRequest {
            host: request.host,
            holding_slug: request.holding_slug,
            headers: request.headers,
        },
    )
    .await?;
    let shares = source
        .shares(&verified.actor, &verified.context_key, predicate)
        .await?;
    let input = LegalPortalQuickAccessSaveInput {
        user_id: verified.actor.user_id.clone(),
        session_id: verified.actor.session_id.clone(),
        email: verified.actor.email.clone(),
        audience: verified.audience.clone(),
        environment: verified.environment.clone(),
        surface: QUICK_ACCESS_SURFACE.to_owned(),
        context_key: verified.context_key,
        pinned_ids: body.pinned_ids,
        expected_version: body.expected_version,
        available_ids: shares.iter().map(PortalShareWire::pin_id).collect(),
        request_key: request.key.to_owned(),
    };
    checked(preferences.save(&input).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Authority;
    impl LegalPortalQuickAccessAuthority for Authority {
        fn verify<'a>(
            &'a self,
            _: LegalPortalQuickAccessVerifyRequest<'a>,
        ) -> LegalPortalQuickAccessFuture<'a, LegalPortalQuickAccessVerified> {
            Box::pin(async move {
                Ok(LegalPortalQuickAccessVerified {
                    actor: LegalPortalQuickAccessActor {
                        user_id: "u1".into(),
                        email: "reader@example.test".into(),
                        session_id: "s1".into(),
                    },
                    context_key: "holding-1".into(),
                    audience: None,
                    environment: None,
                })
            })
        }
    }

    struct Source;
    impl LegalPortalQuickAccessSource for Source {
        fn shares<'a>(
            &'a self,
            _: &'a LegalPortalQuickAccessActor,
            context_key: &'a str,
            predicate: &'a str,
        ) -> LegalPortalQuickAccessFuture<'a, Vec<PortalShareWire>> {
            Box::pin(async move {
                assert_eq!(context_key, "holding-1");
                assert_eq!(predicate, "TRUE");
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
        saved: Mutex<Vec<LegalPortalQuickAccessSaveInput>>,
        reply_pins: Option<Vec<String>>,
    }
    impl LegalPortalQuickAccessPreferences for Preferences {
        fn read<'a>(
            &'a self,
            user_id: &'a str,
            context_key: &'a str,
        ) -> LegalPortalQuickAccessFuture<'a, QuickAccessPreferenceWire> {
            Box::pin(async move {
                assert_eq!((user_id, context_key), ("u1", "holding-1"));
                Ok(QuickAccessPreferenceWire {
                    pinned_ids: None,
                    version: 2,
                })
            })
        }
        fn save<'a>(
            &'a self,
            input: &'a LegalPortalQuickAccessSaveInput,
        ) -> LegalPortalQuickAccessFuture<'a, QuickAccessPreferenceWire> {
            Box::pin(async move {
                self.saved.lock().unwrap().push(input.clone());
                Ok(QuickAccessPreferenceWire {
                    pinned_ids: self.reply_pins.clone(),
                    version: input.expected_version + 1,
                })
            })
        }
    }

    fn headers() -> HeaderMap {
        HeaderMap::new()
    }

    #[tokio::test]
    async fn post_derives_available_pins_and_hands_them_to_the_store() {
        let preferences = Preferences {
            reply_pins: Some(vec!["share:s1".into()]),
            ..Preferences::default()
        };
        let wire = legal_portal_quick_access_post(
            &Authority,
            &Source,
            &preferences,
            "TRUE",
            LegalPortalQuickAccessSaveRequest {
                host: "legal.example.test",
                holding_slug: "acme",
                headers: &headers(),
                body: br#"{"pinnedIds":["share:s1"],"expectedVersion":3}"#,
                key: "cmd-1",
            },
        )
        .await
        .unwrap();
        assert_eq!(wire.version, 4);
        let saved = preferences.saved.lock().unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].surface, "legal_portal");
        assert_eq!(saved[0].context_key, "holding-1");
        assert_eq!(saved[0].available_ids, vec!["share:s1".to_owned()]);
        assert_eq!(saved[0].request_key, "cmd-1");
        assert_eq!(saved[0].email, "reader@example.test");
    }

    #[tokio::test]
    async fn post_rejects_key_body_and_bad_reply_before_the_store() {
        let preferences = Preferences::default();
        let hdrs = headers();
        fn request<'a>(
            hdrs: &'a HeaderMap,
            body: &'a [u8],
            key: &'a str,
        ) -> LegalPortalQuickAccessSaveRequest<'a> {
            LegalPortalQuickAccessSaveRequest {
                host: "legal.example.test",
                holding_slug: "acme",
                headers: hdrs,
                body,
                key,
            }
        }
        let missing_key = legal_portal_quick_access_post(
            &Authority,
            &Source,
            &preferences,
            "TRUE",
            request(&hdrs, br#"{"pinnedIds":null,"expectedVersion":0}"#, ""),
        )
        .await;
        assert_eq!(missing_key.unwrap_err().code, "COMMAND_KEY_REQUIRED");
        let missing_field = legal_portal_quick_access_post(
            &Authority,
            &Source,
            &preferences,
            "TRUE",
            request(&hdrs, br#"{"pinnedIds":null}"#, "cmd-1"),
        )
        .await;
        assert_eq!(missing_field.unwrap_err().code, "INVALID_JSON");
        let duplicates = legal_portal_quick_access_post(
            &Authority,
            &Source,
            &preferences,
            "TRUE",
            request(
                &hdrs,
                br#"{"pinnedIds":["share:a","share:a"],"expectedVersion":0}"#,
                "cmd-1",
            ),
        )
        .await;
        assert_eq!(duplicates.unwrap_err().code, "INVALID_SHORTCUTS");
        let bad_predicate = legal_portal_quick_access_post(
            &Authority,
            &Source,
            &preferences,
            "TRUE OR 1=1",
            request(&hdrs, br#"{"pinnedIds":null,"expectedVersion":0}"#, "cmd-1"),
        )
        .await;
        assert_eq!(bad_predicate.unwrap_err().code, "LEGAL_PORTAL_UNAVAILABLE");
        assert!(preferences.saved.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn get_reads_the_verified_binding_preference() {
        let preferences = Preferences::default();
        let wire = legal_portal_quick_access_get(
            &Authority,
            &preferences,
            LegalPortalQuickAccessReadRequest {
                host: "legal.example.test",
                holding_slug: "acme",
                headers: &headers(),
            },
        )
        .await
        .unwrap();
        assert_eq!(wire.pinned_ids, None);
        assert_eq!(wire.version, 2);
    }
}
