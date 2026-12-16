//! Portable Technology provisioning input policy.
//!
//! Mirrors the retained TypeScript `provisioningInput` schema and the route's
//! retry/apply field parses exactly: defaults, bounds, uniqueness and the two
//! refinements. Nothing here reads a database, request or clock; the owner
//! service behind the HTTP backend re-checks scope, permission, fresh MFA and
//! the preview token inside its unit.
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;

pub const MAX_ID_CHARS: usize = 180;
pub const MAX_REASON_CHARS: usize = 1_000;
pub const MAX_EXCLUDE_CHARS: usize = 500;
pub const MAX_ENGAGEMENTS: usize = 100;
pub const MAX_EXCLUDE: usize = 100;
pub const MAX_REVOKE_IDS: usize = 100;
pub const APPLY_OPERATION: &str = "technology.provision.apply";
pub const RETRY_OPERATION: &str = "technology.provision.retry";

pub fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROVISIONING_REQUEST_INVALID",
        "Review the provisioning request and try again.",
    )
}

fn invalid<T>() -> Result<T, BusinessError> {
    Err(request_invalid())
}

fn valid_id(value: &Value) -> Result<String, BusinessError> {
    let text = value.as_str().ok_or_else(request_invalid)?;
    if text.is_empty() || text.chars().count() > MAX_ID_CHARS {
        return invalid();
    }
    Ok(text.to_owned())
}

fn int_positive(value: &Value) -> Result<i64, BusinessError> {
    let number = value.as_i64().ok_or_else(request_invalid)?;
    if number <= 0 || value.as_f64().is_none_or(|f| f != number as f64) {
        return invalid();
    }
    Ok(number)
}

fn int_value(value: &Value) -> Result<i64, BusinessError> {
    let number = value.as_i64().ok_or_else(request_invalid)?;
    if value.as_f64().is_none_or(|f| f != number as f64) {
        return invalid();
    }
    Ok(number)
}

fn id_list(value: &Value, min: usize, max: usize) -> Result<Vec<String>, BusinessError> {
    let items = value.as_array().ok_or_else(request_invalid)?;
    if items.len() < min || items.len() > max {
        return invalid();
    }
    items.iter().map(valid_id).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Position,
    Supplemental,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvisioningInput {
    pub engagement_ids: Vec<String>,
    pub source_kind: SourceKind,
    pub package_id: Option<String>,
    pub revision: Option<i64>,
    pub exclude: Vec<String>,
    pub valid_until: i64,
    pub restore_access: bool,
    pub revoke_only: bool,
    pub revoke_application_ids: Vec<String>,
    pub reason: String,
}

impl ProvisioningInput {
    /// zod `provisioningInput.parse`: unknown keys are stripped, listed
    /// defaults apply, then both refinements must hold.
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let object = raw.as_object().ok_or_else(request_invalid)?;
        let engagement_ids = id_list(
            object.get("engagementIds").ok_or_else(request_invalid)?,
            1,
            MAX_ENGAGEMENTS,
        )?;
        if engagement_ids.len()
            != engagement_ids
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
        {
            return invalid();
        }
        let source_kind = match object.get("sourceKind") {
            None => SourceKind::Position,
            Some(Value::String(text)) if text == "position" => SourceKind::Position,
            Some(Value::String(text)) if text == "supplemental" => SourceKind::Supplemental,
            Some(_) => return invalid(),
        };
        let package_id = match object.get("packageId") {
            None | Some(Value::Null) => None,
            Some(value) => Some(valid_id(value)?),
        };
        let revision = match object.get("revision") {
            None | Some(Value::Null) => None,
            Some(value) => Some(int_positive(value)?),
        };
        let exclude = match object.get("exclude") {
            None => Vec::new(),
            Some(value) => {
                let items = value.as_array().ok_or_else(request_invalid)?;
                if items.len() > MAX_EXCLUDE {
                    return invalid();
                }
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    let text = item.as_str().ok_or_else(request_invalid)?;
                    if text.is_empty() || text.chars().count() > MAX_EXCLUDE_CHARS {
                        return invalid();
                    }
                    out.push(text.to_owned());
                }
                out
            }
        };
        let valid_until = int_positive(object.get("validUntil").ok_or_else(request_invalid)?)?;
        let restore_access = match object.get("restoreAccess") {
            None => false,
            Some(value) => value.as_bool().ok_or_else(request_invalid)?,
        };
        let revoke_only = match object.get("revokeOnly") {
            None => false,
            Some(value) => value.as_bool().ok_or_else(request_invalid)?,
        };
        let revoke_application_ids = match object.get("revokeApplicationIds") {
            None => Vec::new(),
            Some(value) => id_list(value, 0, MAX_REVOKE_IDS)?,
        };
        let reason_raw = object
            .get("reason")
            .ok_or_else(request_invalid)?
            .as_str()
            .ok_or_else(request_invalid)?;
        let reason = reason_raw.trim().to_owned();
        if reason.chars().count() < 3 || reason.chars().count() > MAX_REASON_CHARS {
            return invalid();
        }
        if revoke_only && revoke_application_ids.is_empty() {
            return invalid();
        }
        if source_kind == SourceKind::Supplemental && (package_id.is_none() || revision.is_none()) {
            return invalid();
        }
        Ok(Self {
            engagement_ids,
            source_kind,
            package_id,
            revision,
            exclude,
            valid_until,
            restore_access,
            revoke_only,
            revoke_application_ids,
            reason,
        })
    }

    pub fn to_json(&self) -> Value {
        serde_json::json!({
            "engagementIds": self.engagement_ids,
            "sourceKind": match self.source_kind {
                SourceKind::Position => "position",
                SourceKind::Supplemental => "supplemental",
            },
            "packageId": self.package_id,
            "revision": self.revision,
            "exclude": self.exclude,
            "validUntil": self.valid_until,
            "restoreAccess": self.restore_access,
            "revokeOnly": self.revoke_only,
            "revokeApplicationIds": self.revoke_application_ids,
            "reason": self.reason,
        })
    }
}

/// Route retry parse: `z.string().parse(raw.id)` and
/// `z.number().int().parse(raw.expectedVersion)` — no positivity bound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetryInput {
    pub id: String,
    pub expected_version: i64,
}

impl RetryInput {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let object = raw.as_object().ok_or_else(request_invalid)?;
        let id = object
            .get("id")
            .ok_or_else(request_invalid)?
            .as_str()
            .ok_or_else(request_invalid)?
            .to_owned();
        let expected_version =
            int_value(object.get("expectedVersion").ok_or_else(request_invalid)?)?;
        Ok(Self {
            id,
            expected_version,
        })
    }
}

/// Reviewed apply: the provisioning input plus `z.string()` preview token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplyInput {
    pub input: ProvisioningInput,
    pub preview_token: String,
}

impl ApplyInput {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let input = ProvisioningInput::parse(raw)?;
        let preview_token = raw
            .as_object()
            .and_then(|object| object.get("previewToken"))
            .and_then(Value::as_str)
            .ok_or_else(request_invalid)?
            .to_owned();
        Ok(Self {
            input,
            preview_token,
        })
    }
}
