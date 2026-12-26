use super::environment::valid_environment;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub const SESSION_LIFETIME_MS: i64 = 12 * 60 * 60 * 1000;
/// Better Auth default `session.freshAge` (24h; ERPX configures only
/// `expiresIn`/`updateAge`, so the default applies): `/list-sessions`
/// requires the session to be younger than this (`freshSessionMiddleware`
/// refuses when `now - createdAt >= freshAge`).
pub const SESSION_FRESH_AGE_MS: i64 = 24 * 60 * 60 * 1000;

/// Whether a session authenticated at `authenticated_at_ms` is still
/// fresh at `now_ms` under the BA 24h window (boundary is stale).
pub fn session_is_fresh(authenticated_at_ms: i64, now_ms: i64) -> bool {
    authenticated_at_ms
        .checked_add(SESSION_FRESH_AGE_MS)
        .is_some_and(|fresh_until| now_ms < fresh_until)
}
/// Better Auth `session.updateAge` (30 minutes): a central session
/// read renews the row once this much time has passed since its
/// last update (BA triggers at `expiresAt - expiresIn + updateAge
/// <= now`, i.e. last-update + updateAge for uncapped rows).
pub const SESSION_UPDATE_AGE_MS: i64 = 30 * 60 * 1000;

/// Whether a central session read may write a sliding renewal:
/// BA `deferSessionRefresh` enabled + non-POST (GET-equivalent)
/// reads defer the write to the next non-GET session call; every
/// other read renews when due. ERPX's BA config does not enable
/// deferral today, so production reads are `Renew`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SessionRenewalMode {
    #[default]
    Renew,
    #[cfg(test)]
    Defer,
}

/// BA derivation: `deferSessionRefresh && ctx.method !== "POST"`.
#[cfg(test)]
pub fn session_renewal_mode(defer_enabled: bool, is_post: bool) -> SessionRenewalMode {
    if defer_enabled && !is_post {
        SessionRenewalMode::Defer
    } else {
        SessionRenewalMode::Renew
    }
}

/// Full renewal decision: age-due and not deferred.
pub fn should_renew_session(updated_at_ms: i64, now_ms: i64, mode: SessionRenewalMode) -> bool {
    mode == SessionRenewalMode::Renew && session_renewal_due(updated_at_ms, now_ms)
}

/// Sliding-renewal due check (BA `shouldBeUpdated`, inclusive
/// boundary): due once `now` reaches `updated_at + updateAge`.
pub fn session_renewal_due(updated_at_ms: i64, now_ms: i64) -> bool {
    updated_at_ms
        .checked_add(SESSION_UPDATE_AGE_MS)
        .is_some_and(|threshold| now_ms >= threshold)
}

/// Renewed row expiry: `now + expiresIn`, capped at the binding
/// absolute expiry (effective auth expiry is unchanged by the cap;
/// BA's uncapped row write is bounded here so the row never claims
/// validity beyond the binding). `None` on arithmetic overflow.
pub fn renewed_session_expiry(now_ms: i64, absolute_expires_at_ms: i64) -> Option<i64> {
    let extended = now_ms.checked_add(SESSION_LIFETIME_MS)?;
    Some(extended.min(absolute_expires_at_ms))
}
pub const SIGN_IN_RESERVATION_MS: i64 = 2 * 60 * 1000;
pub const MAXIMUM_SAVED_ACCOUNTS: usize = 5;
pub const MAX_DEVICE_REVISION: i64 = 9_007_199_254_740_991;

pub fn denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "INVALID_EMAIL_OR_PASSWORD",
        "Check your email, password or approved Directory sign-in.",
    )
}
/// BA `sessionMiddleware`/`freshSessionMiddleware` refusal when no valid
/// session is presented (`UNAUTHORIZED` / "Unauthorized").
pub fn unauthorized() -> BusinessError {
    BusinessError::new(FailureKind::Unauthenticated, "UNAUTHORIZED", "Unauthorized")
}
/// BA `SESSION_NOT_FRESH` refusal (`FORBIDDEN` / "Session is not fresh").
pub fn session_not_fresh() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "SESSION_NOT_FRESH",
        "Session is not fresh",
    )
}
/// Retained TS stored form (`product-sso-store.ts` `ssoHash`): plain
/// SHA-256 of the presented base64url43 wire, base64url without padding.
pub fn sso_hash_base64url(wire: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(wire.as_bytes()))
}

/// Native Rust stored form (`account_crypto.rs` Session digest):
/// labelled SHA-256 hex of the hex64 wire.
pub fn native_session_digest_hex(wire: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(b"erpx-account-v1\0session\0");
    hash.update(wire.as_bytes());
    hex::encode(hash.finalize())
}

pub fn stale_device() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "DEVICE_ACCOUNTS_CHANGED",
        "Your saved accounts changed. Review the current accounts and try again.",
    )
}

#[derive(Clone, Eq, PartialEq)]
pub struct EmailAddress(String);
impl EmailAddress {
    pub fn new(value: &str) -> Result<Self, BusinessError> {
        if !value.is_ascii() {
            return Err(BusinessError::invalid(
                "INVALID_EMAIL",
                "Enter a supported email address.",
            ));
        }
        let value = value.trim().to_lowercase();
        let mut pieces = value.split('@');
        let local = pieces.next().unwrap_or_default();
        let domain = pieces.next().unwrap_or_default();
        if value.len() > 320
            || local.is_empty()
            || local.len() > 64
            || domain.is_empty()
            || !domain.contains('.')
            || !practical_email(local, domain)
            || pieces.next().is_some()
            || value.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(BusinessError::invalid(
                "INVALID_EMAIL",
                "Enter a valid email address.",
            ));
        }
        Ok(Self(value))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
// Match the current installed Zod practical email grammar, with bounded address lengths.
fn practical_email(local: &str, domain: &str) -> bool {
    let local_allowed =
        |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'\'' | b'+' | b'-');
    let local_valid = local
        .split('.')
        .all(|piece| !piece.is_empty() && piece.bytes().all(local_allowed))
        && local
            .as_bytes()
            .last()
            .is_some_and(|byte| local_allowed(*byte) && *byte != b'\'');
    let mut labels = domain.rsplit('.');
    let top = labels.next().unwrap_or_default();
    let tail = labels.collect::<Vec<_>>();
    local_valid
        && top.len() >= 2
        && top.bytes().all(|byte| byte.is_ascii_alphabetic())
        && !tail.is_empty()
        && tail.iter().all(|label| {
            !label.is_empty()
                && label.as_bytes()[0].is_ascii_alphanumeric()
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

/// A password is never a public contract or a debug-printable account field.
pub struct Password(String);
impl Password {
    pub fn sign_in(value: String) -> Result<Self, BusinessError> {
        // BA asserts `password.length` (UTF-16 units) against the
        // default `maxPasswordLength` of 128 before credential lookup
        // on sign-in and before hashing on sign-up/reset/change: an
        // over-long password is refused outright, not a failed verify.
        if value.encode_utf16().count() > 128 {
            return Err(BusinessError::invalid(
                "PASSWORD_TOO_LONG",
                "Use a password of at most 128 characters.",
            ));
        }
        if value.is_empty() || value.len() > 4096 {
            return Err(BusinessError::invalid(
                "INVALID_PASSWORD",
                "Enter a password of at most 4096 bytes.",
            ));
        }
        Ok(Self(value))
    }
    pub fn new_credential(value: String) -> Result<Self, BusinessError> {
        // BA credential policy measures JavaScript String.length
        // (UTF-16): ERPX configures `minPasswordLength: 12` and leaves
        // the 128 maximum to `sign_in` below.
        if value.encode_utf16().count() < 12 {
            return Err(BusinessError::invalid(
                "PASSWORD_TOO_SHORT",
                "Use at least 12 characters.",
            ));
        }
        Self::sign_in(value)
    }
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct PasswordHash(String);
impl PasswordHash {
    pub fn new(value: String) -> Result<Self, BusinessError> {
        let scrypt = value.split_once(':').is_some_and(|(salt, key)| {
            salt.len() == 32
                && salt.bytes().all(|b| b.is_ascii_hexdigit())
                && key.len() == 128
                && key.bytes().all(|b| b.is_ascii_hexdigit())
        });
        if !(value.starts_with("$argon2id$v=19$") || scrypt) || value.len() > 1024 {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "CREDENTIAL_FORMAT_UNAVAILABLE",
                "This account requires a supported password credential.",
            ));
        }
        Ok(Self(value))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
    /// Installed Better Auth credentials use scrypt as `salt:key` hex.
    pub fn is_legacy_scrypt(&self) -> bool {
        !self.0.starts_with("$argon2id$v=19$") && self.0.contains(':')
    }
}

fn hex64(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
/// Retained TS product-session wire shape: 32 random bytes as unpadded
/// base64url (the `ssoHash` oracle's wire). Kept distinct from the native
/// hex64 wire so each stored form stays byte-exactly reproducible; see
/// `SystemAuthenticationSecrets::digest` for the Session-purpose dispatch.
pub(crate) fn base64url43(value: &str) -> bool {
    value.len() == 43
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// The raw browser secret exists only at the adapter/application boundary.
#[derive(Clone)]
pub struct OpaqueSecret(String);
impl OpaqueSecret {
    pub fn new(value: String) -> Result<Self, BusinessError> {
        if !hex64(&value) {
            return Err(BusinessError::invalid(
                "INVALID_SESSION_PROOF",
                "This session proof is invalid.",
            ));
        }
        Ok(Self(value))
    }
    /// Presented session cookie only, at the HTTP boundary: accepts the
    /// native hex64 wire or the retained wider TS product wire
    /// (base64url43). Every other secret flow (device browser, reservation,
    /// mail and invitation proofs) keeps the strict `new` above, so widening
    /// this constructor cannot mint or validate another purpose.
    pub fn presented_session(value: String) -> Result<Self, BusinessError> {
        if !hex64(&value) && !base64url43(&value) {
            return Err(BusinessError::invalid(
                "INVALID_SESSION_PROOF",
                "This session proof is invalid.",
            ));
        }
        Ok(Self(value))
    }
    pub fn is_base64url_wire(&self) -> bool {
        base64url43(&self.0)
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct SecretDigest(String);
impl SecretDigest {
    /// A stored secret digest in either live stored form: native labelled
    /// SHA-256 hex64, or the retained oracle plain SHA-256 base64url43 of a
    /// TS product wire. Both must round-trip, because existing Control rows
    /// hold each form and readers compare against `session.token` verbatim.
    pub fn new(value: String) -> Result<Self, BusinessError> {
        if !hex64(&value) && !base64url43(&value) {
            return Err(BusinessError::invalid(
                "INVALID_SECRET_DIGEST",
                "The session digest is invalid.",
            ));
        }
        Ok(Self(value))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy)]
pub enum SecretPurpose {
    Session,
    DeviceBrowser,
    Reservation,
    EmailVerification,
    PasswordReset,
    Invitation,
}

#[derive(Clone)]
pub struct CredentialSnapshot {
    pub user_id: String,
    pub name: String,
    pub email: String,
    pub image: Option<String>,
    pub email_verified: bool,
    pub active: bool,
    pub password_hash: PasswordHash,
}
impl CredentialSnapshot {
    pub fn can_authenticate(&self, require_verification: bool) -> bool {
        self.active
            && !self.user_id.starts_with("dir_")
            && (!require_verification || self.email_verified)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccountUser {
    pub id: String,
    pub name: String,
    pub email: String,
    pub email_verified: bool,
    pub image: Option<String>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccountSession {
    pub id: String,
    pub user: AccountUser,
    pub authenticated_at: i64,
    pub expires_at: i64,
}

/// One row of the BA `list-sessions` projection, minus `token`: native
/// rows store the labelled session digest in `session.token`, and a
/// stored credential proof is never echoed back. Timestamps are epoch
/// milliseconds (the HTTP layer formats them as RFC 3339).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ListedSession {
    pub id: String,
    pub user_id: String,
    pub expires_at: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
}
impl ListedSession {
    /// Validate one persisted row before it leaves the owner. Every
    /// timestamp must be a positive epoch-ms instant bounded by the
    /// session lifetime window; ids and free text stay bounded.
    pub fn new(
        id: String,
        user_id: String,
        expires_at: i64,
        created_at: i64,
        updated_at: i64,
        ip_address: Option<String>,
        user_agent: Option<String>,
    ) -> Result<Self, BusinessError> {
        let bounded_text = |value: &Option<String>| {
            value
                .as_deref()
                .is_none_or(|text| text.len() <= 1024 && !text.chars().any(char::is_control))
        };
        if id.is_empty()
            || id.len() > 200
            || user_id.is_empty()
            || user_id.len() > 200
            || created_at <= 0
            || updated_at < created_at
            || expires_at <= created_at
            || expires_at > 4_102_444_800_000
            || !bounded_text(&ip_address)
            || !bounded_text(&user_agent)
        {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "SESSION_LIST_UNAVAILABLE",
                "The session list is unavailable.",
            ));
        }
        Ok(Self {
            id,
            user_id,
            expires_at,
            created_at,
            updated_at,
            ip_address,
            user_agent,
        })
    }
}

/// BA `/update-user` field intent: `name`/`image` only (ERPX configures
/// no additional user fields, so unknown body keys never count as an
/// update). `image == Some(None)` clears the stored image.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UserProfileUpdate {
    pub name: Option<String>,
    pub image: Option<Option<String>>,
}
impl UserProfileUpdate {
    /// BA refuses a body with no updatable field ("No fields to update").
    pub fn validate(&self) -> Result<(), BusinessError> {
        let bounded = |value: &str| value.len() <= 8192 && !value.contains('\0');
        if self.name.is_none() && self.image.is_none() {
            return Err(BusinessError::invalid("BAD_REQUEST", "No fields to update"));
        }
        if self.name.as_deref().is_some_and(|name| !bounded(name))
            || self
                .image
                .as_ref()
                .and_then(|image| image.as_deref())
                .is_some_and(|image| !bounded(image))
        {
            return Err(BusinessError::invalid(
                "INVALID_REQUEST_BODY",
                "The Account request is invalid.",
            ));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeviceAccount {
    pub handle: String,
    pub name: String,
    pub email: String,
    pub image: Option<String>,
    pub current: bool,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeviceAccounts {
    pub initialized: bool,
    pub revision: i64,
    pub maximum: usize,
    pub accounts: Vec<DeviceAccount>,
}
impl DeviceAccounts {
    pub fn empty() -> Self {
        Self {
            initialized: false,
            revision: 0,
            maximum: MAXIMUM_SAVED_ACCOUNTS,
            accounts: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RequestAudience {
    Account,
    Holding { audience: String },
}
#[derive(Clone)]
pub struct HoldingOrigin {
    pub origin: String,
    pub host: String,
    pub audience: String,
}

/// A configured public product host. Its audience is the product key (for the
/// retained product SSO store) and it shares one exact Holding binding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProductOrigin {
    pub origin: String,
    pub host: String,
    pub audience: String,
    pub holding_id: HoldingId,
}
#[derive(Clone)]
pub struct AccountPolicy {
    pub account_origin: String,
    pub account_host: String,
    pub environment: String,
    pub require_email_verification: bool,
    pub holdings: Vec<HoldingOrigin>,
    /// Additional public product hosts that start SSO for an existing Holding.
    /// They share the Holding ID/bindings but keep their own host-only callback.
    pub products: Vec<ProductOrigin>,
}
impl AccountPolicy {
    pub fn validate(&self) -> Result<(), BusinessError> {
        let mut hosts = BTreeSet::new();
        let contributor = self.account_host == "account.erpx.localhost:3443";
        let loopback =
            self.environment == "development" && browser_loopback_host(&self.account_host);
        if contributor
            && (self.holdings.len() != 3
                || ![
                    ("h001", "acme.erpx.localhost:3443"),
                    ("h002", "northstar.erpx.localhost:3443"),
                    ("h003", "erpx-internal.erpx.localhost:3443"),
                ]
                .iter()
                .all(|(id, host)| {
                    self.holdings.iter().any(|h| {
                        h.host == *host && h.audience == format!("holding:development:{id}:{host}")
                    })
                }))
        {
            return Err(BusinessError::invalid(
                "INVALID_HOLDING_AUTHORITY",
                "Configure the exact contributor Holding origins.",
            ));
        }
        if self.account_origin != format!("https://{}", self.account_host)
            && !(loopback && self.account_origin == format!("http://{}", self.account_host))
            || !(exact_host(&self.account_host) || contributor || loopback)
            || !valid_environment(&self.environment)
        {
            return Err(BusinessError::invalid(
                "INVALID_ACCOUNT_AUTHORITY",
                "Configure the exact supported Account origin and environment.",
            ));
        }
        hosts.insert(self.account_host.clone());
        let mut product_audiences = BTreeSet::new();
        for product in &self.products {
            if product.origin != format!("https://{}", product.host)
                || !exact_host(&product.host)
                || product.audience.is_empty()
                || product.audience.len() > 128
                || !product
                    .audience
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
                || !product_audiences.insert(product.audience.clone())
                || !hosts.insert(product.host.clone())
            {
                return Err(BusinessError::invalid(
                    "INVALID_HOLDING_AUTHORITY",
                    "Configure distinct exact product origins and audiences.",
                ));
            }
        }
        for holding in &self.holdings {
            let parts = holding.audience.splitn(4, ':').collect::<Vec<_>>();
            if holding.origin != format!("https://{}", holding.host)
                && !(loopback && holding.origin == format!("http://{}", holding.host))
                || !(exact_host(&holding.host)
                    || contributor && contributor_holding_host(&holding.host)
                    || loopback && browser_loopback_host(&holding.host))
                || parts.len() != 4
                || parts[0] != "holding"
                || parts[1] != self.environment
                || parts[2].is_empty()
                || parts[3] != holding.host
                || !hosts.insert(holding.host.clone())
            {
                return Err(BusinessError::invalid(
                    "INVALID_HOLDING_AUTHORITY",
                    "Configure distinct exact Holding origins and audiences.",
                ));
            }
        }
        Ok(())
    }
    pub fn audience(&self, host: &str) -> Option<RequestAudience> {
        if host == self.account_host {
            Some(RequestAudience::Account)
        } else {
            self.holdings
                .iter()
                .find(|holding| holding.host == host)
                .map(|holding| RequestAudience::Holding {
                    audience: holding.audience.clone(),
                })
                .or_else(|| {
                    self.products
                        .iter()
                        .find(|product| product.host == host)
                        .map(|product| RequestAudience::Holding {
                            audience: product.audience.clone(),
                        })
                })
        }
    }
    pub fn device_origin_allowed(&self, origin: &str) -> bool {
        origin == self.account_origin
            || self.holdings.iter().any(|holding| holding.origin == origin)
            || self.products.iter().any(|product| product.origin == origin)
    }
}
pub(crate) fn contributor_holding_host(host: &str) -> bool {
    matches!(
        host,
        "acme.erpx.localhost:3443"
            | "northstar.erpx.localhost:3443"
            | "erpx-internal.erpx.localhost:3443"
    )
}
fn browser_loopback_host(host: &str) -> bool {
    let Some((name, port)) = host.rsplit_once(':') else {
        return false;
    };
    let Ok(port) = port.parse::<u16>() else {
        return false;
    };
    name.ends_with(".erpxbrowser.test")
        && port >= 1024
        && !matches!(
            port,
            3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080
        )
        && !(3200..=3299).contains(&port)
}

fn exact_host(host: &str) -> bool {
    host.len() <= 253
        && host.contains('.')
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.bytes().all(|value| {
                    value.is_ascii_lowercase() || value.is_ascii_digit() || value == b'-'
                })
        })
}

pub fn valid_session_window(authenticated_at: i64, expires_at: i64, now: i64) -> bool {
    authenticated_at <= now
        && expires_at > now
        && expires_at
            .checked_sub(authenticated_at)
            .is_some_and(|lifetime| lifetime > 0 && lifetime <= SESSION_LIFETIME_MS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sso_hash_matches_ts_base64url_vector() {
        // TS `ssoHash` (product-sso-store.ts): plain SHA-256, base64url.
        assert_eq!(
            sso_hash_base64url("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQ"),
            "RqIZl4LIgn8KxW9QO-nTnv7pf0CnNrksx9fF-CXP2FE"
        );
    }

    #[test]
    fn native_session_digest_matches_labelled_hex_vector() {
        // Native stored form: SHA-256("erpx-account-v1\0session\0" + wire), hex.
        assert_eq!(
            native_session_digest_hex(
                "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            ),
            "77b6759adc214ee2a3f9deabdd98e65abf4033910263ea89767fa03ef7f4c905"
        );
        assert_eq!(
            native_session_digest_hex("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQ"),
            "e0e2853da0adf3656d4415fdcf37cb979b7b35a782214beffb6307950419a801"
        );
    }

    #[test]
    fn renewal_due_at_exact_update_age_boundary() {
        let updated = 1_700_000_000_000;
        assert!(!session_renewal_due(
            updated,
            updated + SESSION_UPDATE_AGE_MS - 1
        ));
        // BA `shouldBeUpdated` is inclusive: threshold == now renews.
        assert!(session_renewal_due(
            updated,
            updated + SESSION_UPDATE_AGE_MS
        ));
        assert!(session_renewal_due(
            updated,
            updated + SESSION_UPDATE_AGE_MS + 1
        ));
    }

    #[test]
    fn renewed_expiry_caps_at_absolute() {
        let now = 1_700_000_000_000;
        // Absolute sooner than now+12h wins (binding cap).
        assert_eq!(
            renewed_session_expiry(now, now + 3_600_000),
            Some(now + 3_600_000)
        );
        // Absolute later: plain extension.
        assert_eq!(
            renewed_session_expiry(now, now + SESSION_LIFETIME_MS + 3_600_000),
            Some(now + SESSION_LIFETIME_MS)
        );
        assert_eq!(renewed_session_expiry(i64::MAX, i64::MAX), None);
    }

    #[test]
    fn renewal_defer_matrix_matches_ba() {
        let updated = 1_700_000_000_000;
        let due_at = updated + SESSION_UPDATE_AGE_MS;
        // Config off (ERPX today): every read renews once due.
        assert_eq!(
            session_renewal_mode(false, false),
            SessionRenewalMode::Renew
        );
        assert_eq!(session_renewal_mode(false, true), SessionRenewalMode::Renew);
        // Defer on: GET skips the write, POST renews.
        assert_eq!(session_renewal_mode(true, false), SessionRenewalMode::Defer);
        assert_eq!(session_renewal_mode(true, true), SessionRenewalMode::Renew);
        assert!(should_renew_session(
            updated,
            due_at,
            SessionRenewalMode::Renew
        ));
        assert!(!should_renew_session(
            updated,
            due_at,
            SessionRenewalMode::Defer
        ));
        assert!(!should_renew_session(
            updated,
            due_at - 1,
            SessionRenewalMode::Renew
        ));
        assert!(!should_renew_session(
            updated,
            due_at - 1,
            SessionRenewalMode::Defer
        ));
    }

    #[test]
    fn session_window_boundaries() {
        // Lifetime cap is inclusive at exactly SESSION_LIFETIME_MS.
        assert!(valid_session_window(
            1_000,
            1_000 + SESSION_LIFETIME_MS,
            2_000
        ));
        assert!(!valid_session_window(
            1_000,
            1_000 + SESSION_LIFETIME_MS + 1,
            2_000
        ));
        assert!(!valid_session_window(2_001, 3_000, 2_000));
        assert!(!valid_session_window(1_000, 2_000, 2_000));
    }

    #[test]
    fn new_credential_password_max_is_128_utf16_units() {
        // BA default `maxPasswordLength` (ERPX configures only the
        // 12 minimum): exactly 128 JavaScript length units is
        // accepted, 129 is refused before hashing.
        let accepted = Password::new_credential("a".repeat(128)).unwrap();
        assert_eq!(accepted.as_bytes().len(), 128);
        let Err(error) = Password::new_credential("a".repeat(129)) else {
            panic!("129-unit credential must be refused");
        };
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "PASSWORD_TOO_LONG");
        assert_eq!(error.message, "Use a password of at most 128 characters.");
        // Astral characters count as two UTF-16 units, matching
        // JavaScript `password.length`: 64 keys pass, 65 do not.
        let key = "\u{1f511}";
        assert!(Password::new_credential(key.repeat(64)).is_ok());
        let Err(error) = Password::new_credential(key.repeat(65)) else {
            panic!("130-unit credential must be refused");
        };
        assert_eq!(error.code, "PASSWORD_TOO_LONG");
        // Minimum is twelve units: six astral keys reach it exactly.
        assert!(Password::new_credential(key.repeat(6)).is_ok());
        let Err(error) = Password::new_credential("a".repeat(11)) else {
            panic!("11-unit credential must be refused");
        };
        assert_eq!(error.code, "PASSWORD_TOO_SHORT");
    }

    #[test]
    fn sign_in_password_max_is_128_utf16_units() {
        // BA sign-in asserts not-too-long before credential lookup,
        // so an over-long presented password is this refusal rather
        // than a failed verify against any stored credential.
        assert!(Password::sign_in("a".repeat(128)).is_ok());
        let Err(error) = Password::sign_in("a".repeat(129)) else {
            panic!("129-unit sign-in password must be refused");
        };
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "PASSWORD_TOO_LONG");
        assert_eq!(error.message, "Use a password of at most 128 characters.");
        let key = "\u{1f511}";
        assert!(Password::sign_in(key.repeat(64)).is_ok());
        let Err(error) = Password::sign_in(key.repeat(65)) else {
            panic!("130-unit sign-in password must be refused");
        };
        assert_eq!(error.code, "PASSWORD_TOO_LONG");
        let Err(error) = Password::sign_in(String::new()) else {
            panic!("empty sign-in password must be refused");
        };
        assert_eq!(error.code, "INVALID_PASSWORD");
    }

    #[test]
    fn session_freshness_boundary_matches_ba() {
        // BA refuses when `now - createdAt >= freshAge` (24h default).
        let created = 1_700_000_000_000;
        assert!(session_is_fresh(created, created));
        assert!(session_is_fresh(
            created,
            created + SESSION_FRESH_AGE_MS - 1
        ));
        assert!(!session_is_fresh(created, created + SESSION_FRESH_AGE_MS));
        assert!(!session_is_fresh(
            created,
            created + SESSION_FRESH_AGE_MS + 1
        ));
        assert_eq!(SESSION_FRESH_AGE_MS, 86_400_000);
        let stale = session_not_fresh();
        assert_eq!(stale.kind, FailureKind::Forbidden);
        assert_eq!(stale.code, "SESSION_NOT_FRESH");
        assert_eq!(stale.message, "Session is not fresh");
        let missing = unauthorized();
        assert_eq!(missing.kind, FailureKind::Unauthenticated);
        assert_eq!(missing.code, "UNAUTHORIZED");
    }

    #[test]
    fn listed_session_validation_bounds_rows() {
        let created = 1_700_000_000_000;
        let row = ListedSession::new(
            "session-1".into(),
            "user-1".into(),
            created + SESSION_LIFETIME_MS,
            created,
            created + 60_000,
            Some("203.0.113.7".into()),
            Some("ERPX/1.0".into()),
        )
        .unwrap();
        assert_eq!(row.user_id, "user-1");
        // Expired-at-creation and pre-creation updates fail closed.
        for (expires, updated) in [
            (created, created),
            (created - 1, created),
            (created + 1, created - 1),
        ] {
            assert!(
                ListedSession::new(
                    "session-1".into(),
                    "user-1".into(),
                    expires,
                    created,
                    updated,
                    None,
                    None,
                )
                .is_err()
            );
        }
        // Control characters in free text fail closed.
        assert!(
            ListedSession::new(
                "session-1".into(),
                "user-1".into(),
                created + 1,
                created,
                created,
                None,
                Some("bad\u{7}agent".into()),
            )
            .is_err()
        );
    }

    #[test]
    fn user_profile_update_requires_a_field() {
        // BA: no name/image/additional field -> "No fields to update".
        let none = UserProfileUpdate {
            name: None,
            image: None,
        };
        let Err(error) = none.validate() else {
            panic!("empty update must be refused");
        };
        assert_eq!(error.code, "BAD_REQUEST");
        assert_eq!(error.message, "No fields to update");
        // Empty strings still count as present fields (BA parity), and
        // `image: null` is a deliberate clear.
        assert!(
            UserProfileUpdate {
                name: Some(String::new()),
                image: None,
            }
            .validate()
            .is_ok()
        );
        assert!(
            UserProfileUpdate {
                name: None,
                image: Some(None),
            }
            .validate()
            .is_ok()
        );
        // NUL bytes can never enter the text column.
        assert!(
            UserProfileUpdate {
                name: Some("bad\0name".into()),
                image: None,
            }
            .validate()
            .is_err()
        );
    }
}
