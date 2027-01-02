use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt;

pub const LIFETIME_MS: i64 = 12 * 60 * 60 * 1000;
pub const ABSOLUTE_LIFETIME_MS: i64 = 24 * 60 * 60 * 1000;
pub const UPDATE_AGE_MS: i64 = 30 * 60 * 1000;
pub const FRESH_AGE_MS: i64 = 24 * 60 * 60 * 1000;
pub const MAX_ROWS: usize = 2000;
pub const MAX_USER_AGENT_BYTES: usize = 1024;
pub const MAX_VERSION: i64 = 9_007_199_254_740_991;
pub const TOKEN_BYTES: usize = 32;

pub fn session_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "SESSION_NOT_FOUND",
        "Session not found.",
    )
}
pub fn session_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "SESSION_CHANGED",
        "The session changed. Reload before retrying.",
    )
}
pub fn session_invalid() -> BusinessError {
    BusinessError::invalid("SESSION_INVALID", "Review the session details and try again.")
}
pub fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SESSION_SOURCE_INVALID",
        "The session source is not available.",
    )
}
pub fn actor_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SESSION_ACTOR_INVALID",
        "Use a signed-in account.",
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionStatus {
    Active,
    Expired,
    Revoked,
}

impl SessionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Expired => "expired",
            Self::Revoked => "revoked",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionRow {
    pub id: String,
    pub user_id: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub expires_at: i64,
    pub absolute_expires_at: i64,
    pub revoked_at: Option<i64>,
    pub version: i64,
    pub user_agent: Option<String>,
}

#[derive(Clone, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    pub id: String,
    pub token: Option<String>,
    pub version: i64,
    pub created_at: i64,
    pub expires_at: i64,
    pub user_agent: Option<String>,
    pub status: &'static str,
    pub current: bool,
    pub fresh: bool,
    pub renewal_due: bool,
}

impl fmt::Debug for SessionView {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SessionView")
            .field("id", &self.id)
            .field("token", &self.token.as_ref().map(|_| "<redacted>"))
            .field("version", &self.version)
            .field("created_at", &self.created_at)
            .field("expires_at", &self.expires_at)
            .field("user_agent", &self.user_agent)
            .field("status", &self.status)
            .field("current", &self.current)
            .field("fresh", &self.fresh)
            .field("renewal_due", &self.renewal_due)
            .finish()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RevokePlan {
    pub id: String,
    pub user_id: String,
    pub version: i64,
    pub revoked_at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RenewPlan {
    pub id: String,
    pub user_id: String,
    pub expires_at: i64,
    pub updated_at: i64,
    pub version: i64,
}

pub fn effective_expiry(row: &SessionRow) -> i64 {
    row.expires_at.min(row.absolute_expires_at)
}

pub fn status(row: &SessionRow, now: i64) -> SessionStatus {
    if row.revoked_at.is_some() {
        SessionStatus::Revoked
    } else if effective_expiry(row) <= now {
        SessionStatus::Expired
    } else {
        SessionStatus::Active
    }
}

pub fn is_fresh(row: &SessionRow, now: i64) -> bool {
    row.created_at
        .checked_add(FRESH_AGE_MS)
        .is_some_and(|fresh_until| now < fresh_until)
}

pub fn renewal_due(row: &SessionRow, now: i64) -> bool {
    row.updated_at
        .checked_add(UPDATE_AGE_MS)
        .is_some_and(|threshold| now >= threshold)
}

pub fn renewed_expiry(now: i64, absolute_expires_at: i64) -> Option<i64> {
    let extended = now.checked_add(LIFETIME_MS)?;
    Some(extended.min(absolute_expires_at))
}

pub fn valid_id(value: &str) -> bool {
    value.len() == TOKEN_BYTES * 2
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub fn valid_token(value: &str) -> bool {
    valid_id(value)
}

pub fn digest_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"erpx-sessions-v1\0session\0");
    hasher.update(token.as_bytes());
    hex_encode(&hasher.finalize())
}

pub fn generate_token() -> Result<String, BusinessError> {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes).map_err(|_| source_invalid())?;
    Ok(hex_encode(&bytes))
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

pub fn validate_actor(user_id: &str) -> Result<String, BusinessError> {
    RecordId::new(user_id.to_owned())
        .map_err(|_| actor_invalid())
        .map(|value| value.as_str().to_owned())
}

pub fn validate_row(row: &SessionRow) -> Result<(), BusinessError> {
    if !valid_id(&row.id)
        || RecordId::new(row.user_id.clone()).is_err()
        || !(1..=MAX_VERSION).contains(&row.version)
        || row.created_at < 1
        || row.updated_at < 1
        || row.expires_at < 1
        || row.absolute_expires_at < 1
        || row
            .user_agent
            .as_ref()
            .is_some_and(|value| value.len() > MAX_USER_AGENT_BYTES)
    {
        return Err(session_invalid());
    }
    Ok(())
}

pub fn matches_presented(stored_id: &str, presented: &str) -> bool {
    stored_id == presented || stored_id == digest_token(presented)
}

pub fn view(row: &SessionRow, current_id: Option<&str>, now: i64) -> SessionView {
    SessionView {
        id: row.id.clone(),
        token: None,
        version: row.version,
        created_at: row.created_at,
        expires_at: effective_expiry(row),
        user_agent: row.user_agent.clone(),
        status: status(row, now).as_str(),
        current: current_id.is_some_and(|value| matches_presented(&row.id, value)),
        fresh: is_fresh(row, now),
        renewal_due: renewal_due(row, now),
    }
}

pub fn project(
    rows: &[SessionRow],
    current_id: Option<&str>,
    now: i64,
) -> Result<Vec<SessionView>, BusinessError> {
    let mut seen = BTreeSet::new();
    let mut active = Vec::new();
    for row in rows {
        validate_row(row)?;
        if !seen.insert(row.id.clone()) {
            return Err(source_invalid());
        }
        if status(row, now) == SessionStatus::Active {
            active.push(row);
        }
    }
    if active.len() > MAX_ROWS {
        return Err(source_invalid());
    }
    active.sort_by(|left, right| {
        right
            .created_at
            .cmp(&left.created_at)
            .then_with(|| left.id.cmp(&right.id))
    });
    Ok(active
        .into_iter()
        .map(|row| view(row, current_id, now))
        .collect())
}

fn next_version(row: &SessionRow) -> Result<i64, BusinessError> {
    row.version.checked_add(1).ok_or_else(session_changed)
}

pub fn plan_create(
    actor_user_id: &str,
    token: &str,
    user_agent: Option<String>,
    now: i64,
) -> Result<SessionRow, BusinessError> {
    let actor = validate_actor(actor_user_id)?;
    if !valid_token(token)
        || now < 1
        || user_agent
            .as_ref()
            .is_some_and(|value| value.len() > MAX_USER_AGENT_BYTES)
    {
        return Err(session_invalid());
    }
    let expires_at = now.checked_add(LIFETIME_MS).ok_or_else(session_invalid)?;
    let absolute_expires_at = now
        .checked_add(ABSOLUTE_LIFETIME_MS)
        .ok_or_else(session_invalid)?;
    let row = SessionRow {
        id: digest_token(token),
        user_id: actor,
        created_at: now,
        updated_at: now,
        expires_at,
        absolute_expires_at,
        revoked_at: None,
        version: 1,
        user_agent,
    };
    validate_row(&row)?;
    Ok(row)
}

pub fn plan_revoke(
    actor_user_id: &str,
    row: &SessionRow,
    expected_version: i64,
    now: i64,
) -> Result<RevokePlan, BusinessError> {
    let actor = validate_actor(actor_user_id)?;
    validate_row(row)?;
    if row.user_id != actor || !valid_id(&row.id) {
        return Err(session_not_found());
    }
    if expected_version != row.version || row.revoked_at.is_some() {
        return Err(session_changed());
    }
    Ok(RevokePlan {
        id: row.id.clone(),
        user_id: row.user_id.clone(),
        version: next_version(row)?,
        revoked_at: now,
    })
}

pub fn revoke_applied(row: &SessionRow, expected_version: i64) -> bool {
    row.revoked_at.is_some()
        && (expected_version == row.version
            || expected_version.checked_add(1) == Some(row.version))
}

pub fn plan_revoke_others(
    actor_user_id: &str,
    rows: &[SessionRow],
    current_id: &str,
    now: i64,
) -> Result<Vec<RevokePlan>, BusinessError> {
    let actor = validate_actor(actor_user_id)?;
    if !valid_id(current_id) {
        return Err(session_not_found());
    }
    let mut current_found = false;
    let mut plans = Vec::new();
    for row in rows {
        validate_row(row)?;
        if row.user_id != actor {
            continue;
        }
        if matches_presented(&row.id, current_id) && status(row, now) == SessionStatus::Active {
            current_found = true;
            continue;
        }
        if !matches_presented(&row.id, current_id) && status(row, now) == SessionStatus::Active {
            plans.push(RevokePlan {
                id: row.id.clone(),
                user_id: row.user_id.clone(),
                version: next_version(row).map_err(|_| source_invalid())?,
                revoked_at: now,
            });
        }
    }
    if !current_found {
        return Err(session_not_found());
    }
    plans.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(plans)
}

pub fn plan_renewal(row: &SessionRow, now: i64) -> Option<RenewPlan> {
    if validate_row(row).is_err() || status(row, now) != SessionStatus::Active {
        return None;
    }
    if !renewal_due(row, now) {
        return None;
    }
    let expires_at = renewed_expiry(now, row.absolute_expires_at)?;
    if expires_at <= now {
        return None;
    }
    Some(RenewPlan {
        id: row.id.clone(),
        user_id: row.user_id.clone(),
        expires_at,
        updated_at: now,
        version: row.version.checked_add(1)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_token_matches_known_answer() {
        assert_eq!(
            digest_token(&"a".repeat(64)),
            "04bcb3749c05b97f34565873e43c552ff248672c480476d6cde6bca24866ce26"
        );
    }

    #[test]
    fn view_debug_redacts_token() {
        let view = SessionView {
            id: "a".repeat(64),
            token: Some("b".repeat(64)),
            version: 1,
            created_at: 1,
            expires_at: 2,
            user_agent: None,
            status: "active",
            current: true,
            fresh: true,
            renewal_due: false,
        };
        let rendered = format!("{view:?}");
        assert!(!rendered.contains(&"b".repeat(64)));
        assert!(rendered.contains("<redacted>"));
    }

    #[test]
    fn digest_token_is_stable_labelled_and_not_the_token() {
        let token = "a".repeat(64);
        let digest = digest_token(&token);
        assert_eq!(digest, digest_token(&token));
        assert_ne!(digest, token);
        assert!(valid_id(&digest));
        assert!(valid_token(&token));
        assert!(!valid_token("s-1"));
        assert!(!valid_token(""));
        assert!(!valid_token(&"A".repeat(64)));
        assert!(!valid_token(&"a".repeat(63)));
        assert!(matches_presented(&digest, &token));
        assert!(matches_presented(&digest, &digest));
        assert!(!matches_presented(&digest, "s-1"));
    }

    #[test]
    fn generate_token_returns_fresh_valid_tokens() {
        let first = generate_token().unwrap();
        let second = generate_token().unwrap();
        assert!(valid_token(&first));
        assert!(valid_token(&second));
        assert_ne!(first, second);
    }
}
