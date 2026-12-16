//! Native Work Projection snapshot owner-source adapters.
pub use crate::adapters::work_snapshot_sources::{
    BenefitElectionWorkRow, CustomerDuplicateAuthority, LegalApprovalWorkRow,
    LegalAssignedTaskWorkRow, LegalWorkAuthority, LegalWorkRow, OrganizationChangeWorkRow,
    ProjectedWorkRow, QualityWorkAuthority, SupportAlertAuthority, SupportAlertWorkRow,
    approval_items, benefit_election_items, collaboration_action_items, customer_access_items,
    customer_access_json_items, customer_duplicate_items, field_financial_items,
    field_service_items, learning_assignment_items, legal_approval_items, legal_items,
    legal_task_items, legal_work_items, maintenance_items, marketing_candidate_items,
    operation_exception_items, organization_change_items, organization_workspace_change_items,
    preventive_plan_items, projected_work_items, quality_hold_items, support_alert_items,
    support_incident_items, support_policy_items, support_session_items, support_ticket_items,
};
