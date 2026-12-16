//! Files-owned finance-operations attachment policy and composition ports.
//!
//! Pure decisions live in `domain::finance_operations_policy`; owner fact
//! reads are the application ports below, supplied by composition on the
//! caller's connection. Nothing here grants authority by itself: each
//! port implementation must retain its owner's visibility witness and
//! bind `(target_id, company_id)`, and the caller must still validate
//! the registered Files policy entry. The Finance purchase witness
//! (`authorizeFinanceAttachmentPurchase` in TypeScript) remains
//! composition's responsibility.
//! `authorize_finance_operations_attachment_target` returns `Ok(None)`
//! outside this policy's registry so composition can fall through to the
//! next internal policy, exactly as in TypeScript.
pub use crate::application::finance_operations_policy::{
    CompanyProvisioningOwnerFactsPort, CompanyReleaseOwnerFactsPort, FinanceOperationsOwnerQuery,
    FinanceOwnerFactsPort, IamEvidenceOwnerFactsPort, OrganizationOwnerFactsPort,
    OvertimeFactsPort, PeopleProvisionOwnerFactsPort, PmsOwnerFactsPort, PosOwnerFactsPort,
    TimeEntryOwnerFactsPort, authorize_finance_operations_attachment_target,
    finance_operations_owner_query,
};
pub use crate::domain::finance_operations_policy::Operation as FinanceOperationsOperation;
pub use crate::domain::finance_operations_policy::{
    FORBIDDEN_ATTACHMENT_PURPOSE_KEYS, FinanceOperationsActor, FinanceOperationsOwnerFacts,
    FinanceOperationsPolicy, FinanceOperationsScope, FinanceOperationsTargetKind, FinanceRecord,
    IamEvidenceTarget, OvertimeFacts, PmsKindTarget, PosTarget, SANITIZED_EVIDENCE_TARGETS,
    assert_sanitized_evidence_metadata, company_provisioning_precheck, company_provisioning_scope,
    company_release_precheck, company_release_scope, finance_operations_policies, finance_precheck,
    finance_record, finance_required_permission, finance_scope, iam_evidence_precheck,
    iam_evidence_scope, organization_change_precheck, organization_change_scope,
    organization_node_precheck, organization_node_scope, overtime_scope, people_provision_precheck,
    people_provision_scope, pms_kind_precheck, pms_kind_scope, pms_kind_target,
    pms_property_precheck, pms_property_scope, pms_write_permission, pos_precheck, pos_scope,
    pos_target, requires_sanitized_evidence_attestation, target_kind, time_entry_scope,
};
