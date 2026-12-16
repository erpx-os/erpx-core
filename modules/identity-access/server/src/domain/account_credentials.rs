use super::account_auth::{EmailAddress, SecretPurpose};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub const CREDENTIAL_PROOF_LIFETIME_MS: i64 = 3_600_000;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CredentialProofKind {
    EmailVerification,
    PasswordReset,
}
impl CredentialProofKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::EmailVerification => "email_verification",
            Self::PasswordReset => "password_reset",
        }
    }
    pub fn purpose(self) -> SecretPurpose {
        match self {
            Self::EmailVerification => SecretPurpose::EmailVerification,
            Self::PasswordReset => SecretPurpose::PasswordReset,
        }
    }
}
pub fn invalid_proof() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "ACCOUNT_PROOF_UNAVAILABLE",
        "This link expired, was replaced or was already used. Request a new link.",
    )
}
pub fn signup_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "INVITATION_REQUIRED",
        "Use a current approved invitation to create an Account.",
    )
}

/// A return stays within the exact Account origin, including after percent decoding.
pub fn account_return_path(value: Option<&str>) -> Result<String, BusinessError> {
    let value = value.unwrap_or("/");
    // Retained TS bounds `value.length` in UTF-16 units and rejects the
    // raw value on /[\\\s\u0000-\u001f\u007f]/u. JavaScript \s is the
    // exact set below (including U+FEFF, excluding U+0085), not Rust
    // Unicode whitespace or the wider C1-inclusive control class.
    if value.encode_utf16().count() > 4096
        || !value.starts_with('/')
        || value.starts_with("//")
        || value.chars().any(|c| {
            matches!(c, '\\' | '\u{0000}'..='\u{001f}' | '\u{007f}' | '\u{0020}' | '\u{00a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
        })
    {
        return Err(BusinessError::invalid(
            "INVALID_RETURN_PATH",
            "Choose a relative Account return path.",
        ));
    }
    let mut decoded = Vec::new();
    let bytes = value.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err(BusinessError::invalid(
                    "INVALID_RETURN_PATH",
                    "Choose a valid Account return path.",
                ));
            }
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3])
                .ok()
                .and_then(|part| u8::from_str_radix(part, 16).ok())
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "INVALID_RETURN_PATH",
                        "Choose a valid Account return path.",
                    )
                })?;
            decoded.push(hex);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    let decoded = String::from_utf8(decoded).map_err(|_| {
        BusinessError::invalid("INVALID_RETURN_PATH", "Choose a valid Account return path.")
    })?;
    // The decoded TS class is /[\\\u0000-\u001f\u007f]/u with no \s:
    // encoded space and C1 controls survive this stage.
    if decoded.starts_with("//")
        || decoded
            .chars()
            .any(|c| matches!(c, '\\' | '\u{0000}'..='\u{001f}' | '\u{007f}'))
    {
        return Err(BusinessError::invalid(
            "INVALID_RETURN_PATH",
            "Choose a relative Account return path.",
        ));
    }
    Ok(value.into())
}

#[derive(Clone)]
pub struct InvitationCredentialFacts {
    pub invitation_id: String,
    pub holding_id: String,
    pub company_id: String,
    pub person_id: String,
    pub email: EmailAddress,
    pub expected_email: EmailAddress,
    pub now: i64,
    pub expires_at: i64,
    pub pending: bool,
    pub independently_reviewed: bool,
    pub published_role_current: bool,
    pub person_active: bool,
    pub person_unlinked: bool,
    pub authorizer_current: bool,
    pub authorizer_can_manage: bool,
    pub scope_within_parent: bool,
    pub grant_expires_at: i64,
    pub directory_only: bool,
    pub existing_user: bool,
}
/// Pure policy; facts must come from retained owner sources, never a browser DTO.
pub fn validate_invitation_credential(
    facts: &InvitationCredentialFacts,
) -> Result<(), BusinessError> {
    if facts.invitation_id.is_empty()
        || facts.holding_id.is_empty()
        || facts.company_id.is_empty()
        || facts.person_id.is_empty()
        || !facts.pending
        || facts.expires_at <= facts.now
        || facts.grant_expires_at <= facts.now
        || facts.email != facts.expected_email
        || !facts.independently_reviewed
        || !facts.published_role_current
        || !facts.person_active
        || !facts.person_unlinked
        || !facts.authorizer_current
        || !facts.authorizer_can_manage
        || !facts.scope_within_parent
        || facts.directory_only
        || facts.existing_user
    {
        return Err(signup_unavailable());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_credentials_return_path_length_is_utf16_units_like_retained_ts() {
        // Retained TS `safeProductReturnPath` bounds `value.length`
        // (UTF-16 code units) at 4096, not UTF-8 bytes: a multibyte
        // character counts once per unit and an astral key twice.
        let ascii_ok = format!("/{}", "a".repeat(4095));
        assert_eq!(account_return_path(Some(&ascii_ok)).unwrap(), ascii_ok);
        let error = account_return_path(Some(&format!("/{}", "a".repeat(4096)))).unwrap_err();
        assert_eq!(error.code, "INVALID_RETURN_PATH");
        assert_eq!(error.message, "Choose a relative Account return path.");
        let e_acute = "\u{00e9}";
        assert!(
            account_return_path(Some(&format!("/{e_acute}{}", e_acute.repeat(4094)))).is_ok(),
            "4096 UTF-16 units in 8191 UTF-8 bytes must pass"
        );
        assert!(
            account_return_path(Some(&format!("/{e_acute}{}", e_acute.repeat(4095)))).is_err(),
            "4097 UTF-16 units must fail"
        );
        let key = "\u{1f511}";
        assert!(
            account_return_path(Some(&format!("/{key}{}", key.repeat(2046)))).is_ok(),
            "4095 UTF-16 units must pass"
        );
        assert!(
            account_return_path(Some(&format!("/{key}{}", key.repeat(2047)))).is_err(),
            "4097 UTF-16 units must fail"
        );
    }

    #[test]
    fn account_credentials_return_path_raw_class_matches_retained_ts_regex() {
        // Retained TS rejects the raw value on /[\\\s\u0000-\u001f\u007f]/u:
        // JavaScript \s includes U+FEFF but excludes U+0085, and C1
        // controls beyond U+007F sit outside the explicit ranges.
        for path in [
            "/\u{feff}",
            "/a\u{00a0}b",
            "/a b",
            "/a\tb",
            "/a\u{2003}b",
            "/a\u{3000}b",
            "/\u{001f}",
            "/\u{007f}",
            "/\\evil.test",
        ] {
            assert!(account_return_path(Some(path)).is_err(), "{path:?}");
        }
        for path in ["/\u{0080}", "/\u{0085}", "/\u{009f}"] {
            assert_eq!(account_return_path(Some(path)).unwrap(), path);
        }
        assert_eq!(account_return_path(None).unwrap(), "/");
    }

    #[test]
    fn account_credentials_return_path_decoded_class_matches_retained_ts_regex() {
        // Retained TS rejects one decodeURIComponent pass on
        // /[\\\u0000-\u001f\u007f]/u (no \s there): encoded space and
        // C1 controls survive, encoded DEL, C0 controls, backslash
        // and a decoded leading "//" do not, and a second encoding
        // layer stays encoded. Malformed escapes reject like the
        // TS try/catch around decodeURIComponent.
        for path in [
            "/%20",
            "/%C2%80",
            "/%C2%85",
            "/%C2%9F",
            "/%EF%BB%BF",
            "/%252F%252Fevil.test",
        ] {
            assert_eq!(account_return_path(Some(path)).unwrap(), path);
        }
        for path in [
            "/%7F",
            "/%1F",
            "/%09",
            "/%0D%0A",
            "/%5Cevil.test",
            "/%2F%2Fevil.test",
            "//evil.test",
        ] {
            assert!(account_return_path(Some(path)).is_err(), "{path}");
        }
        for path in ["/%", "/%2", "/%ZZ", "/%FF", "/%C0%AF", "/%ED%A0%80"] {
            assert!(account_return_path(Some(path)).is_err(), "{path}");
        }
        let error = account_return_path(Some("/%")).unwrap_err();
        assert_eq!(error.code, "INVALID_RETURN_PATH");
        assert_eq!(error.message, "Choose a valid Account return path.");
    }

    fn invitation_facts() -> InvitationCredentialFacts {
        InvitationCredentialFacts {
            invitation_id: "invitation".into(),
            holding_id: "holding".into(),
            company_id: "company".into(),
            person_id: "person".into(),
            email: EmailAddress::new("Staff@Example.Test").unwrap(),
            expected_email: EmailAddress::new("staff@example.test").unwrap(),
            now: 100,
            expires_at: 200,
            pending: true,
            independently_reviewed: true,
            published_role_current: true,
            person_active: true,
            person_unlinked: true,
            authorizer_current: true,
            authorizer_can_manage: true,
            scope_within_parent: true,
            grant_expires_at: 300,
            directory_only: false,
            existing_user: false,
        }
    }

    #[test]
    fn account_credentials_invitation_expiry_boundary_is_inclusive() {
        // Retained TS recovery cancellation rejects `expiresAt <= now`;
        // the invitation and its grant share that inclusive boundary.
        // The verified addresses match case-insensitively, as retained
        // TS `invitationAccountAllowed` lowercases both sides.
        let mut facts = invitation_facts();
        assert!(validate_invitation_credential(&facts).is_ok());
        facts.expires_at = facts.now;
        let error = validate_invitation_credential(&facts).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "INVITATION_REQUIRED");
        assert_eq!(
            error.message,
            "Use a current approved invitation to create an Account."
        );
        facts.expires_at = 200;
        facts.grant_expires_at = facts.now;
        assert!(validate_invitation_credential(&facts).is_err());
        facts.grant_expires_at = 300;
        facts.holding_id = String::new();
        assert!(validate_invitation_credential(&facts).is_err());
    }

    #[test]
    fn account_credentials_proof_constants_match_retained_ts() {
        // Retained TS auth config sets `resetPasswordTokenExpiresIn: 3600`.
        assert_eq!(CREDENTIAL_PROOF_LIFETIME_MS, 3_600_000);
        assert_eq!(
            CredentialProofKind::EmailVerification.as_str(),
            "email_verification"
        );
        assert_eq!(
            CredentialProofKind::PasswordReset.as_str(),
            "password_reset"
        );
        let proof = invalid_proof();
        assert_eq!(proof.kind, FailureKind::Unauthenticated);
        assert_eq!(proof.code, "ACCOUNT_PROOF_UNAVAILABLE");
        assert_eq!(
            proof.message,
            "This link expired, was replaced or was already used. Request a new link."
        );
        let signup = signup_unavailable();
        assert_eq!(signup.kind, FailureKind::Forbidden);
        assert_eq!(signup.code, "INVITATION_REQUIRED");
        assert_eq!(
            signup.message,
            "Use a current approved invitation to create an Account."
        );
    }
}
