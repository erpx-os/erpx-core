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

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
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
    let mut input = Vec::with_capacity(token.len() + 24);
    input.extend_from_slice(b"erpx-sessions-v1\0session\0");
    input.extend_from_slice(token.as_bytes());
    hex_encode(&sha256(&input))
}

pub fn generate_token() -> Result<String, BusinessError> {
    use std::io::Read;
    let mut bytes = [0u8; TOKEN_BYTES];
    std::fs::File::open("/dev/urandom")
        .map_err(|_| source_invalid())?
        .read_exact(&mut bytes)
        .map_err(|_| source_invalid())?;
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

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn sha256(input: &[u8]) -> [u8; 32] {
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(input.len() + 72);
    padded.extend_from_slice(input);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for index in 0..16 {
            w[index] = u32::from_be_bytes([
                chunk[index * 4],
                chunk[index * 4 + 1],
                chunk[index * 4 + 2],
                chunk[index * 4 + 3],
            ]);
        }
        for index in 16..64 {
            let s0 = w[index - 15].rotate_right(7) ^ w[index - 15].rotate_right(18) ^ (w[index - 15] >> 3);
            let s1 = w[index - 2].rotate_right(17) ^ w[index - 2].rotate_right(19) ^ (w[index - 2] >> 10);
            w[index] = w[index - 16]
                .wrapping_add(s0)
                .wrapping_add(w[index - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h) =
            (state[0], state[1], state[2], state[3], state[4], state[5], state[6], state[7]);
        for index in 0..64 {
            let sum1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choose = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(sum1)
                .wrapping_add(choose)
                .wrapping_add(SHA256_K[index])
                .wrapping_add(w[index]);
            let sum0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = sum0.wrapping_add(majority);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }
    let mut out = [0u8; 32];
    for (index, word) in state.iter().enumerate() {
        out[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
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
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            hex_encode(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex_encode(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex_encode(&sha256(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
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
