use crate::{
    adapters::account_crypto::SystemAuthenticationSecrets,
    application::account_ports::AuthenticationSecrets, application::account_sso::SsoCryptography,
    domain::account_sso::*,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sha2::{Digest, Sha256};
pub struct SystemSsoCryptography;
fn random_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SSO_RANDOM_UNAVAILABLE",
        "Sign-in is temporarily unavailable.",
    )
}
impl SsoCryptography for SystemSsoCryptography {
    fn issue(&self) -> Result<SsoSecret, BusinessError> {
        let mut value = [0; 32];
        getrandom::fill(&mut value).map_err(|_| random_unavailable())?;
        SsoSecret::new(URL_SAFE_NO_PAD.encode(value))
    }
    fn digest(&self, value: &str) -> SsoDigest {
        SsoDigest::new(URL_SAFE_NO_PAD.encode(Sha256::digest(value.as_bytes())))
            .expect("SHA256 URL-safe digest has 43 ASCII characters")
    }
    fn transaction_id(&self) -> Result<SsoTransactionId, BusinessError> {
        SsoTransactionId::new(
            SystemAuthenticationSecrets
                .identifier()
                .map_err(|_| random_unavailable())?,
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn is_url_safe_43(value: &str) -> bool {
        value.len() == 43
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    }
    #[test]
    fn digest_matches_ts_sso_hash_base64url_vectors() {
        // TS oracle: product-sso-store.ts `createHash("sha256").update(v).digest("base64url")`
        // (Node-verified; RFC 7636 Appendix B for the PKCE row).
        for (input, expected) in [
            ("", "47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU"),
            (
                "public-synthetic-value",
                "_m2iw8D735xQt9l92n3Cft8zvKJupvmycyscE7_UqVw",
            ),
            (
                "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk",
                "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
            ),
            (
                "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQ",
                "RqIZl4LIgn8KxW9QO-nTnv7pf0CnNrksx9fF-CXP2FE",
            ),
            ("héllo-sso", "2YmvkaueRMlQEP5AqmtRnQLK0x07RtgNalOiJZrLqf0"),
        ] {
            assert_eq!(
                SystemSsoCryptography.digest(input).as_str(),
                expected,
                "{input}"
            );
        }
    }
    #[test]
    fn digest_is_deterministic_sensitive_and_unpadded() {
        let left = SystemSsoCryptography.digest("public-synthetic-value");
        assert_eq!(left, SystemSsoCryptography.digest("public-synthetic-value"));
        assert_ne!(
            left,
            SystemSsoCryptography.digest("public-synthetic-value!")
        );
        assert!(is_url_safe_43(left.as_str()));
        assert!(!left.as_str().contains(['+', '/', '=']));
    }
    #[test]
    fn issue_pins_32_byte_base64url43_shape_and_uniqueness() {
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..16 {
            let secret = SystemSsoCryptography.issue().unwrap();
            assert!(is_url_safe_43(secret.expose()));
            assert!(SsoSecret::new(secret.expose().to_owned()).is_ok());
            assert!(seen.insert(secret.expose().to_owned()));
        }
    }
    #[test]
    fn transaction_id_pins_uuidv4_shape_and_uniqueness() {
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..16 {
            let id = SystemSsoCryptography.transaction_id().unwrap();
            let value = id.as_str();
            assert_eq!(value.len(), 36);
            assert_eq!([8, 13, 18, 23].map(|i| value.as_bytes()[i]), [b'-'; 4]);
            assert_eq!(value.as_bytes()[14], b'4');
            assert!(matches!(value.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
            assert!(value.bytes().all(|byte| byte == b'-'
                || byte.is_ascii_digit()
                || (b'a'..=b'f').contains(&byte)));
            assert!(SsoTransactionId::new(value.to_owned()).is_ok());
            assert!(seen.insert(value.to_owned()));
        }
    }
    #[test]
    fn random_unavailable_error_is_pinned() {
        let error = random_unavailable();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "SSO_RANDOM_UNAVAILABLE");
        assert_eq!(error.message, "Sign-in is temporarily unavailable.");
    }
}
