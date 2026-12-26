//! Pure request contract for the native stock-transit GET reads.
//!
//! Owns two operations mirroring the retained TypeScript
//! `listTransit`/`transitDetail` application reads: the holding-scoped list
//! and the scoped detail assembly. Company/branch scope arrives only via
//! headers and is bound as values; no predicate is interpolated into SQL.

use erpx_platform_runtime_server::public::http_support::serde_json::Value;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub const LIST_PATH: &str = "/api/v1/holdings/{holding_slug}/stock-transit";
pub const DETAIL_PATH: &str = "/api/v1/holdings/{holding_slug}/stock-transit/{id}";
/// List/scoped statements bind Company, branch, branch, branch (list) and
/// id, Company, branch, branch, branch (scoped), as the TS adapter did.
pub const LIST_VALUE_COUNT: usize = 4;
pub const DETAIL_VALUE_COUNT: usize = 5;

pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

pub fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_INVENTORY_TRANSIT_READ_UNAVAILABLE",
        "The native transport reader is unavailable.",
    )
}

/// TS `getTransit` miss after the scoped read.
pub fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "TRANSIT_NOT_FOUND",
        "Transport record not found in this scope.",
    )
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransitListRequest {
    pub company: String,
    pub branch: Option<String>,
}

impl TransitListRequest {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_id(&self.company) {
            return Err(invalid(
                "INVENTORY_TRANSIT_COMPANY_INVALID",
                "Use one bounded Company context.",
            ));
        }
        if self.branch.as_deref().is_some_and(|b| !valid_id(b)) {
            return Err(invalid(
                "INVENTORY_TRANSIT_BRANCH_INVALID",
                "Use one bounded branch scope.",
            ));
        }
        Ok(())
    }
    pub fn values(&self) -> Vec<Value> {
        let branch = opt(&self.branch);
        vec![
            Value::String(self.company.clone()),
            branch.clone(),
            branch.clone(),
            branch,
        ]
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransitDetailRequest {
    pub id: String,
    pub company: String,
    pub branch: Option<String>,
}

impl TransitDetailRequest {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_id(&self.id) {
            return Err(invalid(
                "INVENTORY_TRANSIT_ID_INVALID",
                "Use one bounded transport identity.",
            ));
        }
        TransitListRequest {
            company: self.company.clone(),
            branch: self.branch.clone(),
        }
        .validate()
    }
    /// Scoped binds first: id, Company, branch x3. Child reads bind only id.
    pub fn values(&self) -> Vec<Value> {
        let branch = opt(&self.branch);
        vec![
            Value::String(self.id.clone()),
            Value::String(self.company.clone()),
            branch.clone(),
            branch.clone(),
            branch,
        ]
    }
    pub fn child_values(&self) -> Vec<Value> {
        vec![Value::String(self.id.clone())]
    }
}

fn opt(branch: &Option<String>) -> Value {
    match branch {
        Some(b) => Value::String(b.clone()),
        None => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_identities_only() {
        assert!(valid_id("transit-1") && valid_slug("acme"));
        assert!(!valid_id("a b") && !valid_id("a'b") && !valid_slug("Acme"));
        assert!(!valid_id(&"x".repeat(201)));
    }

    #[test]
    fn list_values_keep_retained_bind_order() {
        let holding = TransitListRequest {
            company: "c1".into(),
            branch: None,
        };
        assert_eq!(holding.values().len(), LIST_VALUE_COUNT);
        assert!(holding.values()[1..].iter().all(|v| *v == Value::Null));
        let branch = TransitListRequest {
            company: "c1".into(),
            branch: Some("b1".into()),
        };
        assert!(
            branch.values()[1..]
                .iter()
                .all(|v| *v == Value::String("b1".into()))
        );
        assert!(
            TransitListRequest {
                company: String::new(),
                branch: None
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn detail_values_keep_scoped_then_child_binds() {
        let req = TransitDetailRequest {
            id: "t1".into(),
            company: "c1".into(),
            branch: Some("b1".into()),
        };
        let values = req.values();
        assert_eq!(values.len(), DETAIL_VALUE_COUNT);
        assert_eq!(values[0], Value::String("t1".into()));
        assert_eq!(values[1], Value::String("c1".into()));
        assert_eq!(req.child_values(), vec![Value::String("t1".into())]);
        assert!(
            TransitDetailRequest {
                id: "bad id".into(),
                company: "c1".into(),
                branch: None
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn not_found_matches_ts_code() {
        assert_eq!(not_found().code, "TRANSIT_NOT_FOUND");
        assert_eq!(not_found().kind, FailureKind::NotFound);
    }
}
