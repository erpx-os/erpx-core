//! Portable Technology overview assembly for the default workspace read.
//!
//! Mirrors the retained TypeScript `technologyData` mapping exactly: the
//! caller has already enforced Company scope and `iam.read`; this module
//! only folds the applied-package and provisioning-operation facts into the
//! `TechnologyData` reply. Package facts stay with the People Payroll owner
//! and operation facts with their existing read plans; nothing here reads a
//! database, request or clock, and no authority is minted here.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

/// Platform actors must use a Company workspace for the overview read
/// (TS `scope(actor, "iam.read")` after `assertCompanyScope`).
pub fn platform_scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_SCOPE_REQUIRED",
        "Use a Company workspace.",
    )
}

fn fact_invalid() -> BusinessError {
    BusinessError::invalid(
        "OVERVIEW_FACT_INVALID",
        "Technology overview facts were invalid.",
    )
}

/// TS mapping: every application row is spread unchanged except `scope`,
/// which is `JSON.parse`d when it arrives as a string and passed through
/// untouched otherwise (including absent). Operations pass through as-is.
/// An unparseable scope string fails the whole read, mirroring the throw
/// from `JSON.parse` in the retained service.
pub fn assemble_overview(
    applications: Vec<Value>,
    operations: Vec<Value>,
) -> Result<Value, BusinessError> {
    let mut rows = Vec::with_capacity(applications.len());
    for row in applications {
        let mut object = row.as_object().ok_or_else(fact_invalid)?.clone();
        if let Some(Value::String(text)) = object.get("scope") {
            let parsed: Value = serde_json::from_str(text).map_err(|_| fact_invalid())?;
            object.insert("scope".to_owned(), parsed);
            rows.push(Value::Object(object));
        } else {
            rows.push(Value::Object(object));
        }
    }
    Ok(serde_json::json!({
        "applications": rows,
        "operations": operations,
    }))
}
