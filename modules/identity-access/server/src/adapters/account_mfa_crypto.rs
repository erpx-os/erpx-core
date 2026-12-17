use crate::domain::account_mfa::base32;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    hmac,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub(crate) fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ACCOUNT_MFA_KEY_UNAVAILABLE",
        "Authenticator keys are temporarily unavailable.",
    )
}
/// Secret bytes and injected keys never implement Debug or Serialize.
pub struct MfaSecret([u8; 20]);
impl MfaSecret {
    pub fn from_bytes(bytes: [u8; 20]) -> Self {
        Self(bytes)
    }
    pub fn base32(&self) -> String {
        base32(&self.0)
    }
    pub fn code(&self, counter: i64) -> Result<String, BusinessError> {
        let counter = u64::try_from(counter).map_err(|_| unavailable())?;
        // Existing RFC4226/6238 SHA1 TOTP only; not a signature algorithm choice.
        let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, &self.0);
        let tag = hmac::sign(&key, &counter.to_be_bytes());
        let bytes = tag.as_ref();
        let offset = usize::from(bytes[19] & 15);
        let value = u32::from_be_bytes(
            bytes[offset..offset + 4]
                .try_into()
                .map_err(|_| unavailable())?,
        ) & 0x7fff_ffff;
        Ok(format!("{:06}", value % 1_000_000))
    }
}
impl Drop for MfaSecret {
    fn drop(&mut self) {
        self.0.fill(0);
    }
}
pub struct AccountMfaKeyring {
    active: String,
    keys: BTreeMap<String, LessSafeKey>,
}
impl AccountMfaKeyring {
    pub fn new(active: String, keys: Vec<(String, [u8; 32])>) -> Result<Self, BusinessError> {
        if keys.is_empty() || keys.len() > 4 {
            return Err(unavailable());
        }
        let mut configured = BTreeMap::new();
        for (id, bytes) in keys {
            if id.is_empty()
                || id.chars().count() > 32
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                || bytes == [0; 32]
                || configured.contains_key(&id)
            {
                return Err(unavailable());
            }
            configured.insert(
                id,
                LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &bytes).map_err(|_| unavailable())?),
            );
        }
        if !configured.contains_key(&active) {
            return Err(unavailable());
        }
        Ok(Self {
            active,
            keys: configured,
        })
    }
    pub fn generate(&self) -> Result<MfaSecret, BusinessError> {
        let mut bytes = [0; 20];
        getrandom::fill(&mut bytes).map_err(|_| unavailable())?;
        Ok(MfaSecret(bytes))
    }
    pub fn seal(&self, user: &str, secret: &MfaSecret) -> Result<String, BusinessError> {
        let aad = self.aad(&self.active, user)?;
        let mut nonce = [0; 12];
        getrandom::fill(&mut nonce).map_err(|_| unavailable())?;
        let mut data = secret.0.to_vec();
        self.keys
            .get(&self.active)
            .ok_or_else(unavailable)?
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(aad.as_bytes()),
                &mut data,
            )
            .map_err(|_| unavailable())?;
        Ok(format!(
            "mfa1.{}.{}.{}",
            self.active,
            hex::encode(nonce),
            hex::encode(data)
        ))
    }
    pub fn open(&self, user: &str, envelope: &str) -> Result<MfaSecret, BusinessError> {
        if envelope.chars().count() > 256 {
            return Err(unavailable());
        }
        let pieces = envelope.split('.').collect::<Vec<_>>();
        if pieces.len() == 3 {
            return Self::open_legacy(envelope);
        }
        if pieces.len() != 4 || pieces[0] != "mfa1" {
            return Err(unavailable());
        }
        let aad = self.aad(pieces[1], user)?;
        let nonce = hex::decode(pieces[2]).map_err(|_| unavailable())?;
        let nonce = Nonce::try_assume_unique_for_key(&nonce).map_err(|_| unavailable())?;
        let mut data = hex::decode(pieces[3]).map_err(|_| unavailable())?;
        let plain = self
            .keys
            .get(pieces[1])
            .ok_or_else(unavailable)?
            .open_in_place(nonce, Aad::from(aad.as_bytes()), &mut data)
            .map_err(|_| unavailable())?;
        let bytes = plain.try_into().map_err(|_| unavailable())?;
        Ok(MfaSecret(bytes))
    }
    /// Installed TypeScript MFA enrolments use AES-256-GCM with a key derived
    /// from BETTER_AUTH_SECRET. Opening one keeps the original secret and the
    /// native verify path immediately re-seals it under the current key.
    fn open_legacy(envelope: &str) -> Result<MfaSecret, BusinessError> {
        let secret = std::env::var("BETTER_AUTH_SECRET").map_err(|_| unavailable())?;
        Self::open_legacy_with_secret(&secret, envelope)
    }
    fn open_legacy_with_secret(secret: &str, envelope: &str) -> Result<MfaSecret, BusinessError> {
        if secret.is_empty() || secret.chars().count() > 4096 {
            return Err(unavailable());
        }
        let mut digest = Sha256::new();
        digest.update(secret.as_bytes());
        digest.update(b"erpx-iam-mfa-v1");
        let key = LessSafeKey::new(
            UnboundKey::new(&AES_256_GCM, &digest.finalize()).map_err(|_| unavailable())?,
        );
        let pieces = envelope.split('.').collect::<Vec<_>>();
        let nonce = URL_SAFE_NO_PAD
            .decode(pieces.first().copied().unwrap_or_default())
            .map_err(|_| unavailable())?;
        let tag = URL_SAFE_NO_PAD
            .decode(pieces.get(1).copied().unwrap_or_default())
            .map_err(|_| unavailable())?;
        let mut data = URL_SAFE_NO_PAD
            .decode(pieces.get(2).copied().unwrap_or_default())
            .map_err(|_| unavailable())?;
        data.extend_from_slice(&tag);
        let plain = key
            .open_in_place(
                Nonce::try_assume_unique_for_key(&nonce).map_err(|_| unavailable())?,
                Aad::from(&[]),
                &mut data,
            )
            .map_err(|_| unavailable())?;
        Ok(MfaSecret(
            legacy_secret_bytes(plain).ok_or_else(unavailable)?,
        ))
    }
    fn aad(&self, key: &str, user: &str) -> Result<String, BusinessError> {
        if user.is_empty() || user.chars().count() > 128 || user.chars().any(char::is_control) {
            return Err(unavailable());
        }
        Ok(format!(
            "erpx-native-account-mfa:v1:{}:{key}:{user}",
            user.len()
        ))
    }
}

fn decode_legacy_base32(value: &str) -> Option<Vec<u8>> {
    let mut bits = 0u32;
    let mut accumulator = 0u32;
    let mut output = Vec::with_capacity(20);
    for byte in value.bytes() {
        let index = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'2'..=b'7' => byte - b'2' + 26,
            _ => return None,
        };
        accumulator = (accumulator << 5) | u32::from(index);
        bits += 5;
        if bits >= 8 {
            output.push((accumulator >> (bits - 8)) as u8);
            bits -= 8;
        }
    }
    Some(output)
}

/// TS `sealSecret` seals only the base32 enrollment string, and TS `totp`
/// decodes that string on every use, so valid base32 text of any length that
/// fits the 20-byte native secret is decoded back to the raw key bytes.
/// Shorter keys are zero-padded: HMAC zero-pads short keys to the block size,
/// so generated codes are unchanged. Decoded keys over 20 bytes and all
/// other plaintexts keep the previous fail-closed or raw 20-byte handling.
fn legacy_secret_bytes(plain: &[u8]) -> Option<[u8; 20]> {
    if let Ok(text) = std::str::from_utf8(plain)
        && !text.is_empty()
        && text.bytes().all(|b| matches!(b, b'A'..=b'Z' | b'2'..=b'7'))
    {
        let decoded = decode_legacy_base32(text)?;
        if decoded.is_empty() || decoded.len() > 20 {
            return None;
        }
        let mut bytes = [0; 20];
        bytes[..decoded.len()].copy_from_slice(&decoded);
        return Some(bytes);
    }
    plain.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Envelopes are Node-generated with the retained TS `sealSecret`
    // (sha256(BETTER_AUTH_SECRET + "erpx-iam-mfa-v1"), AES-256-GCM,
    // base64url iv.tag.data) at IV 000102030405060708090a0b.
    const LEGACY_SECRET: &str = "legacy-mfa-test-better-auth-secret-0123456789";
    const LEGACY_32: &str =
        "AAECAwQFBgcICQoL.uUdbHvL-JsRl6jbEoAYD3Q.oYCv4bH0G58nxx7cWdRbVe0X65sFqgK0jQKc7-6Kq04";
    const LEGACY_16: &str = "AAECAwQFBgcICQoL.WfYcj_1zasKyMjIziUK8_A.rIem8q-JHZkl1n3DO8tJVA";
    const LEGACY_20: &str = "AAECAwQFBgcICQoL.dmvhk-tpANASq38KbOrbEQ.rIem8q-JHZkl1n3DO8tJVOAQ4og";
    const LEGACY_BAD_CHAR: &str = "AAECAwQFBgcICQoL.Inmz27M526s3z3p6dQe3QA.rIem8q-JHZkl1n3DO8tJNQ";
    const LEGACY_LOWER: &str = "AAECAwQFBgcICQoL.XTl_llXBdyWb7fjZB2FnIg.jKeG0o-JPbkF9l3jO-tpdA";
    const LEGACY_52: &str = "AAECAwQFBgcICQoL.fD93uLYJNdT5Wny474k5CQ.\
        p4S09LP7AIwhy2nJR9hQTugb944boAmtiG_m-fyAsEtvNdL28D73yCNAeuJd9UIJ9VDZxA";
    const LEGACY_RAW20: &str =
        "AAECAwQFBgcICQoL.i7BYnl1Q8TGUKWTAQxPP5g.GToKWglFpjafYdJ392Tu-1WtTiA";

    fn keyring() -> AccountMfaKeyring {
        AccountMfaKeyring::new("k1".into(), vec![("k1".into(), [3; 32])]).unwrap()
    }

    #[test]
    fn legacy_32_char_envelope_opens_to_the_rfc_secret() {
        let secret = AccountMfaKeyring::open_legacy_with_secret(LEGACY_SECRET, LEGACY_32).unwrap();
        assert_eq!(secret.base32(), "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        assert_eq!(secret.code(0).unwrap(), "755224");
        assert_eq!(secret.code(1).unwrap(), "287082");
        assert_eq!(secret.code(42).unwrap(), "435478");
    }

    #[test]
    fn legacy_16_char_envelope_matches_ts_totp_and_reseals() {
        // TS `totp("JBSWY3DPEHPK3PXP", counter)` oracle values (Node).
        let secret = AccountMfaKeyring::open_legacy_with_secret(LEGACY_SECRET, LEGACY_16).unwrap();
        for (counter, expected) in [
            (0, "282760"),
            (1, "996554"),
            (42, "090604"),
            (37037036, "071271"),
        ] {
            assert_eq!(secret.code(counter).unwrap(), expected, "counter {counter}");
        }
        let sealed = keyring().seal("synthetic-user", &secret).unwrap();
        assert!(sealed.starts_with("mfa1.k1."));
        let reopened = keyring().open("synthetic-user", &sealed).unwrap();
        assert_eq!(reopened.code(42).unwrap(), "090604");
    }

    #[test]
    fn legacy_20_char_base32_envelope_decodes_as_base32_not_raw_bytes() {
        let secret = AccountMfaKeyring::open_legacy_with_secret(LEGACY_SECRET, LEGACY_20).unwrap();
        // TS totp value; decoding the text, not the raw ASCII bytes, gives it.
        assert_eq!(secret.code(42).unwrap(), "461014");
    }

    #[test]
    fn legacy_invalid_base32_or_overlong_text_fails_closed() {
        for envelope in [LEGACY_BAD_CHAR, LEGACY_LOWER, LEGACY_52] {
            assert_eq!(
                AccountMfaKeyring::open_legacy_with_secret(LEGACY_SECRET, envelope).err(),
                Some(unavailable()),
                "{envelope}"
            );
        }
    }

    #[test]
    fn legacy_raw_20_byte_plaintext_keeps_raw_interpretation() {
        let secret =
            AccountMfaKeyring::open_legacy_with_secret(LEGACY_SECRET, LEGACY_RAW20).unwrap();
        assert_eq!(secret.code(42).unwrap(), "750086");
    }

    #[test]
    fn legacy_wrong_empty_or_oversized_env_secret_and_tampering_fail_closed() {
        assert_eq!(
            AccountMfaKeyring::open_legacy_with_secret("wrong-secret", LEGACY_32).err(),
            Some(unavailable())
        );
        assert!(AccountMfaKeyring::open_legacy_with_secret("", LEGACY_32).is_err());
        assert!(AccountMfaKeyring::open_legacy_with_secret(&"x".repeat(4097), LEGACY_32).is_err());
        let mut tampered = LEGACY_32.to_owned();
        tampered.replace_range(50..51, "A");
        assert!(AccountMfaKeyring::open_legacy_with_secret(LEGACY_SECRET, &tampered).is_err());
        assert!(keyring().open("synthetic-user", "iv.tag.data").is_err());
    }

    #[test]
    fn native_seal_open_roundtrip_is_user_bound_and_rotates() {
        let old = AccountMfaKeyring::new("old".into(), vec![("old".into(), [1; 32])]).unwrap();
        let secret = MfaSecret::from_bytes(*b"12345678901234567890");
        let sealed = old.seal("synthetic-user", &secret).unwrap();
        assert!(sealed.starts_with("mfa1.old."));
        assert_eq!(
            old.open("synthetic-user", &sealed)
                .unwrap()
                .code(42)
                .unwrap(),
            secret.code(42).unwrap()
        );
        assert!(old.open("different-user", &sealed).is_err());
        let current = AccountMfaKeyring::new(
            "current".into(),
            vec![("old".into(), [1; 32]), ("current".into(), [2; 32])],
        )
        .unwrap();
        let rotated = current
            .seal(
                "synthetic-user",
                &current.open("synthetic-user", &sealed).unwrap(),
            )
            .unwrap();
        assert!(rotated.starts_with("mfa1.current."));
        assert!(old.open("synthetic-user", &rotated).is_err());
        let mut changed = sealed.into_bytes();
        let last = changed.len() - 1;
        changed[last] = if changed[last] == b'0' { b'1' } else { b'0' };
        assert!(
            current
                .open("synthetic-user", std::str::from_utf8(&changed).unwrap())
                .is_err()
        );
        for envelope in ["v1.old.00.00", "mfa1.unknown.00.00", ""] {
            assert!(
                current.open("synthetic-user", envelope).is_err(),
                "{envelope}"
            );
        }
        assert!(current.open("synthetic-user", &"mfa1.".repeat(60)).is_err());
        assert!(current.seal("", &secret).is_err());
        assert!(current.seal(&"u".repeat(129), &secret).is_err());
    }

    #[test]
    fn keyring_rejects_invalid_configuration() {
        assert_eq!(
            AccountMfaKeyring::new("k".into(), vec![]).err(),
            Some(unavailable())
        );
        let five: Vec<(String, [u8; 32])> =
            (0..5).map(|i| (format!("k{i}"), [i + 1; 32])).collect();
        assert!(AccountMfaKeyring::new("k0".into(), five).is_err());
        assert!(
            AccountMfaKeyring::new(
                "k".into(),
                vec![("k".into(), [1; 32]), ("k".into(), [2; 32])]
            )
            .is_err()
        );
        assert!(AccountMfaKeyring::new("k".into(), vec![("k".into(), [0; 32])]).is_err());
        assert!(AccountMfaKeyring::new("".into(), vec![("".into(), [1; 32])]).is_err());
        assert!(AccountMfaKeyring::new("k".into(), vec![("k".repeat(33), [1; 32])]).is_err());
        assert!(AccountMfaKeyring::new("bad.id".into(), vec![("bad.id".into(), [1; 32])]).is_err());
        assert!(AccountMfaKeyring::new("missing".into(), vec![("old".into(), [1; 32])]).is_err());
    }

    #[test]
    fn secret_code_pins_rfc_vectors_and_unavailable_shape() {
        let secret = MfaSecret::from_bytes(*b"12345678901234567890");
        assert_eq!(secret.base32(), "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        for (counter, expected) in [
            "755224", "287082", "359152", "969429", "338314", "254676", "287922", "162583",
            "399871", "520489",
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(secret.code(counter as i64).unwrap(), *expected);
        }
        assert_eq!(secret.code(-1).unwrap_err(), unavailable());
        let error = unavailable();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "ACCOUNT_MFA_KEY_UNAVAILABLE");
        assert_eq!(
            error.message,
            "Authenticator keys are temporarily unavailable."
        );
    }

    #[test]
    fn generate_returns_distinct_32_char_base32_secrets() {
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..8 {
            let text = keyring().generate().unwrap().base32();
            assert_eq!(text.len(), 32);
            assert!(text.bytes().all(|b| matches!(b, b'A'..=b'Z' | b'2'..=b'7')));
            assert!(seen.insert(text));
        }
    }

    #[test]
    fn legacy_secret_bytes_pin_decoded_raw_and_rejected_shapes() {
        let mut hello = [0; 20];
        hello[..10].copy_from_slice(b"Hello!\xDE\xAD\xBE\xEF");
        assert_eq!(legacy_secret_bytes(b"JBSWY3DPEHPK3PXP"), Some(hello));
        assert_eq!(
            legacy_secret_bytes(b"GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"),
            Some(*b"12345678901234567890")
        );
        assert_eq!(legacy_secret_bytes(&[0xFF; 20]), Some([0xFF; 20]));
        assert_eq!(
            legacy_secret_bytes(b"JBSWY3DPEHPK3PX1JBSW"),
            Some(*b"JBSWY3DPEHPK3PX1JBSW")
        );
        assert_eq!(legacy_secret_bytes(b""), None);
        assert_eq!(legacy_secret_bytes(b"A"), None);
        assert_eq!(legacy_secret_bytes(b"jbswy3dpehpk3pxp"), None);
        assert_eq!(
            legacy_secret_bytes(b"AAAQEAYEAUDAOCAJBIFQYDIOB4IBCEQTCQKRMFYYDENBWHA5DYPQ"),
            None
        );
    }
}
