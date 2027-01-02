//! Native-owned Learning caller-unit plan registry.
//!
//! Fixed reads, guards, locks and version steps formerly composed in the
//! TypeScript Learning adapters live in `learning-plan-sources.json`, bound
//! here with `include_str!`. The TypeScript bridge selects an allow-listed
//! kind and executes the returned statement on the caller's already-open
//! unit, so transaction scope, lock order and result shape stay caller-owned.
//! No caller supplies SQL, a relation name or a predicate.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub const LEARNING_PLAN_SOURCES_JSON: &str = include_str!("../adapters/learning-plan-sources.json");

#[derive(Debug, Deserialize)]
struct PlanSources {
    #[serde(flatten)]
    statements: BTreeMap<String, String>,
}

static SOURCES: OnceLock<PlanSources> = OnceLock::new();

fn sources() -> &'static PlanSources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(LEARNING_PLAN_SOURCES_JSON)
            .expect("learning plan SQL contract must be valid JSON")
    })
}

/// Resolve one allow-listed owner statement by kind.
pub fn statement(kind: &str) -> Option<&'static str> {
    sources().statements.get(kind).map(String::as_str)
}

/// Exact positional bind count for an owner statement.
pub fn bind_count(sql: &str) -> usize {
    sql.matches('?').count()
}

/// Resolve one allow-listed owner read kind.
pub fn read_statement(kind: &str) -> Option<&'static str> {
    kind.strip_prefix("learning_rd_")?;
    statement(kind)
}

/// Resolve one allow-listed owner guard kind.
pub fn guard_statement(kind: &str) -> Option<&'static str> {
    kind.strip_prefix("learning_guard_")?;
    statement(kind)
}

/// Resolve one allow-listed owner lock kind.
pub fn lock_statement(kind: &str) -> Option<&'static str> {
    kind.strip_prefix("learning_lock_")?;
    statement(kind)
}

/// Resolve one allow-listed owner write kind.
pub fn write_statement(kind: &str) -> Option<&'static str> {
    kind.strip_prefix("learning_wr_")?;
    statement(kind)
}

pub const LEARNING_RD_ATTACHMENT_PURCHASE_COURSE_SOURCE: &str = "learning_rd_attachment_purchase_course_source";
pub const LEARNING_RD_ATTACHMENT_PURCHASE_ASSIGNMENT_SOURCE: &str = "learning_rd_attachment_purchase_assignment_source";
pub const LEARNING_RD_ATTACHMENT_PURCHASE_ASSIGNMENT_SOURCE_OWNED: &str = "learning_rd_attachment_purchase_assignment_source_owned";
pub const LEARNING_GUARD_ATTACHMENT_PURCHASE_COURSE_SOURCE: &str = "learning_guard_attachment_purchase_course_source";
pub const LEARNING_GUARD_ATTACHMENT_PURCHASE_ASSIGNMENT_SOURCE: &str = "learning_guard_attachment_purchase_assignment_source";
pub const LEARNING_GUARD_ATTACHMENT_PURCHASE_ASSIGNMENT_SOURCE_OWNED: &str = "learning_guard_attachment_purchase_assignment_source_owned";
pub const LEARNING_RD_ATTACHMENT_READ_IMAGE: &str = "learning_rd_attachment_read_image";
pub const LEARNING_RD_SENSITIVE_LEARNING_COURSE: &str = "learning_rd_sensitive_learning_course";
pub const LEARNING_RD_SENSITIVE_LEARNING_ASSIGNMENT: &str = "learning_rd_sensitive_learning_assignment";
pub const LEARNING_GUARD_SENSITIVE_ATTACHMENT_COURSE_VERSION: &str = "learning_guard_sensitive_attachment_course_version";
pub const LEARNING_WR_SENSITIVE_ATTACHMENT_COURSE_VERSION: &str = "learning_wr_sensitive_attachment_course_version";
pub const LEARNING_GUARD_SENSITIVE_ATTACHMENT_ASSIGNMENT_VERSION: &str = "learning_guard_sensitive_attachment_assignment_version";
pub const LEARNING_WR_SENSITIVE_ATTACHMENT_ASSIGNMENT_VERSION: &str = "learning_wr_sensitive_attachment_assignment_version";
pub const LEARNING_LOCK_BENEFIT_ELIGIBILITY_SOURCES: &str = "learning_lock_benefit_eligibility_sources";
pub const LEARNING_RD_BENEFIT_ELIGIBILITY_WITNESS: &str = "learning_rd_benefit_eligibility_witness";
pub const LEARNING_LOCK_BENEFIT_ELIGIBILITY_SETTLEMENT: &str = "learning_lock_benefit_eligibility_settlement";
pub const LEARNING_RD_ASSIGNMENT_COMMAND_WITNESS: &str = "learning_rd_assignment_command_witness";
pub const LEARNING_RD_LEARNER_REFERENCE_COURSE: &str = "learning_rd_learner_reference_course";
pub const LEARNING_RD_LEARNER_REFERENCE_ASSIGNMENTS: &str = "learning_rd_learner_reference_assignments";
pub const LEARNING_RD_ASSIGNMENT_REFERENCE_SOURCE: &str = "learning_rd_assignment_reference_source";
pub const LEARNING_RD_ASSIGNMENT_REQUIRED_FOR: &str = "learning_rd_assignment_required_for";
pub const LEARNING_RD_METRIC_CURRENT_ASSIGNMENT: &str = "learning_rd_metric_current_assignment";
pub const LEARNING_LOCK_PACKAGE_OBLIGATION_SOURCES: &str = "learning_lock_package_obligation_sources";
pub const LEARNING_RD_PACKAGE_OBLIGATIONS: &str = "learning_rd_package_obligations";
pub const LEARNING_LOCK_PEOPLE_EVALUATION_SOURCES: &str = "learning_lock_people_evaluation_sources";
pub const LEARNING_RD_PURCHASE_TARGET_COURSE: &str = "learning_rd_purchase_target_course";
pub const LEARNING_RD_PURCHASE_TARGET_ASSIGNMENT: &str = "learning_rd_purchase_target_assignment";
pub const LEARNING_RD_PURCHASE_TARGET_CERTIFICATE: &str = "learning_rd_purchase_target_certificate";
pub const LEARNING_LOCK_PURCHASE_SOURCES: &str = "learning_lock_purchase_sources";
pub const LEARNING_RD_PURCHASE_READ_WITNESS: &str = "learning_rd_purchase_read_witness";
pub const LEARNING_RD_COMMAND_RECEIPT_OPERATION: &str = "learning_rd_command_receipt_operation";
pub const LEARNING_RD_NATIVE_SOURCE_IDENTITY: &str = "learning_rd_native_source_identity";
pub const LEARNING_LOCK_ATTACHMENT_PURCHASE_SOURCES: &str = "learning_lock_attachment_purchase_sources";
pub const LEARNING_LOCK_ATTACHMENT_READ_SOURCES: &str = "learning_lock_attachment_read_sources";
pub const LEARNING_RD_PEOPLE_EVALUATION_IMAGE_OPEN: &str = "learning_rd_people_evaluation_image_open";
pub const LEARNING_RD_PEOPLE_EVALUATION_IMAGE_ENFORCED_PERMITTED: &str = "learning_rd_people_evaluation_image_enforced_permitted";
pub const LEARNING_RD_PEOPLE_EVALUATION_IMAGE_ENFORCED_DENIED: &str = "learning_rd_people_evaluation_image_enforced_denied";
pub const LEARNING_RD_PEOPLE_EVALUATION_ROWS_OPEN: &str = "learning_rd_people_evaluation_rows_open";
pub const LEARNING_RD_PEOPLE_EVALUATION_ROWS_ENFORCED_PERMITTED: &str = "learning_rd_people_evaluation_rows_enforced_permitted";
pub const LEARNING_RD_PEOPLE_EVALUATION_ROWS_ENFORCED_DENIED: &str = "learning_rd_people_evaluation_rows_enforced_denied";
pub const LEARNING_RD_RECORD_READ_DEV_PERMITTED: &str = "learning_rd_record_read_dev_permitted";
pub const LEARNING_RD_RECORD_READ_DEV_DENIED: &str = "learning_rd_record_read_dev_denied";
pub const LEARNING_RD_RECORD_READ_PROD_PERMITTED: &str = "learning_rd_record_read_prod_permitted";
pub const LEARNING_RD_RECORD_READ_PROD_DENIED: &str = "learning_rd_record_read_prod_denied";
pub const LEARNING_RD_CURRENT_ASSIGNMENT_RECORDS_READ: &str = "learning_rd_current_assignment_records_read";
pub const LEARNING_RD_CURRENT_ASSIGNMENT_RECORDS_WRITE: &str = "learning_rd_current_assignment_records_write";
pub const LEARNING_RD_CURRENT_ASSIGNMENT_RECORDS_REVIEW: &str = "learning_rd_current_assignment_records_review";

pub const LEARNING_RD_ATTACHMENT_CURRENT_PLAIN: &str = "learning_rd_attachment_current_plain";
pub const LEARNING_RD_ATTACHMENT_CURRENT_HR: &str = "learning_rd_attachment_current_hr";
pub const LEARNING_RD_ATTACHMENT_CURRENT_AUTHORITY: &str = "learning_rd_attachment_current_authority";
pub const LEARNING_RD_ATTACHMENT_CURRENT_AUTHORITY_HR: &str = "learning_rd_attachment_current_authority_hr";

// Executive metric breakdown reads (misc9 census: metric x source mode x
// collapsed label; enforced-prod is the fixed FALSE scheduled render).
pub const LEARNING_RD_EXEC_METRIC_COMPLETIONS_OPEN_BRANCH: &str = "learning_rd_exec_metric_completions_open_branch";
pub const LEARNING_RD_EXEC_METRIC_COMPLETIONS_OPEN_DEPARTMENT: &str = "learning_rd_exec_metric_completions_open_department";
pub const LEARNING_RD_EXEC_METRIC_COMPLETIONS_OPEN_MONTH: &str = "learning_rd_exec_metric_completions_open_month";
pub const LEARNING_RD_EXEC_METRIC_COMPLETIONS_ENFORCED_BRANCH: &str = "learning_rd_exec_metric_completions_enforced_branch";
pub const LEARNING_RD_EXEC_METRIC_COMPLETIONS_ENFORCED_DEPARTMENT: &str = "learning_rd_exec_metric_completions_enforced_department";
pub const LEARNING_RD_EXEC_METRIC_COMPLETIONS_ENFORCED_MONTH: &str = "learning_rd_exec_metric_completions_enforced_month";
pub const LEARNING_RD_EXEC_METRIC_COMPLETIONS_ENFORCED_PROD_BRANCH: &str = "learning_rd_exec_metric_completions_enforced_prod_branch";
pub const LEARNING_RD_EXEC_METRIC_COMPLETIONS_ENFORCED_PROD_DEPARTMENT: &str = "learning_rd_exec_metric_completions_enforced_prod_department";
pub const LEARNING_RD_EXEC_METRIC_COMPLETIONS_ENFORCED_PROD_MONTH: &str = "learning_rd_exec_metric_completions_enforced_prod_month";
pub const LEARNING_RD_EXEC_METRIC_OVERDUE_OPEN_STATUS: &str = "learning_rd_exec_metric_overdue_open_status";
pub const LEARNING_RD_EXEC_METRIC_OVERDUE_OPEN_BRANCH: &str = "learning_rd_exec_metric_overdue_open_branch";
pub const LEARNING_RD_EXEC_METRIC_OVERDUE_OPEN_DEPARTMENT: &str = "learning_rd_exec_metric_overdue_open_department";
pub const LEARNING_RD_EXEC_METRIC_OVERDUE_OPEN_TITLE: &str = "learning_rd_exec_metric_overdue_open_title";
pub const LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_STATUS: &str = "learning_rd_exec_metric_overdue_enforced_status";
pub const LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_BRANCH: &str = "learning_rd_exec_metric_overdue_enforced_branch";
pub const LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_DEPARTMENT: &str = "learning_rd_exec_metric_overdue_enforced_department";
pub const LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_TITLE: &str = "learning_rd_exec_metric_overdue_enforced_title";
pub const LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_PROD_STATUS: &str = "learning_rd_exec_metric_overdue_enforced_prod_status";
pub const LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_PROD_BRANCH: &str = "learning_rd_exec_metric_overdue_enforced_prod_branch";
pub const LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_PROD_DEPARTMENT: &str = "learning_rd_exec_metric_overdue_enforced_prod_department";
pub const LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_PROD_TITLE: &str = "learning_rd_exec_metric_overdue_enforced_prod_title";

// People-evaluation enforced production renders: the fixed FALSE scheduled
// segment (production, no engineering context, learning outside the pilot
// release scope). Dynamic engineering/rollout renders use the
// scheduled-template kinds below; no TS fallback remains.
pub const LEARNING_RD_PEOPLE_EVALUATION_IMAGE_ENFORCED_PROD_PERMITTED: &str = "learning_rd_people_evaluation_image_enforced_prod_permitted";
pub const LEARNING_RD_PEOPLE_EVALUATION_IMAGE_ENFORCED_PROD_DENIED: &str = "learning_rd_people_evaluation_image_enforced_prod_denied";
pub const LEARNING_RD_PEOPLE_EVALUATION_ROWS_ENFORCED_PROD_PERMITTED: &str = "learning_rd_people_evaluation_rows_enforced_prod_permitted";
pub const LEARNING_RD_PEOPLE_EVALUATION_ROWS_ENFORCED_PROD_DENIED: &str = "learning_rd_people_evaluation_rows_enforced_prod_denied";

// People-evaluation scheduled-template kinds: one template per site x
// permitted/denied carrying a single __LEARNING_SCHEDULED__ slot, shared
// by the eng kind (trailing validated segment) and built kind (segment
// constructed from the compiled artifact).
pub const LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_ENG_PERMITTED: &str = "learning_rd_people_evaluation_image_scheduled_eng_permitted";
pub const LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_ENG_DENIED: &str = "learning_rd_people_evaluation_image_scheduled_eng_denied";
pub const LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_BUILT_PERMITTED: &str = "learning_rd_people_evaluation_image_scheduled_built_permitted";
pub const LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_BUILT_DENIED: &str = "learning_rd_people_evaluation_image_scheduled_built_denied";
pub const LEARNING_RD_PEOPLE_EVALUATION_ROWS_SCHEDULED_ENG_PERMITTED: &str = "learning_rd_people_evaluation_rows_scheduled_eng_permitted";
pub const LEARNING_RD_PEOPLE_EVALUATION_ROWS_SCHEDULED_ENG_DENIED: &str = "learning_rd_people_evaluation_rows_scheduled_eng_denied";
pub const LEARNING_RD_PEOPLE_EVALUATION_ROWS_SCHEDULED_BUILT_PERMITTED: &str = "learning_rd_people_evaluation_rows_scheduled_built_permitted";
pub const LEARNING_RD_PEOPLE_EVALUATION_ROWS_SCHEDULED_BUILT_DENIED: &str = "learning_rd_people_evaluation_rows_scheduled_built_denied";

// Executive-metric and record-read scheduled-template kinds: enforced
// templates carrying a single __LEARNING_SCHEDULED__ slot. Record-read is
// eng-only (learning is outside the pilot release scope); executive-metric
// also carries built kinds sharing the eng templates, segment constructed
// from the compiled artifact and failing closed while unbuilt.
pub const LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_ENG_BRANCH: &str = "learning_rd_exec_metric_completions_scheduled_eng_branch";
pub const LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_ENG_DEPARTMENT: &str = "learning_rd_exec_metric_completions_scheduled_eng_department";
pub const LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_ENG_MONTH: &str = "learning_rd_exec_metric_completions_scheduled_eng_month";
pub const LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_ENG_STATUS: &str = "learning_rd_exec_metric_overdue_scheduled_eng_status";
pub const LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_ENG_BRANCH: &str = "learning_rd_exec_metric_overdue_scheduled_eng_branch";
pub const LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_ENG_DEPARTMENT: &str = "learning_rd_exec_metric_overdue_scheduled_eng_department";
pub const LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_ENG_TITLE: &str = "learning_rd_exec_metric_overdue_scheduled_eng_title";
pub const LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_BUILT_BRANCH: &str = "learning_rd_exec_metric_completions_scheduled_built_branch";
pub const LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_BUILT_DEPARTMENT: &str = "learning_rd_exec_metric_completions_scheduled_built_department";
pub const LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_BUILT_MONTH: &str = "learning_rd_exec_metric_completions_scheduled_built_month";
pub const LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_BUILT_STATUS: &str = "learning_rd_exec_metric_overdue_scheduled_built_status";
pub const LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_BUILT_BRANCH: &str = "learning_rd_exec_metric_overdue_scheduled_built_branch";
pub const LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_BUILT_DEPARTMENT: &str = "learning_rd_exec_metric_overdue_scheduled_built_department";
pub const LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_BUILT_TITLE: &str = "learning_rd_exec_metric_overdue_scheduled_built_title";
pub const LEARNING_RD_RECORD_READ_SCHEDULED_ENG_PERMITTED: &str = "learning_rd_record_read_scheduled_eng_permitted";
pub const LEARNING_RD_RECORD_READ_SCHEDULED_ENG_DENIED: &str = "learning_rd_record_read_scheduled_eng_denied";
pub const LEARNING_RD_CURRENT_ASSIGNMENT_RECORDS_ANY_PERMISSION: &str = "learning_rd_current_assignment_records_any_permission";

const KINDS: &[&str] = &[
    LEARNING_RD_ATTACHMENT_PURCHASE_COURSE_SOURCE,
    LEARNING_RD_ATTACHMENT_PURCHASE_ASSIGNMENT_SOURCE,
    LEARNING_RD_ATTACHMENT_PURCHASE_ASSIGNMENT_SOURCE_OWNED,
    LEARNING_GUARD_ATTACHMENT_PURCHASE_COURSE_SOURCE,
    LEARNING_GUARD_ATTACHMENT_PURCHASE_ASSIGNMENT_SOURCE,
    LEARNING_GUARD_ATTACHMENT_PURCHASE_ASSIGNMENT_SOURCE_OWNED,
    LEARNING_RD_ATTACHMENT_READ_IMAGE,
    LEARNING_RD_SENSITIVE_LEARNING_COURSE,
    LEARNING_RD_SENSITIVE_LEARNING_ASSIGNMENT,
    LEARNING_GUARD_SENSITIVE_ATTACHMENT_COURSE_VERSION,
    LEARNING_WR_SENSITIVE_ATTACHMENT_COURSE_VERSION,
    LEARNING_GUARD_SENSITIVE_ATTACHMENT_ASSIGNMENT_VERSION,
    LEARNING_WR_SENSITIVE_ATTACHMENT_ASSIGNMENT_VERSION,
    LEARNING_LOCK_BENEFIT_ELIGIBILITY_SOURCES,
    LEARNING_RD_BENEFIT_ELIGIBILITY_WITNESS,
    LEARNING_LOCK_BENEFIT_ELIGIBILITY_SETTLEMENT,
    LEARNING_RD_ASSIGNMENT_COMMAND_WITNESS,
    LEARNING_RD_LEARNER_REFERENCE_COURSE,
    LEARNING_RD_LEARNER_REFERENCE_ASSIGNMENTS,
    LEARNING_RD_ASSIGNMENT_REFERENCE_SOURCE,
    LEARNING_RD_ASSIGNMENT_REQUIRED_FOR,
    LEARNING_RD_METRIC_CURRENT_ASSIGNMENT,
    LEARNING_LOCK_PACKAGE_OBLIGATION_SOURCES,
    LEARNING_RD_PACKAGE_OBLIGATIONS,
    LEARNING_LOCK_PEOPLE_EVALUATION_SOURCES,
    LEARNING_RD_PURCHASE_TARGET_COURSE,
    LEARNING_RD_PURCHASE_TARGET_ASSIGNMENT,
    LEARNING_RD_PURCHASE_TARGET_CERTIFICATE,
    LEARNING_LOCK_PURCHASE_SOURCES,
    LEARNING_RD_PURCHASE_READ_WITNESS,
    LEARNING_RD_COMMAND_RECEIPT_OPERATION,
    LEARNING_RD_NATIVE_SOURCE_IDENTITY,
    LEARNING_LOCK_ATTACHMENT_PURCHASE_SOURCES,
    LEARNING_LOCK_ATTACHMENT_READ_SOURCES,
    LEARNING_RD_PEOPLE_EVALUATION_IMAGE_OPEN,
    LEARNING_RD_PEOPLE_EVALUATION_IMAGE_ENFORCED_PERMITTED,
    LEARNING_RD_PEOPLE_EVALUATION_IMAGE_ENFORCED_DENIED,
    LEARNING_RD_PEOPLE_EVALUATION_ROWS_OPEN,
    LEARNING_RD_PEOPLE_EVALUATION_ROWS_ENFORCED_PERMITTED,
    LEARNING_RD_PEOPLE_EVALUATION_ROWS_ENFORCED_DENIED,
    LEARNING_RD_RECORD_READ_DEV_PERMITTED,
    LEARNING_RD_RECORD_READ_DEV_DENIED,
    LEARNING_RD_RECORD_READ_PROD_PERMITTED,
    LEARNING_RD_RECORD_READ_PROD_DENIED,
    LEARNING_RD_CURRENT_ASSIGNMENT_RECORDS_READ,
    LEARNING_RD_CURRENT_ASSIGNMENT_RECORDS_WRITE,
    LEARNING_RD_CURRENT_ASSIGNMENT_RECORDS_REVIEW,
    LEARNING_RD_ATTACHMENT_CURRENT_PLAIN,
    LEARNING_RD_ATTACHMENT_CURRENT_HR,
    LEARNING_RD_ATTACHMENT_CURRENT_AUTHORITY,
    LEARNING_RD_ATTACHMENT_CURRENT_AUTHORITY_HR,
    LEARNING_RD_EXEC_METRIC_COMPLETIONS_OPEN_BRANCH,
    LEARNING_RD_EXEC_METRIC_COMPLETIONS_OPEN_DEPARTMENT,
    LEARNING_RD_EXEC_METRIC_COMPLETIONS_OPEN_MONTH,
    LEARNING_RD_EXEC_METRIC_COMPLETIONS_ENFORCED_BRANCH,
    LEARNING_RD_EXEC_METRIC_COMPLETIONS_ENFORCED_DEPARTMENT,
    LEARNING_RD_EXEC_METRIC_COMPLETIONS_ENFORCED_MONTH,
    LEARNING_RD_EXEC_METRIC_COMPLETIONS_ENFORCED_PROD_BRANCH,
    LEARNING_RD_EXEC_METRIC_COMPLETIONS_ENFORCED_PROD_DEPARTMENT,
    LEARNING_RD_EXEC_METRIC_COMPLETIONS_ENFORCED_PROD_MONTH,
    LEARNING_RD_EXEC_METRIC_OVERDUE_OPEN_STATUS,
    LEARNING_RD_EXEC_METRIC_OVERDUE_OPEN_BRANCH,
    LEARNING_RD_EXEC_METRIC_OVERDUE_OPEN_DEPARTMENT,
    LEARNING_RD_EXEC_METRIC_OVERDUE_OPEN_TITLE,
    LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_STATUS,
    LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_BRANCH,
    LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_DEPARTMENT,
    LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_TITLE,
    LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_PROD_STATUS,
    LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_PROD_BRANCH,
    LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_PROD_DEPARTMENT,
    LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_PROD_TITLE,
    LEARNING_RD_PEOPLE_EVALUATION_IMAGE_ENFORCED_PROD_PERMITTED,
    LEARNING_RD_PEOPLE_EVALUATION_IMAGE_ENFORCED_PROD_DENIED,
    LEARNING_RD_PEOPLE_EVALUATION_ROWS_ENFORCED_PROD_PERMITTED,
    LEARNING_RD_PEOPLE_EVALUATION_ROWS_ENFORCED_PROD_DENIED,
    LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_ENG_PERMITTED,
    LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_ENG_DENIED,
    LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_BUILT_PERMITTED,
    LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_BUILT_DENIED,
    LEARNING_RD_PEOPLE_EVALUATION_ROWS_SCHEDULED_ENG_PERMITTED,
    LEARNING_RD_PEOPLE_EVALUATION_ROWS_SCHEDULED_ENG_DENIED,
    LEARNING_RD_PEOPLE_EVALUATION_ROWS_SCHEDULED_BUILT_PERMITTED,
    LEARNING_RD_PEOPLE_EVALUATION_ROWS_SCHEDULED_BUILT_DENIED,
    LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_ENG_BRANCH,
    LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_ENG_DEPARTMENT,
    LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_ENG_MONTH,
    LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_ENG_STATUS,
    LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_ENG_BRANCH,
    LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_ENG_DEPARTMENT,
    LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_ENG_TITLE,
    LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_BUILT_BRANCH,
    LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_BUILT_DEPARTMENT,
    LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_BUILT_MONTH,
    LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_BUILT_STATUS,
    LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_BUILT_BRANCH,
    LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_BUILT_DEPARTMENT,
    LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_BUILT_TITLE,
    LEARNING_RD_RECORD_READ_SCHEDULED_ENG_PERMITTED,
    LEARNING_RD_RECORD_READ_SCHEDULED_ENG_DENIED,
    LEARNING_RD_CURRENT_ASSIGNMENT_RECORDS_ANY_PERMISSION,
];

/// Every allow-listed owner plan kind in registry order.
/// Built rollout segment template for the people-evaluation scheduled kinds
/// (POS/PMS pattern): the release literal is stamped from the same compiled
/// artifact at plan time and the built kinds fail closed while unbuilt.
const PEOPLE_EVALUATION_BUILT_SEGMENT_TEMPLATE: &str = r#"EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=a.company_id AND f.module_id='learning' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__LEARNING_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__LEARNING_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id))))) END))"#;

/// Built rollout segment template for the executive-metric scheduled
/// kinds: same rollout EXISTS form as people-evaluation, scoped to the
/// purchased-history source company expression.
const EXEC_METRIC_BUILT_SEGMENT_TEMPLATE: &str = r#"EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=learning_metric_owned.company_id AND f.module_id='learning' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__LEARNING_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__LEARNING_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id))))) END))"#;


const PEOPLE_EVALUATION_ENG_KINDS: &[&str] = &[
    LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_ENG_PERMITTED,
    LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_ENG_DENIED,
    LEARNING_RD_PEOPLE_EVALUATION_ROWS_SCHEDULED_ENG_PERMITTED,
    LEARNING_RD_PEOPLE_EVALUATION_ROWS_SCHEDULED_ENG_DENIED,
];
const PEOPLE_EVALUATION_BUILT_KINDS: &[&str] = &[
    LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_BUILT_PERMITTED,
    LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_BUILT_DENIED,
    LEARNING_RD_PEOPLE_EVALUATION_ROWS_SCHEDULED_BUILT_PERMITTED,
    LEARNING_RD_PEOPLE_EVALUATION_ROWS_SCHEDULED_BUILT_DENIED,
];

/// Compiled release artifact version, read from the same pinned artifact
/// the TypeScript renderer uses.
pub fn people_evaluation_artifact_version() -> &'static str {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION
        .get_or_init(|| {
            serde_json::from_str::<serde_json::Value>(include_str!(
                "../../../../../platform/catalogue/src/release-artifact.json"
            ))
            .ok()
            .and_then(|value| value.get("softwareVersion")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unbuilt".to_owned())
        })
        .as_str()
}

fn pe_is_lower_hex(s: &str, len: usize) -> bool {
    s.chars().count() == len && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn pe_extract_literal<'a>(s: &'a str, marker: &str) -> Option<&'a str> {
    let start = s.find(marker)? + marker.len();
    let rest = &s[start..];
    let stop = rest.find('\'')?;
    Some(&rest[..stop])
}

fn pe_validate_roster_identity(identity: &str) -> bool {
    let Some(rest) = identity.strip_prefix(
        "/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=",
    ) else {
        return false;
    };
    const MS_END: &str =
        " AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND (";
    let Some(ms_end) = rest.find(MS_END) else {
        return false;
    };
    let ms_str = &rest[..ms_end];
    let Ok(ms) = ms_str.parse::<u64>() else {
        return false;
    };
    if ms == 0 || ms > 9007199254740991 || ms.to_string() != ms_str {
        return false;
    }
    let Some(entries_str) = rest[ms_end + MS_END.len()..].strip_suffix(")))") else {
        return false;
    };
    let mut rest_entries = entries_str;
    let mut count = 0;
    let mut tokens: Vec<&str> = Vec::new();
    let mut oids: Vec<u64> = Vec::new();
    loop {
        let Some(r1) = rest_entries.strip_prefix("(d.datname='erpx_dev_rust_") else {
            return false;
        };
        let Some(tok_end) = r1.find("' AND d.oid=") else {
            return false;
        };
        let token = &r1[..tok_end];
        if !pe_is_lower_hex(token, 32) || tokens.contains(&token) {
            return false;
        }
        let r2 = &r1[tok_end + "' AND d.oid=".len()..];
        const OID_END: &str =
            "::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:";
        let Some(oid_end) = r2.find(OID_END) else {
            return false;
        };
        let oid_str = &r2[..oid_end];
        let Ok(oid) = oid_str.parse::<u64>() else {
            return false;
        };
        if oid == 0 || oid > 4294967295 || oid.to_string() != oid_str || oids.contains(&oid) {
            return false;
        }
        let r3 = &r2[oid_end + OID_END.len()..];
        let Some(tok2_end) = r3.find("')") else {
            return false;
        };
        if &r3[..tok2_end] != token {
            return false;
        }
        tokens.push(token);
        oids.push(oid);
        count += 1;
        let after = &r3[tok2_end + 2..];
        if after.is_empty() {
            break;
        }
        let Some(next) = after.strip_prefix(" OR ") else {
            return false;
        };
        rest_entries = next;
    }
    count == 3
}

/// Validate the renderer-computed engineering scheduled segment for the
/// given subject company expression. Learning is outside the pilot release scope,
/// so the accepted side of the wrapper is the fixed `FALSE` render; the
/// segment is reconstructed identity-exact before substitution.
fn pe_validate_eng_scheduled(scheduled: &str, artifact: &str, subject: &str) -> bool {
    if scheduled.is_empty() || scheduled.chars().count() > 32768 {
        return false;
    }
    const FENCE: &str = "/*erpx-native-engineering-fence*/";
    if scheduled.matches(FENCE).count() > 1 {
        return false;
    }
    let ban_checked = scheduled.replace(FENCE, "");
    if ban_checked.contains(';')
        || ban_checked.contains("--")
        || ban_checked.contains("/*")
        || ban_checked.contains("*/")
    {
        return false;
    }
    const PREFIX: &str = "(SELECT (FALSE OR (";
    if !scheduled.starts_with(PREFIX)
        || !scheduled.ends_with(&format!(
            "FROM (SELECT {subject}::text company_id) engineering_subject)"
        ))
    {
        return false;
    }
    let (Some(run), Some(fingerprint), Some(version), Some(manifest)) = (
        pe_extract_literal(scheduled, "engineering.run_id='"),
        pe_extract_literal(scheduled, "engineering.source_fingerprint='"),
        pe_extract_literal(scheduled, "engineering.software_version='"),
        pe_extract_literal(scheduled, "engineering.release_manifest_sha256='"),
    ) else {
        return false;
    };
    if !pe_is_lower_hex(run, 12) || !pe_is_lower_hex(fingerprint, 64) || !pe_is_lower_hex(manifest, 64) {
        return false;
    }
    if version != format!("release-{fingerprint}") || version != artifact {
        return false;
    }
    const ENG_MARKER: &str =
        " AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE ";
    let Some(eng_idx) = scheduled.find(ENG_MARKER) else {
        return false;
    };
    let identity = &scheduled[PREFIX.len()..eng_idx];
    if identity.starts_with("current_database() IN (") {
        let expected_identity = format!(
            "current_database() IN ('erpx_browser_{run}_h001_db','erpx_browser_{run}_h002_db','erpx_browser_{run}_h003_db')"
        );
        if identity != expected_identity {
            return false;
        }
    } else if !pe_validate_roster_identity(identity) {
        return false;
    }
    let expected = format!("(SELECT (FALSE OR ({identity} AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='{run}' AND engineering.source_fingerprint='{fingerprint}' AND engineering.software_version='{version}' AND engineering.release_manifest_sha256='{manifest}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT {subject}::text company_id) engineering_subject)");
    expected == scheduled
}

fn pe_valid_read_value(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Null => true,
        serde_json::Value::String(s) => !s.is_empty() && s.chars().count() <= 1_000_000,
        serde_json::Value::Number(n) => n.as_i64().is_some_and(|v| v >= 0),
        _ => false,
    }
}

/// Plan one people-evaluation scheduled-template statement. Eng kinds carry
/// the retired binds plus the validated scheduled segment as the trailing
/// value (consumed by the planner, never executed as a bind); built kinds
/// carry only the retired binds and the segment is constructed from the
/// compiled artifact, failing closed while unbuilt.
pub fn plan_people_evaluation_scheduled(
    kind: &str,
    values: &[serde_json::Value],
    artifact: &str,
) -> Option<(String, Vec<serde_json::Value>)> {
    let eng = PEOPLE_EVALUATION_ENG_KINDS.contains(&kind);
    let built = PEOPLE_EVALUATION_BUILT_KINDS.contains(&kind);
    if !eng && !built {
        return None;
    }
    let template = statement(kind)?;
    if template.matches("__LEARNING_SCHEDULED__").count() != 1 {
        return None;
    }
    let binds = template.matches('?').count();
    if values.len() != binds + usize::from(eng)
        || !values[..binds].iter().all(pe_valid_read_value)
    {
        return None;
    }
    let segment = if eng {
        let scheduled = values[binds].as_str()?;
        if !pe_validate_eng_scheduled(scheduled, artifact, "a.company_id") {
            return None;
        }
        scheduled.to_owned()
    } else {
        if artifact == "unbuilt" {
            return None;
        }
        PEOPLE_EVALUATION_BUILT_SEGMENT_TEMPLATE.replace("__LEARNING_RELEASE__", artifact)
    };
    let sql = template.replace("__LEARNING_SCHEDULED__", &segment);
    if sql.contains(';') || sql.contains("__LEARNING_") {
        return None;
    }
    Some((sql, values[..binds].to_vec()))
}


const EXEC_METRIC_ENG_KINDS: &[&str] = &[
    LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_ENG_BRANCH,
    LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_ENG_DEPARTMENT,
    LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_ENG_MONTH,
    LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_ENG_STATUS,
    LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_ENG_BRANCH,
    LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_ENG_DEPARTMENT,
    LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_ENG_TITLE,
];
const EXEC_METRIC_BUILT_KINDS: &[&str] = &[
    LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_BUILT_BRANCH,
    LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_BUILT_DEPARTMENT,
    LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_BUILT_MONTH,
    LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_BUILT_STATUS,
    LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_BUILT_BRANCH,
    LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_BUILT_DEPARTMENT,
    LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_BUILT_TITLE,
];
const RECORD_READ_ENG_KINDS: &[&str] = &[
    LEARNING_RD_RECORD_READ_SCHEDULED_ENG_PERMITTED,
    LEARNING_RD_RECORD_READ_SCHEDULED_ENG_DENIED,
];

fn pe_plan_eng_template(
    kind: &str,
    values: &[serde_json::Value],
    artifact: &str,
    subject: &str,
) -> Option<(String, Vec<serde_json::Value>)> {
    let template = statement(kind)?;
    if template.matches("__LEARNING_SCHEDULED__").count() != 1 {
        return None;
    }
    let binds = template.matches('?').count();
    if values.len() != binds + 1 || !values[..binds].iter().all(pe_valid_read_value) {
        return None;
    }
    let scheduled = values[binds].as_str()?;
    if !pe_validate_eng_scheduled(scheduled, artifact, subject) {
        return None;
    }
    let sql = template.replace("__LEARNING_SCHEDULED__", scheduled);
    if sql.contains(';') || sql.contains("__LEARNING_") {
        return None;
    }
    Some((sql, values[..binds].to_vec()))
}

fn pe_plan_built_template(
    kind: &str,
    values: &[serde_json::Value],
    artifact: &str,
    segment_template: &str,
) -> Option<(String, Vec<serde_json::Value>)> {
    if artifact == "unbuilt" {
        return None;
    }
    let template = statement(kind)?;
    if template.matches("__LEARNING_SCHEDULED__").count() != 1 {
        return None;
    }
    let binds = template.matches('?').count();
    if values.len() != binds || !values.iter().all(pe_valid_read_value) {
        return None;
    }
    let segment = segment_template.replace("__LEARNING_RELEASE__", artifact);
    let sql = template.replace("__LEARNING_SCHEDULED__", &segment);
    if sql.contains(';') || sql.contains("__LEARNING_") {
        return None;
    }
    Some((sql, values.to_vec()))
}

/// Generalized scheduled planner shared by the people-evaluation, executive
/// metric and record-read families. People-evaluation kinds (eng and built)
/// keep their original entry point above. Executive-metric built kinds
/// construct the rollout EXISTS segment from the compiled artifact
/// (failing closed while unbuilt) scoped to the purchased-history source
/// company expression; record-read remains eng-only because learning is
/// outside the pilot release scope, so its scheduled segment never renders
/// the built rollout form (feature-availability returns FALSE for
/// non-release modules in production).
pub fn plan_learning_scheduled(
    kind: &str,
    values: &[serde_json::Value],
    artifact: &str,
) -> Option<(String, Vec<serde_json::Value>)> {
    if PEOPLE_EVALUATION_ENG_KINDS.contains(&kind) || PEOPLE_EVALUATION_BUILT_KINDS.contains(&kind) {
        return plan_people_evaluation_scheduled(kind, values, artifact);
    }
    if EXEC_METRIC_BUILT_KINDS.contains(&kind) {
        return pe_plan_built_template(kind, values, artifact, EXEC_METRIC_BUILT_SEGMENT_TEMPLATE);
    }
    let subject = if EXEC_METRIC_ENG_KINDS.contains(&kind) {
        "learning_metric_owned.company_id"
    } else if RECORD_READ_ENG_KINDS.contains(&kind) {
        "learning_source.company_id"
    } else {
        return None;
    };
    pe_plan_eng_template(kind, values, artifact, subject)
}

/// Plan with the compiled release artifact.
pub fn plan_learning_scheduled_compiled(
    kind: &str,
    values: &[serde_json::Value],
) -> Option<(String, Vec<serde_json::Value>)> {
    if PEOPLE_EVALUATION_ENG_KINDS.contains(&kind) || PEOPLE_EVALUATION_BUILT_KINDS.contains(&kind)
    {
        return plan_people_evaluation_scheduled_compiled(kind, values);
    }
    plan_learning_scheduled(kind, values, people_evaluation_artifact_version())
}

/// Plan with the compiled release artifact.
pub fn plan_people_evaluation_scheduled_compiled(
    kind: &str,
    values: &[serde_json::Value],
) -> Option<(String, Vec<serde_json::Value>)> {
    plan_people_evaluation_scheduled(kind, values, people_evaluation_artifact_version())
}

/// True for scheduled-template kinds (eng or built) across the
/// people-evaluation, executive-metric and record-read families.
fn scheduled_kind(kind: &str) -> bool {
    PEOPLE_EVALUATION_ENG_KINDS.contains(&kind)
        || PEOPLE_EVALUATION_BUILT_KINDS.contains(&kind)
        || EXEC_METRIC_ENG_KINDS.contains(&kind)
        || EXEC_METRIC_BUILT_KINDS.contains(&kind)
        || RECORD_READ_ENG_KINDS.contains(&kind)
}

/// Plain-kind bind parity with the retired TypeScript `planned()` checks:
/// null, any string up to the length cap (empty admitted, unlike the
/// scheduled planner binds), or a non-negative safe integer.
fn valid_plain_value(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Null => true,
        serde_json::Value::String(s) => s.chars().count() <= 1_000_000,
        serde_json::Value::Number(n) => {
            n.as_u64().is_some_and(|v| v <= 9_007_199_254_740_991)
        }
        _ => false,
    }
}

/// Plan one allow-listed kind for the owner command-plan route: scheduled
/// kinds route to the scheduled planners with the compiled artifact;
/// plain kinds resolve by prefix with the retired bridge checks (sql cap,
/// no semicolon, bind count, bind shapes). No caller SQL is accepted.
pub fn plan_kind_compiled(
    kind: &str,
    values: &[serde_json::Value],
) -> Option<(String, Vec<serde_json::Value>)> {
    if scheduled_kind(kind) {
        return plan_learning_scheduled_compiled(kind, values);
    }
    let sql = read_statement(kind)
        .or_else(|| guard_statement(kind))
        .or_else(|| lock_statement(kind))
        .or_else(|| write_statement(kind))?;
    if sql.is_empty()
        || sql.chars().count() > 12_000
        || sql.contains(';')
        || sql.contains("__LEARNING_SCHEDULED__")
    {
        return None;
    }
    if bind_count(sql) != values.len() || !values.iter().all(valid_plain_value) {
        return None;
    }
    Some((sql.to_owned(), values.to_vec()))
}

pub fn kinds() -> &'static [&'static str] {
    KINDS
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn digest(value: &str) -> String {
        format!("{:x}", Sha256::digest(value.as_bytes()))
    }

    #[test]
    fn registry_has_exactly_the_retired_owner_kinds() {
        assert_eq!(kinds().len(), 101);
        assert_eq!(sources().statements.len(), kinds().len() + 2); // +2 built segment template entries (not plan kinds)
        for kind in kinds() {
            assert!(statement(kind).is_some(), "{kind}");
            let prefix = kind.split('_').take(2).collect::<Vec<_>>().join("_");
            let routed = match prefix.as_str() {
                "learning_rd" => read_statement(kind),
                "learning_guard" => guard_statement(kind),
                "learning_lock" => lock_statement(kind),
                "learning_wr" => write_statement(kind),
                other => panic!("unknown prefix {other}"),
            };
            assert_eq!(routed, statement(kind), "{kind}");
        }
        assert!(statement("learning_rd_unknown").is_none());
        assert!(read_statement(LEARNING_GUARD_SENSITIVE_ATTACHMENT_COURSE_VERSION).is_none());
        assert!(lock_statement(LEARNING_RD_PURCHASE_TARGET_COURSE).is_none());
    }

    #[test]
    fn reads_guards_locks_and_writes_keep_their_statement_class() {
        for kind in kinds() {
            let sql = statement(kind).expect("kind");
            let upper = sql.to_ascii_uppercase();
            if kind.starts_with("learning_rd_") {
                assert!(sql.starts_with("SELECT ") || sql.starts_with("WITH "), "{kind}");
                for write in ["INSERT INTO", "DELETE FROM", "UPDATE ", "LOCK TABLE", "FOR UPDATE", "FOR SHARE", "PG_ADVISORY"] {
                    assert!(!upper.contains(write), "{kind}: {write}");
                }
            } else if kind.starts_with("learning_guard_") {
                assert!(sql.starts_with("EXISTS(SELECT 1 "), "{kind}");
                assert!(!upper.contains("INSERT INTO"), "{kind}");
                assert!(!upper.contains("DELETE FROM"), "{kind}");
                assert!(!upper.contains("UPDATE "), "{kind}");
                assert!(!upper.contains("PG_ADVISORY"), "{kind}");
            } else if kind.starts_with("learning_lock_") {
                assert!(
                    upper.starts_with("LOCK TABLE ")
                        || upper.ends_with(" FOR UPDATE")
                        || upper.ends_with(" FOR SHARE"),
                    "{kind}"
                );
                assert!(!upper.contains("INSERT INTO"), "{kind}");
                assert!(!upper.contains("DELETE FROM"), "{kind}");
                assert!(!upper.contains("UPDATE "), "{kind}");
            } else {
                assert!(kind.starts_with("learning_wr_"), "{kind}");
                assert!(upper.starts_with("UPDATE "), "{kind}");
            }
            assert!(!sql.contains(';'), "{kind}");
        }
    }

    #[test]
    fn every_statement_keeps_its_parentheses_balanced() {
        for kind in kinds() {
            let bytes = statement(kind).expect("kind").as_bytes();
            let mut depth = 0isize;
            let mut index = 0;
            while index < bytes.len() {
                match bytes[index] {
                    b'\'' => {
                        index += 1;
                        let mut closed = false;
                        while index < bytes.len() {
                            if bytes[index] != b'\'' {
                                index += 1;
                                continue;
                            }
                            if bytes.get(index + 1) == Some(&b'\'') {
                                index += 2;
                                continue;
                            }
                            index += 1;
                            closed = true;
                            break;
                        }
                        assert!(closed, "{kind}: unterminated string literal");
                    }
                    b'(' => {
                        depth += 1;
                        index += 1;
                    }
                    b')' => {
                        depth -= 1;
                        assert!(depth >= 0, "{kind}: close before open");
                        index += 1;
                    }
                    _ => index += 1,
                }
            }
            assert_eq!(depth, 0, "{kind}");
        }
    }

    #[test]
    fn each_retired_statement_is_byte_pinned_with_its_bind_count() {
        for (kind, bytes, binds, sha) in [
            (LEARNING_RD_ATTACHMENT_PURCHASE_COURSE_SOURCE, 161usize, 2usize, "00e1a355b022869ba26b831bf00ffbf1848ebaefc4761f2ae30ca95735fb89a9"),
            (LEARNING_RD_ATTACHMENT_PURCHASE_ASSIGNMENT_SOURCE, 269usize, 2usize, "d8c0165274a7983e91efc166d10c8fd8a02e8dd987ee0e362fe06784f03730d5"),
            (LEARNING_RD_ATTACHMENT_PURCHASE_ASSIGNMENT_SOURCE_OWNED, 341usize, 2usize, "aca7766577dc67698f05d6442bd95906940155d7d2f9ce2d3ad755cdf7cf932a"),
            (LEARNING_GUARD_ATTACHMENT_PURCHASE_COURSE_SOURCE, 282usize, 5usize, "9f704292e10c5864a07363803c3e4e6ae63d20790ce1da0ed82c55c8d7f098f8"),
            (LEARNING_GUARD_ATTACHMENT_PURCHASE_ASSIGNMENT_SOURCE, 612usize, 10usize, "6f87f3c49dd0e84496f295d6369915dc0267e193698ee70afa6caa49e75bdfeb"),
            (LEARNING_GUARD_ATTACHMENT_PURCHASE_ASSIGNMENT_SOURCE_OWNED, 684usize, 10usize, "a20d46a6efc86fe60af273ecc2bc22b2ea48f566caeeb3bac2011574ab7fc3b3"),
            (LEARNING_RD_ATTACHMENT_READ_IMAGE, 1189usize, 7usize, "43af8f0488d93fa3be1ea9f1c2f6f03b25268b0433b87ccb7b9a031bd6eedf93"),
            (LEARNING_RD_SENSITIVE_LEARNING_COURSE, 337usize, 3usize, "8209ccb5e9c7da2d5a7a79b2302523cd3cddeca13899eb175273b73e99db8ccc"),
            (LEARNING_RD_SENSITIVE_LEARNING_ASSIGNMENT, 238usize, 3usize, "b862a797747cb3bc6b2ad77044bcb2ffbb9eb996ebc2316a63a23a52736e4a90"),
            (LEARNING_GUARD_SENSITIVE_ATTACHMENT_COURSE_VERSION, 80usize, 3usize, "d920229a7e4e74f71e72223134cf06ef7b481000b284b2b3add22c916abfe134"),
            (LEARNING_WR_SENSITIVE_ATTACHMENT_COURSE_VERSION, 83usize, 3usize, "c18815332f2a2a92a673b4fe854422c6f2ee32d04a93f4757162c312fc2e75b6"),
            (LEARNING_GUARD_SENSITIVE_ATTACHMENT_ASSIGNMENT_VERSION, 84usize, 3usize, "afbb3c6374e6a7ca0c8ec444ad640d91c13d5cc1bf376a8b741802c576662ee2"),
            (LEARNING_WR_SENSITIVE_ATTACHMENT_ASSIGNMENT_VERSION, 87usize, 3usize, "40cf2c0ef40bdb7661d809c887df7faf90d2f15cbb1c196c37e0a7119d7402bb"),
            (LEARNING_LOCK_BENEFIT_ELIGIBILITY_SOURCES, 226usize, 0usize, "a69735c618de6f2ad43ba1681809ad456526d6f42bcca83f26ca1a85f755b94b"),
            (LEARNING_RD_BENEFIT_ELIGIBILITY_WITNESS, 574usize, 2usize, "c6bbd468aedb352a1161b0a9bde69d4ca1de6470eeba59807c9ebbdaf6028b95"),
            (LEARNING_LOCK_BENEFIT_ELIGIBILITY_SETTLEMENT, 168usize, 0usize, "d8191796587609457915ec3e36251cc611cf96ee486c868c69737aa953506ace"),
            (LEARNING_RD_ASSIGNMENT_COMMAND_WITNESS, 3097usize, 2usize, "12f32dc891f535c0c5331e7496a89f5d3fa5fa5e45330c8567ef850f03ef8351"),
            (LEARNING_RD_LEARNER_REFERENCE_COURSE, 80usize, 2usize, "8409af64631bca3c9369723eaa1a17c0f582103dd99a2378c305a116da5ab7a1"),
            (LEARNING_RD_LEARNER_REFERENCE_ASSIGNMENTS, 307usize, 2usize, "cc6c00e232175f3f44f74efefc54732abfcdfc12205723c10e038f8477cd9b2e"),
            (LEARNING_RD_ASSIGNMENT_REFERENCE_SOURCE, 81usize, 2usize, "0a2def7c06b5670eaa9054cf828dd0ed89d272e3c366b761cd23758b385c4d3c"),
            (LEARNING_RD_ASSIGNMENT_REQUIRED_FOR, 125usize, 2usize, "d8f474a0375baffd74344f39e91672669427f28127b2f02a622bff0c56df51ae"),
            (LEARNING_RD_METRIC_CURRENT_ASSIGNMENT, 697usize, 6usize, "40b42df7b97a24013f880e884122a036f3dc345101f67c74c41152533dd002c5"),
            (LEARNING_LOCK_PACKAGE_OBLIGATION_SOURCES, 216usize, 0usize, "65cd9a9f0326c81f220350566211ae122b982cb185ac3f5dc48a23bd3cb77ec4"),
            (LEARNING_RD_PACKAGE_OBLIGATIONS, 4229usize, 1usize, "0e3ad94c6cfe32b534f527a8784bc785f7edcddf7003f53deb5ed86bb1ba0fb6"),
            (LEARNING_LOCK_PEOPLE_EVALUATION_SOURCES, 76usize, 0usize, "b1e59f2714603ad7a18d17be6e8b962314ab4d0152619de7e1ce436266f519ab"),
            (LEARNING_RD_PURCHASE_TARGET_COURSE, 99usize, 2usize, "7bd859990f95bfa7f33f051ddb1edea0e03619961f6e439bdfc5e2b7cd373515"),
            (LEARNING_RD_PURCHASE_TARGET_ASSIGNMENT, 103usize, 2usize, "d59a519cdcfd2d950cf72b1bc6ea2565907282f847d7422f0d1b744a3c9e7cca"),
            (LEARNING_RD_PURCHASE_TARGET_CERTIFICATE, 104usize, 2usize, "e5e2adf5746741df0024dd1007b3e0902308c0306ef8bfe557a79ad3c6593538"),
            (LEARNING_LOCK_PURCHASE_SOURCES, 161usize, 0usize, "adef00484edbd55ee6525cbcffa464cbb92974ff696fc67ba842c3fd39ec639c"),
            (LEARNING_RD_PURCHASE_READ_WITNESS, 254usize, 2usize, "1a11c0ab2d6ccf96212facbda5878777a1d792172d4fb3331b7d2a021e2b6ead"),
            (LEARNING_RD_COMMAND_RECEIPT_OPERATION, 114usize, 3usize, "71ba3a5245684f1bfb72568b537ef2933cfa2394c064a8c3a179af97b5320329"),
            (LEARNING_RD_NATIVE_SOURCE_IDENTITY, 1340usize, 1usize, "8c205cc87b7840330ac9af08de5afc102c53c33cd11fa6d876f32c29e30deb2e"),
            (LEARNING_LOCK_ATTACHMENT_PURCHASE_SOURCES, 76usize, 0usize, "366acc225578de6fad0346f3f90b48dcb0da7078c70b92b639f577520782c907"),
            (LEARNING_LOCK_ATTACHMENT_READ_SOURCES, 161usize, 0usize, "adef00484edbd55ee6525cbcffa464cbb92974ff696fc67ba842c3fd39ec639c"),
            (LEARNING_RD_PEOPLE_EVALUATION_IMAGE_OPEN, 284usize, 2usize, "22d45ecb87bcbd965d74bc2bacc0f884ecf93cbaaf3b4ba68f1e0a0f4a086cde"),
            (LEARNING_RD_PEOPLE_EVALUATION_IMAGE_ENFORCED_PERMITTED, 2103usize, 12usize, "895009c012fd788cd671524b64f5a1223a4b9fdc88414a437d76b303b0a207bf"),
            (LEARNING_RD_PEOPLE_EVALUATION_IMAGE_ENFORCED_DENIED, 2104usize, 12usize, "74e5bdb21445c99b4102ef02a0b3ed58462fd19f2605888a5acab1c33de12fd8"),
            (LEARNING_RD_PEOPLE_EVALUATION_ROWS_OPEN, 378usize, 8usize, "b561ceb590cded2a2ed477a317331a82f2baf74cf898335394e15faa512f3197"),
            (LEARNING_RD_PEOPLE_EVALUATION_ROWS_ENFORCED_PERMITTED, 2197usize, 18usize, "db136055faa2e32a4f55cc6a6d8ff157efce7ec52888d98e2f3d5ee7f104122d"),
            (LEARNING_RD_PEOPLE_EVALUATION_ROWS_ENFORCED_DENIED, 2198usize, 18usize, "be19c2f29e3c503fb7b3837bdfc01945a75a9f622aa1f2ec4f1bedb564c3aff1"),
            (LEARNING_RD_RECORD_READ_DEV_PERMITTED, 5052usize, 11usize, "710265900522bdf02aab4142d47c08aed71ceed51524971c23ad40a89e11aefb"),
            (LEARNING_RD_RECORD_READ_DEV_DENIED, 5053usize, 11usize, "517aa1037cf6f4d3f67357a44bc6802772d1435d4573a4d33cc3d87cf5f671de"),
            (LEARNING_RD_RECORD_READ_PROD_PERMITTED, 5053usize, 11usize, "f12445cdf45e3015c572edeefb3e1d62ec66eb13a700026cdae1cfb6ea5fbb6c"),
            (LEARNING_RD_RECORD_READ_PROD_DENIED, 5054usize, 11usize, "edd691c413db18135ecfd6c63916a77dc7f495afcc0ee33d596d50abd79c7d2d"),
            (LEARNING_RD_CURRENT_ASSIGNMENT_RECORDS_READ, 975usize, 9usize, "26c7e81a04515d520cc3b7886426a40f57c0a4be9f81f91f918b734292f5325f"),
            (LEARNING_RD_CURRENT_ASSIGNMENT_RECORDS_WRITE, 976usize, 9usize, "9d4e8ce84971e3c1b1f3c6396d058a501fbf90c17716ff0c9892ac3c17dd0f8d"),
            (LEARNING_RD_CURRENT_ASSIGNMENT_RECORDS_REVIEW, 977usize, 9usize, "e64507ddf4cfa76afb4d6b0be75e340bfc3d79dc19c37639e8025fcda1f66e8f"),
            (LEARNING_RD_ATTACHMENT_CURRENT_PLAIN, 1170usize, 19usize, "c04f56d9ccdfd65708f99f1e1de246208c7972b691e9767e956442b560c525d6"),
            (LEARNING_RD_ATTACHMENT_CURRENT_HR, 2249usize, 23usize, "9154112477ccadd77d8b7fd5931258f810f36ebbcefdceef849a2c8c3ad2bc7b"),
            (LEARNING_RD_ATTACHMENT_CURRENT_AUTHORITY, 1416usize, 25usize, "9cb46f1888330452c5faf4f3a33f423c172c84658ac40f67ac3e900294fa9c25"),
            (LEARNING_RD_ATTACHMENT_CURRENT_AUTHORITY_HR, 2495usize, 29usize, "e9a17b05d89153f6b6b76b0bd27e0cc27467cb56e04681d572a2e6ab877a5147"),
            (LEARNING_RD_EXEC_METRIC_COMPLETIONS_OPEN_BRANCH, 667usize, 7usize, "a232648a8f0e05ee146ce8306103298e8fc16753ce6507854003ad64bd9db9d6"),
            (LEARNING_RD_EXEC_METRIC_COMPLETIONS_OPEN_DEPARTMENT, 675usize, 7usize, "61fd0b3c0f9c441bbf02c804bbdac304d96aa7f0505791be5686188736c16732"),
            (LEARNING_RD_EXEC_METRIC_COMPLETIONS_OPEN_MONTH, 494usize, 7usize, "4a76a0a7be13b9993ae5001dc78ea4353c960dd58ccb0720524a90243d2fb2c9"),
            (LEARNING_RD_EXEC_METRIC_COMPLETIONS_ENFORCED_BRANCH, 2612usize, 10usize, "83ffa3f1e8947cb8ea5864dcd03d5d304b9a5df545b0301f2a7b6804dbca74d4"),
            (LEARNING_RD_EXEC_METRIC_COMPLETIONS_ENFORCED_DEPARTMENT, 2620usize, 10usize, "346fdfc6328192e800013542c662b81bb4e506c062928da3fcbf614d2235297b"),
            (LEARNING_RD_EXEC_METRIC_COMPLETIONS_ENFORCED_MONTH, 2439usize, 10usize, "45b14a5854d072513c23e0f88df1efb299e23119bd05570d4e16d2bf47b9f58f"),
            (LEARNING_RD_EXEC_METRIC_COMPLETIONS_ENFORCED_PROD_BRANCH, 2613usize, 10usize, "7c308b320773725a58403554a60489a2083cf0660b71d83bd5ec877b0d435ebd"),
            (LEARNING_RD_EXEC_METRIC_COMPLETIONS_ENFORCED_PROD_DEPARTMENT, 2621usize, 10usize, "73ea405d537f385d0b7fc36aca4c00c38ed93f096b461fa2b7cc96c0e170b220"),
            (LEARNING_RD_EXEC_METRIC_COMPLETIONS_ENFORCED_PROD_MONTH, 2440usize, 10usize, "6f30f077e49200cb73d89c4521b47620d4de52ff45800cdff80aa066a5294724"),
            (LEARNING_RD_EXEC_METRIC_OVERDUE_OPEN_STATUS, 433usize, 5usize, "d1effc60a31dcf20705d57a7881b21bd5b413ca06707aad091853e54f7676de4"),
            (LEARNING_RD_EXEC_METRIC_OVERDUE_OPEN_BRANCH, 669usize, 5usize, "c8251189cc42f855c384b86547c70570b5c0fba54548c50bc1a0175cf92584ef"),
            (LEARNING_RD_EXEC_METRIC_OVERDUE_OPEN_DEPARTMENT, 677usize, 5usize, "cae051a09aa5ebd915e2e14c0b4f4a02901dee65c333e32e7e49661df97f1953"),
            (LEARNING_RD_EXEC_METRIC_OVERDUE_OPEN_TITLE, 432usize, 5usize, "25c155f72698f1ed0b6c36b1c23945a6733043341195f578cb63daf04fa6e175"),
            (LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_STATUS, 2378usize, 8usize, "6cad33189600334c759003e8c597d1705897d131a2f8388797310d1cdac6239a"),
            (LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_BRANCH, 2614usize, 8usize, "3b3cf05ba8d48984f83bc5dbec32ecd1dfff50c9d4fd045edee0e114d1ef0c60"),
            (LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_DEPARTMENT, 2622usize, 8usize, "384dd2e8a5919e4e9b01c657b31cbebd25c7cd9eb5b1c311c282e0bf8b86edfb"),
            (LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_TITLE, 2377usize, 8usize, "3de99dc958cdce4c576149b98344e65201aff96d54e2ec03d1e34bd0350bc0c7"),
            (LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_PROD_STATUS, 2379usize, 8usize, "e72a1426f5c0379c6eef532b0eec8134918d5f3a4cc483091851cbae7b50c134"),
            (LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_PROD_BRANCH, 2615usize, 8usize, "1fd216db3421dfde78181242dd8ee44306c05c8347ebe9cbad6644aa50081f66"),
            (LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_PROD_DEPARTMENT, 2623usize, 8usize, "e6d445563766aecf774f9714014385580e861107b4a04012291e44c98fab38ed"),
            (LEARNING_RD_EXEC_METRIC_OVERDUE_ENFORCED_PROD_TITLE, 2378usize, 8usize, "62e2f3a3cde889a26b92ca288cd6249d9a94bc3aeb805e6df232388af5736524"),
            (LEARNING_RD_PEOPLE_EVALUATION_IMAGE_ENFORCED_PROD_PERMITTED, 2104usize, 12usize, "f2f53addc4bf76d32fefb3a5159bd7140d426351fdd405df8db93b13b75d7484"),
            (LEARNING_RD_PEOPLE_EVALUATION_IMAGE_ENFORCED_PROD_DENIED, 2105usize, 12usize, "da3e760c9cf5c9e9b033efcb99fa7f6e08d40224e7880672078d3d3db332c3bf"),
            (LEARNING_RD_PEOPLE_EVALUATION_ROWS_ENFORCED_PROD_PERMITTED, 2198usize, 18usize, "38249d75ffca2dc8dae8cc035aaf5522277f426e3b9063409da76ce8ca9549e0"),
            (LEARNING_RD_PEOPLE_EVALUATION_ROWS_ENFORCED_PROD_DENIED, 2199usize, 18usize, "913564373e95c5cf16aa777924cb7f35b0be0eb53dc0e75fb7307d1cd519d3c8"),
            (LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_ENG_PERMITTED, 2121usize, 12usize, "a69cb290ed78c25a6884d9cc84b921fbcee1ed082bcd0c114672f0f31535e623"),
            (LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_ENG_DENIED, 2122usize, 12usize, "06f924370d1e518cce319fd6ad126bc6059be05036ead5f78fc2662b409c82e5"),
            (LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_BUILT_PERMITTED, 2121usize, 12usize, "a69cb290ed78c25a6884d9cc84b921fbcee1ed082bcd0c114672f0f31535e623"),
            (LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_BUILT_DENIED, 2122usize, 12usize, "06f924370d1e518cce319fd6ad126bc6059be05036ead5f78fc2662b409c82e5"),
            (LEARNING_RD_PEOPLE_EVALUATION_ROWS_SCHEDULED_ENG_PERMITTED, 2215usize, 18usize, "100b4701984581ed11a15b6641cda6768d302495d459e8e9bd1488078b2a5c84"),
            (LEARNING_RD_PEOPLE_EVALUATION_ROWS_SCHEDULED_ENG_DENIED, 2216usize, 18usize, "918fb81be4891dc0e6cad03a76e7763c4814a9a42760029dbdc322f41a8598d7"),
            (LEARNING_RD_PEOPLE_EVALUATION_ROWS_SCHEDULED_BUILT_PERMITTED, 2215usize, 18usize, "100b4701984581ed11a15b6641cda6768d302495d459e8e9bd1488078b2a5c84"),
            (LEARNING_RD_PEOPLE_EVALUATION_ROWS_SCHEDULED_BUILT_DENIED, 2216usize, 18usize, "918fb81be4891dc0e6cad03a76e7763c4814a9a42760029dbdc322f41a8598d7"),
            (LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_ENG_BRANCH, 2630usize, 10usize, "92241ab7d27329f650c304a6ffb3466212cb70759433c9a76a741370af0dd18b"),
            (LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_ENG_DEPARTMENT, 2638usize, 10usize, "2e73dc017d0fd6274bc9c8aa8017dd3b6bbb61647e5841bbbec217b75b1562e6"),
            (LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_ENG_MONTH, 2457usize, 10usize, "ef189ec641e044328e196e57c1ba460ec496bfad0ea6b0fe9192e666b212fa32"),
            (LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_ENG_STATUS, 2396usize, 8usize, "b82178327facebebf0922613c0b69cda5ac8b9965ca1a749c361fb6e4a881591"),
            (LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_ENG_BRANCH, 2632usize, 8usize, "a7f9cf3ee9ab53d6574710a7b1e2e3fd14a762235ec9cf99383830ef6501f31f"),
            (LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_ENG_DEPARTMENT, 2640usize, 8usize, "4b5c658a9644445a4a34c034f1b4631d42b161170a7127a951d220594f56c535"),
            (LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_ENG_TITLE, 2395usize, 8usize, "b85a36361b216b54d2a7e5b15dd0e4aced1be56f925923bd35902881fb759568"),
            (LEARNING_RD_RECORD_READ_SCHEDULED_ENG_PERMITTED, 5070usize, 11usize, "2ebdc44a5a8e0367a4e9841917138ee3af84cb39437df863d1323f358164c255"),
            (LEARNING_RD_RECORD_READ_SCHEDULED_ENG_DENIED, 5071usize, 11usize, "76d957a0feeda1f11ae4451182ffacf820ebe26412b8ebc0809a35ee60aed7e7"),
            (LEARNING_RD_CURRENT_ASSIGNMENT_RECORDS_ANY_PERMISSION, 962usize, 10usize, "feb3466378199f21d65d59840fcda9fc7d3ffc87976c6cfdd694460a32c28fd9"),
        ] {
            let sql = statement(kind).expect("kind");
            assert_eq!(sql.len(), bytes, "{kind}");
            assert_eq!(bind_count(sql), binds, "{kind}");
            assert_eq!(digest(sql), sha, "{kind}");
        }
    }

    #[test]
    fn retired_literals_match_their_typescript_renderings() {
        assert_eq!(
            statement(LEARNING_RD_ATTACHMENT_PURCHASE_COURSE_SOURCE),
            Some("SELECT c.*,NULL::text branch_id,NULL::text department_id,(to_jsonb(c)-'version'-'updated_at')::text image FROM learning_courses c WHERE c.id=? AND c.company_id=?")
        );
        assert_eq!(
            statement(LEARNING_GUARD_SENSITIVE_ATTACHMENT_ASSIGNMENT_VERSION),
            Some("EXISTS(SELECT 1 FROM learning_assignments WHERE id=? AND company_id=? AND version=?)")
        );
        assert_eq!(
            statement(LEARNING_WR_SENSITIVE_ATTACHMENT_COURSE_VERSION),
            Some("UPDATE learning_courses SET version=version+1,updated_at=? WHERE id=? AND version=?")
        );
        assert_eq!(
            statement(LEARNING_LOCK_PURCHASE_SOURCES),
            Some("LOCK TABLE learning_courses,learning_assignments,learning_eligibility_handoffs,learning_certificates,learning_certificate_revocations IN SHARE ROW EXCLUSIVE MODE")
        );
        assert_eq!(
            statement(LEARNING_RD_COMMAND_RECEIPT_OPERATION),
            Some("SELECT operation FROM command_receipts WHERE command_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?")
        );
    }


    #[test]
    fn people_evaluation_scheduled_assemblies_are_byte_equal_to_census() {
        const SEGMENT_DB: &str = r#"(SELECT (FALSE OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.software_version='release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.release_manifest_sha256='bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT a.company_id::text company_id) engineering_subject)"#;
        const SEGMENT_ROSTER: &str = r#"(SELECT (FALSE OR (/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=1750000000000 AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND ((d.datname='erpx_dev_rust_11111111111111111111111111111111' AND d.oid=16384::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:11111111111111111111111111111111') OR (d.datname='erpx_dev_rust_22222222222222222222222222222222' AND d.oid=16385::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:22222222222222222222222222222222') OR (d.datname='erpx_dev_rust_33333333333333333333333333333333' AND d.oid=16386::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:33333333333333333333333333333333')))) AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.software_version='release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.release_manifest_sha256='bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT a.company_id::text company_id) engineering_subject)"#;
        const SEGMENT_BUILT: &str = r#"EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=a.company_id AND f.module_id='learning' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id))))) END))"#;
        let artifact = format!("release-{}", "a".repeat(64));
        assert_eq!(PEOPLE_EVALUATION_BUILT_SEGMENT_TEMPLATE.replace("__LEARNING_RELEASE__", &artifact), SEGMENT_BUILT);
        assert_eq!(statement("learning_segment_people_evaluation_rollout_built"), Some(PEOPLE_EVALUATION_BUILT_SEGMENT_TEMPLATE));
        let binds12: Vec<serde_json::Value> = (0..12).map(|i| serde_json::json!(format!("b{i}"))).collect();
        let binds18: Vec<serde_json::Value> = (0..18).map(|i| serde_json::json!(format!("b{i}"))).collect();
        for (kind, segment, binds, expected_sha) in [
            (LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_ENG_PERMITTED, SEGMENT_DB, &binds12, "92fef5fd8cfbb1110d8da3417a4e13c8f59add58bdb21e11e552b66f3a635f93"),
            (LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_ENG_DENIED, SEGMENT_DB, &binds12, "6f022095abc72d2017a1ba3f97f461df67bbf559b51ab1733e3cd07717f3bd2f"),
            (LEARNING_RD_PEOPLE_EVALUATION_ROWS_SCHEDULED_ENG_PERMITTED, SEGMENT_ROSTER, &binds18, "a041299a2a78af7d7cc54fa8effaa590beb0b502dfb5e7f3903ae62bb80abf8f"),
            (LEARNING_RD_PEOPLE_EVALUATION_ROWS_SCHEDULED_ENG_DENIED, SEGMENT_ROSTER, &binds18, "240f1f861e1116d0f31acd0024fe2d7354222c4b999006b6173d825326a78ae3"),
        ] {
            let mut values = binds.clone();
            values.push(serde_json::json!(segment));
            let (sql, planned) = plan_people_evaluation_scheduled(kind, &values, &artifact).expect("eng plan");
            assert_eq!(planned.len(), binds.len(), "{kind}");
            assert_eq!(digest(&sql), expected_sha, "{kind}");
            assert!(!sql.contains("__LEARNING_SCHEDULED__"), "{kind}");
        }
        for (kind, binds, expected_sha) in [
            (LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_BUILT_PERMITTED, &binds12, "7f9a4b3b721dc6e1bd261148a684e1a5723a6bfe65f16a71411dc8d10c04e6fe"),
            (LEARNING_RD_PEOPLE_EVALUATION_ROWS_SCHEDULED_BUILT_DENIED, &binds18, "5d5b71d821c758a3ef834d14756dafdcaeb78dcb78cb844723a35efc8629d47d"),
        ] {
            let (sql, planned) = plan_people_evaluation_scheduled(kind, binds, &artifact).expect("built plan");
            assert_eq!(planned.len(), binds.len(), "{kind}");
            assert_eq!(digest(&sql), expected_sha, "{kind}");
        }
    }

    #[test]
    fn people_evaluation_scheduled_plans_fail_closed_on_bad_segments() {
        const SEGMENT_DB: &str = r#"(SELECT (FALSE OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.software_version='release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.release_manifest_sha256='bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT a.company_id::text company_id) engineering_subject)"#;
        let artifact = format!("release-{}", "a".repeat(64));
        let binds12: Vec<serde_json::Value> = (0..12).map(|i| serde_json::json!(format!("b{i}"))).collect();
        let eng = LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_ENG_PERMITTED;
        let with_segment = |segment: &str| {
            let mut values = binds12.clone();
            values.push(serde_json::json!(segment));
            values
        };
        for bad in [
            SEGMENT_DB.replace("run_id='0123456789ab'", "run_id='ZZZZZZZZZZZZ'"),
            SEGMENT_DB.replace("release-aaaa", "release-cccc"),
            format!("{SEGMENT_DB};"),
            SEGMENT_DB.replace("engineering.run_id", "engineering.run_idx"),
        ] {
            assert!(plan_people_evaluation_scheduled(eng, &with_segment(&bad), &artifact).is_none(), "{bad}");
        }
        // Fabricated version must equal the compiled artifact.
        assert!(plan_people_evaluation_scheduled(eng, &with_segment(SEGMENT_DB), "unbuilt").is_none());
        assert!(plan_people_evaluation_scheduled(eng, &with_segment(SEGMENT_DB), &format!("release-{}", "c".repeat(64))).is_none());
        // Built kinds fail closed while unbuilt and carry no trailing segment.
        let built = LEARNING_RD_PEOPLE_EVALUATION_ROWS_SCHEDULED_BUILT_PERMITTED;
        assert!(plan_people_evaluation_scheduled(built, &binds12, "unbuilt").is_none());
        let mut extra = binds12.clone();
        extra.push(serde_json::json!(SEGMENT_DB));
        assert!(plan_people_evaluation_scheduled(built, &extra, &artifact).is_none());
        // Every scheduled template carries exactly one slot.
        for kind in PEOPLE_EVALUATION_ENG_KINDS.iter().chain(PEOPLE_EVALUATION_BUILT_KINDS) {
            assert_eq!(statement(kind).unwrap().matches("__LEARNING_SCHEDULED__").count(), 1, "{kind}");
        }
    }



    #[test]
    fn exec_and_record_scheduled_assemblies_are_byte_equal_to_census() {
        const SEG_EXEC_DB: &str = r#"(SELECT (FALSE OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.software_version='release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.release_manifest_sha256='bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT learning_metric_owned.company_id::text company_id) engineering_subject)"#;
        const SEG_EXEC_ROSTER: &str = r#"(SELECT (FALSE OR (/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=1750000000000 AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND ((d.datname='erpx_dev_rust_11111111111111111111111111111111' AND d.oid=16384::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:11111111111111111111111111111111') OR (d.datname='erpx_dev_rust_22222222222222222222222222222222' AND d.oid=16385::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:22222222222222222222222222222222') OR (d.datname='erpx_dev_rust_33333333333333333333333333333333' AND d.oid=16386::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:33333333333333333333333333333333')))) AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.software_version='release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.release_manifest_sha256='bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT learning_metric_owned.company_id::text company_id) engineering_subject)"#;
        const SEG_RECORD_DB: &str = r#"(SELECT (FALSE OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.software_version='release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.release_manifest_sha256='bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT learning_source.company_id::text company_id) engineering_subject)"#;
        const SEG_RECORD_ROSTER: &str = r#"(SELECT (FALSE OR (/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=1750000000000 AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND ((d.datname='erpx_dev_rust_11111111111111111111111111111111' AND d.oid=16384::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:11111111111111111111111111111111') OR (d.datname='erpx_dev_rust_22222222222222222222222222222222' AND d.oid=16385::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:22222222222222222222222222222222') OR (d.datname='erpx_dev_rust_33333333333333333333333333333333' AND d.oid=16386::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:33333333333333333333333333333333')))) AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.software_version='release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.release_manifest_sha256='bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT learning_source.company_id::text company_id) engineering_subject)"#;
        let artifact = format!("release-{}", "a".repeat(64));
        for (kind, segment, binds, expected_sha) in [
            (LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_ENG_BRANCH, SEG_EXEC_DB, 10usize, "2e4e4d626a485c117174a2222f1d8e3d9e2b835d4df0e2f28c0ba168782e30cd"),
            (LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_ENG_TITLE, SEG_EXEC_ROSTER, 8usize, "7e18fdf78ce5c2b5594308b9a7149da85e50ee5148cd9e4335226232986222b9"),
            (LEARNING_RD_RECORD_READ_SCHEDULED_ENG_PERMITTED, SEG_RECORD_DB, 11usize, "8e917185bbc51566a7655fcb45f1a83495cd7051603f0525fdf352e658d84023"),
            (LEARNING_RD_RECORD_READ_SCHEDULED_ENG_DENIED, SEG_RECORD_ROSTER, 11usize, "b72925363d6c972358593f8ec0c4f9a6dc25b985eb476138dfa5803e59530cf0"),
        ] {
            let mut values: Vec<serde_json::Value> = (0..binds).map(|i| serde_json::json!(format!("b{i}"))).collect();
            values.push(serde_json::json!(segment));
            let (sql, planned) = plan_learning_scheduled(kind, &values, &artifact).expect("scheduled plan");
            assert_eq!(planned.len(), binds, "{kind}");
            assert_eq!(digest(&sql), expected_sha, "{kind}");
        }
        assert_eq!(statement("learning_segment_exec_metric_rollout_built"), Some(EXEC_METRIC_BUILT_SEGMENT_TEMPLATE));
        for (kind, binds, expected_sha) in [
            (LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_BUILT_BRANCH, 10usize, "8c3cfcd3282c8c32076fa7531e71bc0cb3a0de6b42d9ae01643a66b1a991783a"),
            (LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_BUILT_MONTH, 10usize, "3418d522416b37ad5b3a62a5ff054f96e71f954571515739bf6ddb143381ea3f"),
            (LEARNING_RD_EXEC_METRIC_OVERDUE_SCHEDULED_BUILT_TITLE, 8usize, "c44631f8d7f9e56a44f4e576e62fbf2dd9c653adb2c5397298d5b20a2995b9eb"),
        ] {
            let values: Vec<serde_json::Value> = (0..binds).map(|i| serde_json::json!(format!("b{i}"))).collect();
            let (sql, planned) = plan_learning_scheduled(kind, &values, &artifact).expect("built plan");
            assert_eq!(planned.len(), binds, "{kind}");
            assert_eq!(digest(&sql), expected_sha, "{kind}");
            assert!(!sql.contains("__LEARNING_"), "{kind}");
        }
    }

    #[test]
    fn exec_and_record_scheduled_plans_fail_closed_on_wrong_subject_or_artifact() {
        const SEG_EXEC_DB: &str = r#"(SELECT (FALSE OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.software_version='release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.release_manifest_sha256='bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT learning_metric_owned.company_id::text company_id) engineering_subject)"#;
        const SEG_PEOPLE_DB: &str = r#"(SELECT (FALSE OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.software_version='release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.release_manifest_sha256='bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT a.company_id::text company_id) engineering_subject)"#;
        let artifact = format!("release-{}", "a".repeat(64));
        let mut values: Vec<serde_json::Value> = (0..10).map(|i| serde_json::json!(format!("b{i}"))).collect();
        values.push(serde_json::json!(SEG_EXEC_DB));
        let exec_kind = LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_ENG_BRANCH;
        assert!(plan_learning_scheduled(exec_kind, &values, "unbuilt").is_none());
        let mut wrong_subject = values.clone();
        *wrong_subject.last_mut().unwrap() = serde_json::json!(SEG_PEOPLE_DB);
        assert!(plan_learning_scheduled(exec_kind, &wrong_subject, &artifact).is_none());
        let mut semicolon = values.clone();
        *semicolon.last_mut().unwrap() = serde_json::json!(format!("{SEG_EXEC_DB};"));
        assert!(plan_learning_scheduled(exec_kind, &semicolon, &artifact).is_none());
        for kind in EXEC_METRIC_ENG_KINDS.iter().chain(RECORD_READ_ENG_KINDS) {
            assert_eq!(statement(kind).unwrap().matches("__LEARNING_SCHEDULED__").count(), 1, "{kind}");
        }
        // Executive built kinds fail closed while unbuilt and carry no
        // trailing segment value (the planner constructs it).
        let built_kind = LEARNING_RD_EXEC_METRIC_COMPLETIONS_SCHEDULED_BUILT_BRANCH;
        let built_binds: Vec<serde_json::Value> = (0..10).map(|i| serde_json::json!(format!("b{i}"))).collect();
        assert!(plan_learning_scheduled(built_kind, &built_binds, "unbuilt").is_none());
        let mut built_extra = built_binds.clone();
        built_extra.push(serde_json::json!(SEG_EXEC_DB));
        assert!(plan_learning_scheduled(built_kind, &built_extra, &artifact).is_none());
        for kind in EXEC_METRIC_BUILT_KINDS {
            assert_eq!(statement(kind).unwrap().matches("__LEARNING_SCHEDULED__").count(), 1, "{kind}");
        }
    }

    #[test]
    fn contract_bytes_are_pinned() {
        // Re-pinned after the three unbalanced Learning statements were repaired:
        // the attachment image was missing the jsonb_build_object close, the
        // package obligation assignment probe carried a stray close, and the
        // purchase read witness carried one. Every kind now balances.
        assert_eq!(
            digest(LEARNING_PLAN_SOURCES_JSON),
            "3466e3707c6b9411342d56fb8ac194a76f8068ebaedb5fb4c6ab20b39fe8420c"
        );
    }
}
