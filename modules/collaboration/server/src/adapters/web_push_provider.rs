//! RFC 8291 aes128gcm, RFC 8292 VAPID and the existing Node AES-256-GCM
//! subscription envelope. Reuses Ring already needed by native Account/TLS.
//! Secrets, endpoints and prepared authorization deliberately have no Debug.
use crate::domain::push_session::{PushSubscriptionInput, validate_push_subscription};
use crate::domain::web_push_codec::{JsString, RawJson, stringify_js_string};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use ring::{
    aead, agreement, hmac,
    rand::{SecureRandom, SystemRandom},
    signature::{self, KeyPair},
};
use serde::{Deserialize, Serialize};
use std::{sync::Arc, time::Duration};
type Error = BusinessError;
fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "PUSH_PROVIDER_UNAVAILABLE",
        "Push delivery is unavailable.",
    )
}
fn invalid() -> Error {
    BusinessError::invalid(
        "INVALID_PUSH_SUBSCRIPTION",
        "This browser's push service is not supported.",
    )
}
fn decode(value: &str, max: usize) -> Result<Vec<u8>, Error> {
    if value.len() > max {
        return Err(invalid());
    }
    B64.decode(value).map_err(|_| invalid())
}
fn agree(key: agreement::EphemeralPrivateKey, peer: &[u8]) -> Result<Vec<u8>, Error> {
    agreement::agree_ephemeral(
        key,
        &agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, peer),
        |shared| shared.to_vec(),
    )
    .map_err(|_| invalid())
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PushSubscriptionKeys {
    pub p256dh: String,
    pub auth: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PushSubscription {
    pub endpoint: String,
    pub keys: PushSubscriptionKeys,
}
/// Registration follows the legacy Zod/WHATWG URL contract. It deliberately
/// does not apply the provider's stronger curve/fragment checks: the saved
/// subscription is revalidated when a delivery is prepared. Validation is
/// the shared domain rule over raw units; this wrapper keeps the scalar
/// `serde_json` entry point for existing callers.
pub fn parse_push_registration(raw: &serde_json::Value) -> Result<PushSubscription, Error> {
    let raw = RawJson::from_value(raw);
    let input = validate_push_subscription(&raw)?;
    Ok(PushSubscription {
        endpoint: input.endpoint.lossy(),
        keys: PushSubscriptionKeys {
            p256dh: input.p256dh,
            auth: input.auth,
        },
    })
}

/// Codec form: validate a raw-unit registration payload, endpoint intact.
pub fn parse_push_registration_js(
    raw: &RawJson,
) -> Result<crate::domain::push_session::PushSubscriptionInput, Error> {
    validate_push_subscription(raw)
}
impl PushSubscription {
    pub fn validate(&self) -> Result<url::Url, Error> {
        let u = url::Url::parse(&self.endpoint).map_err(|_| invalid())?;
        let host = u.host_str().ok_or_else(invalid)?;
        let known = matches!(
            host,
            "fcm.googleapis.com" | "updates.push.services.mozilla.com" | "web.push.apple.com"
        ) || host.ends_with(".notify.windows.com");
        let authority = self.endpoint.split('/').nth(2).unwrap_or("");
        if self.endpoint.encode_utf16().count() > 2048
            || u.scheme() != "https"
            || !known
            || !u.username().is_empty()
            || u.password().is_some()
            || u.port().is_some()
            || authority.contains(':')
            || u.fragment().is_some()
            || decode(&self.keys.auth, 80)?.len() != 16
        {
            return Err(invalid());
        }
        let receiver = decode(&self.keys.p256dh, 160)?;
        if receiver.len() != 65 || receiver[0] != 4 {
            return Err(invalid());
        }
        // Ring validates the complete P-256 point during agreement, including the
        // point-at-infinity and off-curve cases, before accepting stored metadata.
        agree(
            agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &SystemRandom::new())
                .map_err(|_| unavailable())?,
            &receiver,
        )?;
        Ok(u)
    }
}
/// Decode the configured 32-byte subscription data key (base64url).
pub fn push_data_key(value: &str) -> Result<[u8; 32], Error> {
    decode(value, 80)?.try_into().map_err(|_| unavailable())
}

/// `JSON.stringify` plaintext of a subscription in Zod output key order
/// (`endpoint`, then `keys.p256dh`, `keys.auth`), lone units escaped.
fn subscription_plaintext(endpoint: &JsString, p256dh: &str, auth: &str) -> String {
    let p256dh = JsString::from_text(p256dh);
    let auth = JsString::from_text(auth);
    format!(
        "{{\"endpoint\":{},\"keys\":{{\"p256dh\":{},\"auth\":{}}}}}",
        stringify_js_string(endpoint.units()),
        stringify_js_string(p256dh.units()),
        stringify_js_string(auth.units())
    )
}

fn seal_plaintext(data_key: &[u8; 32], clear: &[u8]) -> Result<String, Error> {
    let key = aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_256_GCM, data_key).map_err(|_| unavailable())?,
    );
    let mut iv = [0u8; 12];
    SystemRandom::new()
        .fill(&mut iv)
        .map_err(|_| unavailable())?;
    let mut body = clear.to_vec();
    key.seal_in_place_append_tag(
        aead::Nonce::assume_unique_for_key(iv),
        aead::Aad::empty(),
        &mut body,
    )
    .map_err(|_| unavailable())?;
    let mut sealed = iv.to_vec();
    // seal_in_place_append_tag appends the tag; split it back before the cipher
    // so the layout is iv || tag || ciphertext, matching the TS envelope.
    let split = body.len() - 16;
    sealed.extend_from_slice(&body[split..]);
    sealed.extend_from_slice(&body[..split]);
    Ok(B64.encode(sealed))
}

/// Seal a validated subscription exactly as the retired TS `seal`: random
/// 12-byte IV, AES-256-GCM, `iv || tag || ciphertext` as unpadded base64url.
/// `prepare` opens this envelope; a fresh IV is generated per registration.
pub fn seal_subscription(
    data_key: &[u8; 32],
    subscription: &PushSubscription,
) -> Result<String, Error> {
    let endpoint = JsString::from_text(&subscription.endpoint);
    let clear = subscription_plaintext(
        &endpoint,
        &subscription.keys.p256dh,
        &subscription.keys.auth,
    );
    seal_plaintext(data_key, clear.as_bytes())
}

/// Codec form: seal a validated registration whose endpoint may carry lone
/// UTF-16 units. The plaintext is the exact Node `JSON.stringify` bytes, so
/// distinct lone units seal distinctly (their hashes still collide).
pub fn seal_subscription_js(
    data_key: &[u8; 32],
    subscription: &PushSubscriptionInput,
) -> Result<String, Error> {
    let clear = subscription_plaintext(
        &subscription.endpoint,
        &subscription.p256dh,
        &subscription.auth,
    );
    seal_plaintext(data_key, clear.as_bytes())
}

/// Open a sealed subscription plaintext with the raw codec. Unknown or
/// duplicate fields are rejected, preserving the retired deny-unknown
/// contract; the endpoint returns in its Node lossy view for URL delivery.
fn open_subscription(clear: &[u8]) -> Option<PushSubscription> {
    fn unique(pairs: &[(JsString, RawJson)], allowed: &[&str]) -> bool {
        pairs.iter().enumerate().all(|(index, (key, _))| {
            allowed.iter().any(|name| key.eq_str(name))
                && !pairs[..index].iter().any(|(seen, _)| seen == key)
        })
    }
    let raw = RawJson::parse(clear).ok()?;
    let pairs = raw.as_obj()?;
    if !unique(pairs, &["endpoint", "keys"]) {
        return None;
    }
    let endpoint = raw.get("endpoint")?.as_js_str()?.lossy();
    let keys = raw.get("keys")?;
    if !unique(keys.as_obj()?, &["p256dh", "auth"]) {
        return None;
    }
    let field = |name: &str| keys.get(name)?.as_js_str()?.ascii();
    Some(PushSubscription {
        endpoint,
        keys: PushSubscriptionKeys {
            p256dh: field("p256dh")?,
            auth: field("auth")?,
        },
    })
}

fn hmac(key: &[u8], value: &[u8]) -> Vec<u8> {
    hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), value)
        .as_ref()
        .to_vec()
}
fn expand(prk: &[u8], info: &[u8], len: usize) -> Vec<u8> {
    let mut value = info.to_vec();
    value.push(1);
    let mut out = hmac(prk, &value);
    out.truncate(len);
    out
}
/// Content-encryption boundary after validated P-256 agreement. Explicit inputs
/// support RFC vectors; normal preparation always generates fresh key and salt.
pub fn encrypt_message(
    payload: &[u8],
    receiver: &[u8],
    auth: &[u8],
    sender_public: &[u8],
    shared: &[u8],
    salt: &[u8],
) -> Result<Vec<u8>, Error> {
    if payload.len() > 3993
        || receiver.len() != 65
        || receiver[0] != 4
        || sender_public.len() != 65
        || sender_public[0] != 4
        || shared.len() != 32
        || auth.len() != 16
        || salt.len() != 16
    {
        return Err(invalid());
    }
    let mut info = b"WebPush: info\0".to_vec();
    info.extend_from_slice(receiver);
    info.extend_from_slice(sender_public);
    let ikm = expand(&hmac(auth, shared), &info, 32);
    let prk = hmac(salt, &ikm);
    let cek = expand(&prk, b"Content-Encoding: aes128gcm\0", 16);
    let nonce: [u8; 12] = expand(&prk, b"Content-Encoding: nonce\0", 12)
        .try_into()
        .map_err(|_| unavailable())?;
    let key = aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_128_GCM, &cek).map_err(|_| unavailable())?,
    );
    let mut encrypted = payload.to_vec();
    encrypted.push(2);
    key.seal_in_place_append_tag(
        aead::Nonce::assume_unique_for_key(nonce),
        aead::Aad::empty(),
        &mut encrypted,
    )
    .map_err(|_| unavailable())?;
    let mut body = salt.to_vec();
    body.extend_from_slice(&4096u32.to_be_bytes());
    body.push(65);
    body.extend_from_slice(sender_public);
    body.extend(encrypted);
    Ok(body)
}
pub struct PreparedPush {
    endpoint: url::Url,
    authorization: String,
    body: Vec<u8>,
}
impl PreparedPush {
    /// Trusted boundary; never log endpoint or authorization.
    pub fn parts(&self) -> (&url::Url, &str, &[u8]) {
        (&self.endpoint, &self.authorization, &self.body)
    }
}
pub struct NativePushProvider {
    public: String,
    key: signature::EcdsaKeyPair,
    subject: String,
    data_key: [u8; 32],
    client: reqwest::Client,
}
impl NativePushProvider {
    pub fn new(public: &str, private: &str, subject: &str, data_key: &str) -> Result<Self, Error> {
        if subject.len() > 2048
            || subject.chars().any(char::is_control)
            || !(subject.starts_with("mailto:") || subject.starts_with("https://"))
        {
            return Err(unavailable());
        }
        let key = signature::EcdsaKeyPair::from_private_key_and_public_key(
            &signature::ECDSA_P256_SHA256_FIXED_SIGNING,
            &decode(private, 80)?,
            &decode(public, 160)?,
            &SystemRandom::new(),
        )
        .map_err(|_| unavailable())?;
        let data_key: [u8; 32] = decode(data_key, 80)?
            .try_into()
            .map_err(|_| unavailable())?;
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|_| unavailable())?
        .with_root_certificates(rustls::RootCertStore::from_iter(
            webpki_roots::TLS_SERVER_ROOTS.iter().cloned(),
        ))
        .with_no_client_auth();
        let client = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .referer(false)
            .https_only(true)
            .timeout(Duration::from_secs(8))
            .connect_timeout(Duration::from_secs(3))
            .pool_max_idle_per_host(1)
            .build()
            .map_err(|_| unavailable())?;
        Ok(Self {
            public: public.into(),
            key,
            subject: subject.into(),
            data_key,
            client,
        })
    }
    pub fn prepare(
        &self,
        sealed: &str,
        payload: &[u8],
        now_ms: i64,
    ) -> Result<PreparedPush, Error> {
        if !(0..=9_007_199_254_740_991).contains(&now_ms) {
            return Err(unavailable());
        }
        let bytes = decode(sealed, 16384)?;
        if bytes.len() < 28 {
            return Err(invalid());
        }
        let key = aead::LessSafeKey::new(
            aead::UnboundKey::new(&aead::AES_256_GCM, &self.data_key).map_err(|_| unavailable())?,
        );
        let mut cipher = bytes[28..].to_vec();
        cipher.extend_from_slice(&bytes[12..28]);
        let nonce: [u8; 12] = bytes[..12].try_into().map_err(|_| invalid())?;
        let clear = key
            .open_in_place(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::empty(),
                &mut cipher,
            )
            .map_err(|_| invalid())?;
        let subscription = open_subscription(clear).ok_or_else(invalid)?;
        let endpoint = subscription.validate()?;
        let ephemeral =
            agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &SystemRandom::new())
                .map_err(|_| unavailable())?;
        let public = ephemeral.compute_public_key().map_err(|_| unavailable())?;
        let shared = agree(ephemeral, &decode(&subscription.keys.p256dh, 160)?)?;
        let mut salt = [0u8; 16];
        SystemRandom::new()
            .fill(&mut salt)
            .map_err(|_| unavailable())?;
        let body = encrypt_message(
            payload,
            &decode(&subscription.keys.p256dh, 160)?,
            &decode(&subscription.keys.auth, 80)?,
            public.as_ref(),
            &shared,
            &salt,
        )?;
        let header = B64.encode(br#"{"typ":"JWT","alg":"ES256"}"#);
        let claims=B64.encode(serde_json::to_vec(&serde_json::json!({"aud":endpoint.origin().ascii_serialization(),"exp":now_ms/1000+12*60*60,"sub":self.subject})).map_err(|_|unavailable())?);
        let token = format!("{header}.{claims}");
        let signature = self
            .key
            .sign(&SystemRandom::new(), token.as_bytes())
            .map_err(|_| unavailable())?;
        debug_assert_eq!(self.key.public_key().as_ref().len(), 65);
        Ok(PreparedPush {
            endpoint,
            authorization: format!(
                "vapid t={token}.{}, k={}",
                B64.encode(signature.as_ref()),
                self.public
            ),
            body,
        })
    }
    pub async fn send(&self, request: PreparedPush) -> Result<u16, Error> {
        let mut authorization = reqwest::header::HeaderValue::from_str(&request.authorization)
            .map_err(|_| unavailable())?;
        authorization.set_sensitive(true);
        let response = self
            .client
            .post(request.endpoint)
            .header("Authorization", authorization)
            .header("TTL", "300")
            .header("Urgency", "normal")
            .header("Content-Encoding", "aes128gcm")
            .header("Content-Type", "application/octet-stream")
            .body(request.body)
            .send()
            .await
            .map_err(|_| unavailable())?;
        Ok(response.status().as_u16())
    }
}

#[cfg(test)]
mod seal_tests {
    use super::*;

    #[test]
    fn sealed_envelope_round_trips_through_the_prepare_open_layout() {
        let data_key = push_data_key(&B64.encode([9u8; 32])).unwrap();
        let subscription = PushSubscription {
            endpoint: "https://fcm.googleapis.com/fcm/send/test-token".into(),
            keys: PushSubscriptionKeys {
                p256dh: B64.encode([1u8; 65]),
                auth: B64.encode([2u8; 16]),
            },
        };
        let sealed = seal_subscription(&data_key, &subscription).unwrap();
        assert!(!sealed.contains(subscription.endpoint.as_str()));
        // Mirror prepare(): iv || tag || ciphertext, AES-256-GCM open.
        let bytes = B64.decode(&sealed).unwrap();
        assert_eq!(
            bytes.len(),
            12 + 16 + serde_json::to_vec(&subscription).unwrap().len()
        );
        let key =
            aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, &data_key).unwrap());
        let mut cipher = bytes[28..].to_vec();
        cipher.extend_from_slice(&bytes[12..28]);
        let clear = key
            .open_in_place(
                aead::Nonce::assume_unique_for_key(bytes[..12].try_into().unwrap()),
                aead::Aad::empty(),
                &mut cipher,
            )
            .unwrap();
        let opened: PushSubscription = serde_json::from_slice(clear).unwrap();
        assert_eq!(opened.endpoint, subscription.endpoint);
        assert_eq!(opened.keys.p256dh, subscription.keys.p256dh);
        // Fresh IV per seal.
        assert_ne!(seal_subscription(&data_key, &subscription).unwrap(), sealed);
    }

    #[test]
    fn data_key_rejects_wrong_lengths() {
        assert!(push_data_key(&B64.encode([9u8; 31])).is_err());
        assert!(push_data_key("not!!b64").is_err());
    }

    const PUBLIC: &str =
        "BP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A8";
    const PRIVATE: &str = "yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw";
    const RECEIVER: &str =
        "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";

    fn open_plain(sealed: &str, data_key: &[u8; 32]) -> Vec<u8> {
        let bytes = B64.decode(sealed).unwrap();
        let key =
            aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, data_key).unwrap());
        let mut cipher = bytes[28..].to_vec();
        cipher.extend_from_slice(&bytes[12..28]);
        key.open_in_place(
            aead::Nonce::assume_unique_for_key(bytes[..12].try_into().unwrap()),
            aead::Aad::empty(),
            &mut cipher,
        )
        .unwrap()
        .to_vec()
    }

    fn js_input(endpoint: JsString, p256dh: String) -> PushSubscriptionInput {
        PushSubscriptionInput {
            endpoint,
            p256dh,
            auth: B64.encode([2u8; 16]),
        }
    }

    fn endpoint_with(units: Vec<u16>) -> JsString {
        let mut all: Vec<u16> = "https://fcm.googleapis.com/fcm/send/"
            .encode_utf16()
            .collect();
        all.extend(units);
        JsString::from_units(all)
    }

    #[test]
    fn seal_js_plaintext_escapes_lone_surrogates_like_node() {
        let data_key = push_data_key(&B64.encode([9u8; 32])).unwrap();
        let p256dh = B64.encode([1u8; 65]);
        let auth = B64.encode([2u8; 16]);
        let input = js_input(endpoint_with(vec![0xD800]), p256dh.clone());
        let sealed = seal_subscription_js(&data_key, &input).unwrap();
        let clear = open_plain(&sealed, &data_key);
        let expected = format!(
            r#"{{"endpoint":"https://fcm.googleapis.com/fcm/send/\ud800","keys":{{"p256dh":"{p256dh}","auth":"{auth}"}}}}"#
        );
        assert_eq!(clear, expected.as_bytes());
        // Distinct lone units and literal U+FFFD seal distinctly...
        let other = js_input(endpoint_with(vec![0xD801]), p256dh.clone());
        let other_clear = open_plain(&seal_subscription_js(&data_key, &other).unwrap(), &data_key);
        assert_ne!(clear, other_clear);
        let literal = js_input(endpoint_with(vec![0xFFFD]), p256dh.clone());
        let literal_clear = open_plain(
            &seal_subscription_js(&data_key, &literal).unwrap(),
            &data_key,
        );
        assert_ne!(clear, literal_clear);
        assert!(String::from_utf8_lossy(&literal_clear).contains('\u{FFFD}'));
        // ...while their Node hashes collide.
        let hash = |value: &JsString| crate::domain::push_session::endpoint_hash_js(value);
        assert_eq!(hash(&input.endpoint), hash(&other.endpoint));
        assert_eq!(hash(&input.endpoint), hash(&literal.endpoint));
        // A valid pair seals as the raw astral scalar, not escapes.
        let pair = js_input(endpoint_with(vec![0xD83D, 0xDE00]), p256dh);
        let pair_clear = open_plain(&seal_subscription_js(&data_key, &pair).unwrap(), &data_key);
        assert!(String::from_utf8_lossy(&pair_clear).contains("\u{1F600}"));
    }

    #[test]
    fn scalar_seal_keeps_the_serde_plaintext_bytes() {
        // The pre-codec envelope plaintext must stay byte-identical so rows
        // sealed by either path open interchangeably.
        let data_key = push_data_key(&B64.encode([9u8; 32])).unwrap();
        let subscription = PushSubscription {
            endpoint: "https://fcm.googleapis.com/fcm/send/caf\u{e9}".into(),
            keys: PushSubscriptionKeys {
                p256dh: B64.encode([1u8; 65]),
                auth: B64.encode([2u8; 16]),
            },
        };
        let sealed = seal_subscription(&data_key, &subscription).unwrap();
        assert_eq!(
            open_plain(&sealed, &data_key),
            serde_json::to_vec(&subscription).unwrap()
        );
    }

    #[test]
    fn prepare_opens_lone_surrogate_sealed_endpoint() {
        let data_key_b64 = B64.encode([9u8; 32]);
        let data_key = push_data_key(&data_key_b64).unwrap();
        let provider = NativePushProvider::new(
            PUBLIC,
            PRIVATE,
            "mailto:synthetic@example.test",
            &data_key_b64,
        )
        .unwrap();
        let input = js_input(endpoint_with(vec![0xD800]), RECEIVER.into());
        let sealed = seal_subscription_js(&data_key, &input).unwrap();
        let request = provider
            .prepare(&sealed, b"payload", 1_700_000_000_000)
            .unwrap();
        let (url, _, _) = request.parts();
        assert_eq!(url.host_str(), Some("fcm.googleapis.com"));
        // Node `new URL` serializes the replacement bytes percent-encoded.
        assert!(
            url.path().to_uppercase().ends_with("%EF%BF%BD"),
            "{}",
            url.path()
        );
    }

    #[test]
    fn registration_accepts_empty_userinfo_but_delivery_rejects_it() {
        // TS truthiness accepts `https://@host/...` at registration; the
        // provider delivery check keeps rejecting any password presence.
        let raw = serde_json::json!({
            "endpoint": "https://:@fcm.googleapis.com/send",
            "keys": {
                "p256dh": format!("{}B", "A".repeat(86)),
                "auth": format!("{}B", "A".repeat(21))
            }
        });
        let saved = parse_push_registration(&raw).unwrap();
        assert!(saved.validate().is_err());
    }
}
