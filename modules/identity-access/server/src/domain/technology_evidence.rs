//! Portable System-evidence binding input policy for Technology.
//!
//! Mirrors the retained TypeScript `systemEvidenceInput` zod schema and
//! `systemEvidenceOwners` table in the Platform Administration owner
//! (`domain/system-evidence.ts`): strict object, positive expected
//! version, one to twenty non-empty attachment set ids, trimmed reason
//! of 3 to 2000 characters. Only the provisioning target is bound by
//! the Technology catch-all; the other two owners are recorded here so
//! the table stays byte-identical to the retained one. Scope, fresh
//! MFA and the command envelope stay with the caller.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

pub const OWNER_NOT_FOUND_CODE: &str = "SYSTEM_EVIDENCE_OWNER_NOT_FOUND";
pub const STALE_VERSION_CODE: &str = "STALE_VERSION";

/// Retained `systemEvidenceOwners` row for the provisioning target.
pub const PROVISIONING_TARGET_TYPE: &str = "people_provision_operation";
pub const PROVISIONING_PURPOSE: &str = "sanitized_provisioning_evidence";
pub const PROVISIONING_PERMISSION: &str = "iam.directory.apply";
pub const PROVISIONING_BINDING_TYPE: &str = "people_provision_operation_evidence";
pub const PROVISIONING_COMPONENT_REF: &str = "people_provision_operation:evidence";

pub fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "SYSTEM_EVIDENCE_REQUEST_INVALID",
        "Review the evidence request and try again.",
    )
}

pub fn owner_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        OWNER_NOT_FOUND_CODE,
        "The evidence owner is unavailable in this Company.",
    )
}

pub fn stale_version() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        STALE_VERSION_CODE,
        "Reload the owner before binding its sanitized evidence.",
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemEvidenceInput {
    pub expected_version: i64,
    pub attachment_set_ids: Vec<String>,
    pub reason: String,
}

impl SystemEvidenceInput {
    /// zod `systemEvidenceInput.parse` with `.strict()`: unknown keys
    /// are invalid (not stripped), `reason` is trimmed before bounds.
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let object = raw.as_object().ok_or_else(request_invalid)?;
        if object.keys().any(|key| {
            !matches!(
                key.as_str(),
                "expectedVersion" | "attachmentSetIds" | "reason"
            )
        }) {
            return Err(request_invalid());
        }
        let expected_version = object
            .get("expectedVersion")
            .and_then(Value::as_i64)
            .filter(|version| *version > 0)
            .ok_or_else(request_invalid)?;
        let sets = object
            .get("attachmentSetIds")
            .and_then(Value::as_array)
            .ok_or_else(request_invalid)?;
        if sets.is_empty() || sets.len() > 20 {
            return Err(request_invalid());
        }
        let mut attachment_set_ids = Vec::with_capacity(sets.len());
        for set in sets {
            let text = set
                .as_str()
                .filter(|text| !text.is_empty())
                .ok_or_else(request_invalid)?;
            attachment_set_ids.push(text.to_owned());
        }
        let reason_raw = object
            .get("reason")
            .and_then(Value::as_str)
            .ok_or_else(request_invalid)?;
        let reason = reason_raw.trim().to_owned();
        if reason.chars().count() < 3 || reason.chars().count() > 2000 {
            return Err(request_invalid());
        }
        Ok(Self {
            expected_version,
            attachment_set_ids,
            reason,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_retained_shape_and_trims_reason() {
        let input = SystemEvidenceInput::parse(&json!({
            "expectedVersion": 3,
            "attachmentSetIds": ["set-1", "set-2"],
            "reason": "  Sanitized screenshots  "
        }))
        .unwrap();
        assert_eq!(input.expected_version, 3);
        assert_eq!(input.attachment_set_ids, ["set-1", "set-2"]);
        assert_eq!(input.reason, "Sanitized screenshots");
    }

    #[test]
    fn rejects_unknown_keys_and_bounds() {
        for raw in [
            json!({"expectedVersion":1,"attachmentSetIds":["s"],"reason":"because","extra":1}),
            json!({"expectedVersion":0,"attachmentSetIds":["s"],"reason":"because"}),
            json!({"expectedVersion":1.5,"attachmentSetIds":["s"],"reason":"because"}),
            json!({"expectedVersion":1,"attachmentSetIds":[],"reason":"because"}),
            json!({"expectedVersion":1,"attachmentSetIds":[""],"reason":"because"}),
            json!({"expectedVersion":1,"attachmentSetIds":["s"],"reason":"ab"}),
            json!({"attachmentSetIds":["s"],"reason":"because"}),
        ] {
            assert_eq!(
                SystemEvidenceInput::parse(&raw).unwrap_err().code,
                "SYSTEM_EVIDENCE_REQUEST_INVALID",
                "{raw}"
            );
        }
        let many = (0..21).map(|i| json!(format!("s{i}"))).collect::<Vec<_>>();
        let raw = json!({"expectedVersion":1,"attachmentSetIds":many,"reason":"because"});
        assert!(SystemEvidenceInput::parse(&raw).is_err());
    }
}
