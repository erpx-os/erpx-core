use erpx_client::wire::command_key;

use super::{js_trim, nonce_valid};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetentionPolicy {
    pub id: String,
    pub name: String,
    pub days: i64,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetentionAssignment {
    pub policy_id: String,
    pub policy_version: i64,
    pub eligible_at: i64,
    pub assigned_by: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DestructionRequest {
    pub id: String,
    pub policy_id: String,
    pub policy_version: i64,
    pub requested_by: String,
    pub approved_by: Option<String>,
    pub state: String,
    pub reason: String,
    pub created_at: i64,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetentionState {
    pub policies: Vec<RetentionPolicy>,
    pub assignment: Option<RetentionAssignment>,
    pub requests: Vec<DestructionRequest>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetentionReceipt {
    pub id: String,
    pub version: i64,
}

pub fn checked_retention_id(value: &str) -> Option<String> {
    let value = js_trim(value);
    if !value.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
    {
        Some(value.to_owned())
    } else {
        None
    }
}

pub fn retention_assignable(state: &str) -> bool {
    matches!(state, "archived" | "closed" | "completed" | "expired" | "terminated")
}

pub fn valid_decide_action(action: &str) -> bool {
    matches!(action, "approve" | "cancel" | "retry")
}

pub fn destruction_actionable(action: &str, state: &str) -> bool {
    match action {
        "approve" => state == "requested",
        "cancel" => matches!(state, "requested" | "approved" | "blocked" | "failed"),
        "retry" => matches!(state, "blocked" | "failed" | "executing"),
        _ => false,
    }
}

pub fn retention_assign_key(
    id: &str,
    expected_version: i64,
    policy_id: &str,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let policy_id = js_trim(policy_id);
    let reason = js_trim(reason);
    Some(command_key(
        "legal-retention-assign",
        &[nonce, id, &version, policy_id, reason],
    ))
}

pub fn retention_request_key(
    id: &str,
    expected_version: i64,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let reason = js_trim(reason);
    Some(command_key(
        "legal-retention-request",
        &[nonce, id, &version, reason],
    ))
}

pub fn retention_decide_key(
    id: &str,
    expected_version: i64,
    request_id: &str,
    action: &str,
    confirmation: &str,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) || !valid_decide_action(action) {
        return None;
    }
    let version = expected_version.to_string();
    let request_id = js_trim(request_id);
    let confirmation = js_trim(confirmation);
    let reason = js_trim(reason);
    let scope = match action {
        "approve" => "legal-retention-approve",
        "cancel" => "legal-retention-cancel",
        _ => "legal-retention-retry",
    };
    Some(command_key(
        scope,
        &[nonce, id, &version, request_id, action, confirmation, reason],
    ))
}

#[cfg(test)]
mod tests {
    use erpx_client::wire::valid_command_key;

    use super::*;

    #[test]
    fn retention_keys_gates_and_bounds() {
        assert_eq!(checked_retention_id(" pol1 ").as_deref(), Some("pol1"));
        assert!(checked_retention_id("").is_none());
        assert!(checked_retention_id(&"x".repeat(201)).is_none());
        assert!(checked_retention_id("p\u{0001}1").is_none());
        for state in ["archived", "closed", "completed", "expired", "terminated"] {
            assert!(retention_assignable(state), "{state}");
        }
        for state in ["draft", "active", "review", "approved"] {
            assert!(!retention_assignable(state), "{state}");
        }
        assert!(destruction_actionable("approve", "requested"));
        assert!(!destruction_actionable("approve", "approved"));
        assert!(destruction_actionable("cancel", "requested"));
        assert!(destruction_actionable("cancel", "approved"));
        assert!(!destruction_actionable("cancel", "executing"));
        assert!(!destruction_actionable("cancel", "completed"));
        assert!(destruction_actionable("retry", "blocked"));
        assert!(destruction_actionable("retry", "failed"));
        assert!(!destruction_actionable("retry", "requested"));
        assert!(!destruction_actionable("destroy", "requested"));
        assert!(valid_decide_action("approve"));
        assert!(!valid_decide_action("assign"));
        let nonce = "0123456789abcdef0123456789abcdef";
        let assign = retention_assign_key("m1", 4, "pol1", "Close file under policy.", nonce)
            .expect("assign key");
        let request =
            retention_request_key("m1", 4, "Retention elapsed.", nonce).expect("request key");
        let approve = retention_decide_key(
            "m1",
            4,
            "des1",
            "approve",
            "des1",
            "Reviewed and approved.",
            nonce,
        )
        .expect("approve key");
        assert!(valid_command_key(&assign));
        assert!(valid_command_key(&request));
        assert!(valid_command_key(&approve));
        assert_ne!(assign, request);
        assert_ne!(request, approve);
        assert_ne!(assign, approve);
        assert!(retention_assign_key("m1", 4, "pol1", "Close file under policy.", "short").is_none());
        assert!(retention_decide_key("m1", 4, "des1", "destroy", "", "Reviewed.", nonce).is_none());
    }
}
