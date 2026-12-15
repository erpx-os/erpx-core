//! Pure Legal-scope rules for the release-acceptance writes.
//!
//! The Company release rows, gate reviews and command receipts stay owned by
//! platform-administration (`native_release_acceptance_write`); this module
//! owns only the Legal catch-all's two scope rules on top of the constants
//! already in `domain::auxiliary`: the submitted `scopeVersion` is forced to
//! the Legal scope, and a review/revoke target must be a Legal-scope release.
use crate::domain::auxiliary::LEGAL_RELEASE_SCOPE_VERSION;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

/// The retained handler spread `{ ...raw, scopeVersion: legalVersion }`
/// (route.ts:437): a client-supplied `scopeVersion` never survives, and a
/// non-object body passes through unchanged so the owner parser still
/// rejects it after its authority check, exactly as the zod schema did.
pub fn with_legal_scope(raw: &Value) -> Value {
    let Some(object) = raw.as_object() else {
        return raw.clone();
    };
    let mut object = object.clone();
    object.insert(
        "scopeVersion".to_owned(),
        Value::String(LEGAL_RELEASE_SCOPE_VERSION.to_owned()),
    );
    Value::Object(object)
}

/// Retained `releaseAcceptance(id)` refusal when no release row exists.
pub fn release_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "RELEASE_NOT_FOUND",
        "Release not found.",
    )
}

/// Retained catch-all refusal when the target release belongs to another
/// scope (route.ts:431-435), evaluated before any mutation.
pub fn legal_release_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "RELEASE_NOT_FOUND",
        "Legal release not found.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scope_is_forced_and_non_objects_pass_through() {
        let forced = with_legal_scope(
            &json!({"scopeVersion": "thai-hotel-v1-crm-analytics", "reason": "Ready."}),
        );
        assert_eq!(forced["scopeVersion"], "legal-th-operations-v1");
        assert_eq!(with_legal_scope(&json!(["x"])), json!(["x"]));
        assert_eq!(release_not_found().code, "RELEASE_NOT_FOUND");
        assert_eq!(
            legal_release_not_found().message,
            "Legal release not found."
        );
    }
}
