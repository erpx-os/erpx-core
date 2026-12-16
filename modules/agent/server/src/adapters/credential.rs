//! AES-GCM credential sealing/opening for BYOK provider keys, ported from
//! retained `adapters/ai-transport.ts:53-105` (`sealAiKey`/`openAiKey`).
//!
//! Sealed form is JSON `{keyId, nonce, ciphertext}` with standard base64
//! fields; the key ring is the `AI_CREDENTIAL_KEYS` JSON map
//! `keyId -> base64(32-byte key)`, and the sealing key id defaults to
//! `v1` (retained env `AI_CREDENTIAL_KEY_ID`). AAD is
//! `{companyId}:{providerId}`. `ring` appends the 16-byte GCM tag to the
//! ciphertext exactly as WebCrypto does, so values sealed by either
//! runtime open in the other. Every failure collapses to the retained
//! `503 AI_KEY_STORAGE_UNAVAILABLE` — no detail about the ring, the
//! ciphertext or the plaintext ever escapes.
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::Value;

/// Deployment credential-ring configuration. `ring_json` is the raw
/// `AI_CREDENTIAL_KEYS` value; `key_id` is the id used when sealing new
/// values (retained default `v1`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CredentialKeys {
    ring_json: String,
    key_id: String,
}

impl CredentialKeys {
    pub fn new(ring_json: impl Into<String>, key_id: Option<&str>) -> Self {
        Self {
            ring_json: ring_json.into(),
            key_id: key_id.filter(|value| !value.is_empty()).unwrap_or("v1").to_owned(),
        }
    }

    /// No ring configured: every seal/open fails closed with the retained
    /// storage-unavailable error, as before this port landed.
    pub fn unconfigured() -> Self {
        Self { ring_json: String::new(), key_id: "v1".to_owned() }
    }

    pub fn key_id(&self) -> &str {
        &self.key_id
    }
}

fn storage_unavailable(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, "AI_KEY_STORAGE_UNAVAILABLE", message)
}

fn lookup_key(ring_json: &str, key_id: &str) -> Result<Vec<u8>, BusinessError> {
    let err = || {
        storage_unavailable("Encrypted credential storage needs deployment configuration.")
    };
    let ring: Value = serde_json::from_str(ring_json).map_err(|_| err())?;
    let encoded = ring.get(key_id).and_then(Value::as_str).ok_or_else(err)?;
    let raw = STANDARD.decode(encoded).map_err(|_| err())?;
    if raw.len() != 32 {
        return Err(err());
    }
    Ok(raw)
}

fn less_safe(raw: &[u8]) -> Result<LessSafeKey, ring::error::Unspecified> {
    Ok(LessSafeKey::new(UnboundKey::new(&AES_256_GCM, raw)?))
}

fn nonce(bytes: &[u8]) -> Result<Nonce, ring::error::Unspecified> {
    Nonce::try_assume_unique_for_key(bytes)
}

fn sealed_json(key_id: &str, nonce: &[u8; 12], ciphertext: &[u8]) -> String {
    let quoted = |value: &str| serde_json::to_string(value).unwrap_or_default();
    format!(
        "{{\"keyId\":{},\"nonce\":{},\"ciphertext\":{}}}",
        quoted(key_id),
        quoted(&STANDARD.encode(nonce)),
        quoted(&STANDARD.encode(ciphertext))
    )
}

/// Seal with a caller-supplied 12-byte nonce (retained WebCrypto seals
/// always used 12 random bytes). Prefer [`seal_ai_key_random`] in
/// production; this form exists for deterministic tests.
pub fn seal_ai_key(
    keys: &CredentialKeys,
    company_id: &str,
    provider_id: &str,
    key: &str,
    nonce_bytes: [u8; 12],
) -> Result<String, BusinessError> {
    let seal = |keys: &CredentialKeys| -> Result<String, ring::error::Unspecified> {
        let raw = lookup_key(&keys.ring_json, &keys.key_id).map_err(|_| ring::error::Unspecified)?;
        let sealed_key = less_safe(&raw)?;
        let aad = format!("{company_id}:{provider_id}");
        let mut ciphertext = key.as_bytes().to_vec();
        sealed_key.seal_in_place_append_tag(
            nonce(&nonce_bytes)?,
            Aad::from(aad.as_bytes()),
            &mut ciphertext,
        )?;
        Ok(sealed_json(&keys.key_id, &nonce_bytes, &ciphertext))
    };
    seal(keys).map_err(|_| {
        storage_unavailable("Encrypted credential storage needs deployment configuration.")
    })
}

/// Seal with a fresh OS-random nonce.
pub fn seal_ai_key_random(
    keys: &CredentialKeys,
    company_id: &str,
    provider_id: &str,
    key: &str,
) -> Result<String, BusinessError> {
    let mut nonce_bytes = [0_u8; 12];
    SystemRandom::new()
        .fill(&mut nonce_bytes)
        .map_err(|_| {
            storage_unavailable("Encrypted credential storage needs deployment configuration.")
        })?;
    seal_ai_key(keys, company_id, provider_id, key, nonce_bytes)
}

/// Open a sealed credential. Any failure — malformed JSON, unknown key
/// id, wrong key length, non-12-byte nonce, tag/AAD mismatch, non-UTF8
/// plaintext — is the retained `AI_KEY_STORAGE_UNAVAILABLE` with the
/// open-side message.
pub fn open_ai_key(
    keys: &CredentialKeys,
    company_id: &str,
    provider_id: &str,
    sealed: &str,
) -> Result<String, BusinessError> {
    let open = |keys: &CredentialKeys| -> Result<String, ()> {
        let value: Value = serde_json::from_str(sealed).map_err(|_| ())?;
        let key_id = value.get("keyId").and_then(Value::as_str).ok_or(())?;
        let nonce_raw =
            STANDARD.decode(value.get("nonce").and_then(Value::as_str).ok_or(())?).map_err(|_| ())?;
        let mut ciphertext = STANDARD
            .decode(value.get("ciphertext").and_then(Value::as_str).ok_or(())?)
            .map_err(|_| ())?;
        let raw = lookup_key(&keys.ring_json, key_id).map_err(|_| ())?;
        let opened_key = less_safe(&raw).map_err(|_| ())?;
        let aad = format!("{company_id}:{provider_id}");
        let plaintext = opened_key
            .open_in_place(nonce(&nonce_raw).map_err(|_| ())?, Aad::from(aad.as_bytes()), &mut ciphertext)
            .map_err(|_| ())?;
        String::from_utf8(plaintext.to_vec()).map_err(|_| ())
    };
    open(keys).map_err(|_| {
        storage_unavailable(
            "This connection's encrypted credential cannot be opened. Check deployment key configuration.",
        )
    })
}
