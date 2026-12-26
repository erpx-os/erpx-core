//! Native owner slice for `GET .../people/explorer-detail`.
//!
//! Selection, Holding authorize, directory options, private person,
//! pay-group options, lifecycle facts and staff-level history execute
//! with sqlx here, using the retained owner statements token-for-token
//! (binds rewritten `?` to `$n`, whitespace collapsed). Wide retained
//! rows travel through the sibling `to_jsonb(x)` fence. The remaining
//! detail branches (organization overview, staff settings, branding,
//! administration, appointment authority) are cross-owner reads behind
//! `PeopleExplorerBindings` for composition; unbound branches fail
//! closed with `unavailable` instead of inventing SQL. No TypeScript
//! SQL or fallback is added, and the retained Next route is left in
//! place for the lead.

use crate::adapters::native_pay_group_options::{PayGroupOptionsRead, PgPayGroupOptionsRead};
use crate::application::native_r3_people_explorer_detail::{
    AdministrationAccessPort, AppointmentOverviewPort, BrandProfilesPort, GpoRulesPort,
    OrganizationOverviewPort, PeopleExplorerBindings, PeopleExplorerDetailRequest,
    PeopleExplorerFacts, PeopleExplorerFuture, PeopleExplorerPorts, PeopleExplorerSearch,
    StaffSettingsPort, WorkforcePurchaseControlsPort,
    people_explorer_detail,
};
use crate::domain::native_r3_people_explorer_detail::{
    PeopleExplorerActor, PeopleExplorerKind, PeopleExplorerTarget, assignment_forbidden,
    configuration_invalid, invalid_selection, not_found, permission_required,
    person_details_forbidden, person_not_found, scope_required, scoped, unavailable, valid_change,
    valid_id, valid_slug,
};
use erpx_commercial_server::public::people_purchase_controls::people_enforcement_mode;
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value, json};
use sqlx::Row;
use std::{collections::BTreeMap, sync::Arc, time::SystemTime};

/// Retained `people_payroll_rd_directory_selected_current` plan verbatim
/// (`adapters/native_read_sql.rs`); binds: engagement id.
pub const SQL_PEOPLE_EXPLORER_PERSON: &str = "SELECT p.id AS person_id,e.id AS engagement_id,e.company_id FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id JOIN (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) c ON c.id=e.company_id AND c.kind='company' AND c.status='active' WHERE p.status='active' AND p.merged_into_id IS NULL AND e.worker_type='employee' AND e.status IN ('active','suspended') AND e.start_date<=CURRENT_DATE::text AND (e.end_date IS NULL OR e.end_date>=CURRENT_DATE::text) AND e.id=$1";
/// Retained `people_payroll_rd_directory_selected_archived` plan verbatim;
/// binds: company, branch, branch, department, department, engagement id
/// (`archivedScope(actor)` then the selection id).
pub const SQL_PEOPLE_EXPLORER_PERSON_ARCHIVED: &str = "SELECT p.id AS person_id,e.id AS engagement_id,p.company_id FROM hr_people p LEFT JOIN LATERAL(SELECT x.id,x.company_id,x.branch_id,x.department_id,x.position_id,x.job_title,x.status FROM hr_engagements x WHERE x.person_id=p.id AND x.company_id=p.company_id AND x.worker_type='employee' ORDER BY CASE WHEN x.status IN ('active','onboarding','suspended') THEN 0 ELSE 1 END,x.start_date DESC,x.id LIMIT 1) e ON true LEFT JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"title\",\"level_id\",\"reports_to_position_id\",\"is_ceo\",\"active\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"requirements\",\"roster_required\" FROM organization_positions) op ON op.id=e.position_id AND op.company_id=p.company_id AND op.active=1 WHERE p.company_id=$1 AND p.merged_into_id IS NULL AND (EXISTS(SELECT 1 FROM hr_engagements employee WHERE employee.person_id=p.id AND employee.company_id=p.company_id AND employee.worker_type='employee') OR NOT EXISTS(SELECT 1 FROM hr_engagements any_engagement WHERE any_engagement.person_id=p.id AND any_engagement.company_id=p.company_id)) AND (p.status='archived' OR e.status='ended') AND NOT EXISTS(SELECT 1 FROM hr_engagements current WHERE current.person_id=p.id AND current.company_id=p.company_id AND current.status IN ('active','onboarding','suspended')) AND ($2::text IS NULL OR e.branch_id=$3) AND ($4::text IS NULL OR e.department_id=$5) AND e.id=$6";
/// Retained `org_read_system_directory_company_node` (company/unassigned).
pub const SQL_PEOPLE_EXPLORER_COMPANY_NODE: &str = "SELECT id AS \"companyId\" FROM organization_nodes WHERE id=$1 AND kind='company' AND status='active'";
/// Retained `org_read_system_directory_position_company`.
pub const SQL_PEOPLE_EXPLORER_POSITION_COMPANY: &str = "SELECT p.company_id AS \"companyId\" FROM organization_positions p JOIN organization_nodes c ON c.id=p.company_id AND c.kind='company' AND c.status='active' WHERE p.id=$1 AND p.active=1";
/// Retained `org_read_system_directory_level_company`.
pub const SQL_PEOPLE_EXPLORER_LEVEL_COMPANY: &str = "SELECT l.company_id AS \"companyId\" FROM staff_levels l JOIN organization_nodes c ON c.id=l.company_id AND c.kind='company' AND c.status='active' WHERE l.id=$1 AND l.active=1";
/// Retained `org_read_system_directory_node_company` (branch/department/
/// team; a branch selection also resolves a `headquarters` node). Binds:
/// id, kind, kind.
pub const SQL_PEOPLE_EXPLORER_NODE_COMPANY: &str = "SELECT n.company_id AS \"companyId\" FROM organization_nodes n JOIN organization_nodes c ON c.id=n.company_id AND c.kind='company' AND c.status='active' WHERE n.id=$1 AND n.status='active' AND (n.kind=$2 OR ($3='branch' AND n.kind='headquarters'))";
/// Retained `pc_directory_assignment_facts` verbatim
/// (identity-access `control_read_plan.rs`); binds: assignment, user,
/// role, company, scope kind, now ms, now ms.
pub const SQL_PEOPLE_EXPLORER_ASSIGNMENT: &str = "SELECT 1 FROM assignments a JOIN (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) c ON c.id=a.company_id AND c.kind='company' AND c.status='active' WHERE a.id=$1 AND a.user_id=$2 AND a.role=$3 AND a.company_id=$4 AND a.scope_kind=$5 AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=$6 AND a.valid_until>$7";
/// Retained lane-28 `LEVEL_HISTORY_SQL` verbatim (operations
/// `native_lane_28/domain.rs`); binds: engagement id.
pub const SQL_PEOPLE_EXPLORER_LEVEL_HISTORY: &str = "SELECT h.created_at,h.reason,l.name AS level_name,old.name AS previous_level_name FROM (SELECT \"id\",\"engagement_id\",\"previous_level_id\",\"level_id\",\"actor_id\",\"reason\",\"command_id\",\"created_at\",\"insertion_order\" FROM staff_level_history) h JOIN (SELECT \"id\",\"company_id\",\"code\",\"name\",\"rank\",\"active\",\"version\",\"created_at\",\"updated_at\",\"level_number\" FROM staff_levels) l ON l.id=h.level_id LEFT JOIN (SELECT \"id\",\"company_id\",\"code\",\"name\",\"rank\",\"active\",\"version\",\"created_at\",\"updated_at\",\"level_number\" FROM staff_levels) old ON old.id=h.previous_level_id WHERE h.engagement_id=$1 ORDER BY h.created_at DESC";

/// Retained `people_directory_nodes` (Organization `organization_owner_write.rs`
/// `sql()`); binds: company, branch, branch, department, department
/// (`directoryOptions` actor windows).
pub const SQL_PEOPLE_EXPLORER_DIRECTORY_NODES: &str = "SELECT id,kind,display_name,branch_id FROM organization_nodes WHERE company_id=$1 AND status='active' AND kind IN ('branch','department') AND ($2::text IS NULL OR branch_id=$3) AND ($4::text IS NULL OR kind='branch' OR id=$5) ORDER BY display_name";
/// Retained `people_payroll_rd_org_directory_person` verbatim
/// (`adapters/native_read_sql.rs`); binds: engagement, engagement,
/// person, company, engagement, engagement, branch, branch,
/// department, department (`directoryPerson` argument order).
pub const SQL_PEOPLE_EXPLORER_DIRECTORY_PERSON: &str = "SELECT p.*,e.id AS engagement_id,e.version AS engagement_version,e.branch_id,e.department_id,e.job_title,e.worker_type,e.employment_type,e.start_date,e.end_date,e.currency,e.status AS engagement_status,e.manager_person_id,e.pay_group_id,e.position_id,e.level_id,(SELECT name FROM staff_levels WHERE id=e.level_id) level_name,(SELECT level_number FROM staff_levels WHERE id=e.level_id) level_number FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p LEFT JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.id=(SELECT x.id FROM (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) x WHERE x.person_id=p.id AND x.company_id=p.company_id AND x.worker_type='employee' AND ($1::text IS NULL OR x.id=$2) ORDER BY CASE WHEN x.status IN ('active','onboarding','suspended') THEN 0 ELSE 1 END,x.start_date DESC,x.id LIMIT 1) WHERE p.id=$3 AND p.company_id=$4 AND p.merged_into_id IS NULL AND e.worker_type='employee' AND ($5::text IS NULL OR e.id=$6) AND ($7::text IS NULL OR e.branch_id=$8) AND ($9::text IS NULL OR e.department_id=$10)";
/// Retained `people_payroll_rd_payroll_person_compensation` verbatim;
/// binds: engagement id.
pub const SQL_PEOPLE_EXPLORER_COMPENSATION: &str = "SELECT base_amount_minor,hourly_rate_minor,pay_frequency,effective_from AS compensation_effective_from FROM hr_compensation_revisions WHERE engagement_id=$1 AND status='approved' AND effective_from<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (effective_to IS NULL OR effective_to>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) ORDER BY effective_from DESC LIMIT 1";
/// Retained `people_payroll_rd_person_leave_open` verbatim; binds:
/// person, company, branch, branch.
pub const SQL_PEOPLE_EXPLORER_LEAVE_OPEN: &str = "SELECT l.id,l.number,l.start_date,l.days,l.state,l.decision_note FROM leave_requests l JOIN employees e ON e.id=l.employee_id WHERE e.person_id=$1 AND l.company_id=$2 AND ($3::text IS NULL OR l.branch_id=$4) AND TRUE ORDER BY l.start_date DESC LIMIT 24";
/// Retained `people_payroll_rd_person_leave_enforced` verbatim (purchase
/// predicate retained); binds: person, company, branch, branch.
pub const SQL_PEOPLE_EXPLORER_LEAVE_ENFORCED: &str = "SELECT l.id,l.number,l.start_date,l.days,l.state,l.decision_note FROM leave_requests l JOIN employees e ON e.id=l.employee_id WHERE e.person_id=$1 AND l.company_id=$2 AND ($3::text IS NULL OR l.branch_id=$4) AND (SELECT ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=l.company_id AND starts_at<=workforce_history_clock.now_ms AND state<>'inactive' UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=l.company_id AND retained_at<=workforce_history_clock.now_ms AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='people-workforce' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=l.company_id AND starts_at<=workforce_history_clock.now_ms AND state<>'inactive' UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=l.company_id AND retained_at<=workforce_history_clock.now_ms AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='people' AND parent.package_version IN (1)))) FROM (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) workforce_history_clock) ORDER BY l.start_date DESC LIMIT 24";
/// Retained `people_payroll_rd_person_time_open` verbatim; binds:
/// engagement id.
pub const SQL_PEOPLE_EXPLORER_TIME_OPEN: &str = "SELECT t.id,t.version,t.submitted_by,t.approved_by,t.work_date,t.regular_hours,t.overtime_hours,t.status,t.note,t.rejection_reason FROM hr_time_entries t JOIN hr_engagements e ON e.id=t.engagement_id AND e.company_id=t.company_id WHERE t.engagement_id=$1 AND TRUE ORDER BY t.work_date DESC LIMIT 24";
/// Retained `people_payroll_rd_person_time_enforced` verbatim (purchase
/// predicate retained); binds: engagement id.
pub const SQL_PEOPLE_EXPLORER_TIME_ENFORCED: &str = "SELECT t.id,t.version,t.submitted_by,t.approved_by,t.work_date,t.regular_hours,t.overtime_hours,t.status,t.note,t.rejection_reason FROM hr_time_entries t JOIN hr_engagements e ON e.id=t.engagement_id AND e.company_id=t.company_id WHERE t.engagement_id=$1 AND (SELECT ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=t.company_id AND starts_at<=workforce_history_clock.now_ms AND state<>'inactive' UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=t.company_id AND retained_at<=workforce_history_clock.now_ms AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='people-workforce' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=t.company_id AND starts_at<=workforce_history_clock.now_ms AND state<>'inactive' UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=t.company_id AND retained_at<=workforce_history_clock.now_ms AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='people' AND parent.package_version IN (1)))) FROM (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) workforce_history_clock) ORDER BY t.work_date DESC LIMIT 24";
/// Retained `people_payroll_rd_payroll_person_revisions` verbatim;
/// binds: engagement id.
pub const SQL_PEOPLE_EXPLORER_REVISIONS: &str = "SELECT * FROM hr_compensation_revisions WHERE engagement_id=$1 ORDER BY effective_from DESC,created_at DESC";
/// Retained `people_payroll_rd_payroll_recommended_pay` verbatim;
/// binds: company, position.
pub const SQL_PEOPLE_EXPLORER_RECOMMENDED_PAY: &str = "SELECT currency,monthly_amount_minor,version FROM (SELECT \"id\",\"company_id\",\"position_id\",\"version\",\"pay_group_id\",\"currency\",\"monthly_amount_minor\",\"created_by\",\"created_at\" FROM position_pay_defaults) position_pay_defaults WHERE company_id=$1 AND position_id=$2 ORDER BY version DESC LIMIT 1";
/// Retained `people_payroll_rd_payroll_recommended_leave` verbatim;
/// binds: company, level.
pub const SQL_PEOPLE_EXPLORER_RECOMMENDED_LEAVE: &str = "SELECT p.name,d.version, max(CASE WHEN t.code='annual' THEN r.grant_units END) annual_days, max(CASE WHEN t.code='sick' THEN r.grant_units END) sick_days FROM (SELECT \"id\",\"company_id\",\"level_id\",\"version\",\"policy_version_id\",\"created_by\",\"created_at\" FROM level_leave_defaults) d JOIN leave_policy_versions p ON p.id=d.policy_version_id JOIN leave_policy_rules r ON r.policy_version_id=p.id JOIN leave_types t ON t.id=r.leave_type_id WHERE d.company_id=$1 AND d.level_id=$2 AND d.version=(SELECT max(x.version) FROM (SELECT \"id\",\"company_id\",\"level_id\",\"version\",\"policy_version_id\",\"created_by\",\"created_at\" FROM level_leave_defaults) x WHERE x.company_id=d.company_id AND x.level_id=d.level_id) GROUP BY p.name,d.version";
/// Retained `people_payroll_rd_payroll_leave_assignment` verbatim;
/// binds: company, engagement.
pub const SQL_PEOPLE_EXPLORER_LEAVE_ASSIGNMENT: &str = "SELECT p.name,p.version,a.effective_from,a.effective_to FROM leave_policy_assignments a JOIN leave_policy_versions p ON p.id=a.policy_version_id WHERE a.company_id=$1 AND a.engagement_id=$2 AND a.effective_from<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (a.effective_to IS NULL OR a.effective_to>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) ORDER BY a.effective_from DESC LIMIT 1";

/// Retained `people_payroll_rd_org_position_packages_by_position` verbatim;
/// binds: company.
pub const SQL_PEOPLE_EXPLORER_LIFECYCLE_POSITIONS: &str = "SELECT p.id,p.title,p.version,p.requirements,p.branch_id,p.department_id,p.level_id,p.active,b.package_id,b.revision package_revision FROM organization_positions p LEFT JOIN (SELECT \"company_id\",\"position_id\",\"package_id\",\"revision\" FROM people_position_packages) b ON b.company_id=p.company_id AND b.position_id=p.id WHERE p.company_id=$1 ORDER BY p.title,p.id";
/// Retained `people_payroll_rd_lifecycle_access_packages` verbatim;
/// binds: company.
pub const SQL_PEOPLE_EXPLORER_LIFECYCLE_PACKAGES: &str =
    "SELECT * FROM people_access_packages WHERE company_id=$1 ORDER BY definition->>'name',id";
/// Retained `people_lifecycle_data_nodes` (Organization registry);
/// binds: company.
pub const SQL_PEOPLE_EXPLORER_LIFECYCLE_NODES: &str = "SELECT id,display_name name,kind FROM organization_nodes WHERE company_id=$1 AND status='active' ORDER BY display_name,id";
/// Retained `people_payroll_rd_iam_lifecycle_cases_hr` verbatim; binds:
/// company, branch, branch, department, department.
pub const SQL_PEOPLE_EXPLORER_LIFECYCLE_CASES_HR: &str = "SELECT c.*,CASE WHEN NOT EXISTS(SELECT 1 FROM iam_identities i JOIN iam_members m ON m.identity_id=i.id AND m.user_id=i.user_id AND m.company_id=i.company_id WHERE m.company_id=c.company_id AND m.person_id=c.person_id AND m.status='active') THEN 'not_required' WHEN NOT EXISTS(SELECT 1 FROM iam_identities i JOIN iam_members m ON m.identity_id=i.id AND m.user_id=i.user_id AND m.company_id=i.company_id WHERE m.company_id=c.company_id AND m.person_id=c.person_id AND m.status='active' AND NOT EXISTS(SELECT 1 FROM people_directory_operations o WHERE o.company_id=c.company_id AND o.connection_id=i.connection_id AND o.status='completed' AND o.result->>'verified'='true' AND o.definition->'action'->>'kind'='account.disable' AND o.definition->'action'->>'caseId'=c.id AND o.definition->'action'->>'objectId'=i.external_id)) THEN 'verified' ELSE 'pending' END AS \"directoryStatus\" FROM (SELECT \"id\", \"company_id\", \"person_id\", \"engagement_id\", \"kind\", \"status\", \"version\", \"effective_at\", \"package_id\", \"package_revision\", \"attempts\", \"next_attempt_at\", \"last_error\", \"definition\", \"review_snapshot\", \"authorizing_assignment_id\", \"created_by\", \"updated_at\", \"departure_reason\", \"workflow\" FROM people_lifecycle_cases) c JOIN (SELECT \"id\", \"person_id\", \"company_id\", \"branch_id\", \"department_id\", \"worker_type\", \"employment_type\", \"status\", \"start_date\", \"end_date\", \"manager_person_id\", \"job_title\", \"currency\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"pay_group_id\", \"level_id\", \"position_id\", \"self_service_top_level\" FROM hr_engagements) e ON e.id=c.engagement_id AND e.company_id=c.company_id WHERE c.company_id=$1 AND e.worker_type='employee' AND ($2::text IS NULL OR e.branch_id=$3) AND ($4::text IS NULL OR e.department_id=$5) ORDER BY c.updated_at DESC,c.id";
/// Retained `people_payroll_rd_iam_lifecycle_cases_restricted` verbatim;
/// binds: company, branch, branch, department, department.
pub const SQL_PEOPLE_EXPLORER_LIFECYCLE_CASES_RESTRICTED: &str = "SELECT c.id,c.company_id,c.person_id,c.engagement_id,c.kind,c.status,c.version,c.effective_at,c.package_id,c.package_revision,c.updated_at,CASE WHEN c.last_error IS NOT NULL THEN 'Preparation needs attention' ELSE NULL END AS last_error,CASE WHEN NOT EXISTS(SELECT 1 FROM iam_identities i JOIN iam_members m ON m.identity_id=i.id AND m.user_id=i.user_id AND m.company_id=i.company_id WHERE m.company_id=c.company_id AND m.person_id=c.person_id AND m.status='active') THEN 'not_required' WHEN NOT EXISTS(SELECT 1 FROM iam_identities i JOIN iam_members m ON m.identity_id=i.id AND m.user_id=i.user_id AND m.company_id=i.company_id WHERE m.company_id=c.company_id AND m.person_id=c.person_id AND m.status='active' AND NOT EXISTS(SELECT 1 FROM people_directory_operations o WHERE o.company_id=c.company_id AND o.connection_id=i.connection_id AND o.status='completed' AND o.result->>'verified'='true' AND o.definition->'action'->>'kind'='account.disable' AND o.definition->'action'->>'caseId'=c.id AND o.definition->'action'->>'objectId'=i.external_id)) THEN 'verified' ELSE 'pending' END AS \"directoryStatus\" FROM (SELECT \"id\", \"company_id\", \"person_id\", \"engagement_id\", \"kind\", \"status\", \"version\", \"effective_at\", \"package_id\", \"package_revision\", \"attempts\", \"next_attempt_at\", \"last_error\", \"definition\", \"review_snapshot\", \"authorizing_assignment_id\", \"created_by\", \"updated_at\", \"departure_reason\", \"workflow\" FROM people_lifecycle_cases) c JOIN (SELECT \"id\", \"person_id\", \"company_id\", \"branch_id\", \"department_id\", \"worker_type\", \"employment_type\", \"status\", \"start_date\", \"end_date\", \"manager_person_id\", \"job_title\", \"currency\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"pay_group_id\", \"level_id\", \"position_id\", \"self_service_top_level\" FROM hr_engagements) e ON e.id=c.engagement_id AND e.company_id=c.company_id WHERE c.company_id=$1 AND e.worker_type='employee' AND ($2::text IS NULL OR e.branch_id=$3) AND ($4::text IS NULL OR e.department_id=$5) ORDER BY c.updated_at DESC,c.id";
/// Retained `people_payroll_rd_lifecycle_preparation_tasks` verbatim;
/// binds: company.
pub const SQL_PEOPLE_EXPLORER_LIFECYCLE_TASKS: &str =
    "SELECT * FROM people_preparation_tasks WHERE company_id=$1 ORDER BY updated_at DESC,id";
/// Retained `people_payroll_rd_lifecycle_preparation_tasks_directory`
/// verbatim; binds: company.
pub const SQL_PEOPLE_EXPLORER_LIFECYCLE_TASKS_DIRECTORY: &str = "SELECT id,position_id,case_id,kind,title,status,assignee_id,version,updated_at,application_id,clearance_type FROM people_preparation_tasks WHERE company_id=$1 AND (clearance_type IS NULL OR clearance_type='directory') ORDER BY updated_at DESC,id";
/// Retained `people_payroll_rd_lifecycle_settings` verbatim; binds:
/// company.
pub const SQL_PEOPLE_EXPLORER_LIFECYCLE_SETTINGS: &str =
    "SELECT version,definition FROM people_lifecycle_settings WHERE company_id=$1";
/// Retained `people_payroll_rd_lifecycle_roster` verbatim; binds:
/// company, branch, branch, department, department.
pub const SQL_PEOPLE_EXPLORER_LIFECYCLE_ROSTER: &str = "SELECT p.id,p.legal_name \"name\",e.id \"engagementId\",e.position_id \"positionId\",e.manager_person_id \"managerPersonId\",e.status FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.company_id=$1 AND p.merged_into_id IS NULL AND e.worker_type='employee' AND (e.status!='ended' OR EXISTS(SELECT 1 FROM people_lifecycle_cases lc WHERE lc.engagement_id=e.id AND lc.company_id=e.company_id)) AND ($2::text IS NULL OR e.branch_id=$3) AND ($4::text IS NULL OR e.department_id=$5) ORDER BY p.legal_name,e.id";
/// Retained `people_payroll_rd_iam_lifecycle_preparation` verbatim;
/// binds: now ms, company.
pub const SQL_PEOPLE_EXPLORER_LIFECYCLE_PREPARATION: &str = "SELECT ap.engagement_id,ap.position_id,ap.package_id,ap.package_revision,people_application_active(ap.id,$1) active,op.status,EXISTS(SELECT 1 FROM (SELECT \"id\", \"operation_id\", \"application_id\", \"definition\", \"review_id\", \"assignment_id\" FROM people_provision_grants) g JOIN iam_reviews r ON r.id=g.review_id WHERE g.application_id=ap.id AND r.status='pending') OR EXISTS(SELECT 1 FROM (SELECT \"id\", \"company_id\", \"position_id\", \"case_id\", \"kind\", \"title\", \"status\", \"assignee_id\", \"version\", \"updated_at\", \"due_date\", \"responsibility\", \"privileged\", \"completed_by\", \"completed_at\", \"clearance_type\", \"completion_reason\", \"document_references\", \"application_id\" FROM people_preparation_tasks) t WHERE t.application_id=ap.id AND t.status='pending') AS pending FROM (SELECT \"id\", \"company_id\", \"person_id\", \"engagement_id\", \"position_id\", \"package_id\", \"package_revision\", \"definition\", \"source_kind\", \"scope\", \"case_id\", \"operation_id\", \"authorizing_assignment_id\", \"valid_from\", \"valid_until\", \"ended_at\", \"created_at\" FROM people_applied_packages) ap LEFT JOIN (SELECT \"id\", \"company_id\", \"definition\", \"evidence\", \"status\", \"version\", \"created_by\", \"assignment_id\", \"session_id\", \"created_at\", \"updated_at\", \"last_error\", \"steps\", \"next_attempt_at\" FROM people_provision_operations) op ON op.id=ap.operation_id WHERE ap.company_id=$2 AND ap.ended_at IS NULL";
/// Retained `pc_lifecycle_gpo_accounts` (Identity Access
/// `control_read_plan.rs`); binds: company.
pub const SQL_PEOPLE_EXPLORER_GPO_ACCOUNTS: &str = "SELECT DISTINCT m.person_id,i.connection_id,i.external_id FROM iam_members m JOIN iam_identities i ON i.id=m.identity_id AND i.company_id=m.company_id AND i.user_id=m.user_id WHERE m.company_id=$1 AND m.status='active' AND m.person_id IS NOT NULL AND i.enabled=true";
/// Retained `people_payroll_rd_lifecycle_gpo_jobs` verbatim; binds:
/// company.
pub const SQL_PEOPLE_EXPLORER_GPO_JOBS: &str = "SELECT j.position_id,j.person_id,j.engagement_id,j.account_id,j.status,j.connection_id, COALESCE(j.rule_id,'legacy-position:'||j.position_id) rule_id FROM (SELECT \"id\",\"company_id\",\"position_id\",\"person_id\",\"revision\",\"engagement_version\",\"connection_id\",\"gpo_id\",\"filter_group_id\",\"computer_target_ou_id\",\"desired_action\",\"status\",\"version\",\"attempts\",\"last_error\",\"directory_observed_at\",\"endpoint_observed_at\",\"created_at\",\"updated_at\",\"engagement_id\",\"account_id\",\"rule_id\",\"source_id\" FROM position_gpo_jobs) j JOIN (SELECT \"id\",\"company_id\",\"target_kind\",\"target_id\",\"version\",\"revision\",\"connection_id\",\"gpo_id\",\"user_filter_group_id\",\"computer_target_ou_id\",\"active\",\"directory_config_status\",\"directory_config_error\",\"legacy_position_id\",\"last_actor_id\",\"last_reason\",\"updated_at\" FROM organization_gpo_rules) r ON r.company_id=j.company_id AND r.id=COALESCE(j.rule_id,'legacy-position:'||j.position_id) AND r.revision=j.revision AND r.active WHERE j.company_id=$1 AND j.desired_action='add' AND j.status<>'superseded'";
/// Retained `people_payroll_rd_lifecycle_active_people` verbatim;
/// binds: company.
pub const SQL_PEOPLE_EXPLORER_LIFECYCLE_MANAGERS: &str = "SELECT DISTINCT p.id,p.legal_name name FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.company_id=$1 AND p.status='active' AND e.worker_type='employee' AND e.status='active' ORDER BY p.legal_name,p.id";
/// Retained `people_payroll_rd_iam_lifecycle_clearance_owners` verbatim;
/// binds: company, now ms.
pub const SQL_PEOPLE_EXPLORER_CLEARANCE_OWNERS: &str = "SELECT a.user_id id,coalesce(max(p.legal_name),a.user_id) \"name\",bool_or(iam_role_allows(a.role,a.company_id,'payroll.prepare') AND a.scope_kind='holding') payroll,bool_or(iam_role_allows(a.role,a.company_id,'finance.write') AND a.scope_kind='holding') finance,true equipment FROM assignments a LEFT JOIN (SELECT \"id\", \"user_id\", \"company_id\", \"legal_name\", \"preferred_name\", \"email\", \"phone\", \"country_code\", \"status\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"merged_into_id\", \"work_email\", \"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id AND p.merged_into_id IS NULL WHERE a.company_id=$1 AND iam_assignment_active(a.id,$2) GROUP BY a.user_id ORDER BY name";

/// Sibling `to_jsonb(x)` + `OFFSET 0` fence for wide retained rows
/// (`native_r3_payroll_deferred::wrap_json_row` precedent): the driver
/// row travels as one JSON value with retained column names.
fn wrap_json_row(statement: &str) -> String {
    format!("SELECT to_jsonb(x)::text AS image FROM ({statement} OFFSET 0) x")
}

fn image(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let text: String = row.try_get("image").map_err(|_| unavailable())?;
    serde_json::from_str(&text).map_err(|_| unavailable())
}

fn image_rows(rows: &[sqlx::postgres::PgRow]) -> Result<Vec<Value>, BusinessError> {
    rows.iter().map(image).collect()
}

fn text_of<'v>(row: &'v Value, key: &str) -> Option<&'v str> {
    row.get(key)
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())
}

fn map_err(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Pg ports for the branches this owner executes itself (selection,
/// authorize, directory options, private person, pay groups, lifecycle
/// facts, level history). Cross-owner branches fail closed until
/// composition binds them; use `bounded_people_explorer_ports` with a
/// composing implementation to serve the full aggregate. The GPO-rules
/// and workforce-controls bindings are consumed here: an absent GPO
/// binding fails `lifecycle` closed, an absent workforce binding omits
/// the `workforcePurchase` attach key (TS `disabled` parity).
pub struct PgPeopleExplorerPorts {
    pool: DatabasePool,
    pay_groups: PgPayGroupOptionsRead,
    workforce: Option<Arc<dyn WorkforcePurchaseControlsPort>>,
    gpo_rules: Option<Arc<dyn GpoRulesPort>>,
}

impl PgPeopleExplorerPorts {
    pub fn new(pool: DatabasePool) -> Self {
        Self::with_person_bindings(pool, None, None)
    }

    pub fn with_person_bindings(
        pool: DatabasePool,
        workforce: Option<Arc<dyn WorkforcePurchaseControlsPort>>,
        gpo_rules: Option<Arc<dyn GpoRulesPort>>,
    ) -> Self {
        Self {
            pay_groups: PgPayGroupOptionsRead::new(pool.clone()),
            workforce,
            gpo_rules,
            pool,
        }
    }
}

fn person_facts(row: &sqlx::postgres::PgRow) -> Result<PeopleExplorerFacts, BusinessError> {
    Ok(PeopleExplorerFacts {
        company_id: row.try_get("company_id").map_err(|_| unavailable())?,
        person_id: Some(row.try_get("person_id").map_err(|_| unavailable())?),
        engagement_id: Some(row.try_get("engagement_id").map_err(|_| unavailable())?),
    })
}

fn company_facts(row: &sqlx::postgres::PgRow) -> Result<PeopleExplorerFacts, BusinessError> {
    Ok(PeopleExplorerFacts {
        company_id: row.try_get("companyId").map_err(|_| unavailable())?,
        person_id: None,
        engagement_id: None,
    })
}

impl PeopleExplorerPorts for PgPeopleExplorerPorts {
    fn selection<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
        binding_id: &'a str,
        kind: PeopleExplorerKind,
        id: &'a str,
        archived: bool,
    ) -> PeopleExplorerFuture<'a, Option<PeopleExplorerFacts>> {
        if !scoped(actor, binding_id) {
            return Box::pin(async move { Err(scope_required()) });
        }
        // Verified-context completeness fails closed like the scope
        // assert: a missing/invalid role header never reaches the
        // assignment witness as a selection miss. An invalid selection
        // id stays a miss (404 at the orchestrator), as in TS.
        if actor.role.as_deref().is_none_or(|v| !valid_id(v)) {
            return Box::pin(async move { Err(scope_required()) });
        }
        if !valid_id(id) {
            return Box::pin(async move { Ok(None) });
        }
        let unit = PgUnitOfWork::new(self.pool.clone());
        let (company, branch, department, user, assignment, role, scope_kind, id, now) = (
            actor.company_id.clone(),
            actor.branch_id.clone(),
            actor.department_id.clone(),
            actor.user_id.clone(),
            actor.assignment_id.clone(),
            actor.role.clone().unwrap_or_default(),
            actor.assignment_scope.clone().unwrap_or_default(),
            id.to_owned(),
            now_ms(),
        );
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (company, branch, department, id, role, scope_kind, user, assignment) = (
                    company.clone(),
                    branch.clone(),
                    department.clone(),
                    id.clone(),
                    role.clone(),
                    scope_kind.clone(),
                    user.clone(),
                    assignment.clone(),
                );
                Box::pin(async move {
                    let active = sqlx::query(SQL_PEOPLE_EXPLORER_ASSIGNMENT)
                        .bind(&assignment)
                        .bind(&user)
                        .bind(&role)
                        .bind(&company)
                        .bind(&scope_kind)
                        .bind(now)
                        .bind(now)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?
                        .is_some();
                    if !active {
                        return Err(assignment_forbidden().into());
                    }
                    if kind == PeopleExplorerKind::Person {
                        let current = sqlx::query(SQL_PEOPLE_EXPLORER_PERSON)
                            .bind(id.as_str())
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        if let Some(row) = current {
                            return Ok(Some(person_facts(&row)?));
                        }
                        if !archived {
                            return Ok(None);
                        }
                        let archived_row = sqlx::query(SQL_PEOPLE_EXPLORER_PERSON_ARCHIVED)
                            .bind(company.as_str())
                            .bind(branch.as_deref())
                            .bind(branch.as_deref())
                            .bind(department.as_deref())
                            .bind(department.as_deref())
                            .bind(id.as_str())
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        return Ok(match archived_row {
                            Some(row) => Some(person_facts(&row)?),
                            None => None,
                        });
                    }
                    let row = match kind {
                        PeopleExplorerKind::Company | PeopleExplorerKind::Unassigned => {
                            sqlx::query(SQL_PEOPLE_EXPLORER_COMPANY_NODE)
                                .bind(id.as_str())
                                .fetch_optional(&mut *connection)
                                .await
                        }
                        PeopleExplorerKind::Position => {
                            sqlx::query(SQL_PEOPLE_EXPLORER_POSITION_COMPANY)
                                .bind(id.as_str())
                                .fetch_optional(&mut *connection)
                                .await
                        }
                        PeopleExplorerKind::Level => {
                            sqlx::query(SQL_PEOPLE_EXPLORER_LEVEL_COMPANY)
                                .bind(id.as_str())
                                .fetch_optional(&mut *connection)
                                .await
                        }
                        PeopleExplorerKind::Branch
                        | PeopleExplorerKind::Department
                        | PeopleExplorerKind::Team
                        | PeopleExplorerKind::Person => {
                            sqlx::query(SQL_PEOPLE_EXPLORER_NODE_COMPANY)
                                .bind(id.as_str())
                                .bind(kind.as_str())
                                .bind(kind.as_str())
                                .fetch_optional(&mut *connection)
                                .await
                        }
                    }
                    .map_err(|_| unavailable())?;
                    Ok(row.as_ref().map(company_facts).transpose()?)
                })
            })
            .await
            .map_err(map_err)
        })
    }

    fn organization<'a>(
        &'a self,
        _: &'a PeopleExplorerActor,
        _: &'a PeopleExplorerSearch,
    ) -> PeopleExplorerFuture<'a, Value> {
        Box::pin(async move { Err(unavailable()) })
    }
    fn person<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
        person_id: &'a str,
        engagement_id: &'a str,
    ) -> PeopleExplorerFuture<'a, Value> {
        if !valid_id(person_id) || !valid_id(engagement_id) {
            return Box::pin(async move { Err(unavailable()) });
        }
        // TS `readGetPersonLeavetime*` select the enforced statement
        // only in enforced mode; configuration failures propagate.
        let enforced = match people_enforcement_mode() {
            Ok(mode) => mode == PackageEnforcementMode::Enforced,
            Err(error) => return Box::pin(async move { Err(error) }),
        };
        let unit = PgUnitOfWork::new(self.pool.clone());
        let (company, branch, department, user, can_manage, can_comp, person_id, engagement) = (
            actor.company_id.clone(),
            actor.branch_id.clone(),
            actor.department_id.clone(),
            actor.user_id.clone(),
            actor.can_manage(),
            actor.has("people.compensation.read") || actor.has("people.compensation.payroll"),
            person_id.to_owned(),
            engagement_id.to_owned(),
        );
        let workforce = self.workforce.clone();
        let workforce_actor = actor.clone();
        Box::pin(async move {
            let mut out = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let (company, branch, department, user, person_id, engagement) = (
                        company.clone(),
                        branch.clone(),
                        department.clone(),
                        user.clone(),
                        person_id.clone(),
                        engagement.clone(),
                    );
                    Box::pin(async move {
                        let row = sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(
                            SQL_PEOPLE_EXPLORER_DIRECTORY_PERSON,
                        )))
                        .bind(engagement.as_str())
                        .bind(engagement.as_str())
                        .bind(person_id.as_str())
                        .bind(company.as_str())
                        .bind(engagement.as_str())
                        .bind(engagement.as_str())
                        .bind(branch.as_deref())
                        .bind(branch.as_deref())
                        .bind(department.as_deref())
                        .bind(department.as_deref())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?
                        .as_ref()
                        .map(image)
                        .transpose()?;
                        let mut person = row.ok_or_else(person_not_found)?;
                        let private_access = can_comp
                            || (person.get("user_id").and_then(Value::as_str)
                                == Some(user.as_str()));
                        if !can_manage && !private_access {
                            return Err(person_details_forbidden().into());
                        }
                        let compensation = if private_access {
                            sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(
                                SQL_PEOPLE_EXPLORER_COMPENSATION,
                            )))
                            .bind(engagement.as_str())
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?
                            .as_ref()
                            .map(image)
                            .transpose()?
                        } else {
                            None
                        };
                        let (leave, time) = if private_access {
                            let leave_rows =
                                sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(if enforced {
                                    SQL_PEOPLE_EXPLORER_LEAVE_ENFORCED
                                } else {
                                    SQL_PEOPLE_EXPLORER_LEAVE_OPEN
                                })))
                                .bind(person_id.as_str())
                                .bind(company.as_str())
                                .bind(branch.as_deref())
                                .bind(branch.as_deref())
                                .fetch_all(&mut *connection)
                                .await
                                .map_err(|_| unavailable())?;
                            let time_rows =
                                sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(if enforced {
                                    SQL_PEOPLE_EXPLORER_TIME_ENFORCED
                                } else {
                                    SQL_PEOPLE_EXPLORER_TIME_OPEN
                                })))
                                .bind(engagement.as_str())
                                .fetch_all(&mut *connection)
                                .await
                                .map_err(|_| unavailable())?;
                            (image_rows(&leave_rows)?, image_rows(&time_rows)?)
                        } else {
                            (Vec::new(), Vec::new())
                        };
                        if !private_access && let Some(object) = person.as_object_mut() {
                            object.insert("phone".to_owned(), Value::Null);
                        }
                        if let Some(compensation) = &compensation
                            && let (Some(target), Some(source)) =
                                (person.as_object_mut(), compensation.as_object())
                        {
                            for (key, value) in source {
                                target.insert(key.clone(), value.clone());
                            }
                        }
                        let revisions = if private_access {
                            let rows = sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(
                                SQL_PEOPLE_EXPLORER_REVISIONS,
                            )))
                            .bind(engagement.as_str())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                            image_rows(&rows)?
                        } else {
                            Vec::new()
                        };
                        let recommended_pay =
                            if private_access && text_of(&person, "position_id").is_some() {
                                let position_id = text_of(&person, "position_id")
                                    .unwrap_or_default()
                                    .to_owned();
                                sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(
                                    SQL_PEOPLE_EXPLORER_RECOMMENDED_PAY,
                                )))
                                .bind(company.as_str())
                                .bind(position_id.as_str())
                                .fetch_optional(&mut *connection)
                                .await
                                .map_err(|_| unavailable())?
                                .as_ref()
                                .map(image)
                                .transpose()?
                            } else {
                                None
                            };
                        let recommended_leave = if text_of(&person, "level_id").is_some() {
                            let level_id =
                                text_of(&person, "level_id").unwrap_or_default().to_owned();
                            sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(
                                SQL_PEOPLE_EXPLORER_RECOMMENDED_LEAVE,
                            )))
                            .bind(company.as_str())
                            .bind(level_id.as_str())
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?
                            .as_ref()
                            .map(image)
                            .transpose()?
                        } else {
                            None
                        };
                        let leave_assignment = if text_of(&person, "engagement_id").is_some() {
                            sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(
                                SQL_PEOPLE_EXPLORER_LEAVE_ASSIGNMENT,
                            )))
                            .bind(company.as_str())
                            .bind(engagement.as_str())
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?
                            .as_ref()
                            .map(image)
                            .transpose()?
                        } else {
                            None
                        };
                        let mut out = Map::new();
                        out.insert("person".to_owned(), person);
                        out.insert("leave".to_owned(), Value::Array(leave));
                        out.insert("time".to_owned(), Value::Array(time));
                        out.insert("privateAccess".to_owned(), json!(private_access));
                        out.insert("revisions".to_owned(), Value::Array(revisions));
                        out.insert(
                            "recommendedPay".to_owned(),
                            recommended_pay.unwrap_or(Value::Null),
                        );
                        out.insert(
                            "recommendedLeave".to_owned(),
                            recommended_leave.unwrap_or(Value::Null),
                        );
                        out.insert(
                            "leaveAssignment".to_owned(),
                            leave_assignment.unwrap_or(Value::Null),
                        );
                        Ok(Value::Object(out))
                    })
                })
                .await
                .map_err(map_err)?;
            if let Some(port) = workforce
                && let Some(controls) = port.workforce_purchase_controls(&workforce_actor).await?
                && let Some(object) = out.as_object_mut()
            {
                object.insert("workforcePurchase".to_owned(), controls);
            }
            Ok(out)
        })
    }
    fn directory_options<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let (company, branch, department) = (
            actor.company_id.clone(),
            actor.branch_id.clone(),
            actor.department_id.clone(),
        );
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (company, branch, department) =
                    (company.clone(), branch.clone(), department.clone());
                Box::pin(async move {
                    let rows = sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(
                        SQL_PEOPLE_EXPLORER_DIRECTORY_NODES,
                    )))
                    .bind(company.as_str())
                    .bind(branch.as_deref())
                    .bind(branch.as_deref())
                    .bind(department.as_deref())
                    .bind(department.as_deref())
                    .fetch_all(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?;
                    Ok(Value::Array(image_rows(&rows)?))
                })
            })
            .await
            .map_err(map_err)
        })
    }
    fn staff<'a>(&'a self, _: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
        Box::pin(async move { Err(unavailable()) })
    }
    fn payroll<'a>(&'a self, actor: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
        let company = actor.company_id.clone();
        Box::pin(async move {
            let groups = self.pay_groups.options(&company).await?;
            Ok(Value::Array(
                groups
                    .iter()
                    .map(|group| {
                        json!({
                            "id": group.id,
                            "name": group.name,
                            "currency": group.currency,
                            "frequency": group.frequency,
                        })
                    })
                    .collect(),
            ))
        })
    }
    fn lifecycle<'a>(&'a self, actor: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
        // Retained `readable(actor)` gate; the explorer orchestrator
        // already requires `people.manage`, so this passes there.
        if !(actor.has("people.manage")
            || actor.has("iam.read")
            || actor.has("organization.manage"))
        {
            return Box::pin(async move { Err(permission_required()) });
        }
        let Some(gpo) = self.gpo_rules.clone() else {
            return Box::pin(async move { Err(unavailable()) });
        };
        let unit = PgUnitOfWork::new(self.pool.clone());
        let (company, branch, department, hr_view, now) = (
            actor.company_id.clone(),
            actor.branch_id.clone(),
            actor.department_id.clone(),
            actor.can_manage(),
            now_ms(),
        );
        let actor = actor.clone();
        Box::pin(async move {
            let gpo_policies = gpo.effective_gpo_rules(&actor).await?;
            let raw = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let (company, branch, department) =
                        (company.clone(), branch.clone(), department.clone());
                    Box::pin(async move {
                        let all = |rows: Vec<sqlx::postgres::PgRow>| image_rows(&rows);
                        let positions = sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(
                            SQL_PEOPLE_EXPLORER_LIFECYCLE_POSITIONS,
                        )))
                        .bind(company.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                        let positions = all(positions)?;
                        let packages = sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(
                            SQL_PEOPLE_EXPLORER_LIFECYCLE_PACKAGES,
                        )))
                        .bind(company.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                        let packages = all(packages)?;
                        let cases = sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(if hr_view {
                            SQL_PEOPLE_EXPLORER_LIFECYCLE_CASES_HR
                        } else {
                            SQL_PEOPLE_EXPLORER_LIFECYCLE_CASES_RESTRICTED
                        })))
                        .bind(company.as_str())
                        .bind(branch.as_deref())
                        .bind(branch.as_deref())
                        .bind(department.as_deref())
                        .bind(department.as_deref())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                        let cases = all(cases)?;
                        let tasks = sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(if hr_view {
                            SQL_PEOPLE_EXPLORER_LIFECYCLE_TASKS
                        } else {
                            SQL_PEOPLE_EXPLORER_LIFECYCLE_TASKS_DIRECTORY
                        })))
                        .bind(company.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                        let tasks = all(tasks)?;
                        let settings_row = sqlx::query(SQL_PEOPLE_EXPLORER_LIFECYCLE_SETTINGS)
                            .bind(company.as_str())
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        let settings = match settings_row {
                            Some(row) => {
                                let version = row
                                    .try_get::<i64, _>("version")
                                    .or_else(|_| row.try_get::<i32, _>("version").map(i64::from))
                                    .map_err(|_| unavailable())?;
                                let definition = match row.try_get::<Value, _>("definition") {
                                    Ok(value) => value,
                                    Err(_) => {
                                        let text: String =
                                            row.try_get("definition").map_err(|_| unavailable())?;
                                        serde_json::from_str(&text).map_err(|_| unavailable())?
                                    }
                                };
                                Some(json!({"version": version, "definition": definition}))
                            }
                            None => None,
                        };
                        let roster = sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(
                            SQL_PEOPLE_EXPLORER_LIFECYCLE_ROSTER,
                        )))
                        .bind(company.as_str())
                        .bind(branch.as_deref())
                        .bind(branch.as_deref())
                        .bind(department.as_deref())
                        .bind(department.as_deref())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                        let roster = all(roster)?;
                        let preparation = sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(
                            SQL_PEOPLE_EXPLORER_LIFECYCLE_PREPARATION,
                        )))
                        .bind(now)
                        .bind(company.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                        let preparation = all(preparation)?;
                        let gpo_accounts = sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(
                            SQL_PEOPLE_EXPLORER_GPO_ACCOUNTS,
                        )))
                        .bind(company.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                        let gpo_accounts = all(gpo_accounts)?;
                        let gpo_jobs = sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(
                            SQL_PEOPLE_EXPLORER_GPO_JOBS,
                        )))
                        .bind(company.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                        let gpo_jobs = all(gpo_jobs)?;
                        let managers = sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(
                            SQL_PEOPLE_EXPLORER_LIFECYCLE_MANAGERS,
                        )))
                        .bind(company.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                        let managers = all(managers)?;
                        let nodes = sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(
                            SQL_PEOPLE_EXPLORER_LIFECYCLE_NODES,
                        )))
                        .bind(company.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                        let nodes = all(nodes)?;
                        let clearance_owners = sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(
                            SQL_PEOPLE_EXPLORER_CLEARANCE_OWNERS,
                        )))
                        .bind(company.as_str())
                        .bind(now)
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                        let clearance_owners = all(clearance_owners)?;
                        Ok(LifecycleRaw {
                            positions,
                            packages,
                            cases,
                            tasks,
                            settings,
                            roster,
                            preparation,
                            gpo_accounts,
                            gpo_jobs,
                            managers,
                            nodes,
                            clearance_owners,
                        })
                    })
                })
                .await
                .map_err(map_err)?;
            Ok(shape_lifecycle(&actor, now, gpo_policies, raw))
        })
    }
    fn branding<'a>(&'a self, _: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
        Box::pin(async move { Err(unavailable()) })
    }
    fn administration<'a>(&'a self, _: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
        Box::pin(async move { Err(unavailable()) })
    }
    fn authority<'a>(&'a self, _: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
        Box::pin(async move { Err(unavailable()) })
    }
    fn history<'a>(
        &'a self,
        _: &'a PeopleExplorerActor,
        engagement_id: Option<&'a str>,
    ) -> PeopleExplorerFuture<'a, Value> {
        let Some(engagement_id) = engagement_id else {
            return Box::pin(async move { Ok(json!([])) });
        };
        if !valid_id(engagement_id) {
            return Box::pin(async move { Err(unavailable()) });
        }
        let unit = PgUnitOfWork::new(self.pool.clone());
        let engagement_id = engagement_id.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let engagement_id = engagement_id.clone();
                Box::pin(async move {
                    let rows = sqlx::query(SQL_PEOPLE_EXPLORER_LEVEL_HISTORY)
                        .bind(engagement_id.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let mut out = Vec::with_capacity(rows.len());
                    for row in &rows {
                        out.push(json!({
                            "created_at": row.try_get::<i64, _>("created_at").map_err(|_| unavailable())?,
                            "reason": row.try_get::<String, _>("reason").map_err(|_| unavailable())?,
                            "level_name": row.try_get::<Option<String>, _>("level_name").map_err(|_| unavailable())?,
                            "previous_level_name": row.try_get::<Option<String>, _>("previous_level_name").map_err(|_| unavailable())?,
                        }));
                    }
                    Ok(Value::Array(out))
                })
            })
            .await
            .map_err(map_err)
        })
    }
}

/// Raw lifecycle read rows before retained shaping.
struct LifecycleRaw {
    positions: Vec<Value>,
    packages: Vec<Value>,
    cases: Vec<Value>,
    tasks: Vec<Value>,
    settings: Option<Value>,
    roster: Vec<Value>,
    preparation: Vec<Value>,
    gpo_accounts: Vec<Value>,
    gpo_jobs: Vec<Value>,
    managers: Vec<Value>,
    nodes: Vec<Value>,
    clearance_owners: Vec<Value>,
}

fn visible_row(actor: &PeopleExplorerActor, row: &Value) -> bool {
    (actor.branch_id.is_none()
        || row.get("branch_id").and_then(Value::as_str) == actor.branch_id.as_deref())
        && (actor.department_id.is_none()
            || row.get("department_id").and_then(Value::as_str) == actor.department_id.as_deref())
}

fn number_of(row: &Value, key: &str) -> Option<f64> {
    let value = row.get(key)?;
    value
        .as_i64()
        .map(|n| n as f64)
        .or_else(|| value.as_u64().map(|n| n as f64))
        .or_else(|| value.as_f64())
}

/// Retained `peopleLifecycleData` shaping (`application/people-lifecycle.ts`),
/// over rows already read. Pure: unit-tested without a database.
fn shape_lifecycle(
    actor: &PeopleExplorerActor,
    now: i64,
    gpo_policies: Vec<Value>,
    raw: LifecycleRaw,
) -> Value {
    let hr_view = actor.can_manage();
    let scoped = actor.branch_id.is_some() || actor.department_id.is_some();
    let mut positions: Vec<Value> = raw
        .positions
        .into_iter()
        .filter(|row| visible_row(actor, row))
        .collect();
    for position in &mut positions {
        let id = text_of(position, "id").unwrap_or_default().to_owned();
        let owned: Vec<&Value> = gpo_policies
            .iter()
            .filter(|policy| text_of(policy, "position_id") == Some(id.as_str()))
            .collect();
        let status = if owned.is_empty() {
            Value::Null
        } else if owned
            .iter()
            .any(|p| p.get("directory_config_status").and_then(Value::as_str) == Some("blocked"))
        {
            json!("blocked")
        } else if owned.iter().all(|p| {
            p.get("directory_config_status").and_then(Value::as_str) == Some("directory_applied")
        }) {
            json!("directory_applied")
        } else {
            json!("pending")
        };
        if let Some(object) = position.as_object_mut() {
            object.insert(
                "gpo".to_owned(),
                json!({"mapped": !owned.is_empty(), "directoryStatus": status}),
            );
        }
    }
    let mut packages = raw.packages;
    if scoped {
        let position_packages: Vec<Option<&str>> =
            positions.iter().map(|p| text_of(p, "package_id")).collect();
        packages.retain(|package| {
            position_packages
                .iter()
                .any(|id| *id == text_of(package, "id"))
        });
    }
    let mut cases = raw.cases;
    for case in &mut cases {
        let cutoff = matches!(
            case.get("status").and_then(Value::as_str),
            Some("scheduled" | "completed")
        ) && number_of(case, "effective_at").is_some_and(|at| at <= now as f64);
        if let Some(object) = case.as_object_mut() {
            object.insert("cutoffEffective".to_owned(), json!(cutoff));
        }
    }
    let position_ids: Vec<Option<&str>> = positions.iter().map(|p| text_of(p, "id")).collect();
    let case_ids: Vec<Option<&str>> = cases.iter().map(|c| text_of(c, "id")).collect();
    let can_iam_directory = actor.has("iam.directory.manage");
    let mut tasks: Vec<Value> = raw
        .tasks
        .into_iter()
        .filter(|task| {
            if let Some(position_id) = text_of(task, "position_id") {
                position_ids.contains(&Some(position_id))
            } else if text_of(task, "application_id").is_some() {
                !scoped && can_iam_directory
            } else {
                text_of(task, "case_id")
                    .is_some_and(|case_id| case_ids.contains(&Some(case_id)))
            }
        })
        .collect();
    for task in &mut tasks {
        if let Some(object) = task.as_object_mut() {
            object.insert("document_references".to_owned(), json!([]));
            if matches!(
                object.get("clearance_type").and_then(Value::as_str),
                Some("finance" | "payroll")
            ) {
                object.remove("completion_reason");
            }
        }
    }
    let mut roster = raw.roster;
    for employee in &mut roster {
        let engagement = text_of(employee, "engagementId");
        let position = text_of(employee, "positionId")
            .and_then(|id| positions.iter().find(|p| text_of(p, "id") == Some(id)));
        let applied: Vec<&Value> = raw
            .preparation
            .iter()
            .filter(|row| row.get("engagement_id").and_then(Value::as_str) == engagement)
            .collect();
        let it_status = if applied
            .iter()
            .any(|row| row.get("status").and_then(Value::as_str) == Some("blocked"))
        {
            "problem"
        } else if applied.iter().any(|row| {
            matches!(
                row.get("status").and_then(Value::as_str),
                Some("queued" | "running" | "retry")
            ) || row.get("pending").and_then(Value::as_bool) == Some(true)
        }) {
            "working"
        } else if position.is_some()
            && applied.iter().any(|row| {
                row.get("active").and_then(Value::as_bool) == Some(true)
                    && row.get("position_id") == employee.get("positionId")
                    && row.get("package_id")
                        == position.map(|p| p.get("package_id")).unwrap_or(None)
                    && row.get("package_revision")
                        == position.map(|p| p.get("package_revision")).unwrap_or(None)
            })
        {
            "ready"
        } else {
            "waiting"
        };
        let position_id = text_of(employee, "positionId").map(str::to_owned);
        let policies: Vec<&Value> = position_id
            .as_deref()
            .map(|id| {
                gpo_policies
                    .iter()
                    .filter(|policy| text_of(policy, "position_id") == Some(id))
                    .collect()
            })
            .unwrap_or_default();
        let delivery = if text_of(employee, "status") != Some("active") || policies.is_empty() {
            "none".to_owned()
        } else {
            let mut deliveries: Vec<&str> = Vec::new();
            for policy in &policies {
                if policy
                    .get("directory_config_status")
                    .and_then(Value::as_str)
                    == Some("blocked")
                {
                    deliveries.push("blocked");
                    continue;
                }
                let accounts: Vec<&Value> = raw
                    .gpo_accounts
                    .iter()
                    .filter(|account| {
                        account.get("person_id") == employee.get("id")
                            && account.get("connection_id") == policy.get("connection_id")
                    })
                    .collect();
                let jobs: Vec<&Value> = raw
                    .gpo_jobs
                    .iter()
                    .filter(|job| {
                        job.get("rule_id") == policy.get("id")
                            && job.get("connection_id") == policy.get("connection_id")
                            && job.get("position_id") == employee.get("positionId")
                            && job.get("person_id") == employee.get("id")
                            && job.get("engagement_id") == employee.get("engagementId")
                    })
                    .collect();
                if jobs
                    .iter()
                    .any(|job| job.get("status").and_then(Value::as_str) == Some("blocked"))
                {
                    deliveries.push("blocked");
                    continue;
                }
                if accounts.is_empty() {
                    deliveries.push("awaiting_identity");
                    continue;
                }
                let applied_all = policy
                    .get("directory_config_status")
                    .and_then(Value::as_str)
                    == Some("directory_applied")
                    && accounts.iter().all(|account| {
                        jobs.iter().any(|job| {
                            job.get("account_id") == account.get("external_id")
                                && job.get("status").and_then(Value::as_str)
                                    == Some("directory_applied")
                        })
                    });
                deliveries.push(if applied_all {
                    "directory_applied"
                } else {
                    "queued"
                });
            }
            if deliveries.contains(&"blocked") {
                "blocked"
            } else if deliveries.contains(&"awaiting_identity") {
                "awaiting_identity"
            } else if deliveries.contains(&"queued") {
                "queued"
            } else {
                "directory_applied"
            }
            .to_owned()
        };
        if let Some(object) = employee.as_object_mut() {
            object.insert("itStatus".to_owned(), json!(it_status));
            object.insert("gpoDelivery".to_owned(), json!(delivery));
        }
    }
    let settings = {
        let (version, definition) = match &raw.settings {
            Some(row) => (
                row.get("version").cloned().unwrap_or_else(|| json!(0)),
                row.get("definition").cloned(),
            ),
            None => (json!(0), None),
        };
        let mut out = Map::new();
        out.insert("version".to_owned(), version);
        if hr_view {
            out.insert("itAssigneeId".to_owned(), Value::Null);
            out.insert("onboardingTasks".to_owned(), json!([]));
            out.insert(
                "offboardingTasks".to_owned(),
                json!([
                    "Hand over work and pending approvals",
                    "Return assigned equipment"
                ]),
            );
            if let Some(definition) = definition.as_ref().and_then(Value::as_object) {
                for (key, value) in definition {
                    out.insert(key.clone(), value.clone());
                }
            }
        } else {
            out.insert(
                "itAssigneeId".to_owned(),
                definition
                    .as_ref()
                    .and_then(|d| d.get("itAssigneeId"))
                    .cloned()
                    .unwrap_or(Value::Null),
            );
            out.insert("onboardingTasks".to_owned(), json!([]));
            out.insert("offboardingTasks".to_owned(), json!([]));
        }
        Value::Object(out)
    };
    let mut out = Map::new();
    out.insert(
        "clearanceOwners".to_owned(),
        if hr_view {
            Value::Array(raw.clearance_owners)
        } else {
            json!([])
        },
    );
    out.insert("roster".to_owned(), Value::Array(roster));
    out.insert(
        "managers".to_owned(),
        if hr_view {
            Value::Array(raw.managers)
        } else {
            json!([])
        },
    );
    out.insert("nodes".to_owned(), Value::Array(raw.nodes));
    out.insert("positions".to_owned(), Value::Array(positions));
    out.insert("packages".to_owned(), Value::Array(packages));
    out.insert("cases".to_owned(), Value::Array(cases));
    out.insert("tasks".to_owned(), Value::Array(tasks));
    out.insert("settings".to_owned(), settings);
    out.insert(
        "canPrepare".to_owned(),
        json!(actor.has("iam.directory.manage") && !scoped),
    );
    out.insert("canManage".to_owned(), json!(hr_view));
    out.insert("canReview".to_owned(), json!(actor.has("iam.manage")));
    Value::Object(out)
}

/// Composing bundle: owner Pg branches delegate to
/// [`PgPeopleExplorerPorts`]; the five cross-owner branches delegate to
/// their binding or fail closed `unavailable` when unbound.
pub struct BoundedPeopleExplorerPorts {
    inner: PgPeopleExplorerPorts,
    organization: Option<Arc<dyn OrganizationOverviewPort>>,
    staff: Option<Arc<dyn StaffSettingsPort>>,
    branding: Option<Arc<dyn BrandProfilesPort>>,
    administration: Option<Arc<dyn AdministrationAccessPort>>,
    authority: Option<Arc<dyn AppointmentOverviewPort>>,
}

/// Owner-local `bounded_people_explorer_ports` equivalent (r15w13 §5):
/// builds the Pg selection/payroll/history/directory/person/lifecycle
/// branches from `pool` and binds the cross-owner branches from
/// `bindings`. The lead mounts the returned ports per Holding target.
pub fn bounded_people_explorer_ports(
    pool: DatabasePool,
    bindings: PeopleExplorerBindings,
) -> Arc<dyn PeopleExplorerPorts> {
    Arc::new(BoundedPeopleExplorerPorts {
        inner: PgPeopleExplorerPorts::with_person_bindings(
            pool,
            bindings.workforce_purchase_controls,
            bindings.gpo_rules,
        ),
        organization: bindings.organization,
        staff: bindings.staff,
        branding: bindings.branding,
        administration: bindings.administration,
        authority: bindings.authority,
    })
}

impl PeopleExplorerPorts for BoundedPeopleExplorerPorts {
    fn selection<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
        binding_id: &'a str,
        kind: PeopleExplorerKind,
        id: &'a str,
        archived: bool,
    ) -> PeopleExplorerFuture<'a, Option<PeopleExplorerFacts>> {
        self.inner.selection(actor, binding_id, kind, id, archived)
    }
    fn organization<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
        search: &'a PeopleExplorerSearch,
    ) -> PeopleExplorerFuture<'a, Value> {
        match &self.organization {
            Some(port) => port.overview(actor, search),
            None => Box::pin(async move { Err(unavailable()) }),
        }
    }
    fn person<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
        person_id: &'a str,
        engagement_id: &'a str,
    ) -> PeopleExplorerFuture<'a, Value> {
        self.inner.person(actor, person_id, engagement_id)
    }
    fn directory_options<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Value> {
        self.inner.directory_options(actor)
    }
    fn staff<'a>(&'a self, actor: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
        match &self.staff {
            Some(port) => port.staff_settings(actor),
            None => Box::pin(async move { Err(unavailable()) }),
        }
    }
    fn payroll<'a>(&'a self, actor: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
        self.inner.payroll(actor)
    }
    fn lifecycle<'a>(&'a self, actor: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
        self.inner.lifecycle(actor)
    }
    fn branding<'a>(&'a self, actor: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
        match &self.branding {
            Some(port) => port.brand_profiles(actor),
            None => Box::pin(async move { Err(unavailable()) }),
        }
    }
    fn administration<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Value> {
        match &self.administration {
            Some(port) => port.administration_access(actor),
            None => Box::pin(async move { Err(unavailable()) }),
        }
    }
    fn authority<'a>(&'a self, actor: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
        match &self.authority {
            Some(port) => port.appointment_overview(actor),
            None => Box::pin(async move { Err(unavailable()) }),
        }
    }
    fn history<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
        engagement_id: Option<&'a str>,
    ) -> PeopleExplorerFuture<'a, Value> {
        self.inner.history(actor, engagement_id)
    }
}

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const CONTEXT_ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");
const CONTEXT_ASSIGNMENT_SCOPE: HeaderName =
    HeaderName::from_static("x-erpx-context-assignment-scope");
const CONTEXT_SCOPE_HOLDING: HeaderName = HeaderName::from_static("x-erpx-context-scope-holding");
const CONTEXT_SCOPE_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-scope-company");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");

struct AppState {
    targets: BTreeMap<(String, String), (PeopleExplorerTarget, Arc<dyn PeopleExplorerPorts>)>,
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response()
}

fn unique(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid_selection());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid_selection()))
        .transpose()
}

fn required(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let value = unique(headers, name)?
        .filter(|v| valid_id(v))
        .ok_or_else(invalid_selection)?;
    Ok(value.to_owned())
}

fn optional_id(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    Ok(unique(headers, name)?
        .filter(|value| valid_id(value))
        .map(str::to_owned))
}

fn actor(headers: &HeaderMap, binding_id: &str) -> Result<PeopleExplorerActor, BusinessError> {
    let permissions = unique(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(PeopleExplorerActor {
        holding_id: binding_id.to_owned(),
        scope_holding_id: optional_id(headers, CONTEXT_SCOPE_HOLDING)?,
        scope_company_id: optional_id(headers, CONTEXT_SCOPE_COMPANY)?,
        company_id: required(headers, CONTEXT_COMPANY)?,
        user_id: required(headers, CONTEXT_USER)?,
        assignment_id: required(headers, CONTEXT_ASSIGNMENT)?,
        role: optional_id(headers, CONTEXT_ROLE)?,
        assignment_scope: optional_id(headers, CONTEXT_ASSIGNMENT_SCOPE)?,
        permissions,
        branch_id: optional_id(headers, WORKSPACE_BRANCH)?,
        department_id: optional_id(headers, WORKSPACE_DEPARTMENT)?,
    })
}

type Configured =
    BTreeMap<(String, String), (PeopleExplorerTarget, Arc<dyn PeopleExplorerPorts>)>;

fn configure(
    entries: impl IntoIterator<Item = (PeopleExplorerTarget, Arc<dyn PeopleExplorerPorts>)>,
) -> Result<Configured, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, ports) in entries {
        if target.host.is_empty()
            || target.host.len() > 253
            || !valid_slug(&target.holding_slug)
            || !valid_id(&target.binding_id)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    (target, ports),
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(configured)
}

fn finish(
    targets: BTreeMap<(String, String), (PeopleExplorerTarget, Arc<dyn PeopleExplorerPorts>)>,
) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/explorer-detail",
            get(detail),
        )
        .with_state(Arc::new(AppState { targets }))
}

/// Router for the lead to mount on the private native People Payroll axum
/// service. Each target carries its exact Holding binding and ports.
pub fn router(
    targets: Vec<(PeopleExplorerTarget, Arc<dyn PeopleExplorerPorts>)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

/// Reader-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(PeopleExplorerTarget, Arc<dyn PeopleExplorerPorts>)>,
) -> Result<Router, BusinessError> {
    router(targets)
}

fn ok(data: Value) -> Response {
    let mut response = (StatusCode::OK, Json(json!({"data": data}))).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = |at: usize| -> Option<u8> {
                    let digit = |byte: u8| -> Option<u8> {
                        match byte {
                            b'0'..=b'9' => Some(byte - b'0'),
                            b'a'..=b'f' => Some(byte - b'a' + 10),
                            b'A'..=b'F' => Some(byte - b'A' + 10),
                            _ => None,
                        }
                    };
                    Some(digit(bytes[at])? * 16 + digit(bytes[at + 1])?)
                };
                match hex(index + 1) {
                    Some(byte) => {
                        out.push(byte);
                        index += 3;
                    }
                    None => {
                        out.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Retained `Object.fromEntries(searchParams)`: percent-decoded, a bare
/// key yields `""`, and the last occurrence of a repeated key wins.
fn params(query: Option<&str>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(query) = query {
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            out.insert(percent_decode(key), percent_decode(value));
        }
    }
    out
}

async fn detail(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = request.uri().query().map(str::to_owned);
    let result = async {
        let host = unique(&headers, header::HOST)?
            .filter(|host| !host.is_empty() && host.len() <= 253)
            .ok_or_else(not_found)?;
        let (target, ports) = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(not_found)?;
        let who = actor(&headers, &target.binding_id)?;
        let query = params(query.as_deref());
        let get = |name: &str| query.get(name).map(String::as_str);
        // Retained route zod bounds, in retained failure order.
        let kind = get("kind")
            .and_then(PeopleExplorerKind::parse)
            .ok_or_else(invalid_selection)?;
        let id = get("id")
            .filter(|v| !v.is_empty() && v.len() <= 180)
            .ok_or_else(invalid_selection)?;
        let tab = get("tab")
            .filter(|v| !v.is_empty() && v.len() <= 40)
            .ok_or_else(invalid_selection)?;
        let archived = match get("archived") {
            None | Some("false") => false,
            Some("true") => true,
            _ => return Err(invalid_selection()),
        };
        if !valid_change(get("changeId"), 200, 1)
            || !valid_change(get("changeState"), 20, 0)
            || !valid_change(get("changeQuery"), 120, 0)
            || !valid_change(get("changePage"), 12, 0)
        {
            return Err(invalid_selection());
        }
        let changes: Vec<(String, String)> =
            ["changeId", "changeState", "changeQuery", "changePage"]
                .iter()
                .filter_map(|name| get(name).map(|value| ((*name).to_owned(), value.to_owned())))
                .collect();
        people_explorer_detail(
            ports.as_ref(),
            PeopleExplorerDetailRequest {
                actor: &who,
                binding_id: &target.binding_id,
                holding_slug: &slug,
                kind,
                id,
                tab,
                archived,
                changes: &changes,
            },
        )
        .await
    }
    .await;
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakePorts {
        facts: Option<PeopleExplorerFacts>,
    }

    impl PeopleExplorerPorts for FakePorts {
        fn selection<'a>(
            &'a self,
            _: &'a PeopleExplorerActor,
            _: &'a str,
            _: PeopleExplorerKind,
            _: &'a str,
            _: bool,
        ) -> PeopleExplorerFuture<'a, Option<PeopleExplorerFacts>> {
            let facts = self.facts.clone();
            Box::pin(async move { Ok(facts) })
        }
        fn organization<'a>(
            &'a self,
            _: &'a PeopleExplorerActor,
            _: &'a PeopleExplorerSearch,
        ) -> PeopleExplorerFuture<'a, Value> {
            Box::pin(async move { Ok(json!({"id": "org-1"})) })
        }
        fn person<'a>(
            &'a self,
            _: &'a PeopleExplorerActor,
            _: &'a str,
            _: &'a str,
        ) -> PeopleExplorerFuture<'a, Value> {
            Box::pin(async move { Err(unavailable()) })
        }
        fn directory_options<'a>(
            &'a self,
            _: &'a PeopleExplorerActor,
        ) -> PeopleExplorerFuture<'a, Value> {
            Box::pin(async move { Ok(json!([])) })
        }
        fn staff<'a>(&'a self, _: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
            Box::pin(async move { Ok(Value::Null) })
        }
        fn payroll<'a>(&'a self, _: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
            Box::pin(async move { Ok(json!([])) })
        }
        fn lifecycle<'a>(&'a self, _: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
            Box::pin(async move { Ok(Value::Null) })
        }
        fn branding<'a>(&'a self, _: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
            Box::pin(async move { Ok(json!({})) })
        }
        fn administration<'a>(
            &'a self,
            _: &'a PeopleExplorerActor,
        ) -> PeopleExplorerFuture<'a, Value> {
            Box::pin(async move { Ok(json!({})) })
        }
        fn authority<'a>(&'a self, _: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
            Box::pin(async move { Ok(Value::Null) })
        }
        fn history<'a>(
            &'a self,
            _: &'a PeopleExplorerActor,
            _: Option<&'a str>,
        ) -> PeopleExplorerFuture<'a, Value> {
            Box::pin(async move { Ok(json!([])) })
        }
    }

    fn target() -> PeopleExplorerTarget {
        PeopleExplorerTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
            binding_id: "h-1".into(),
        }
    }

    fn ports() -> Arc<dyn PeopleExplorerPorts> {
        Arc::new(FakePorts {
            facts: Some(PeopleExplorerFacts {
                company_id: "acme-co".into(),
                person_id: None,
                engagement_id: None,
            }),
        })
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let code = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (code, serde_json::from_str(&body).unwrap_or(Value::Null))
    }

    async fn serve(raw: String) -> (u16, Value) {
        let router = router_with_ports(vec![(target(), ports())]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let result = http(addr, raw).await;
        server.abort();
        result
    }

    fn request(query: &str, permissions: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/people/explorer-detail?{query} HTTP/1.1\r\nHost: acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\nx-erpx-context-permissions: {permissions}\r\nConnection: close\r\n\r\n"
        )
    }

    fn explorer_actor() -> PeopleExplorerActor {
        PeopleExplorerActor {
            holding_id: "h-1".into(),
            scope_holding_id: Some("h-1".into()),
            scope_company_id: Some("c-1".into()),
            company_id: "c-1".into(),
            user_id: "u-1".into(),
            assignment_id: "a-1".into(),
            role: Some("holding_owner".into()),
            assignment_scope: Some("holding".into()),
            permissions: vec!["people.manage".into()],
            branch_id: None,
            department_id: None,
        }
    }

    fn lazy_ports() -> PgPeopleExplorerPorts {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        let pool = connect_pool_lazy(
            &DatabaseConfig::from_url("postgres://127.0.0.1:1/erpx_test").unwrap(),
            PoolLimits::default(),
        )
        .unwrap();
        PgPeopleExplorerPorts::new(pool)
    }

    #[tokio::test]
    async fn selection_fails_closed_without_verified_scope_context() {
        let ports = lazy_ports();
        // Missing scope-company header value: 403 before any SQL.
        let mut no_scope_company = explorer_actor();
        no_scope_company.scope_company_id = None;
        let error = ports
            .selection(
                &no_scope_company,
                "h-1",
                PeopleExplorerKind::Company,
                "acme-co",
                false,
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "HOLDING_SCOPE_REQUIRED");
        // Valid scope assert but unverified role: 403, never a miss.
        let mut no_role = explorer_actor();
        no_role.role = None;
        let error = ports
            .selection(
                &no_role,
                "h-1",
                PeopleExplorerKind::Company,
                "acme-co",
                false,
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "HOLDING_SCOPE_REQUIRED");
        // Missing assignment-scope kind: 403 via the scope assert.
        let mut no_kind = explorer_actor();
        no_kind.assignment_scope = None;
        let error = ports
            .selection(
                &no_kind,
                "h-1",
                PeopleExplorerKind::Company,
                "acme-co",
                false,
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "HOLDING_SCOPE_REQUIRED");
        // Fully verified context with an invalid selection id stays a
        // miss (404 at the orchestrator) and touches no database.
        let who = explorer_actor();
        let miss = ports
            .selection(&who, "h-1", PeopleExplorerKind::Company, "bad id", false)
            .await
            .unwrap();
        assert_eq!(miss, None);
    }

    #[tokio::test]
    async fn bounded_ports_fail_unbound_cross_owner_branches_closed() {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        let pool = connect_pool_lazy(
            &DatabaseConfig::from_url("postgres://127.0.0.1:1/erpx_test").unwrap(),
            PoolLimits::default(),
        )
        .unwrap();
        let who = explorer_actor();
        let search = PeopleExplorerSearch::default();
        let unbound =
            bounded_people_explorer_ports(pool.clone(), PeopleExplorerBindings::default());
        for value in [
            unbound.organization(&who, &search).await,
            unbound.staff(&who).await,
            unbound.branding(&who).await,
            unbound.administration(&who).await,
            unbound.authority(&who).await,
            unbound.lifecycle(&who).await,
        ] {
            let error = value.unwrap_err();
            assert_eq!(error.code, "PEOPLE_PAYROLL_EXPLORER_DETAIL_UNAVAILABLE");
        }
        // Lifecycle without the readable permissions fails 403 first.
        let reader = PeopleExplorerActor {
            permissions: Vec::new(),
            ..explorer_actor()
        };
        let error = unbound.lifecycle(&reader).await.unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");

        struct FakeOrganization;
        impl OrganizationOverviewPort for FakeOrganization {
            fn overview<'a>(
                &'a self,
                _: &'a PeopleExplorerActor,
                _: &'a PeopleExplorerSearch,
            ) -> PeopleExplorerFuture<'a, Value> {
                Box::pin(async move { Ok(json!({"id": "org-bound"})) })
            }
        }
        let bound = bounded_people_explorer_ports(
            pool,
            PeopleExplorerBindings {
                organization: Some(Arc::new(FakeOrganization)),
                ..Default::default()
            },
        );
        assert_eq!(
            bound.organization(&who, &search).await.unwrap(),
            json!({"id": "org-bound"})
        );
    }

    #[test]
    fn lifecycle_shaping_matches_the_retained_projection() {
        let who = explorer_actor();
        let raw = LifecycleRaw {
            positions: vec![
                json!({"id": "pos-1", "branch_id": null, "department_id": null, "package_id": "pkg-1"}),
                json!({"id": "pos-2", "branch_id": "br-1", "department_id": null, "package_id": null}),
            ],
            packages: vec![
                json!({"id": "pkg-1", "definition": {"name": "Ops"}}),
                json!({"id": "pkg-2", "definition": {"name": "Other"}}),
            ],
            cases: vec![
                json!({"id": "case-1", "status": "scheduled", "effective_at": 100}),
                json!({"id": "case-2", "status": "completed", "effective_at": 999}),
            ],
            tasks: vec![
                json!({"id": "t-1", "position_id": "pos-1", "case_id": null, "application_id": null, "clearance_type": "directory", "completion_reason": "done"}),
                json!({"id": "t-2", "position_id": "pos-x", "case_id": null, "application_id": null, "clearance_type": "directory"}),
                json!({"id": "t-3", "position_id": null, "case_id": "case-1", "application_id": null, "clearance_type": "finance", "completion_reason": "secret"}),
            ],
            settings: Some(
                json!({"version": 3, "definition": {"itAssigneeId": "u-9", "onboardingTasks": ["Setup laptop"]}}),
            ),
            roster: vec![
                json!({"id": "p-1", "engagementId": "e-1", "positionId": "pos-1", "status": "active"}),
            ],
            preparation: vec![],
            gpo_accounts: vec![],
            gpo_jobs: vec![],
            managers: vec![json!({"id": "p-2", "name": "Bee"})],
            nodes: vec![json!({"id": "n-1", "name": "HQ", "kind": "branch"})],
            clearance_owners: vec![json!({"id": "u-2", "name": "Cee"})],
        };
        let policies = vec![json!({
            "id": "rule-1", "position_id": "pos-1", "connection_id": "conn-1",
            "directory_config_status": "pending"
        })];
        let out = shape_lifecycle(&who, 500, policies, raw);
        assert_eq!(
            out["positions"][0]["gpo"],
            json!({"mapped": true, "directoryStatus": "pending"})
        );
        assert_eq!(
            out["positions"][1]["gpo"],
            json!({"mapped": false, "directoryStatus": null})
        );
        // Unscoped actor keeps every package.
        assert_eq!(out["packages"].as_array().unwrap().len(), 2);
        assert_eq!(out["cases"][0]["cutoffEffective"], json!(true));
        assert_eq!(out["cases"][1]["cutoffEffective"], json!(false));
        let tasks = out["tasks"].as_array().unwrap();
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0]["document_references"], json!([]));
        let finance = tasks.iter().find(|t| t["id"] == "t-3").unwrap();
        assert!(finance.get("completion_reason").is_none());
        assert_eq!(out["roster"][0]["itStatus"], json!("waiting"));
        assert_eq!(out["roster"][0]["gpoDelivery"], json!("awaiting_identity"));
        // HR settings: defaults first, definition spread overrides.
        assert_eq!(out["settings"]["version"], json!(3));
        assert_eq!(out["settings"]["itAssigneeId"], json!("u-9"));
        assert_eq!(out["settings"]["onboardingTasks"], json!(["Setup laptop"]));
        assert_eq!(
            out["settings"]["offboardingTasks"],
            json!([
                "Hand over work and pending approvals",
                "Return assigned equipment"
            ])
        );
        assert_eq!(out["clearanceOwners"].as_array().unwrap().len(), 1);
        assert_eq!(out["managers"].as_array().unwrap().len(), 1);
        assert_eq!(out["canManage"], json!(true));
        assert_eq!(out["canPrepare"], json!(false));
        assert_eq!(out["canReview"], json!(false));
    }

    #[test]
    fn statements_keep_the_retained_scopes() {
        assert!(SQL_PEOPLE_EXPLORER_PERSON.contains("e.status IN ('active','suspended')"));
        assert!(SQL_PEOPLE_EXPLORER_PERSON.contains("e.id=$1"));
        assert!(
            SQL_PEOPLE_EXPLORER_PERSON_ARCHIVED.contains("p.status='archived' OR e.status='ended'")
        );
        assert!(SQL_PEOPLE_EXPLORER_PERSON_ARCHIVED.contains("e.id=$6"));
        assert!(SQL_PEOPLE_EXPLORER_COMPANY_NODE.contains("kind='company'"));
        assert!(SQL_PEOPLE_EXPLORER_POSITION_COMPANY.contains("p.active=1"));
        assert!(SQL_PEOPLE_EXPLORER_POSITION_COMPANY.contains("organization_positions"));
        assert!(SQL_PEOPLE_EXPLORER_LEVEL_COMPANY.contains("l.active=1"));
        assert!(SQL_PEOPLE_EXPLORER_LEVEL_COMPANY.contains("staff_levels"));
        assert!(SQL_PEOPLE_EXPLORER_NODE_COMPANY.contains("n.kind='headquarters'"));
        assert!(SQL_PEOPLE_EXPLORER_ASSIGNMENT.contains("iam_assignment_active"));
        assert!(SQL_PEOPLE_EXPLORER_ASSIGNMENT.contains("a.valid_from<=$6"));
        assert!(SQL_PEOPLE_EXPLORER_LEVEL_HISTORY.contains("h.engagement_id=$1"));
        assert!(SQL_PEOPLE_EXPLORER_LEVEL_HISTORY.contains("ORDER BY h.created_at DESC"));
        for sql in [
            SQL_PEOPLE_EXPLORER_PERSON,
            SQL_PEOPLE_EXPLORER_PERSON_ARCHIVED,
            SQL_PEOPLE_EXPLORER_COMPANY_NODE,
            SQL_PEOPLE_EXPLORER_POSITION_COMPANY,
            SQL_PEOPLE_EXPLORER_LEVEL_COMPANY,
            SQL_PEOPLE_EXPLORER_NODE_COMPANY,
            SQL_PEOPLE_EXPLORER_ASSIGNMENT,
            SQL_PEOPLE_EXPLORER_LEVEL_HISTORY,
            SQL_PEOPLE_EXPLORER_DIRECTORY_NODES,
            SQL_PEOPLE_EXPLORER_DIRECTORY_PERSON,
            SQL_PEOPLE_EXPLORER_COMPENSATION,
            SQL_PEOPLE_EXPLORER_LEAVE_OPEN,
            SQL_PEOPLE_EXPLORER_LEAVE_ENFORCED,
            SQL_PEOPLE_EXPLORER_TIME_OPEN,
            SQL_PEOPLE_EXPLORER_TIME_ENFORCED,
            SQL_PEOPLE_EXPLORER_REVISIONS,
            SQL_PEOPLE_EXPLORER_RECOMMENDED_PAY,
            SQL_PEOPLE_EXPLORER_RECOMMENDED_LEAVE,
            SQL_PEOPLE_EXPLORER_LEAVE_ASSIGNMENT,
            SQL_PEOPLE_EXPLORER_LIFECYCLE_POSITIONS,
            SQL_PEOPLE_EXPLORER_LIFECYCLE_PACKAGES,
            SQL_PEOPLE_EXPLORER_LIFECYCLE_NODES,
            SQL_PEOPLE_EXPLORER_LIFECYCLE_CASES_HR,
            SQL_PEOPLE_EXPLORER_LIFECYCLE_CASES_RESTRICTED,
            SQL_PEOPLE_EXPLORER_LIFECYCLE_TASKS,
            SQL_PEOPLE_EXPLORER_LIFECYCLE_TASKS_DIRECTORY,
            SQL_PEOPLE_EXPLORER_LIFECYCLE_SETTINGS,
            SQL_PEOPLE_EXPLORER_LIFECYCLE_ROSTER,
            SQL_PEOPLE_EXPLORER_LIFECYCLE_PREPARATION,
            SQL_PEOPLE_EXPLORER_GPO_ACCOUNTS,
            SQL_PEOPLE_EXPLORER_GPO_JOBS,
            SQL_PEOPLE_EXPLORER_LIFECYCLE_MANAGERS,
            SQL_PEOPLE_EXPLORER_CLEARANCE_OWNERS,
        ] {
            assert!(!sql.contains('?'), "retained ? bind leaked: {sql}");
        }
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        assert!(router_with_ports(vec![(target(), ports())]).is_ok());
        assert!(router_with_ports(vec![(target(), ports()), (target(), ports())]).is_err());
    }

    #[tokio::test]
    async fn route_bounds_and_decoding_match_the_retained_route() {
        let (code, body) = serve(request(
            "kind=company&id=acme-co&tab=overview",
            "people.manage",
        ))
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["tab"], json!("Overview"));
        assert_eq!(body["data"]["selection"]["kind"], json!("company"));

        let (code, body) = serve(request(
            "kind=robot&id=acme-co&tab=overview",
            "people.manage",
        ))
        .await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("INVALID_EXPLORER_SELECTION"));

        // Repeated keys: last wins; percent-decoding reaches the tab gate.
        let (code, body) = serve(request(
            "kind=robot&kind=company&id=acme-co&tab=over%76iew",
            "people.manage",
        ))
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["tab"], json!("Overview"));
    }
}
