//! Pure DTOs, schema gates and error constructors for the directory
//! access writes D23-D27: `invitePerson`, `retryInvitationDelivery`,
//! `revokeInvitation`, `grantPersonAccess`, `revokePersonAccess`
//! (retained identity-access domain/application `account-access`).
//! No I/O here.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const OP_RESERVE: &str = "invitation.reserve";
pub const OP_RETRY: &str = "invitation.delivery.retry";
pub const OP_REVOKE_INVITATION: &str = "invitation.revoke";
pub const MAX_BODY: usize = 64 * 1024;

/// `businessRoles` keys (`platform-contracts/business-role-modules`).
pub const BUSINESS_ROLES: [&str; 36] = [
    "support_agent",
    "support_manager",
    "quality_inspector",
    "quality_manager",
    "legal_counsel",
    "legal_manager",
    "legal_requester",
    "executive_author",
    "pms_reservation",
    "pms_frontdesk",
    "pms_cashier",
    "pms_housekeeping",
    "pms_supervisor",
    "pms_maintenance",
    "pms_night_auditor",
    "pms_manager",
    "pos_cashier",
    "pos_server",
    "pos_kitchen",
    "pos_manager",
    "it_admin",
    "employee",
    "people_manager",
    "hr_admin",
    "payroll_preparer",
    "payroll_approver",
    "finance_preparer",
    "finance_approver",
    "treasury",
    "sales_operator",
    "sales_manager",
    "purchasing_operator",
    "purchasing_manager",
    "warehouse_manager",
    "operations_manager",
    "auditor",
];

/// Gateway-trusted actor for the directory-access gates.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DirectoryActor {
    pub holding_id: String,
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    /// `WorkContext.assignmentScope` as forwarded
    /// (`x-erpx-context-assignment-scope`); absent header derives
    /// from workspace ids (holding when neither is present).
    pub assignment_scope: String,
}

impl DirectoryActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

/// Parsed `grantSchema`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GrantInput {
    pub role: String,
    pub scope: String,
    pub expires_at: String,
}

/// `requested()` grant request handed to the IAM grant port.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GrantRequest {
    pub user_id: String,
    pub role_id: String,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
    pub valid_until: i64,
    pub reason: String,
}

/// `directoryPerson` fact projection (fields the gates read).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PersonFact {
    pub id: String,
    pub user_id: Option<String>,
    pub status: String,
    pub engagement_status: String,
    pub email: Option<String>,
    pub legal_name: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_DIRECTORY_ACCESS_UNAVAILABLE",
        "The native People Payroll directory service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_DIRECTORY_ACCESS_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

/// Fail-closed composition-port surface (IAM grant/revoke, fresh
/// MFA, invitation token secret, review proposal): the lead binds
/// the identity-access owners at mount time.
pub fn port_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "DIRECTORY_ACCESS_PORT_UNAVAILABLE",
        "The native directory access port is unavailable.",
    )
}

pub fn err(kind: FailureKind, code: &'static str, message: String) -> BusinessError {
    BusinessError::new(kind, code, Box::leak(message.into_boxed_str()))
}

pub fn validation(message: &'static str) -> BusinessError {
    invalid("VALIDATION_FAILED", message)
}

pub fn permission_required() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.".to_owned(),
    )
}

/// Retained `owner(actor)`: `requirePermission(actor,'iam.manage')`.
pub fn require_owner(actor: &DirectoryActor) -> Result<(), BusinessError> {
    if !actor.has("iam.manage") {
        return Err(permission_required());
    }
    Ok(())
}

pub fn valid_id(value: &str) -> bool {
    RecordId::new(value).is_ok()
        && !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

pub fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Retained IAM command key gate shape for `iam_receipts` writes
/// (8..=180 constrained keys as in sibling ledger slices).
pub fn valid_commit_key(key: &str) -> bool {
    (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
}

fn quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

pub fn sha256_hex(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// HMAC-SHA256 hex (invitation token:
/// `createHmac('sha256', BETTER_AUTH_SECRET).update('invitation:'+id)`).
pub fn hmac_sha256_hex(secret: &str, message: &str) -> String {
    let mut key_block = [0u8; 64];
    if secret.len() > 64 {
        let hashed = Sha256::digest(secret.as_bytes());
        key_block[..32].copy_from_slice(&hashed);
    } else {
        key_block[..secret.len()].copy_from_slice(secret.as_bytes());
    }
    let mut inner = Vec::with_capacity(64 + message.len());
    inner.extend(key_block.iter().map(|byte| byte ^ 0x36));
    inner.extend_from_slice(message.as_bytes());
    let inner_hash = Sha256::digest(&inner);
    let mut outer = Vec::with_capacity(64 + 32);
    outer.extend(key_block.iter().map(|byte| byte ^ 0x5c));
    outer.extend_from_slice(&inner_hash);
    let digest = Sha256::digest(&outer);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Strict ISO calendar date (`z.iso.date()` shape).
pub fn valid_iso_date(value: &str) -> bool {
    epoch_ms_of_date(value).is_some()
}

/// JS `Date.parse('YYYY-MM-DD')`: UTC-midnight epoch milliseconds.
pub fn epoch_ms_of_date(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let digits = |range: std::ops::Range<usize>| bytes[range].iter().all(|b| b.is_ascii_digit());
    if !digits(0..4) || !digits(5..7) || !digits(8..10) {
        return None;
    }
    let year: i64 = value[0..4].parse().ok()?;
    let month: u32 = value[5..7].parse().ok()?;
    let day: u32 = value[8..10].parse().ok()?;
    if !(1..=12).contains(&month) || day == 0 {
        return None;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap => 29,
        _ => 28,
    };
    if day > max_day {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400_000)
}

/// Civil-from-days inverse pair (Howard Hinnant's algorithms).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let mp = if month > 2 { month - 3 } else { month + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + (day - 1) as u64;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// Retained `assertGrantScope` (assignment-scope fence + placement
/// requirement) with the retained codes/messages.
pub fn assert_grant_scope(
    actor: &DirectoryActor,
    input: &GrantInput,
    person: &PersonFact,
) -> Result<(), BusinessError> {
    if (actor.assignment_scope == "branch" && input.scope == "holding")
        || (actor.assignment_scope == "department" && input.scope != "department")
    {
        return Err(err(
            FailureKind::Forbidden,
            "GRANT_SCOPE_FORBIDDEN",
            "The role must stay within your HR assignment scope.".to_owned(),
        ));
    }
    if (input.scope == "branch" && person.branch_id.is_none())
        || (input.scope == "department" && person.department_id.is_none())
    {
        return Err(err(
            FailureKind::InvalidInput,
            "PLACEMENT_REQUIRED",
            "Set the staff placement before granting this scope.".to_owned(),
        ));
    }
    Ok(())
}

/// Retained `requested()` mapping.
pub fn requested(
    person: &PersonFact,
    input: &GrantInput,
    user_id: &str,
    reason: &str,
) -> GrantRequest {
    let valid_until = epoch_ms_of_date(&input.expires_at).unwrap_or(0) + 86_400_000;
    GrantRequest {
        user_id: user_id.to_owned(),
        role_id: input.role.clone(),
        scope_kind: input.scope.clone(),
        scope_node_id: match input.scope.as_str() {
            "holding" => None,
            "branch" => person.branch_id.clone(),
            _ => person.department_id.clone(),
        },
        valid_until,
        reason: reason.to_owned(),
    }
}

/// JSON fingerprint of parsed `grantSchema` (zod order:
/// `role`, `scope`, `expiresAt`, as parsed — refine adds no keys).
pub fn grant_input_json(input: &GrantInput) -> String {
    format!(
        "{{\"role\":{},\"scope\":{},\"expiresAt\":{}}}",
        quoted(&input.role),
        quoted(&input.scope),
        quoted(&input.expires_at),
    )
}

/// Parse `grantSchema`: role enum, scope enum, ISO date, and the
/// `it_admin` holding-scope refine.
pub fn parse_grant(body: &Value) -> Result<GrantInput, BusinessError> {
    if !body.is_object() {
        return Err(validation("Expected object, received value."));
    }
    let role = body
        .get("role")
        .and_then(Value::as_str)
        .filter(|value| BUSINESS_ROLES.contains(value))
        .ok_or_else(|| validation("Invalid enum value."))?
        .to_owned();
    let scope = body
        .get("scope")
        .and_then(Value::as_str)
        .filter(|value| matches!(*value, "holding" | "branch" | "department"))
        .ok_or_else(|| validation("Invalid enum value."))?
        .to_owned();
    let expires_at = body
        .get("expiresAt")
        .and_then(Value::as_str)
        .filter(|value| valid_iso_date(value))
        .ok_or_else(|| validation("Invalid date."))?
        .to_owned();
    if role == "it_admin" && scope != "holding" {
        return Err(err(
            FailureKind::InvalidInput,
            "VALIDATION_FAILED",
            "IT administrators require company scope.".to_owned(),
        ));
    }
    Ok(GrantInput {
        role,
        scope,
        expires_at,
    })
}

/// Parse the revoke body `{assignmentId}` (handler inline schema).
pub fn parse_revoke_body(body: &Value) -> Result<String, BusinessError> {
    if !body.is_object() {
        return Err(validation("Expected object, received value."));
    }
    body.get("assignmentId")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .ok_or_else(|| validation("String is required."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_grant_schema_and_refine() {
        let input =
            parse_grant(&json!({"role": "employee", "scope": "branch", "expiresAt": "2026-06-01"}))
                .unwrap();
        assert_eq!(input.scope, "branch");
        assert!(
            parse_grant(&json!({"role": "it_admin", "scope": "branch", "expiresAt": "2026-06-01"}))
                .is_err()
        );
        assert!(
            parse_grant(&json!({"role": "nope", "scope": "holding", "expiresAt": "2026-06-01"}))
                .is_err()
        );
        assert!(
            parse_grant(
                &json!({"role": "employee", "scope": "holding", "expiresAt": "2026-02-30"})
            )
            .is_err()
        );
        // 2026-06-01 UTC midnight + 1 day (requested validUntil).
        assert_eq!(epoch_ms_of_date("2026-06-01"), Some(1_780_272_000_000));
    }

    #[test]
    fn hmac_matches_rfc4231_case1() {
        // RFC 4231 test case 1 key is 20 bytes of 0x0b (not valid
        // UTF-8 text); use the well-known "key"/fox vector instead.
        assert_eq!(
            hmac_sha256_hex("key", "The quick brown fox jumps over the lazy dog"),
            "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
        );
    }

    #[test]
    fn scope_assert_keeps_retained_codes() {
        let person = PersonFact {
            id: "person-1".into(),
            user_id: Some("u2".into()),
            status: "active".into(),
            engagement_status: "active".into(),
            email: Some("a@b.test".into()),
            legal_name: "A".into(),
            branch_id: None,
            department_id: None,
        };
        let actor = DirectoryActor {
            assignment_scope: "holding".into(),
            ..Default::default()
        };
        let input = GrantInput {
            role: "employee".into(),
            scope: "branch".into(),
            expires_at: "2026-06-01".into(),
        };
        let error = assert_grant_scope(&actor, &input, &person).unwrap_err();
        assert_eq!(error.code, "PLACEMENT_REQUIRED");
    }
}
