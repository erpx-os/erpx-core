use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde::Serialize;
use std::collections::BTreeSet;

pub const LIFETIME_MS: i64 = 12 * 60 * 60 * 1000;
pub const ABSOLUTE_LIFETIME_MS: i64 = 24 * 60 * 60 * 1000;
pub const UPDATE_AGE_MS: i64 = 30 * 60 * 1000;
pub const FRESH_AGE_MS: i64 = 24 * 60 * 60 * 1000;
pub const MAX_ROWS: usize = 2000;
pub const MAX_USER_AGENT_BYTES: usize = 1024;
pub const MAX_VERSION: i64 = 9_007_199_254_740_991;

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

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    pub id: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub user_agent: Option<String>,
    pub status: &'static str,
    pub current: bool,
    pub fresh: bool,
    pub renewal_due: bool,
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
    !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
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

pub fn view(row: &SessionRow, current_id: Option<&str>, now: i64) -> SessionView {
    SessionView {
        id: row.id.clone(),
        created_at: row.created_at,
        expires_at: effective_expiry(row),
        user_agent: row.user_agent.clone(),
        status: status(row, now).as_str(),
        current: current_id == Some(row.id.as_str()),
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
    session_id: &str,
    user_agent: Option<String>,
    now: i64,
) -> Result<SessionRow, BusinessError> {
    let actor = validate_actor(actor_user_id)?;
    if !valid_id(session_id)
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
        id: session_id.to_owned(),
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
        if row.id == current_id && status(row, now) == SessionStatus::Active {
            current_found = true;
            continue;
        }
        if row.id != current_id && status(row, now) == SessionStatus::Active {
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
        expires_at,
        updated_at: now,
        version: row.version.checked_add(1)?,
    })
}
