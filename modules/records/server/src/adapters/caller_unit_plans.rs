//! Native-owned closed caller-unit plans for the Records TypeScript tail.
//!
//! Four fixed statements remain outside the read-plan registry because their
//! callers must return a `SqlStatement` synchronously: the attachment owner CAS
//! version step and the three retained source locks. Their exact text lives in
//! this owner's JSON contract, bound into Rust with `include_str!` and imported
//! by the TypeScript adapter. Kinds are closed owner discriminators; no caller
//! supplies SQL or a relation name.
use serde::Deserialize;
use std::sync::OnceLock;

/// Native-owned Records caller-unit statement contract.
pub const RECORDS_CALLER_UNIT_PLANS_JSON: &str = include_str!("records-caller-unit-plans.json");

#[derive(Clone, Debug, Deserialize)]
pub struct RecordsCallerUnitPlans {
    #[serde(rename = "attachmentVersionStep")]
    pub attachment_version_step: String,
    #[serde(rename = "commerceOwnerSourceLock")]
    pub commerce_owner_source_lock: String,
    #[serde(rename = "legalRequestSourceLock")]
    pub legal_request_source_lock: String,
    #[serde(rename = "legalApprovalSourceLock")]
    pub legal_approval_source_lock: String,
}

static PLANS: OnceLock<RecordsCallerUnitPlans> = OnceLock::new();

pub fn records_caller_unit_plans() -> &'static RecordsCallerUnitPlans {
    PLANS.get_or_init(|| {
        serde_json::from_str(RECORDS_CALLER_UNIT_PLANS_JSON)
            .expect("records caller-unit SQL contract must be valid JSON")
    })
}

/// Closed statement kinds shared with the TypeScript `native-caller-unit` port.
pub const PLAN_ATTACHMENT_VERSION_STEP: &str = "attachmentVersionStep";
pub const PLAN_COMMERCE_OWNER_SOURCE_LOCK: &str = "commerceOwnerSourceLock";
pub const PLAN_LEGAL_REQUEST_SOURCE_LOCK: &str = "legalRequestSourceLock";
pub const PLAN_LEGAL_APPROVAL_SOURCE_LOCK: &str = "legalApprovalSourceLock";

/// Exact fixed statement of one closed caller-unit kind.
pub fn records_caller_unit_plan(kind: &str) -> Option<&'static str> {
    let plans = records_caller_unit_plans();
    match kind {
        PLAN_ATTACHMENT_VERSION_STEP => Some(&plans.attachment_version_step),
        PLAN_COMMERCE_OWNER_SOURCE_LOCK => Some(&plans.commerce_owner_source_lock),
        PLAN_LEGAL_REQUEST_SOURCE_LOCK => Some(&plans.legal_request_source_lock),
        PLAN_LEGAL_APPROVAL_SOURCE_LOCK => Some(&plans.legal_approval_source_lock),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: &str =
        "UPDATE employee_requests SET version=version+1,updated_at=? WHERE id=? AND version=?";
    const COMMERCE_LOCK: &str = "LOCK TABLE employee_requests IN SHARE ROW EXCLUSIVE MODE";
    const LEGAL_REQUEST_LOCK: &str =
        "LOCK TABLE employee_requests,employee_request_events IN SHARE ROW EXCLUSIVE MODE";
    const LEGAL_APPROVAL_LOCK: &str = "LOCK TABLE approval_instances,approval_steps,approval_decisions IN SHARE ROW EXCLUSIVE MODE";

    #[test]
    fn retired_caller_unit_plans_are_byte_identical_and_bound_in_order() {
        assert_eq!(
            records_caller_unit_plan(PLAN_ATTACHMENT_VERSION_STEP),
            Some(STEP)
        );
        assert_eq!(
            records_caller_unit_plan(PLAN_COMMERCE_OWNER_SOURCE_LOCK),
            Some(COMMERCE_LOCK)
        );
        assert_eq!(
            records_caller_unit_plan(PLAN_LEGAL_REQUEST_SOURCE_LOCK),
            Some(LEGAL_REQUEST_LOCK)
        );
        assert_eq!(
            records_caller_unit_plan(PLAN_LEGAL_APPROVAL_SOURCE_LOCK),
            Some(LEGAL_APPROVAL_LOCK)
        );
        assert_eq!(STEP.matches('?').count(), 3);
        assert_eq!(COMMERCE_LOCK.matches('?').count(), 0);
        assert_eq!(LEGAL_REQUEST_LOCK.matches('?').count(), 0);
        assert_eq!(LEGAL_APPROVAL_LOCK.matches('?').count(), 0);
        assert!(STEP.starts_with("UPDATE employee_requests SET version=version+1,updated_at=?"));
        assert!(STEP.ends_with(" WHERE id=? AND version=?"));
        for lock in [COMMERCE_LOCK, LEGAL_REQUEST_LOCK, LEGAL_APPROVAL_LOCK] {
            assert!(lock.starts_with("LOCK TABLE "));
            assert!(lock.ends_with(" IN SHARE ROW EXCLUSIVE MODE"));
        }
    }

    #[test]
    fn contract_is_one_cas_update_and_three_locks_without_other_tokens() {
        let plans = records_caller_unit_plans();
        assert_eq!(plans.attachment_version_step, STEP);
        assert_eq!(plans.commerce_owner_source_lock, COMMERCE_LOCK);
        assert_eq!(plans.legal_request_source_lock, LEGAL_REQUEST_LOCK);
        assert_eq!(plans.legal_approval_source_lock, LEGAL_APPROVAL_LOCK);
        for name in [
            "\"attachmentVersionStep\"",
            "\"commerceOwnerSourceLock\"",
            "\"legalRequestSourceLock\"",
            "\"legalApprovalSourceLock\"",
        ] {
            assert_eq!(RECORDS_CALLER_UNIT_PLANS_JSON.matches(name).count(), 1);
        }
        assert!(!RECORDS_CALLER_UNIT_PLANS_JSON.contains(';'));
        assert!(!RECORDS_CALLER_UNIT_PLANS_JSON.contains("DELETE"));
        assert!(!RECORDS_CALLER_UNIT_PLANS_JSON.contains("INSERT"));
        assert!(!RECORDS_CALLER_UNIT_PLANS_JSON.contains("FOR UPDATE"));
        assert!(!RECORDS_CALLER_UNIT_PLANS_JSON.contains("FOR SHARE"));
        assert!(!RECORDS_CALLER_UNIT_PLANS_JSON.contains("PG_ADVISORY"));
    }

    #[test]
    fn kind_discriminator_is_closed_and_never_accepts_caller_sql() {
        assert_eq!(records_caller_unit_plan("employee_requests"), None);
        assert_eq!(
            records_caller_unit_plan("attachmentVersionStep SET state='x'"),
            None
        );
        assert_eq!(records_caller_unit_plan(""), None);
    }
}
