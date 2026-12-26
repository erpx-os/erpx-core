//! Native-owned Organization write registry and executor.
//!
//! This is the authoritative owner model for every remaining TypeScript write
//! literal in `modules/organization/server/src/**/*.ts`. The SQL and its
//! positional argument order live here, in the Organization owner crate. A
//! transport calls [`execute_owner_write`] with an allow-listed typed `kind`
//! and caller-supplied values; the executor runs the statement on the
//! caller-owned serializable unit together with receipt/audit/outbox effects.
//!
//! No TypeScript SQL copy, no fallback writer and no mirrored manifest remain
//! for a retired kind.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::Value;
use sqlx::{Arguments, Connection, PgConnection};
use std::sync::OnceLock;

type Error = PgTransactionError<BusinessError>;

// -- attachments-finance-facts ------------------------------------------------
pub const ORG_ATTACHMENT_NODE_VERSION_STEP: &str = "org_attachment_node_version_step";
/// Native-owned foundation Company node image. SELECT-only and node-id keyed
/// over the org-owned `organization_nodes` table; no lock and no cross-owner
/// source. The caller keeps its attachment read authority.
pub const ATTACHMENT_ORGANIZATION_SOURCE_IMAGE: &str = "attachment_organization_source_image";
/// Native-owned attachment source images for an organization node or change.
/// SELECT-only, id + Company keyed over org-owned `organization_nodes` and
/// `organization_node_changes`; the caller keeps its attachment scope check.
pub const ATTACHMENT_SOURCE_NODE_IMAGE: &str = "attachment_source_node_image";
pub const ATTACHMENT_SOURCE_CHANGE_IMAGE: &str = "attachment_source_change_image";
/// Cross-owner attachment version step. Only the allow-listed tables below are
/// admitted; the table name is never accepted as SQL text from a caller.
pub const ATTACHMENT_OWNER_VERSION_STEP: &str = "attachment_owner_version_step";

// -- beta-onboarding-effects --------------------------------------------------
pub const BETA_BRANCH_INSERT: &str = "beta_branch_insert";
pub const BETA_DEPARTMENT_INSERT: &str = "beta_department_insert";

// -- company-business-acceptance ---------------------------------------------
pub const ACCEPTANCE_SUBMIT: &str = "acceptance_submit";
pub const ACCEPTANCE_SUBMITTED_EVENT: &str = "acceptance_submitted_event";
pub const ACCEPTANCE_REVIEW: &str = "acceptance_review";
pub const ACCEPTANCE_REVIEW_EVENT: &str = "acceptance_review_event";
pub const ACCEPTANCE_REVOKE: &str = "acceptance_revoke";
pub const ACCEPTANCE_REVOKED_EVENT: &str = "acceptance_revoked_event";

// -- department-authority -----------------------------------------------------
pub const AUTHORITY_SEAT_UPSERT: &str = "authority_seat_upsert";
pub const AUTHORITY_APPOINTMENT_INSERT: &str = "authority_appointment_insert";
pub const DEPARTMENT_HEAD_UPSERT: &str = "department_head_upsert";
pub const DEPARTMENT_FLOW_VERSION_INSERT: &str = "department_flow_version_insert";

// -- department-authority-reads: owner-local read kinds -----------------------
// These ten `SELECT` predicates are the owner-local half of the retired
// `department-authority-reads.ts` family. Their SQL is authoritative here and
// reached only with a typed kind and positional values (statement mode) on the
// caller's unit. The three cross-owner reads (hr_people/hr_engagements owned by
// people_payroll) stay behind that owner's projection port and are deliberately
// NOT duplicated in this registry.
pub const DEPT_AUTH_READ_SEAT: &str = "dept_auth_read_seat";
pub const DEPT_AUTH_READ_HISTORY: &str = "dept_auth_read_history";
pub const DEPT_AUTH_READ_POLICIES: &str = "dept_auth_read_policies";
pub const DEPT_AUTH_READ_DEPARTMENTS: &str = "dept_auth_read_departments";
pub const DEPT_AUTH_READ_DEPARTMENT_ACTIVE: &str = "dept_auth_read_department_active";
pub const DEPT_AUTH_READ_POSITION_VALID: &str = "dept_auth_read_position_valid";
pub const DEPT_AUTH_READ_FLOW_VERSION: &str = "dept_auth_read_flow_version";
pub const DEPT_AUTH_READ_POLICY: &str = "dept_auth_read_policy";
pub const DEPT_AUTH_READ_LEGACY_HEAD: &str = "dept_auth_read_legacy_head";
/// Deferred workflow assertion predicate for a published department policy.
/// Stored verbatim as the owner's predicate; the cross-owner workflow layer
/// evaluates it inside its own command transaction.
pub const DEPT_AUTH_READ_POLICY_CHECK: &str = "dept_auth_read_policy_check";
/// Deferred workflow assertion predicate for a staff engagement version.
/// Retired from `department-authority-reads.ts`: the predicate text is the
/// people-payroll explicit-column `hr_engagements` owner projection filtered
/// by id/Company/version/active, byte-identical to the retired TS rendering.
/// Stored verbatim like the policy check; the cross-owner workflow layer
/// evaluates it inside its own command transaction.
pub const DEPT_AUTH_READ_ENGAGEMENT_CHECK: &str = "dept_auth_read_engagement_check";

// -- organization-work: owner-local change reads ------------------------------
// The two `SELECT` reads retired from `organization-work.ts`. Both are
// Company-keyed reads of the org-owned `organization_node_changes` table; the
// `iam_same_person` predicate is a scalar function, not a cross-owner table,
// so no people_payroll hr_* source is duplicated here.
pub const ORG_WORK_READ_CHANGE_EXISTS: &str = "org_work_read_change_exists";
pub const ORG_WORK_READ_CHANGES: &str = "org_work_read_changes";

// -- change-event snapshots ----------------------------------------------------
/// Native-owned latest change-event snapshot reads (applied draft mapping and
/// submitted relocation snapshot). SELECT-only and id keyed; the application
/// keeps its company and review authority checks.
pub const CHANGE_EVENT_SNAPSHOT_APPLIED: &str = "change_event_snapshot_applied";
pub const CHANGE_EVENT_SNAPSHOT_SUBMITTED: &str = "change_event_snapshot_submitted";

// -- access.ts / organization.ts: owner-local access projection reads ---------
// The `SELECT` reads retired from `adapters/access.ts` and the `levels`/
// `templates` ports of `adapters/organization.ts`. All are Company-keyed reads
// of org-owned tables (`organization_nodes`, `staff_levels` and
// `organization_templates`); no people_payroll hr_* source is needed for these
// scoped projections. The `?::text IS NULL` predicates are the branch and
// department visibility windows and keep the exact `?` placeholder form the
// caller binds on its own unit.
pub const ORG_ACCESS_READ_NODES: &str = "org_access_read_nodes";
pub const ORG_ACCESS_READ_LEVELS: &str = "org_access_read_levels";
/// Native-owned Company template list retired from the `templates` port of
/// `adapters/organization.ts`. SELECT-only and Company keyed over the org-owned
/// `organization_templates` table; the caller keeps every permission check.
pub const ORG_ACCESS_READ_TEMPLATES: &str = "org_access_read_templates";

// -- organization.ts: fixed node, change and relocation reads ----------------
// The fixed `SELECT` reads retired from the `portsFor` readers and relocation
// snapshots of `adapters/organization.ts`. All are Company-keyed reads of
// owner-local tables (`organization_nodes`, `organization_node_changes`,
// `authority_seats`, `department_heads`, `department_flow_versions`,
// `staff_levels`); the caller keeps every permission check and transport never
// substitutes for it. The `iam_same_person` guard reads an owner-owned scalar
// function, not a cross-owner relation.
pub const ORG_READ_SAME_PERSON: &str = "org_read_same_person";
pub const ORG_READ_BRANCH_ACTIVE: &str = "org_read_branch_active";
pub const ORG_READ_DEPARTMENT_ACTIVE: &str = "org_read_department_active";
/// Full branch/department node projection retired from the `node` port. The
/// shape is exactly `OrganizationNode`; the caller keeps its Company authority.
pub const ORG_ACCESS_READ_NODE: &str = "org_access_read_node";
pub const ORG_READ_NODE_CHILD_EXISTS: &str = "org_read_node_child_exists";
pub const ORG_READ_NODE_IMPACT: &str = "org_read_node_impact";
pub const ORG_READ_DRAFT_RESERVATION: &str = "org_read_draft_reservation";
pub const ORG_READ_CHANGE_TOTAL: &str = "org_read_change_total";
pub const ORG_READ_CHANGE_LIST: &str = "org_read_change_list";
pub const ORG_READ_NODE_CHILD_SLUG: &str = "org_read_node_child_slug";
pub const ORG_READ_CHANGE_BY_ID: &str = "org_read_change_by_id";
pub const ORG_READ_NODE_TARGET: &str = "org_read_node_target";
/// Native-owned visible node list retired from the `nodes` port of
/// `adapters/organization.ts`. SELECT-only and Company keyed with the caller's
/// branch/department visibility windows; permission checks stay in the caller.
pub const ORG_READ_VISIBLE_NODES: &str = "org_read_visible_nodes";
/// Native-owned change-event list projection retired from the `events` port of
/// `adapters/organization.ts`. SELECT-only over the org-owned event table; the
/// caller maps People Payroll legal names through that owner's public native
/// work-report people read.
pub const ORG_READ_CHANGE_EVENTS: &str = "org_read_change_events";
/// Native-owned relocation position snapshot (`id,version`) retired from the
/// relocation-snapshot read of `adapters/organization.ts`. SELECT-only.
pub const ORG_READ_RELOCATION_POSITIONS: &str = "org_read_relocation_positions";
/// Native-owned staff-level number lookup retired from the `level` port of
/// `adapters/organization.ts`. SELECT-only and Company keyed.
pub const ORG_READ_LEVEL_NUMBER: &str = "org_read_level_number";
/// Caller-unit branch-active guard retired from the relocation stage of
/// `adapters/organization.ts`. SELECT-only; the assertion writer records the
/// audit row and evaluates the condition on the caller's open unit.
pub const ORG_GUARD_BRANCH_ACTIVE: &str = "org_guard_branch_active";
/// Latest relocation authority-seat snapshot (`version,position_id,person_id,
/// effective_at`). Read-only; the relocation command keeps its own guards.
pub const ORG_READ_RELOCATION_HEAD: &str = "org_read_relocation_head";
/// Legacy department-head snapshot (`version,person_id`). Read-only.
pub const ORG_READ_RELOCATION_LEGACY_HEAD: &str = "org_read_relocation_legacy_head";
/// Latest department-flow snapshot (`id,version,steps_json`). Read-only.
pub const ORG_READ_RELOCATION_FLOW: &str = "org_read_relocation_flow";
/// Deferred relocation/change version assertion. SELECT-only predicate stored
/// verbatim by the caller's command-assertion layer.
pub const ORG_GUARD_CHANGE_VERSION_EDITABLE: &str = "org_guard_change_version_editable";
/// Caller-unit review and relocation assertions retired from
/// `adapters/organization.ts`. Every statement is a fixed owner-local
/// `EXISTS`/`NOT EXISTS` predicate over `organization_nodes`,
/// `organization_node_changes`, `authority_seats`, `department_heads` or
/// `department_flow_versions`; the assertion writer records the audit row and
/// evaluates the condition on the caller's open unit. No cross-owner source is
/// duplicated and no permission check moves out of the TypeScript caller.
pub const ORG_GUARD_CHANGE_VERSION_SUBMITTED: &str = "org_guard_change_version_submitted";
/// Independent-review assertion retired from `adapters/organization.ts`
/// (`reviewGuards`): the reviewer and requester must not be the same person
/// in the bound Company (third bind is the Company passed to the scalar
/// `iam_same_person` function, exactly as the retired literal bound it).
pub const ORG_GUARD_INDEPENDENT_REVIEW: &str = "org_guard_independent_review";
pub const ORG_GUARD_NODE_VERSION: &str = "org_guard_node_version";
pub const ORG_GUARD_NODE_NO_CHILDREN: &str = "org_guard_node_no_children";
pub const ORG_GUARD_NODE_SLUG_AVAILABLE: &str = "org_guard_node_slug_available";
pub const ORG_GUARD_RELOCATION_HEAD: &str = "org_guard_relocation_head";
pub const ORG_GUARD_RELOCATION_HEAD_ABSENT: &str = "org_guard_relocation_head_absent";
pub const ORG_GUARD_RELOCATION_LEGACY_HEAD: &str = "org_guard_relocation_legacy_head";
pub const ORG_GUARD_RELOCATION_LEGACY_HEAD_ABSENT: &str = "org_guard_relocation_legacy_head_absent";
pub const ORG_GUARD_RELOCATION_FLOW: &str = "org_guard_relocation_flow";
pub const ORG_GUARD_RELOCATION_FLOW_ABSENT: &str = "org_guard_relocation_flow_absent";

// -- staff-defaults.ts: fixed owner reads ------------------------------------
// The fixed `SELECT` reads retired from `adapters/staff-defaults.ts`. All are
// Company-keyed reads over owner tables (`organization_positions`,
// `position_pay_defaults`, `staff_levels`) or a join to the owner position
// table; the caller keeps its permission and scope checks.
pub const STAFF_DEFAULT_POSITION_ACTIVE: &str = "staff_default_position_active";
pub const STAFF_DEFAULT_PAY_VERSION: &str = "staff_default_pay_version";
pub const STAFF_DEFAULT_LEVEL: &str = "staff_default_level";
pub const STAFF_DEFAULT_PAY_DEFAULT: &str = "staff_default_pay_default";
/// Native-owned level-leave version lookup retired from the `leaveVersion`
/// port of `adapters/staff-defaults.ts`. SELECT-only and Company keyed.
pub const STAFF_DEFAULT_LEAVE_VERSION: &str = "staff_default_leave_version";
/// Staff-default leave policy point read retired from the `leaveDefault`
/// helper of `staff-defaults.ts`; two Company/level binds.
pub const STAFF_DEFAULT_LEAVE_DEFAULT: &str = "staff_default_leave_default";
/// Effective leave assignment lookup retired from `existingLeave`;
/// Company/engagement/start-date binds.
pub const STAFF_DEFAULT_EXISTING_LEAVE: &str = "staff_default_existing_leave";

// -- operations-level-history-effects / people-placement-level-history -------
pub const STAFF_LEVEL_HISTORY_INSERT: &str = "staff_level_history_insert";

// -- operations-staff-settings-facts -----------------------------------------
pub const STAFF_LEVEL_UPDATE: &str = "staff_level_update";
pub const STAFF_LEVEL_INSERT: &str = "staff_level_insert";
pub const STAFF_DEPARTMENT_HEAD_UPSERT: &str = "staff_department_head_upsert";

// -- organization-drafts ------------------------------------------------------
pub const DRAFT_OPEN: &str = "draft_open";
pub const DRAFT_SAVE: &str = "draft_save";
pub const DRAFT_REQUEST_DEPARTMENT: &str = "draft_request_department";
pub const DRAFT_REQUEST_GROUP: &str = "draft_request_group";
pub const DRAFT_RESERVATION_INSERT: &str = "draft_reservation_insert";
pub const DRAFT_SUBMIT: &str = "draft_submit";
pub const DRAFT_REQUEST_APPLIED: &str = "draft_request_applied";
pub const DRAFT_REQUEST_SCHEDULED: &str = "draft_request_scheduled";
pub const DRAFT_POSITION_APPLY: &str = "draft_position_apply";
pub const DRAFT_RESERVATION_DELETE: &str = "draft_reservation_delete";
pub const DRAFT_REQUEST_NEEDS_REVIEW: &str = "draft_request_needs_review";

// -- organization-drafts: orchestration reads ---------------------------------
/// Native-owned, Company-keyed draft reads. SELECT-only and executed on the
/// caller's unit; every permission check stays in the TypeScript application
/// and the transport never substitutes for that check.
pub const DRAFT_READ_ACTIVE: &str = "draft_read_active";
pub const DRAFT_READ_BY_ID: &str = "draft_read_by_id";
/// Native-owned draft request list. SELECT-only, draft-id keyed; the caller
/// passes its Company for transport and keeps its draft authority.
pub const DRAFT_READ_REQUESTS: &str = "draft_read_requests";
pub const DRAFT_READ_RECENT: &str = "draft_read_recent";
pub const DRAFT_READ_PENDING_POSITIONS: &str = "draft_read_pending_positions";
pub const DRAFT_READ_RESERVATIONS: &str = "draft_read_reservations";
pub const DRAFT_READ_LEVEL_LEAVE_DEFAULT: &str = "draft_read_level_leave_default";
/// Native-owned draft leave-default list. SELECT-only and Company keyed over
/// the org-owned `level_leave_defaults` table.
pub const DRAFT_READ_LEAVE_DEFAULTS: &str = "draft_read_leave_defaults";
pub const DRAFT_READ_NODE_CHANGE_STATE: &str = "draft_read_node_change_state";
/// Draft/position-move payroll evaluation date. One fixed session GUC key; the
/// caller executes the returned statement on its already-open unit so the
/// transaction-local setting keeps its exact scope.
pub const DRAFT_SET_PAYROLL_DATE: &str = "draft_set_payroll_date";

// -- organization.ts ----------------------------------------------------------
pub const NODE_CREATE: &str = "node_create";
pub const NODE_RELOCATE_COPY: &str = "node_relocate_copy";
pub const NODE_ARCHIVE: &str = "node_archive";
pub const NODE_POSITION_RELOCATE: &str = "node_position_relocate";
pub const RELOCATED_AUTHORITY_SEAT: &str = "relocated_authority_seat";
pub const RELOCATED_AUTHORITY_APPOINTMENT: &str = "relocated_authority_appointment";
pub const RELOCATED_DEPARTMENT_HEAD: &str = "relocated_department_head";
pub const RELOCATED_FLOW_VERSION: &str = "relocated_flow_version";
pub const NODE_UPDATE: &str = "node_update";
pub const CHANGE_REVIEW: &str = "change_review";
pub const CHANGE_EVENT_INSERT: &str = "change_event_insert";
pub const CHANGE_SAVE: &str = "change_save";
pub const CHANGE_CANCEL: &str = "change_cancel";

// -- people-lifecycle-facts ---------------------------------------------------
pub const LIFECYCLE_POSITION_VERSION_STEP: &str = "lifecycle_position_version_step";
/// Native-owned people-lifecycle active node list. SELECT-only and Company
/// keyed over the org-owned `organization_nodes` table; the caller keeps its
/// own lifecycle data authority and receives the retained `{id,name,kind}[]`
/// row shape through the typed kind.
pub const PEOPLE_LIFECYCLE_DATA_NODES: &str = "people_lifecycle_data_nodes";
/// Native-owned lifecycle save position snapshot. SELECT-only and Company
/// keyed with the position id; the caller keeps its lifecycle authority and
/// receives the retained level/branch/department row or null.
pub const LIFECYCLE_READ_SAVE_POSITION: &str = "lifecycle_read_save_position";
/// Native-owned rehire and lifecycle-worker active position snapshot.
/// SELECT-only and Company keyed with the position id; both callers keep
/// their own authority checks and receive the retained active-position
/// row(s) or null.
pub const LIFECYCLE_READ_REHIRE_POSITION: &str = "lifecycle_read_rehire_position";
/// Native-owned lifecycle preview recommended pay default. SELECT-only and
/// Company keyed over the owner-local `position_pay_defaults` and
/// `organization_positions` tables; the lifecycle caller keeps its own
/// authority and scope checks.
pub const LIFECYCLE_READ_RECOMMENDED_PAY: &str = "lifecycle_read_recommended_pay";

// -- people-directory-facts ---------------------------------------------------
/// Native-owned directory node option list. SELECT-only and Company keyed over
/// the org-owned `organization_nodes` table; the caller keeps its branch and
/// department scope checks.
pub const PEOPLE_DIRECTORY_NODES: &str = "people_directory_nodes";
/// Native-owned roster-required position fact retired from the directory save
/// reads. SELECT-only and Company keyed over `organization_positions`.
pub const PEOPLE_DIRECTORY_ROSTER_REQUIRED: &str = "people_directory_roster_required";
/// Caller-unit directory department assertion retired from the directory save
/// guards. SELECT-only and Company keyed over the owner-local
/// `organization_nodes` table; the optional department window is bound as
/// NULL without changing the SQL text.
pub const PEOPLE_DIRECTORY_GUARD_DEPARTMENT: &str = "people_directory_guard_department";

// -- project-worker-startup-sources ------------------------------------------
/// Native-owned project-worker startup organization image reads. SELECT-only
/// and Company keyed over the org-owned node/position/level/seat tables; the
/// caller keeps its worker-source authority checks. LOCK TABLE statements stay
/// in the TypeScript unit because they are caller-unit transaction effects.
pub const PROJECT_WORKER_NODES: &str = "project_worker_nodes";
pub const PROJECT_WORKER_POSITIONS: &str = "project_worker_positions";
pub const PROJECT_WORKER_LEVELS: &str = "project_worker_levels";

// -- operations-staff-settings-facts -----------------------------------------
/// Native-owned staff-settings level and department facts. SELECT-only and
/// Company keyed over `staff_levels` and `organization_nodes`; the caller keeps
/// its staff-policy authority checks.
pub const STAFF_SETTINGS_READ_LEVEL_NUMBER: &str = "staff_settings_read_level_number";
pub const STAFF_SETTINGS_READ_DEPARTMENT_BRANCH: &str = "staff_settings_read_department_branch";
/// Caller-unit staff-settings assertions retired from
/// `adapters/operations-staff-settings-facts.ts`. SELECT-only and owner-local
/// over `staff_levels`, `organization_nodes` and `department_heads`; the
/// caller keeps its staff-policy authority checks and the assertion writer
/// evaluates each predicate on the caller's open unit.
pub const STAFF_SETTINGS_GUARD_LEVEL_VERSION: &str = "staff_settings_guard_level_version";
pub const STAFF_SETTINGS_GUARD_LEVEL_ACTIVE: &str = "staff_settings_guard_level_active";
pub const STAFF_SETTINGS_GUARD_DEPARTMENT: &str = "staff_settings_guard_department";
pub const STAFF_SETTINGS_GUARD_HEAD_VERSION: &str = "staff_settings_guard_head_version";

// -- front-company-facts ------------------------------------------------------
/// Native-owned front-company slug reads. SELECT-only over owner-local
/// `organization_nodes`; the caller keeps its public-storefront scope checks.
pub const FRONT_COMPANY_BRANCH_SLUG: &str = "front_company_branch_slug";
pub const FRONT_COMPANY_DEPARTMENT_SLUG: &str = "front_company_department_slug";
pub const FRONT_COMPANY_ACTOR_SLUG: &str = "front_company_actor_slug";
/// Fixed Commerce warehouse record-detail read used by the Organization
/// record-details adapter; the Commerce projection is expanded here verbatim.
pub const RECORD_DETAILS_COMMERCE_WAREHOUSE: &str = "record_details_commerce_warehouse";

// -- profile-media-command ----------------------------------------------------
pub const PROFILE_MEDIA_UPLOAD_AVATAR: &str = "profile_media_upload_avatar";
pub const PROFILE_MEDIA_UPLOAD_COVER: &str = "profile_media_upload_cover";
pub const PROFILE_MEDIA_UPDATE_AVATAR: &str = "profile_media_update_avatar";
pub const PROFILE_MEDIA_UPDATE_COVER: &str = "profile_media_update_cover";
pub const PROFILE_MEDIA_REMOVE_AVATAR: &str = "profile_media_remove_avatar";
pub const PROFILE_MEDIA_REMOVE_COVER: &str = "profile_media_remove_cover";

// -- spending-template-owner --------------------------------------------------
pub const SPENDING_TEMPLATE_PUBLISH: &str = "spending_template_publish";

// -- staff-defaults -----------------------------------------------------------
pub const POSITION_PAY_DEFAULT_INSERT: &str = "position_pay_default_insert";
pub const LEVEL_LEAVE_DEFAULT_INSERT: &str = "level_leave_default_insert";
/// Native-owned staff-levels list for operations staff settings. SELECT-only,
/// Company keyed over the org-owned `staff_levels` table; no lock.
pub const STAFF_SETTINGS_LIST_LEVELS: &str = "staff_settings_list_levels";
/// Native-owned department-head request-route fact. SELECT-only and Company +
/// department keyed over the org-owned `department_heads`/`organization_nodes`
/// tables; no lock.
pub const STAFF_POLICY_REQUEST_ROUTE_HEAD: &str = "staff_policy_request_route_head";

// -- presentation-reads (draft / company identity) ------------------------------
/// Native-owned draft/presentation company-name read. Read-only and Company
/// scoped (`id=? AND company_id=?`); permission checks stay in the caller.
pub const PRESENTATION_DRAFT_COMPANY_NAME: &str = "presentation_draft_company_name";
/// Native-owned active Holding company identity read. `id` is the Company node
/// id, so this is Company scoped; read-only.
pub const PRESENTATION_ACTIVE_COMPANY_IDENTITY: &str = "presentation_active_company_identity";
pub const PRESENTATION_ACTIVE_COMPANY_SLUG: &str = "presentation_active_company_slug";
pub const PRESENTATION_ACTIVE_COMPANY_NAME: &str = "presentation_active_company_name";
/// Native-owned active branch display-name read for the current Company.
pub const PRESENTATION_SCOPED_BRANCH_NAMES: &str = "presentation_scoped_branch_names";
/// Native-owned active Level options read for the current Company.
pub const PRESENTATION_LEAVE_DEFAULT_LEVELS: &str = "presentation_leave_default_levels";

// -- roster-reads ---------------------------------------------------------------
/// Retired `organizationRoster` people read: non-ended employee people with
/// their level projection. Read-only; the retained role gate stays in the
/// TypeScript application and transport never substitutes for the check.
pub const ORG_READROSTERPEOPLE: &str = "org_readrosterpeople";
/// Retired `organizationRoster` positions read: Company positions with level
/// numbers. Read-only; same gate/transport contract as the people read.
pub const ORG_READROSTERPOSITIONS: &str = "org_readrosterpositions";

// -- company-business-acceptance reads ----------------------------------------
/// Native-owned Company setup acceptance readiness reads. SELECT-only and
/// Company keyed; the retained authority/scope checks stay in the TypeScript
/// application and transport never substitutes for those checks.
pub const ACCEPTANCE_READ_COMPANY: &str = "acceptance_read_company";
pub const ACCEPTANCE_READ_BRANCHES: &str = "acceptance_read_branches";
pub const ACCEPTANCE_READ_CEO: &str = "acceptance_read_ceo";
pub const ACCEPTANCE_READ_CURRENT: &str = "acceptance_read_current";
pub const ACCEPTANCE_READ_EVENTS: &str = "acceptance_read_events";
/// Native-owned Company-acceptance version assertion predicates. SELECT-only
/// and Company keyed; these are the exact `EXISTS(SELECT ...)` predicates that
/// the retired `company-business-acceptance.ts` version checks inlined. The
/// cross-owner workflow layer stores them verbatim as command assertions.
pub const ACCEPTANCE_SUBMIT_VERSION_CHECK: &str = "acceptance_submit_version_check";
pub const ACCEPTANCE_REVIEW_VERSION_CHECK: &str = "acceptance_review_version_check";
pub const ACCEPTANCE_REVOKE_VERSION_CHECK: &str = "acceptance_revoke_version_check";

// -- company-acceptance-result-projection -------------------------------------
/// Native-owned Company-acceptance result projection. The retired TS module
/// exported this `SELECT` as a string constant; the SQL and column order live
/// here and are reached only by typed kind and positional values. SELECT-only
/// and Company keyed.
pub const COMPANY_ACCEPTANCE_RESULT_PROJECTION: &str = "company_acceptance_result_projection";

// -- profile-facts -------------------------------------------------------------
/// Native-owned active-department fact. SELECT-only and Company keyed; the
/// boolean reduction stays in the TypeScript caller.
pub const PROFILE_ACTIVE_DEPARTMENT: &str = "profile_active_department";

// -- workspace-route-company ---------------------------------------------------
/// Native-owned structural company-route read. SELECT-only and Company scoped
/// via the caller's bound Company key; branch/department/company slugs are
/// optional positional values (`NULL` means "no filter"). The caller keeps the
/// current access check, and this owner never substitutes for that check.
pub const WORKSPACE_ROUTE_COMPANY: &str = "workspace_route_company";

// -- public-marketing-receiving-branch -----------------------------------------
/// Native-owned public-form receiving-branch read. SELECT-only, Company keyed
/// and owner-local (`organization_nodes`); the caller keeps the form authority
/// check and the transport never substitutes for it.
pub const PUBLIC_MARKETING_RECEIVING_BRANCH: &str = "public_marketing_receiving_branch";

// -- work-report-facts ---------------------------------------------------------
/// Native-owned work-report node list. SELECT-only and Company keyed; the
/// single work_projection consumer keeps its own report authority checks.
pub const WORK_REPORT_ORGANIZATION_NODES: &str = "work_report_organization_nodes";

// -- spending-position ---------------------------------------------------------
/// Native-owned active-spending-position fact. SELECT-only and Company keyed;
/// the boolean reduction stays in the TypeScript caller.
pub const SPENDING_ACTIVE_POSITION: &str = "spending_active_position";

// -- pms-rollout-facts ---------------------------------------------------------
/// Native-owned PMS rollout active-branch fact. SELECT-only and Company keyed
/// over the org-owned `organization_nodes` table; the boolean reduction stays
/// in the TypeScript consumer.
pub const PMS_ROLLOUT_ACTIVE_BRANCH: &str = "pms_rollout_active_branch";

// -- calendar-access-facts ----------------------------------------------------
/// Native-owned calendar-access organization-node list. SELECT-only and
/// Company keyed over the org-owned `organization_nodes` table; the
/// work_projection consumer keeps its own access checks and receives the same
/// `CalendarNode[]` row-list shape through the typed kind.
pub const CALENDAR_ACCESS_ORGANIZATION_NODES: &str = "calendar_access_organization_nodes";

// -- finance-starter-sources ---------------------------------------------------
/// Native-owned finance-starter branch/department node list. SELECT-only and
/// Company keyed over the org-owned `organization_nodes` table; the caller
/// keeps its own starter authority and the transport never substitutes for it.
pub const FINANCE_STARTER_ORGANIZATION_NODES: &str = "finance_starter_organization_nodes";

// -- remaining fixed owner reads and guards -----------------------------------
/// Native-owned active-node scope reads and guard. SELECT/EXISTS-only over the
/// org-owned `organization_nodes` table; callers keep their scope/authority
/// checks. The `kind` and `branch_id` predicates are bound positionally, never
/// interpolated.
pub const ORG_READ_NODE_ACTIVE_SCOPE: &str = "org_read_node_active_scope";
pub const ORG_READ_NODE_ACTIVE_BRANCH: &str = "org_read_node_active_branch";
pub const ORG_GUARD_NODE_ACTIVE_SCOPE: &str = "org_guard_node_active_scope";
/// Native-owned optional-id branch node list retired from the Commerce facts.
/// SELECT-only and Company keyed; the caller keeps its scope checks.
pub const ORG_READ_BRANCH_NODES_OPTIONAL: &str = "org_read_branch_nodes_optional";
/// Native-owned active branch list retired from the collaboration home read.
/// SELECT-only and Company keyed with the caller's optional branch window.
pub const ORG_READ_ACTIVE_BRANCHES: &str = "org_read_active_branches";
/// Native-owned PMS hospitality branch list retired from
/// `pms-hospitality-setup-facts.ts`. SELECT-only and Company keyed with the
/// caller's optional branch window; projects `display_name name` ordered by
/// display name, unlike `org_read_branch_nodes_optional`.
pub const ORG_READ_PMS_HOSPITALITY_BRANCHES: &str = "org_read_pms_hospitality_branches";
/// Native-owned branch-by-id-and-Company read retired from `pos-daily-facts.ts`.
/// SELECT-only; carries no status predicate, unlike `org_read_branch_active`.
pub const ORG_READ_BRANCH_BY_ID_COMPANY: &str = "org_read_branch_by_id_company";
/// Native-owned HR transition deadline read. SELECT-only and Company keyed over
/// the org-owned `authority_seats` table; the policy caller keeps its authority.
pub const ORG_READ_HR_TRANSITION_DEADLINE: &str = "org_read_hr_transition_deadline";
/// Native-owned Company existence/identity reads retired from the engineering,
/// finance and payroll fact adapters. SELECT-only; the caller keeps its access.
pub const ORG_READ_COMPANY_EXISTS: &str = "org_read_company_exists";
pub const ORG_READ_ACTIVE_COMPANY_BY_ID: &str = "org_read_active_company_by_id";
pub const ORG_READ_COMPANY_DISPLAY_NAME: &str = "org_read_company_display_name";
/// Native-owned node display-name read retired from `org-sources.ts`
/// (`ORG_NODE_DISPLAY_NAME_SOURCE`). SELECT-only and id keyed; unlike
/// `org_read_company_display_name` it carries no kind predicate and is
/// byte-identical to the retired literal. Callers keep their scope checks.
pub const ORG_READ_NODE_DISPLAY_NAME: &str = "org_read_node_display_name";
/// Native-owned appointed HR/CEO seat read retired from the approvals source
/// repository. SELECT-only and Company keyed over `authority_seats`.
pub const ORG_READ_APPOINTED_AUTHORITY: &str = "org_read_appointed_authority";
/// Native-owned department flow history read. SELECT-only and Company keyed over
/// the org-owned `department_flow_versions` table.
pub const ORG_READ_DEPARTMENT_FLOW_HISTORY: &str = "org_read_department_flow_history";
/// Caller-unit hire-placement and planning branch assertions retired from the
/// Organization read tail. Fixed predicates over `organization_nodes`; the
/// assertion writer records the audit row and evaluates them on the caller unit.
pub const PEOPLE_HIRE_PLACEMENT_GUARD: &str = "people_hire_placement_guard";
pub const PLANNING_RESOURCE_BRANCH_GUARD: &str = "planning_resource_branch_guard";
/// Native-owned approval-template read and caller-unit version assertion.
pub const SPENDING_TEMPLATE_READ: &str = "spending_template_read";
pub const SPENDING_TEMPLATE_GUARD: &str = "spending_template_guard";

// -- next-read-family-6: profile, directory and attachment reads --------------
/// Native-owned front-company branch/department slug pair. SELECT-only over two
/// org-owned `organization_nodes` rows; the public storefront keeps its scope.
pub const FRONT_COMPANY_BRANCH_DEPARTMENT_SLUG: &str = "front_company_branch_department_slug";
/// Native-owned active Company display name retired from `product-company.ts`.
/// SELECT-only and id keyed; the caller keeps its account access check.
pub const PRODUCT_COMPANY_READ: &str = "product_company_read";
/// Native-owned member level-history read. SELECT-only over org-owned
/// `staff_level_history`/`staff_levels`; the profile caller keeps its authority.
pub const MEMBER_PROFILE_LEVEL_HISTORY: &str = "member_profile_level_history";
/// Native-owned member profile row. SELECT-only and user keyed; the caller keeps
/// its active-holding member authority.
pub const MEMBER_PROFILE: &str = "member_profile";
pub const MEMBER_PROFILE_MEDIA_AVATAR: &str = "member_profile_media_avatar";
pub const MEMBER_PROFILE_MEDIA_COVER: &str = "member_profile_media_cover";
const SQL_MEMBER_PROFILE_MEDIA_AVATAR: &str = "SELECT avatar_key AS key,avatar_media_type AS media_type FROM member_profiles WHERE user_id=?";
const SQL_MEMBER_PROFILE_MEDIA_COVER: &str = "SELECT cover_key AS key,cover_media_type AS media_type FROM member_profiles WHERE user_id=?";
/// Native-owned profile-media image-at-version read. SELECT-only.
pub const PROFILE_MEDIA_IMAGE_AVATAR: &str = "profile_media_image_avatar";
pub const PROFILE_MEDIA_IMAGE_COVER: &str = "profile_media_image_cover";
/// Caller-unit profile-media version assertions. SELECT-only owner-local
/// predicates; the assertion writer records the audit row on the caller unit.
pub const PROFILE_MEDIA_VERSION_ABSENT: &str = "profile_media_version_absent";
pub const PROFILE_MEDIA_VERSION: &str = "profile_media_version";
pub const PROFILE_MEDIA_VERSION_AVATAR: &str = "profile_media_version_avatar";
pub const PROFILE_MEDIA_VERSION_COVER: &str = "profile_media_version_cover";
/// Native-owned people-placement active position id list. SELECT-only.
pub const PEOPLE_PLACEMENT_ACTIVE_POSITIONS: &str = "people_placement_active_positions";
/// Native-owned records request-page node option list. SELECT-only and Company
/// keyed with the caller's branch/department visibility windows.
pub const RECORDS_REQUEST_PAGE_NODES: &str = "records_request_page_nodes";
/// Native-owned AI gateway Company scope probe. SELECT-only.
pub const AI_GATEWAY_COMPANY_SCOPE: &str = "ai_gateway_company_scope";
/// Native-owned finance attachment change image. SELECT-only.
pub const ATTACHMENT_FINANCE_CHANGE_IMAGE: &str = "attachment_finance_change_image";
/// Caller-unit attachment owner guards retired from the Finance and Service
/// attachment facts. SELECT-only predicates over org-owned `organization_nodes`.
pub const ATTACHMENT_NODE_VERSION_GUARD: &str = "attachment_node_version_guard";
pub const ATTACHMENT_HOLDING_BRAND_GUARD: &str = "attachment_holding_brand_guard";
pub const ATTACHMENT_BRANCH_BRAND_GUARD: &str = "attachment_branch_brand_guard";
pub const ATTACHMENT_COMPANY_STOREFRONT_BRAND_GUARD: &str = "attachment_company_storefront_brand_guard";
/// Native-owned legacy company-brand scope read. SELECT-only; the migration
/// caller keeps its source authority.
pub const LEGACY_COMPANY_BRAND_SCOPE: &str = "legacy_company_brand_scope";

// -- next-read-family-7: relocation, staff-default and system reads -----------
/// Fixed relocation snapshot reads retired from `organization.ts`. The first
/// binds the payroll engagement projection without a join; the assignment and
/// GPO-version reads bind the identity projections without a join. Each query
/// keeps the retired SQL byte for byte; the relocation caller keeps its review
/// authority and transaction. `iam_same_person` stays a scalar function.
pub const ORG_READ_RELOCATION_ENGAGEMENTS: &str = "org_read_relocation_engagements";
pub const ORG_READ_RELOCATION_ASSIGNMENT_VERSIONS: &str = "org_read_relocation_assignment_versions";
pub const ORG_READ_RELOCATION_GPO_VERSIONS: &str = "org_read_relocation_gpo_versions";
/// Fixed spending-approver grant read retired from the `managerGrants` port of
/// `organization.ts`. SELECT-only over the identity assignment projection; no
/// join and no caller SQL.
pub const ORG_READ_SPENDING_MANAGER_GRANTS: &str = "org_read_spending_manager_grants";
/// Fixed staff-default payroll reads retired from `staff-defaults.ts`. Each is
/// a single-relation SELECT over the people_payroll projection; the caller
/// keeps its permission and scope checks and the SQL text is unchanged.
pub const STAFF_DEFAULT_PAY_GROUP: &str = "staff_default_pay_group";
pub const STAFF_DEFAULT_LEAVE_TYPES: &str = "staff_default_leave_types";
pub const STAFF_DEFAULT_PRIOR_COMPENSATION: &str = "staff_default_prior_compensation";
/// Fixed roster department tree read retired from `people-roster-facts.ts`.
/// SELECT-only owner-local CTE over `organization_nodes`; the caller keeps its
/// roster scope and the optional branch/department windows as bound values.
pub const ROSTER_READ_DEPARTMENTS: &str = "roster_read_departments";
/// Fixed roster coverage-gap read retired from `roster-source-scope.ts`
/// (parameters mode). SELECT-only over the people/payroll owner projections
/// and `organization_positions`; binds are week_start, company, department,
/// then the five repeated week_start values in textual order.
pub const ROSTER_READ_GAPS: &str = "roster_read_gaps";
/// Fixed project-worker startup organization image retired from
/// `project-worker-startup-sources.ts`. SELECT-only over the org-owned
/// node/position/level/seat tables; the caller keeps its worker-source checks.
pub const PROJECT_WORKER_SOURCE_IMAGE: &str = "project_worker_source_image";
/// Caller-unit department-authority assertions retired from
/// `department-authority.ts`. SELECT-only owner-local predicates; the
/// assertion writer records the audit row and evaluates the condition on the
/// caller's open unit.
pub const DEPT_AUTH_GUARD_APPOINTMENT_VERSION: &str = "dept_auth_guard_appointment_version";
pub const DEPT_AUTH_GUARD_FLOW_VERSION: &str = "dept_auth_guard_flow_version";
/// Caller-unit attachment change-version guard retired from the Finance
/// attachment facts. SELECT-only over the org-owned change table.
pub const ATTACHMENT_CHANGE_VERSION_GUARD: &str = "attachment_change_version_guard";
/// Zero-bind system reads whose caller supplies the Company ids. The active
/// Company list and workspace node list keep their closed placeholder set;
/// the first supplied Company is only the transport context.
pub const FRONT_ACTIVE_COMPANIES: &str = "front_active_companies";
pub const WORKSPACE_CHOICE_NODES: &str = "workspace_choice_nodes";

// -- next-read-family-8: unbound system reads and owner point reads ------------
/// Owner-local unbound reads planned without a Company. The statement planner
/// route returns only the fixed SQL and positional values; callers execute the
/// returned statement on their own open unit. No cross-owner table is read.
pub const ORG_READ_SYSTEM_BRAND_COMPANIES: &str = "org_read_system_brand_companies";
pub const ORG_READ_SYSTEM_BRAND_BRANCH: &str = "org_read_system_brand_branch";
pub const ORG_READ_SYSTEM_COMMERCIAL_COMPANIES: &str = "org_read_system_commercial_companies";
pub const ORG_READ_SYSTEM_COMMERCIAL_USAGE_NODES: &str = "org_read_system_commercial_usage_nodes";
pub const ORG_READ_SYSTEM_SCHEDULED_DRAFTS: &str = "org_read_system_scheduled_drafts";
pub const ORG_READ_SYSTEM_DIRECTORY_COMPANY_NODE: &str = "org_read_system_directory_company_node";
pub const ORG_READ_SYSTEM_DIRECTORY_POSITION_COMPANY: &str = "org_read_system_directory_position_company";
pub const ORG_READ_SYSTEM_DIRECTORY_LEVEL_COMPANY: &str = "org_read_system_directory_level_company";
pub const ORG_READ_SYSTEM_DIRECTORY_NODE_COMPANY: &str = "org_read_system_directory_node_company";
pub const ORG_READ_SYSTEM_BRANCH_COMPANY: &str = "org_read_system_branch_company";
pub const ORG_READ_SYSTEM_PERSON_LEVEL_HISTORY: &str = "org_read_system_person_level_history";
/// Company-bound owner point reads retained from the lifecycle and draft
/// workers. Each keeps the exact caller bind order; the caller keeps its own
/// permission, scope and transaction decisions.
pub const LIFECYCLE_GUARD_NODE_ACTIVE: &str = "lifecycle_guard_node_active";
pub const LIFECYCLE_READ_POSITION_PAY: &str = "lifecycle_read_position_pay";
/// Organization graph snapshot point read; five Company binds.
pub const ORG_READ_ORGANIZATION_GRAPH: &str = "org_read_organization_graph";
/// Caller-unit graph snapshot guard; five Company binds and the snapshot.
pub const ORG_GUARD_ORGANIZATION_GRAPH: &str = "org_guard_organization_graph";
/// Lifecycle worker rehire-eligibility engagement read; binds are level,
/// manager and Company in that textual order.
pub const LIFECYCLE_READ_REHIRE_ENGAGEMENT: &str = "lifecycle_read_rehire_engagement";
/// Lifecycle worker leave policy default read; Company and level binds.
pub const LIFECYCLE_READ_LEAVE_DEFAULT: &str = "lifecycle_read_leave_default";
/// Owner-local staff-default pay-default catalog. The People Payroll native
/// pay-group options helper supplies the pay-group names.
pub const STAFF_DEFAULT_CATALOG_PAY: &str = "staff_default_catalog_pay";
pub const DRAFT_READ_GPO_POLICIES: &str = "draft_read_gpo_policies";
pub const DRAFT_READ_ASSIGNMENT_VALID: &str = "draft_read_assignment_valid";
/// Caller-unit owner-power assertion retired from `department-authority.ts`.
pub const DEPT_AUTH_GUARD_OWNER_POWER: &str = "dept_auth_guard_owner_power";
/// Caller-unit appointed-approval assertions retired from
/// `workflow-approvals-facts.ts`. The two closed variants cover the policy
/// person step and the appointed HR authority step; the workflow assertion
/// writer records the audit row and evaluates the predicate on its own unit.
pub const ORG_GUARD_APPOINTED_POLICY_PERSON: &str = "org_guard_appointed_policy_person";
pub const ORG_GUARD_APPOINTED_POLICY_AUTHORITY: &str = "org_guard_appointed_policy_authority";

// -- org8 one-site slice (run-20261209-g5-lead-r2) -----------------------------
/// Workspace-choice assignment reads retired from `workspace-choices.ts`.
/// SELECT-only unbound reads (no Company bind; the caller selects the Holding
/// unit and keeps its session authority). The by-id variant adds `AND a.id=?`.
pub const WORKSPACE_CHOICE_ASSIGNMENTS: &str = "workspace_choice_assignments";
pub const WORKSPACE_CHOICE_ASSIGNMENT_BY_ID: &str = "workspace_choice_assignment_by_id";
/// Caller-unit appointed HR authority-seat guard retired from
/// `workflow-approvals-facts.ts` guard12. SELECT-only EXISTS predicate over
/// `authority_seats` joined to the people_payroll hr_people projection.
pub const ORG_GUARD_APPOINTED_HR_SEAT: &str = "org_guard_appointed_hr_seat";
/// Roster manager notification read retired from `people-roster-facts.ts`.
/// SELECT-only; recursive ancestors CTE binds precede the assignment binds.
pub const ROSTER_READ_NOTIFY_MANAGERS: &str = "roster_read_notify_managers";
/// Front-company brand by slug retired from `front-company-facts.ts`.
/// SELECT-only unbound read (slug bind only; caller keeps storefront scope).
pub const FRONT_COMPANY_BRAND_BY_SLUG: &str = "front_company_brand_by_slug";
/// Executive metric count reads retired from `executive-metric-projections.ts`.
/// Breakdown collapses: every non-branch breakdown uses the kind label; branch
/// uses the COALESCE branch label. SELECT-only, Company bound.
pub const EXEC_METRIC_ACTIVE_ORGANIZATION_NODES_KIND: &str = "exec_metric_active_organization_nodes_kind";
pub const EXEC_METRIC_ACTIVE_ORGANIZATION_NODES_BRANCH: &str = "exec_metric_active_organization_nodes_branch";
pub const EXEC_METRIC_PENDING_STRUCTURE_CHANGES_KIND: &str = "exec_metric_pending_structure_changes_kind";
pub const EXEC_METRIC_PENDING_STRUCTURE_CHANGES_BRANCH: &str = "exec_metric_pending_structure_changes_branch";
/// Worker-company rollout guards retired from the executive-generation and
/// collaboration-reply rollout files. Open = non-production TRUE predicates;
/// prod = production, no-engineering, unbuilt-artifact rollout EXISTS with
/// the agent predicate FALSE; built = the same EXISTS with the release
/// accepted-release segment substituted from the compiled artifact by the
/// planner; eng = the parameterized engineering-attestation fragment for
/// the `engineering_subject` company expression, re-validated
/// identity-exact by the planner, which rebuilds the scheduled pair
/// (accepted segment from the compiled-artifact template, agent arm
/// literal FALSE) before substitution.
pub const ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_OPEN: &str = "org_guard_executive_workspace_rollout_open";
pub const ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_PROD: &str = "org_guard_executive_workspace_rollout_prod";
pub const ORG_GUARD_CONVERSATION_ROLLOUT_OPEN: &str = "org_guard_conversation_rollout_open";
pub const ORG_GUARD_CONVERSATION_ROLLOUT_PROD: &str = "org_guard_conversation_rollout_prod";
pub const ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_BUILT: &str = "org_guard_executive_workspace_rollout_built";
pub const ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_ENG: &str = "org_guard_executive_workspace_rollout_eng";
pub const ORG_GUARD_CONVERSATION_ROLLOUT_BUILT: &str = "org_guard_conversation_rollout_built";
pub const ORG_GUARD_CONVERSATION_ROLLOUT_ENG: &str = "org_guard_conversation_rollout_eng";
/// Attachment actor-scope reads retired from `attachment-read.ts`. SELECT-only
/// first-row probes over the bound workforce_actor_scope row; the four
/// variants are the authority-context and HR-appointment combinations.
pub const ATTACHMENT_ACTOR_SCOPE_PLAIN: &str = "attachment_actor_scope_plain";
pub const ATTACHMENT_ACTOR_SCOPE_HR: &str = "attachment_actor_scope_hr";
pub const ATTACHMENT_ACTOR_SCOPE_AUTHORITY: &str = "attachment_actor_scope_authority";
pub const ATTACHMENT_ACTOR_SCOPE_AUTHORITY_HR: &str = "attachment_actor_scope_authority_hr";

/// Ledger-only kind. Business effects are already owner-native statements on
/// the caller's unit; this kind writes the caller's workflow-compatible
/// receipt/audit/outbox under the caller Idempotency-Key. No business SQL runs.
pub const COMMAND_RECEIPT: &str = "command.receipt";

/// Every kind this owner module accepts. Anything else is fail-closed.
pub const KINDS: &[&str] = &[
    COMMAND_RECEIPT,
    ORG_ATTACHMENT_NODE_VERSION_STEP,
    ATTACHMENT_OWNER_VERSION_STEP,
    ATTACHMENT_ORGANIZATION_SOURCE_IMAGE,
    ATTACHMENT_SOURCE_NODE_IMAGE,
    ATTACHMENT_SOURCE_CHANGE_IMAGE,
    BETA_BRANCH_INSERT,
    BETA_DEPARTMENT_INSERT,
    ACCEPTANCE_SUBMIT,
    ACCEPTANCE_SUBMITTED_EVENT,
    ACCEPTANCE_REVIEW,
    ACCEPTANCE_REVIEW_EVENT,
    ACCEPTANCE_REVOKE,
    ACCEPTANCE_REVOKED_EVENT,
    AUTHORITY_SEAT_UPSERT,
    AUTHORITY_APPOINTMENT_INSERT,
    DEPARTMENT_HEAD_UPSERT,
    DEPARTMENT_FLOW_VERSION_INSERT,
    DEPT_AUTH_READ_SEAT,
    DEPT_AUTH_READ_HISTORY,
    DEPT_AUTH_READ_POLICIES,
    DEPT_AUTH_READ_DEPARTMENTS,
    DEPT_AUTH_READ_DEPARTMENT_ACTIVE,
    DEPT_AUTH_READ_POSITION_VALID,
    DEPT_AUTH_READ_FLOW_VERSION,
    DEPT_AUTH_READ_POLICY,
    DEPT_AUTH_READ_LEGACY_HEAD,
    DEPT_AUTH_READ_POLICY_CHECK,
    DEPT_AUTH_READ_ENGAGEMENT_CHECK,
    ORG_WORK_READ_CHANGE_EXISTS,
    ORG_WORK_READ_CHANGES,
    CHANGE_EVENT_SNAPSHOT_APPLIED,
    CHANGE_EVENT_SNAPSHOT_SUBMITTED,
    ORG_ACCESS_READ_NODES,
    ORG_ACCESS_READ_LEVELS,
    ORG_ACCESS_READ_TEMPLATES,
    ORG_READ_SAME_PERSON,
    ORG_READ_BRANCH_ACTIVE,
    ORG_READ_DEPARTMENT_ACTIVE,
    ORG_ACCESS_READ_NODE,
    ORG_READ_NODE_CHILD_EXISTS,
    ORG_READ_NODE_IMPACT,
    ORG_READ_DRAFT_RESERVATION,
    ORG_READ_CHANGE_TOTAL,
    ORG_READ_CHANGE_LIST,
    ORG_READ_NODE_CHILD_SLUG,
    ORG_READ_CHANGE_BY_ID,
    ORG_READ_NODE_TARGET,
    ORG_READ_VISIBLE_NODES,
    ORG_READ_CHANGE_EVENTS,
    ORG_READ_RELOCATION_POSITIONS,
    ORG_READ_LEVEL_NUMBER,
    ORG_GUARD_BRANCH_ACTIVE,
    ORG_READ_RELOCATION_HEAD,
    ORG_READ_RELOCATION_LEGACY_HEAD,
    ORG_READ_RELOCATION_FLOW,
    ORG_GUARD_CHANGE_VERSION_EDITABLE,
    ORG_GUARD_CHANGE_VERSION_SUBMITTED,
    ORG_GUARD_INDEPENDENT_REVIEW,
    ORG_GUARD_NODE_VERSION,
    ORG_GUARD_NODE_NO_CHILDREN,
    ORG_GUARD_NODE_SLUG_AVAILABLE,
    ORG_GUARD_RELOCATION_HEAD,
    ORG_GUARD_RELOCATION_HEAD_ABSENT,
    ORG_GUARD_RELOCATION_LEGACY_HEAD,
    ORG_GUARD_RELOCATION_LEGACY_HEAD_ABSENT,
    ORG_GUARD_RELOCATION_FLOW,
    ORG_GUARD_RELOCATION_FLOW_ABSENT,
    STAFF_DEFAULT_POSITION_ACTIVE,
    STAFF_DEFAULT_PAY_VERSION,
    STAFF_DEFAULT_LEVEL,
    STAFF_DEFAULT_PAY_DEFAULT,
    STAFF_DEFAULT_LEAVE_VERSION,
    STAFF_DEFAULT_LEAVE_DEFAULT,
    STAFF_DEFAULT_EXISTING_LEAVE,
    STAFF_LEVEL_HISTORY_INSERT,
    STAFF_LEVEL_UPDATE,
    STAFF_LEVEL_INSERT,
    STAFF_DEPARTMENT_HEAD_UPSERT,
    DRAFT_OPEN,
    DRAFT_SAVE,
    DRAFT_REQUEST_DEPARTMENT,
    DRAFT_REQUEST_GROUP,
    DRAFT_RESERVATION_INSERT,
    DRAFT_SUBMIT,
    DRAFT_REQUEST_APPLIED,
    DRAFT_REQUEST_SCHEDULED,
    DRAFT_POSITION_APPLY,
    DRAFT_RESERVATION_DELETE,
    DRAFT_REQUEST_NEEDS_REVIEW,
    DRAFT_READ_ACTIVE,
    DRAFT_READ_BY_ID,
    DRAFT_READ_REQUESTS,
    DRAFT_READ_RECENT,
    DRAFT_READ_PENDING_POSITIONS,
    DRAFT_READ_RESERVATIONS,
    DRAFT_READ_LEVEL_LEAVE_DEFAULT,
    DRAFT_READ_LEAVE_DEFAULTS,
    DRAFT_READ_NODE_CHANGE_STATE,
    NODE_CREATE,
    NODE_RELOCATE_COPY,
    NODE_ARCHIVE,
    NODE_POSITION_RELOCATE,
    RELOCATED_AUTHORITY_SEAT,
    RELOCATED_AUTHORITY_APPOINTMENT,
    RELOCATED_DEPARTMENT_HEAD,
    RELOCATED_FLOW_VERSION,
    NODE_UPDATE,
    CHANGE_REVIEW,
    CHANGE_EVENT_INSERT,
    CHANGE_SAVE,
    CHANGE_CANCEL,
    LIFECYCLE_POSITION_VERSION_STEP,
    PEOPLE_LIFECYCLE_DATA_NODES,
    LIFECYCLE_READ_SAVE_POSITION,
    LIFECYCLE_READ_REHIRE_POSITION,
    LIFECYCLE_READ_RECOMMENDED_PAY,
    PEOPLE_DIRECTORY_NODES,
    PEOPLE_DIRECTORY_ROSTER_REQUIRED,
    PEOPLE_DIRECTORY_GUARD_DEPARTMENT,
    PROJECT_WORKER_NODES,
    PROJECT_WORKER_POSITIONS,
    PROJECT_WORKER_LEVELS,
    STAFF_SETTINGS_READ_LEVEL_NUMBER,
    STAFF_SETTINGS_READ_DEPARTMENT_BRANCH,
    STAFF_SETTINGS_GUARD_LEVEL_VERSION,
    STAFF_SETTINGS_GUARD_LEVEL_ACTIVE,
    STAFF_SETTINGS_GUARD_DEPARTMENT,
    STAFF_SETTINGS_GUARD_HEAD_VERSION,
    FRONT_COMPANY_BRANCH_SLUG,
    FRONT_COMPANY_DEPARTMENT_SLUG,
    FRONT_COMPANY_ACTOR_SLUG,
    RECORD_DETAILS_COMMERCE_WAREHOUSE,
    PROFILE_MEDIA_UPLOAD_AVATAR,
    PROFILE_MEDIA_UPLOAD_COVER,
    PROFILE_MEDIA_UPDATE_AVATAR,
    PROFILE_MEDIA_UPDATE_COVER,
    PROFILE_MEDIA_REMOVE_AVATAR,
    PROFILE_MEDIA_REMOVE_COVER,
    SPENDING_TEMPLATE_PUBLISH,
    POSITION_PAY_DEFAULT_INSERT,
    LEVEL_LEAVE_DEFAULT_INSERT,
    STAFF_SETTINGS_LIST_LEVELS,
    STAFF_POLICY_REQUEST_ROUTE_HEAD,
    PRESENTATION_DRAFT_COMPANY_NAME,
    PRESENTATION_ACTIVE_COMPANY_IDENTITY,
    PRESENTATION_ACTIVE_COMPANY_SLUG,
    PRESENTATION_ACTIVE_COMPANY_NAME,
    PRESENTATION_SCOPED_BRANCH_NAMES,
    PRESENTATION_LEAVE_DEFAULT_LEVELS,
    ORG_READROSTERPEOPLE,
    ORG_READROSTERPOSITIONS,
    ACCEPTANCE_READ_COMPANY,
    ACCEPTANCE_READ_BRANCHES,
    ACCEPTANCE_READ_CEO,
    ACCEPTANCE_READ_CURRENT,
    ACCEPTANCE_READ_EVENTS,
    ACCEPTANCE_SUBMIT_VERSION_CHECK,
    ACCEPTANCE_REVIEW_VERSION_CHECK,
    ACCEPTANCE_REVOKE_VERSION_CHECK,
    COMPANY_ACCEPTANCE_RESULT_PROJECTION,
    PROFILE_ACTIVE_DEPARTMENT,
    WORKSPACE_ROUTE_COMPANY,
    PUBLIC_MARKETING_RECEIVING_BRANCH,
    WORK_REPORT_ORGANIZATION_NODES,
    SPENDING_ACTIVE_POSITION,
    PMS_ROLLOUT_ACTIVE_BRANCH,
    CALENDAR_ACCESS_ORGANIZATION_NODES,
    FINANCE_STARTER_ORGANIZATION_NODES,
    ORG_READ_NODE_ACTIVE_SCOPE,
    ORG_READ_NODE_ACTIVE_BRANCH,
    ORG_GUARD_NODE_ACTIVE_SCOPE,
    ORG_READ_BRANCH_NODES_OPTIONAL,
    ORG_READ_ACTIVE_BRANCHES,
    ORG_READ_PMS_HOSPITALITY_BRANCHES,
    ORG_READ_BRANCH_BY_ID_COMPANY,
    ORG_READ_HR_TRANSITION_DEADLINE,
    ORG_READ_COMPANY_EXISTS,
    ORG_READ_ACTIVE_COMPANY_BY_ID,
    ORG_READ_COMPANY_DISPLAY_NAME,
    ORG_READ_NODE_DISPLAY_NAME,
    ORG_READ_APPOINTED_AUTHORITY,
    ORG_READ_DEPARTMENT_FLOW_HISTORY,
    PEOPLE_HIRE_PLACEMENT_GUARD,
    PLANNING_RESOURCE_BRANCH_GUARD,
    SPENDING_TEMPLATE_READ,
    SPENDING_TEMPLATE_GUARD,
    FRONT_COMPANY_BRANCH_DEPARTMENT_SLUG,
    PRODUCT_COMPANY_READ,
    MEMBER_PROFILE_LEVEL_HISTORY,
    MEMBER_PROFILE,
    MEMBER_PROFILE_MEDIA_AVATAR,
    MEMBER_PROFILE_MEDIA_COVER,
    PROFILE_MEDIA_IMAGE_AVATAR,
    PROFILE_MEDIA_IMAGE_COVER,
    PROFILE_MEDIA_VERSION_ABSENT,
    PROFILE_MEDIA_VERSION,
    PROFILE_MEDIA_VERSION_AVATAR,
    PROFILE_MEDIA_VERSION_COVER,
    PEOPLE_PLACEMENT_ACTIVE_POSITIONS,
    RECORDS_REQUEST_PAGE_NODES,
    AI_GATEWAY_COMPANY_SCOPE,
    ATTACHMENT_FINANCE_CHANGE_IMAGE,
    ATTACHMENT_NODE_VERSION_GUARD,
    ATTACHMENT_HOLDING_BRAND_GUARD,
    ATTACHMENT_BRANCH_BRAND_GUARD,
    ATTACHMENT_COMPANY_STOREFRONT_BRAND_GUARD,
    LEGACY_COMPANY_BRAND_SCOPE,
    ORG_READ_RELOCATION_ENGAGEMENTS,
    ORG_READ_RELOCATION_ASSIGNMENT_VERSIONS,
    ORG_READ_RELOCATION_GPO_VERSIONS,
    ORG_READ_SPENDING_MANAGER_GRANTS,
    STAFF_DEFAULT_PAY_GROUP,
    STAFF_DEFAULT_LEAVE_TYPES,
    STAFF_DEFAULT_PRIOR_COMPENSATION,
    ROSTER_READ_DEPARTMENTS,
    ROSTER_READ_GAPS,
    PROJECT_WORKER_SOURCE_IMAGE,
    DEPT_AUTH_GUARD_APPOINTMENT_VERSION,
    DEPT_AUTH_GUARD_FLOW_VERSION,
    ATTACHMENT_CHANGE_VERSION_GUARD,
    FRONT_ACTIVE_COMPANIES,
    WORKSPACE_CHOICE_NODES,
    ORG_READ_SYSTEM_BRAND_COMPANIES,
    ORG_READ_SYSTEM_BRAND_BRANCH,
    ORG_READ_SYSTEM_COMMERCIAL_COMPANIES,
    ORG_READ_SYSTEM_COMMERCIAL_USAGE_NODES,
    ORG_READ_SYSTEM_SCHEDULED_DRAFTS,
    ORG_READ_SYSTEM_DIRECTORY_COMPANY_NODE,
    ORG_READ_SYSTEM_DIRECTORY_POSITION_COMPANY,
    ORG_READ_SYSTEM_DIRECTORY_LEVEL_COMPANY,
    ORG_READ_SYSTEM_DIRECTORY_NODE_COMPANY,
    ORG_READ_SYSTEM_BRANCH_COMPANY,
    ORG_READ_SYSTEM_PERSON_LEVEL_HISTORY,
    LIFECYCLE_GUARD_NODE_ACTIVE,
    LIFECYCLE_READ_POSITION_PAY,
    ORG_READ_ORGANIZATION_GRAPH,
    ORG_GUARD_ORGANIZATION_GRAPH,
    LIFECYCLE_READ_REHIRE_ENGAGEMENT,
    LIFECYCLE_READ_LEAVE_DEFAULT,
    STAFF_DEFAULT_CATALOG_PAY,
    DRAFT_READ_GPO_POLICIES,
    DRAFT_READ_ASSIGNMENT_VALID,
    DEPT_AUTH_GUARD_OWNER_POWER,
    ORG_GUARD_APPOINTED_POLICY_PERSON,
    ORG_GUARD_APPOINTED_POLICY_AUTHORITY,
    DRAFT_SET_PAYROLL_DATE,
    WORKSPACE_CHOICE_ASSIGNMENTS,
    WORKSPACE_CHOICE_ASSIGNMENT_BY_ID,
    ORG_GUARD_APPOINTED_HR_SEAT,
    ROSTER_READ_NOTIFY_MANAGERS,
    FRONT_COMPANY_BRAND_BY_SLUG,
    EXEC_METRIC_ACTIVE_ORGANIZATION_NODES_KIND,
    EXEC_METRIC_ACTIVE_ORGANIZATION_NODES_BRANCH,
    EXEC_METRIC_PENDING_STRUCTURE_CHANGES_KIND,
    EXEC_METRIC_PENDING_STRUCTURE_CHANGES_BRANCH,
    ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_OPEN,
    ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_PROD,
    ORG_GUARD_CONVERSATION_ROLLOUT_OPEN,
    ORG_GUARD_CONVERSATION_ROLLOUT_PROD,
    ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_BUILT,
    ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_ENG,
    ORG_GUARD_CONVERSATION_ROLLOUT_BUILT,
    ORG_GUARD_CONVERSATION_ROLLOUT_ENG,
    ATTACHMENT_ACTOR_SCOPE_PLAIN,
    ATTACHMENT_ACTOR_SCOPE_HR,
    ATTACHMENT_ACTOR_SCOPE_AUTHORITY,
    ATTACHMENT_ACTOR_SCOPE_AUTHORITY_HR,
];

/// One fixed caller-unit lock statement. The SQL and bind order live here;
/// the caller executes the returned statement on its already-open unit so
/// lock order and batch semantics stay unchanged.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OrganizationLockStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

// -- caller-unit lock plan -----------------------------------------------------
pub const ORG_LOCK_ATTACHMENT_READ_SOURCES: &str = "org_lock_attachment_read_sources";
pub const ORG_LOCK_FOUNDATION_ATTACHMENT_SOURCE: &str = "org_lock_foundation_attachment_source";
pub const ORG_LOCK_TALENT_SETTLEMENT_PLACEMENTS: &str = "org_lock_talent_settlement_placements";
pub const ORG_LOCK_LEGACY_AUTHORITY: &str = "org_lock_legacy_authority";
pub const ORG_LOCK_PROJECT_WORKER_SOURCES: &str = "org_lock_project_worker_sources";
pub const ORG_LOCK_STAFF_HISTORY_SHARE: &str = "org_lock_staff_history_share";
pub const ORG_LOCK_STAFF_HISTORY_WRITE: &str = "org_lock_staff_history_write";
pub const ORG_LOCK_PMS_BRANCH_ACTIVE: &str = "org_lock_pms_branch_active";
pub const ORG_LOCK_DRAFT_DRAIN_ADVISORY: &str = "org_lock_draft_drain_advisory";
pub const ORG_LOCK_DRAFT_REQUEST: &str = "org_lock_draft_request";
pub const ORG_LOCK_POS_COMPANY: &str = "org_lock_pos_company";
pub const ORG_LOCK_FINANCE_STARTER_COMPANY: &str = "org_lock_finance_starter_company";
pub const ORG_LOCK_LIFECYCLE_POSITION_ROW: &str = "org_lock_lifecycle_position_row";

const LOCKS: &[OrganizationLockStatement] = &[
    OrganizationLockStatement {
        kind: ORG_LOCK_ATTACHMENT_READ_SOURCES,
        sql: "LOCK TABLE organization_nodes,organization_node_changes,organization_node_change_events IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    OrganizationLockStatement {
        kind: ORG_LOCK_FOUNDATION_ATTACHMENT_SOURCE,
        sql: "LOCK TABLE organization_nodes IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    OrganizationLockStatement {
        kind: ORG_LOCK_TALENT_SETTLEMENT_PLACEMENTS,
        sql: "LOCK TABLE organization_nodes IN SHARE MODE",
        bind_count: 0,
    },
    OrganizationLockStatement {
        kind: ORG_LOCK_LEGACY_AUTHORITY,
        sql: "LOCK TABLE organization_nodes,authority_seats,organization_positions IN SHARE MODE",
        bind_count: 0,
    },
    OrganizationLockStatement {
        kind: ORG_LOCK_PROJECT_WORKER_SOURCES,
        sql: "LOCK TABLE organization_nodes,organization_positions,staff_levels,authority_seats IN SHARE MODE",
        bind_count: 0,
    },
    OrganizationLockStatement {
        kind: ORG_LOCK_STAFF_HISTORY_SHARE,
        sql: "LOCK TABLE staff_organization_history,staff_level_history IN SHARE MODE",
        bind_count: 0,
    },
    OrganizationLockStatement {
        kind: ORG_LOCK_STAFF_HISTORY_WRITE,
        sql: "LOCK TABLE staff_organization_history,staff_level_history IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    OrganizationLockStatement {
        kind: ORG_LOCK_PMS_BRANCH_ACTIVE,
        sql: "SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind='branch' AND status='active' FOR SHARE",
        bind_count: 2,
    },
    OrganizationLockStatement {
        kind: ORG_LOCK_DRAFT_DRAIN_ADVISORY,
        sql: "SELECT pg_try_advisory_xact_lock(821039320) acquired",
        bind_count: 0,
    },
    OrganizationLockStatement {
        kind: ORG_LOCK_DRAFT_REQUEST,
        sql: "SELECT * FROM organization_draft_requests WHERE id=? AND state IN ('scheduled','waiting_dependency','waiting_approval') FOR UPDATE",
        bind_count: 1,
    },
    OrganizationLockStatement {
        kind: ORG_LOCK_POS_COMPANY,
        sql: "SELECT id FROM organization_nodes WHERE id=? AND kind='company' FOR UPDATE",
        bind_count: 1,
    },
    OrganizationLockStatement {
        kind: ORG_LOCK_FINANCE_STARTER_COMPANY,
        sql: "SELECT id FROM organization_nodes WHERE id=? AND kind='company' AND status='active' FOR UPDATE",
        bind_count: 1,
    },
    OrganizationLockStatement {
        kind: ORG_LOCK_LIFECYCLE_POSITION_ROW,
        sql: "SELECT * FROM organization_positions WHERE company_id=? AND id=? AND active=1 FOR UPDATE",
        bind_count: 2,
    },
];

/// Resolve one registered caller-unit lock by typed kind.
pub fn lock_statement(kind: &str) -> Option<&'static OrganizationLockStatement> {
    LOCKS.iter().find(|lock| lock.kind == kind)
}

/// Whether a kind is a caller-unit lock plan.
pub fn lock_supported(kind: &str) -> bool {
    lock_statement(kind).is_some()
}

/// Unbound system reads whose SQL has no Company binding and may be planned
/// without a caller Company context.
const UNBOUND_READS: &[&str] = &[
    ORG_READ_SYSTEM_BRAND_COMPANIES,
    ORG_READ_SYSTEM_BRAND_BRANCH,
    ORG_READ_SYSTEM_COMMERCIAL_COMPANIES,
    ORG_READ_SYSTEM_COMMERCIAL_USAGE_NODES,
    ORG_READ_SYSTEM_SCHEDULED_DRAFTS,
    ORG_READ_SYSTEM_DIRECTORY_COMPANY_NODE,
    ORG_READ_SYSTEM_DIRECTORY_POSITION_COMPANY,
    ORG_READ_SYSTEM_DIRECTORY_LEVEL_COMPANY,
    ORG_READ_SYSTEM_DIRECTORY_NODE_COMPANY,
    ORG_READ_SYSTEM_BRANCH_COMPANY,
    ORG_READ_SYSTEM_PERSON_LEVEL_HISTORY,
    WORKSPACE_CHOICE_ASSIGNMENTS,
    WORKSPACE_CHOICE_ASSIGNMENT_BY_ID,
    FRONT_COMPANY_BRAND_BY_SLUG,
];

/// Whether an owner-local read can be planned without a Company context.
pub fn unbound_read_supported(kind: &str) -> bool {
    UNBOUND_READS.contains(&kind)
}

/// Kinds accepted by the unbound statement planner: every caller-unit lock and
/// the closed unbound system read set.
pub fn unbound_statement_supported(kind: &str) -> bool {
    lock_supported(kind) || unbound_read_supported(kind)
}

/// Kinds reachable through the read-only `statement` transport plan.
pub fn statement_supported(kind: &str) -> bool {
    supported(kind) || lock_supported(kind)
}

/// Tables admitted for the generic attachment owner version step. Column is
/// always `version`; only a table from this list can be interpolated.
pub(crate) const ATTACHMENT_VERSION_TABLES: &[&str] = &[
    "organization_node_changes",
    "finance_bank_statements",
    "finance_periods",
    "finance_assets",
    "finance_plan_editions",
    "finance_book_rules",
    "finance_business_billing_runs",
    "iam_reviews",
    "iam_migrations",
    "company_provisioning",
];

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "ORGANIZATION_OWNER_WRITE_INVALID",
        "Review the organization write request.",
    )
}

/// Whether a write kind belongs to this native owner module.
pub fn supported(kind: &str) -> bool {
    KINDS.contains(&kind)
}

/// Authoritative SQL for an owner write kind. Placeholders use `?` exactly as
/// the retained TypeScript statements did; the executor translates them to
/// positional `$N` parameters before binding. No caller supplies SQL text.
fn sql(kind: &str) -> Option<&'static str> {
    Some(match kind {
        ORG_ATTACHMENT_NODE_VERSION_STEP => {
            "UPDATE organization_nodes SET hierarchy_revision=hierarchy_revision+1 WHERE id=? AND hierarchy_revision=?"
        }
        ATTACHMENT_OWNER_VERSION_STEP => "", // built from an allow-listed table in sql_for
        ATTACHMENT_ORGANIZATION_SOURCE_IMAGE => {
            "SELECT to_jsonb(company)::text image FROM organization_nodes company WHERE company.id=? AND company.kind='company'"
        }
        ATTACHMENT_SOURCE_NODE_IMAGE => {
            "SELECT jsonb_build_object('node',to_jsonb(node),'company',(SELECT to_jsonb(company) FROM organization_nodes company WHERE company.id=node.company_id AND company.kind='company'),\n 'branch',(SELECT to_jsonb(branch) FROM organization_nodes branch WHERE branch.id=node.branch_id AND branch.company_id=node.company_id))::text image FROM organization_nodes node WHERE node.id=? AND node.company_id=? AND node.kind IN('company','headquarters','branch','department')"
        }
        ATTACHMENT_SOURCE_CHANGE_IMAGE => {
            "SELECT jsonb_build_object('change',to_jsonb(change),'target',(SELECT to_jsonb(node) FROM organization_nodes node WHERE node.id=change.target_node_id AND node.company_id=change.company_id),\n 'branch',(SELECT to_jsonb(branch) FROM organization_nodes branch WHERE branch.id=change.branch_id AND branch.company_id=change.company_id),\n 'events',(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.version,event.id) FROM organization_node_change_events event WHERE event.change_id=change.id AND event.company_id=change.company_id))::text image FROM organization_node_changes change WHERE change.id=? AND change.company_id=?"
        }
        BETA_BRANCH_INSERT => {
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES(?,'branch',?,?,?,?,?) ON CONFLICT DO NOTHING"
        }
        BETA_DEPARTMENT_INSERT => {
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES(?,'department','team','Team',?,?,?) ON CONFLICT DO NOTHING"
        }
        ACCEPTANCE_SUBMIT => {
            "INSERT INTO company_business_acceptance(company_id,status,version,requested_by,requested_at,reason,updated_at) VALUES(?,'submitted',?,?,?,?,?) ON CONFLICT(company_id) DO UPDATE SET status='submitted',version=excluded.version,requested_by=excluded.requested_by,reviewed_by=NULL,requested_at=excluded.requested_at,reviewed_at=NULL,reason=excluded.reason,review_reason=NULL,updated_at=excluded.updated_at"
        }
        ACCEPTANCE_SUBMITTED_EVENT => {
            "INSERT INTO company_business_acceptance_events(id,company_id,action,actor_id,version,reason,created_at) VALUES(?,?,'submitted',?,?,?,?)"
        }
        ACCEPTANCE_REVIEW => {
            "UPDATE company_business_acceptance SET status=?,version=?,reviewed_by=?,reviewed_at=?,review_reason=?,updated_at=? WHERE company_id=?"
        }
        ACCEPTANCE_REVIEW_EVENT => {
            "INSERT INTO company_business_acceptance_events(id,company_id,action,actor_id,version,reason,created_at) VALUES(?,?,?,?,?,?,?)"
        }
        ACCEPTANCE_REVOKE => {
            "UPDATE company_business_acceptance SET status='revoked',version=?,reviewed_by=NULL,reviewed_at=?,review_reason=?,updated_at=? WHERE company_id=?"
        }
        ACCEPTANCE_REVOKED_EVENT => {
            "INSERT INTO company_business_acceptance_events(id,company_id,action,actor_id,version,reason,created_at) VALUES(?,?,'revoked',?,?,?,?)"
        }
        AUTHORITY_SEAT_UPSERT => {
            "INSERT INTO authority_seats(company_id,kind,scope_id,version,position_id,person_id,effective_at) VALUES(?,?,?,?,?,?,?) ON CONFLICT(company_id,kind,scope_id) DO UPDATE SET version=excluded.version,position_id=excluded.position_id,person_id=excluded.person_id,effective_at=excluded.effective_at"
        }
        AUTHORITY_APPOINTMENT_INSERT => {
            "INSERT INTO authority_appointments(id,company_id,kind,scope_id,version,position_id,person_id,effective_at,appointed_by,reason,provenance,command_id,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,'explicit',?,?)"
        }
        DEPARTMENT_HEAD_UPSERT => {
            "INSERT INTO department_heads(department_id,company_id,person_id,version,updated_by,updated_at) VALUES(?,?,?,?,?,?) ON CONFLICT(department_id) DO UPDATE SET person_id=excluded.person_id,version=department_heads.version+1,updated_by=excluded.updated_by,updated_at=excluded.updated_at"
        }
        DEPARTMENT_FLOW_VERSION_INSERT => {
            "INSERT INTO department_flow_versions(id,company_id,department_id,version,steps_json,published_by,reason,command_id,created_at) VALUES(?,?,?,?,CAST(? AS text)::jsonb,?,?,?,?)"
        }
        DEPT_AUTH_READ_SEAT => {
            "SELECT * FROM authority_seats WHERE company_id=? AND kind=? AND scope_id=?"
        }
        DEPT_AUTH_READ_HISTORY => {
            "SELECT * FROM authority_appointments WHERE company_id=? ORDER BY created_at DESC,id DESC LIMIT 200"
        }
        DEPT_AUTH_READ_POLICIES => {
            "SELECT DISTINCT ON (department_id) department_id,version,steps_json,published_by,reason,created_at FROM department_flow_versions WHERE company_id=? ORDER BY department_id,version DESC"
        }
        DEPT_AUTH_READ_DEPARTMENTS => {
            "SELECT id,display_name FROM organization_nodes WHERE company_id=? AND kind='department' AND status='active' ORDER BY display_name"
        }
        DEPT_AUTH_READ_DEPARTMENT_ACTIVE => {
            "SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind='department' AND status='active'"
        }
        DEPT_AUTH_READ_POSITION_VALID => {
            "SELECT id FROM organization_positions WHERE id=? AND company_id=? AND active=1 AND (?<>'ceo' OR is_ceo=1) AND (?<>'head' OR department_id=?)"
        }
        DEPT_AUTH_READ_FLOW_VERSION => {
            "SELECT COALESCE(MAX(version),0) version FROM department_flow_versions WHERE company_id=? AND department_id=?"
        }
        DEPT_AUTH_READ_POLICY => {
            "SELECT id,version,steps_json FROM department_flow_versions WHERE company_id=? AND department_id=? ORDER BY version DESC LIMIT 1"
        }
        DEPT_AUTH_READ_LEGACY_HEAD => {
            "SELECT person_id FROM department_heads WHERE company_id=? AND department_id=?"
        }
        DEPT_AUTH_READ_POLICY_CHECK => {
            "EXISTS(SELECT 1 FROM department_flow_versions WHERE id=? AND company_id=? AND version=?)"
        }
        DEPT_AUTH_READ_ENGAGEMENT_CHECK => {
            "EXISTS(SELECT 1 FROM (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) hr_engagements WHERE id=? AND company_id=? AND version=? AND status='active')"
        }
        ORG_WORK_READ_CHANGE_EXISTS => {
            "SELECT 1 FROM organization_node_changes WHERE id=? AND company_id=?"
        }
        ORG_WORK_READ_CHANGES => {
            "SELECT c.*,iam_same_person(c.requested_by,?,c.company_id) same_requester FROM organization_node_changes c WHERE c.company_id=? AND (c.requested_by=? OR c.state='submitted' OR c.reviewed_by=?) ORDER BY c.updated_at DESC,c.id"
        }
        CHANGE_EVENT_SNAPSHOT_APPLIED => {
            "SELECT snapshot_json FROM organization_node_change_events WHERE change_id=? AND action='applied' ORDER BY created_at DESC LIMIT 1"
        }
        CHANGE_EVENT_SNAPSHOT_SUBMITTED => {
            "SELECT snapshot_json FROM organization_node_change_events WHERE change_id=? AND action='submitted' ORDER BY created_at DESC,id DESC LIMIT 1"
        }
        ORG_ACCESS_READ_NODES => {
            "SELECT id,kind,slug,display_name,branch_id,status,hierarchy_revision FROM organization_nodes WHERE company_id=? AND kind IN ('company','branch','department') AND (?::text IS NULL OR kind='company' OR id=? OR branch_id=?) AND (?::text IS NULL OR kind!='department' OR id=?) ORDER BY display_name,id"
        }
        ORG_ACCESS_READ_LEVELS => {
            "SELECT id,name,level_number FROM staff_levels WHERE company_id=? AND active=1 AND level_number IS NOT NULL ORDER BY level_number"
        }
        ORG_ACCESS_READ_TEMPLATES => {
            "SELECT id,name,version,positions_json FROM organization_templates WHERE company_id=? ORDER BY name"
        }
        ORG_READ_SAME_PERSON => {
            "SELECT iam_same_person(?,?,?) same_person"
        }
        ORG_READ_BRANCH_ACTIVE => {
            "SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind='branch' AND status='active'"
        }
        ORG_READ_DEPARTMENT_ACTIVE => {
            "SELECT 1 FROM organization_nodes WHERE company_id=? AND id=? AND kind='department' AND status='active' AND branch_id IS NOT DISTINCT FROM ?"
        }
        ORG_ACCESS_READ_NODE => {
            "SELECT id,kind,slug,display_name,branch_id,status,hierarchy_revision FROM organization_nodes WHERE id=? AND company_id=? AND kind IN ('branch','department')"
        }
        ORG_READ_NODE_IMPACT => {
            "SELECT\n (SELECT count(*) FROM organization_nodes WHERE company_id=? AND parent_id=? AND status='active') child_nodes,\n (SELECT count(*) FROM (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) hr_engagements WHERE company_id=? AND status='active' AND (branch_id=? OR department_id=?)) staff,\n (SELECT count(*) FROM organization_positions WHERE company_id=? AND active=1 AND (branch_id=? OR department_id=?)) positions,\n (SELECT count(*) FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) assignments WHERE company_id=? AND revoked_at IS NULL AND scope_node_id=?) assignments,\n (SELECT count(*) FROM (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) commerce_warehouses WHERE company_id=? AND branch_id=?) warehouses"
        }
        ORG_READ_DRAFT_RESERVATION => {
            "SELECT 1 FROM organization_draft_reservations r WHERE r.company_id=? AND ((r.kind='position' AND EXISTS(SELECT 1 FROM organization_positions p WHERE p.id=r.entity_id AND p.company_id=r.company_id AND p.department_id=?)) OR (r.kind='person' AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e WHERE e.id=r.entity_id AND e.company_id=r.company_id AND e.department_id=?))) LIMIT 1"
        }
        ORG_READ_CHANGE_TOTAL => {
            "SELECT count(*) total FROM organization_node_changes WHERE company_id=? AND (?::text IS NULL OR id=?) AND (CASE WHEN ?::text='open' THEN state IN ('draft','submitted','rejected') WHEN ?::text='all' THEN TRUE ELSE state=?::text END) AND (display_name ILIKE ? OR reason ILIKE ?)"
        }
        ORG_READ_CHANGE_LIST => {
            "SELECT *,NOT iam_same_person(requested_by,?,company_id) independent_reviewer FROM organization_node_changes WHERE company_id=? AND (?::text IS NULL OR id=?) AND (CASE WHEN ?::text='open' THEN state IN ('draft','submitted','rejected') WHEN ?::text='all' THEN TRUE ELSE state=?::text END) AND (display_name ILIKE ? OR reason ILIKE ?) ORDER BY updated_at DESC,id LIMIT ? OFFSET ?"
        }
        ORG_READ_NODE_CHILD_EXISTS => {
            "SELECT 1 FROM organization_nodes WHERE company_id=? AND parent_id=? AND status<>'archived' LIMIT 1"
        }
        ORG_READ_NODE_CHILD_SLUG => {
            "SELECT 1 FROM organization_nodes WHERE company_id=? AND parent_id=? AND slug=? LIMIT 1"
        }
        ORG_READ_CHANGE_BY_ID => {
            "SELECT * FROM organization_node_changes WHERE id=? AND company_id=?"
        }
        ORG_READ_NODE_TARGET => {
            "SELECT branch_id,slug FROM organization_nodes WHERE id=? AND company_id=?"
        }
        ORG_READ_VISIBLE_NODES => {
            "SELECT id,kind,slug,display_name,branch_id,status,hierarchy_revision FROM organization_nodes WHERE company_id=? AND kind IN ('company','branch','department') AND (?::text IS NULL OR id=? OR branch_id=?) AND (?::text IS NULL OR kind!='department' OR id=?) ORDER BY status,display_name"
        }
        ORG_READ_CHANGE_EVENTS => {
            "SELECT e.change_id,e.action,e.version,e.created_at,e.snapshot_json,e.actor_id FROM organization_node_change_events e WHERE e.company_id=? AND e.change_id IN (SELECT jsonb_array_elements_text(?::jsonb)) ORDER BY e.version,e.created_at,e.id"
        }
        ORG_READ_RELOCATION_POSITIONS => {
            "SELECT id,version FROM organization_positions WHERE company_id=? AND department_id=? AND active=1 ORDER BY id"
        }
        ORG_READ_LEVEL_NUMBER => {
            "SELECT level_number FROM staff_levels WHERE company_id=? AND id=? AND active=1"
        }
        ORG_GUARD_BRANCH_ACTIVE => {
            "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind='branch' AND status='active')"
        }
        ORG_READ_RELOCATION_HEAD => {
            "SELECT version,position_id,person_id,effective_at FROM authority_seats WHERE company_id=? AND kind='head' AND scope_id=?"
        }
        ORG_READ_RELOCATION_LEGACY_HEAD => {
            "SELECT version,person_id FROM department_heads WHERE company_id=? AND department_id=?"
        }
        ORG_READ_RELOCATION_FLOW => {
            "SELECT id,version,steps_json FROM department_flow_versions WHERE company_id=? AND department_id=? ORDER BY version DESC LIMIT 1"
        }
        ORG_GUARD_CHANGE_VERSION_EDITABLE => {
            "EXISTS(SELECT 1 FROM organization_node_changes WHERE id=? AND company_id=? AND version=? AND state IN ('draft','rejected'))"
        }
        ORG_GUARD_CHANGE_VERSION_SUBMITTED => {
            "EXISTS(SELECT 1 FROM organization_node_changes WHERE id=? AND company_id=? AND version=? AND state='submitted')"
        }
        ORG_GUARD_INDEPENDENT_REVIEW => {
            "NOT iam_same_person(?,?,?)"
        }
        ORG_GUARD_NODE_VERSION => {
            "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND hierarchy_revision=? AND kind=? AND branch_id IS NOT DISTINCT FROM ?)"
        }
        ORG_GUARD_NODE_NO_CHILDREN => {
            "NOT EXISTS(SELECT 1 FROM organization_nodes WHERE company_id=? AND parent_id=? AND status<>'archived')"
        }
        ORG_GUARD_NODE_SLUG_AVAILABLE => {
            "NOT EXISTS(SELECT 1 FROM organization_nodes destination JOIN organization_nodes source ON source.id=? AND source.company_id=destination.company_id WHERE destination.company_id=? AND destination.parent_id=? AND destination.slug=source.slug)"
        }
        ORG_GUARD_RELOCATION_HEAD => {
            "EXISTS(SELECT 1 FROM authority_seats WHERE company_id=? AND kind='head' AND scope_id=? AND version=? AND position_id IS NOT DISTINCT FROM ? AND person_id IS NOT DISTINCT FROM ? AND effective_at IS NOT DISTINCT FROM ?)"
        }
        ORG_GUARD_RELOCATION_HEAD_ABSENT => {
            "NOT EXISTS(SELECT 1 FROM authority_seats WHERE company_id=? AND kind='head' AND scope_id=?)"
        }
        ORG_GUARD_RELOCATION_LEGACY_HEAD => {
            "EXISTS(SELECT 1 FROM department_heads WHERE company_id=? AND department_id=? AND version=? AND person_id=?)"
        }
        ORG_GUARD_RELOCATION_LEGACY_HEAD_ABSENT => {
            "NOT EXISTS(SELECT 1 FROM department_heads WHERE company_id=? AND department_id=?)"
        }
        ORG_GUARD_RELOCATION_FLOW => {
            "(SELECT id FROM department_flow_versions WHERE company_id=? AND department_id=? ORDER BY version DESC LIMIT 1)=? AND EXISTS(SELECT 1 FROM department_flow_versions WHERE id=? AND company_id=? AND department_id=? AND version=? AND steps_json=?::jsonb)"
        }
        ORG_GUARD_RELOCATION_FLOW_ABSENT => {
            "NOT EXISTS(SELECT 1 FROM department_flow_versions WHERE company_id=? AND department_id=?)"
        }
        STAFF_DEFAULT_POSITION_ACTIVE => {
            "SELECT id FROM organization_positions WHERE id=? AND company_id=? AND active=1 AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?)"
        }
        STAFF_DEFAULT_PAY_VERSION => {
            "SELECT coalesce(max(version),0) version FROM position_pay_defaults WHERE company_id=? AND position_id=?"
        }
        STAFF_DEFAULT_LEVEL => {
            "SELECT level_number FROM staff_levels WHERE id=? AND company_id=? AND active=1"
        }
        STAFF_DEFAULT_PAY_DEFAULT => {
            "SELECT d.* FROM position_pay_defaults d JOIN organization_positions p ON p.id=d.position_id WHERE d.company_id=? AND d.position_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?) ORDER BY d.version DESC LIMIT 1"
        }
        STAFF_DEFAULT_LEAVE_VERSION => {
            "SELECT coalesce(max(version),0) version FROM level_leave_defaults WHERE company_id=? AND level_id=?"
        }
        STAFF_DEFAULT_LEAVE_DEFAULT => {
            r#"SELECT d.policy_version_id,p.effective_from FROM level_leave_defaults d JOIN (SELECT "id","company_id","policy_key","version","name","status","effective_from","effective_to","timezone","workweek_json","allow_negative","created_by","created_at" FROM leave_policy_versions) p ON p.id=d.policy_version_id WHERE d.company_id=? AND d.level_id=? ORDER BY d.version DESC LIMIT 1"#
        }
        STAFF_DEFAULT_EXISTING_LEAVE => {
            r#"SELECT a.id,a.effective_from,a.effective_to,p.policy_key FROM (SELECT "id","company_id","engagement_id","policy_version_id","holiday_calendar_id","effective_from","effective_to","created_by","created_at","version" FROM leave_policy_assignments) a JOIN (SELECT "id","company_id","policy_key","version","name","status","effective_from","effective_to","timezone","workweek_json","allow_negative","created_by","created_at" FROM leave_policy_versions) p ON p.id=a.policy_version_id WHERE a.company_id=? AND a.engagement_id=? AND (a.effective_to IS NULL OR a.effective_to>=?) ORDER BY a.effective_from DESC LIMIT 1"#
        }
        STAFF_LEVEL_HISTORY_INSERT => {
            "INSERT INTO staff_level_history(id,engagement_id,previous_level_id,level_id,actor_id,reason,command_id,created_at) VALUES(?,?,?,?,?,?,?,?)"
        }
        STAFF_LEVEL_UPDATE => {
            "UPDATE staff_levels SET code=?,name=?,rank=?,active=?,level_number=COALESCE(?,level_number),version=version+1,updated_at=? WHERE id=?"
        }
        STAFF_LEVEL_INSERT => {
            "INSERT INTO staff_levels(id,company_id,code,name,rank,active,level_number,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?)"
        }
        STAFF_DEPARTMENT_HEAD_UPSERT => {
            "INSERT INTO department_heads(department_id,company_id,person_id,version,updated_by,updated_at) VALUES(?,?,?,?,?,?) ON CONFLICT(department_id) DO UPDATE SET person_id=excluded.person_id,version=excluded.version,updated_by=excluded.updated_by,updated_at=excluded.updated_at"
        }
        DRAFT_OPEN => {
            "INSERT INTO organization_drafts(id,company_id,owner_id,definition,created_at,updated_at) VALUES(?,?,?,CAST(? AS text)::jsonb,?,?) ON CONFLICT(company_id,owner_id) WHERE state='draft' DO NOTHING"
        }
        DRAFT_SAVE => {
            "UPDATE organization_drafts SET definition=CAST(? AS text)::jsonb,base_snapshot=CAST(? AS text)::jsonb,state=?,version=version+1,updated_at=? WHERE id=? AND version=? RETURNING *"
        }
        DRAFT_REQUEST_DEPARTMENT => {
            "INSERT INTO organization_draft_requests(id,draft_id,company_id,item_keys,definition,baseline,dependencies,change_id,state,actor_json,effective_at,created_at,updated_at) VALUES(?,?,?,CAST(? AS text)::jsonb,CAST(? AS text)::jsonb,'{}','[]',?,'waiting_approval',CAST(? AS text)::jsonb,?,?,?)"
        }
        DRAFT_REQUEST_GROUP => {
            "INSERT INTO organization_draft_requests(id,draft_id,company_id,item_keys,definition,baseline,dependencies,state,actor_json,effective_at,created_at,updated_at) VALUES(?,?,?,CAST(? AS text)::jsonb,CAST(? AS text)::jsonb,CAST(? AS text)::jsonb,CAST(? AS text)::jsonb,?,CAST(? AS text)::jsonb,?,?,?)"
        }
        DRAFT_RESERVATION_INSERT => {
            "INSERT INTO organization_draft_reservations(company_id,kind,entity_id,request_id) VALUES(?,?,?,?)"
        }
        DRAFT_SUBMIT => {
            "UPDATE organization_drafts SET state='submitted',version=version+1,updated_at=? WHERE id=? AND state='draft' AND version=?"
        }
        DRAFT_REQUEST_APPLIED => {
            "UPDATE organization_draft_requests SET state='applied',applied_at=?,updated_at=? WHERE id=?"
        }
        DRAFT_REQUEST_SCHEDULED => {
            "UPDATE organization_draft_requests SET state='scheduled',updated_at=? WHERE id=?"
        }
        DRAFT_POSITION_APPLY => {
            "UPDATE organization_positions SET branch_id=?,department_id=?,level_id=?,reports_to_position_id=?,version=version+1,updated_at=? WHERE company_id=? AND id=?"
        }
        DRAFT_RESERVATION_DELETE => "DELETE FROM organization_draft_reservations WHERE request_id=?",
        DRAFT_REQUEST_NEEDS_REVIEW => {
            "UPDATE organization_draft_requests SET state='needs_review',last_error=?,updated_at=? WHERE id=? AND state!='applied'"
        }
        DRAFT_READ_ACTIVE => {
            "SELECT * FROM organization_drafts WHERE company_id=? AND owner_id=? AND state='draft'"
        }
        DRAFT_READ_BY_ID => {
            "SELECT * FROM organization_drafts WHERE company_id=? AND owner_id=? AND id=?"
        }
        DRAFT_READ_REQUESTS => {
            "SELECT id,item_keys,state,last_error,change_id FROM organization_draft_requests WHERE draft_id=? ORDER BY created_at,id"
        }
        DRAFT_READ_RECENT => {
            "SELECT id,updated_at,jsonb_array_length(definition->'items') count FROM organization_drafts WHERE company_id=? AND owner_id=? AND state='submitted' ORDER BY updated_at DESC LIMIT 20"
        }
        DRAFT_READ_PENDING_POSITIONS => {
            "SELECT position_id FROM organization_position_moves WHERE company_id=? AND status='scheduled'"
        }
        DRAFT_READ_RESERVATIONS => {
            "SELECT kind,entity_id FROM organization_draft_reservations WHERE company_id=?"
        }
        DRAFT_READ_LEVEL_LEAVE_DEFAULT => {
            "SELECT 1 FROM level_leave_defaults WHERE company_id=? AND level_id=?"
        }
        DRAFT_READ_LEAVE_DEFAULTS => {
            "SELECT level_id,version,policy_version_id FROM level_leave_defaults WHERE company_id=? ORDER BY level_id,version"
        }
        DRAFT_READ_NODE_CHANGE_STATE => {
            "SELECT state FROM organization_node_changes WHERE id=? AND company_id=?"
        }
        DRAFT_SET_PAYROLL_DATE => {
            "SELECT set_config('erpx.payroll_assignment_date',?,true)"
        }
        NODE_CREATE => {
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES(?,?,?,?,?,?,?,'active',1)"
        }
        NODE_RELOCATE_COPY => {
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) SELECT ?,kind,slug,?,?,company_id,?,'active',1 FROM organization_nodes WHERE id=? AND company_id=?"
        }
        NODE_ARCHIVE => {
            "UPDATE organization_nodes SET status='archived',hierarchy_revision=hierarchy_revision+1 WHERE id=? AND company_id=?"
        }
        NODE_POSITION_RELOCATE => {
            "UPDATE organization_positions SET branch_id=?,department_id=?,updated_at=? WHERE company_id=? AND department_id=? AND active=1"
        }
        RELOCATED_AUTHORITY_SEAT => {
            "INSERT INTO authority_seats(company_id,kind,scope_id,version,position_id,person_id,effective_at) SELECT company_id,kind,?,1,position_id,person_id,effective_at FROM authority_seats WHERE company_id=? AND kind='head' AND scope_id=?"
        }
        RELOCATED_AUTHORITY_APPOINTMENT => {
            "INSERT INTO authority_appointments(id,company_id,kind,scope_id,version,position_id,person_id,effective_at,appointed_by,reason,provenance,source_reference,command_id,created_at) SELECT ?,company_id,'head',?,1,position_id,person_id,COALESCE(effective_at,CAST(? AS text)::bigint),?,'Carried forward during department relocation','explicit',?,?,? FROM authority_seats WHERE company_id=? AND kind='head' AND scope_id=?"
        }
        RELOCATED_DEPARTMENT_HEAD => {
            "INSERT INTO department_heads(department_id,company_id,person_id,version,updated_by,updated_at) SELECT ?,company_id,person_id,1,?,CAST(? AS text)::bigint FROM authority_seats WHERE company_id=? AND kind='head' AND scope_id=? AND person_id IS NOT NULL UNION ALL SELECT ?,legacy.company_id,legacy.person_id,1,?,CAST(? AS text)::bigint FROM department_heads legacy WHERE legacy.company_id=? AND legacy.department_id=? AND NOT EXISTS(SELECT 1 FROM authority_seats s WHERE s.company_id=legacy.company_id AND s.kind='head' AND s.scope_id=legacy.department_id)"
        }
        RELOCATED_FLOW_VERSION => {
            "INSERT INTO department_flow_versions(id,company_id,department_id,version,steps_json,published_by,reason,command_id,created_at) SELECT ?,company_id,?,1,steps_json,?,'Carried forward during department relocation',?,? FROM department_flow_versions WHERE company_id=? AND department_id=? ORDER BY version DESC LIMIT 1"
        }
        NODE_UPDATE => {
            "UPDATE organization_nodes SET display_name=?,status=COALESCE(?,status),hierarchy_revision=hierarchy_revision+1 WHERE id=? AND company_id=?"
        }
        CHANGE_REVIEW => {
            "UPDATE organization_node_changes SET state=?,version=?,reviewed_by=?,review_reason=?,reviewed_at=?,applied_at=?,updated_at=? WHERE id=? AND company_id=?"
        }
        CHANGE_EVENT_INSERT => {
            "INSERT INTO organization_node_change_events(id,change_id,company_id,action,actor_id,version,snapshot_json,created_at) VALUES(?,?,?,?,?,?,CAST(? AS text)::jsonb,?)"
        }
        CHANGE_SAVE => {
            "INSERT INTO organization_node_changes(id,company_id,target_node_id,action,node_kind,slug,display_name,branch_id,source_branch_id,expected_node_version,state,version,requested_by,reason,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET target_node_id=excluded.target_node_id,action=excluded.action,node_kind=excluded.node_kind,slug=excluded.slug,display_name=excluded.display_name,branch_id=excluded.branch_id,source_branch_id=excluded.source_branch_id,expected_node_version=excluded.expected_node_version,state=excluded.state,version=excluded.version,reason=excluded.reason,reviewed_by=NULL,review_reason=NULL,reviewed_at=NULL,updated_at=excluded.updated_at"
        }
        CHANGE_CANCEL => {
            "UPDATE organization_node_changes SET state='cancelled',version=?,updated_at=? WHERE id=? AND company_id=?"
        }
        LIFECYCLE_POSITION_VERSION_STEP => {
            "UPDATE organization_positions SET version=version+1 WHERE company_id=? AND id=?"
        }
        PEOPLE_LIFECYCLE_DATA_NODES => {
            "SELECT id,display_name name,kind FROM organization_nodes WHERE company_id=? AND status='active' ORDER BY display_name,id"
        }
        LIFECYCLE_READ_SAVE_POSITION => {
            "SELECT level_id,branch_id,department_id FROM organization_positions WHERE company_id=? AND id=?"
        }
        LIFECYCLE_READ_REHIRE_POSITION => {
            "SELECT * FROM organization_positions WHERE company_id=? AND id=? AND active=1"
        }
        LIFECYCLE_READ_RECOMMENDED_PAY => {
            "SELECT d.currency,d.monthly_amount_minor FROM position_pay_defaults d JOIN organization_positions p ON p.id=d.position_id WHERE d.company_id=? AND d.position_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?) ORDER BY d.version DESC LIMIT 1"
        }
        PEOPLE_DIRECTORY_NODES => {
            "SELECT id,kind,display_name,branch_id FROM organization_nodes WHERE company_id=? AND status='active' AND kind IN ('branch','department') AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR kind='branch' OR id=?) ORDER BY display_name"
        }
        PEOPLE_DIRECTORY_ROSTER_REQUIRED => {
            "SELECT roster_required FROM organization_positions WHERE company_id=? AND id=?"
        }
        PEOPLE_DIRECTORY_GUARD_DEPARTMENT => {
            "?::text IS NULL OR EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND branch_id=? AND kind='department' AND status='active')"
        }
        PROJECT_WORKER_NODES => {
            "SELECT id,kind,display_name,branch_id FROM organization_nodes WHERE company_id=? AND status='active' AND kind IN ('branch','headquarters','department') ORDER BY kind,id"
        }
        PROJECT_WORKER_POSITIONS => {
            "SELECT id,title,branch_id,department_id,level_id,is_ceo FROM organization_positions WHERE company_id=? AND active=1 ORDER BY title,id"
        }
        PROJECT_WORKER_LEVELS => {
            "SELECT id,name FROM staff_levels WHERE company_id=? AND active=1 ORDER BY rank,id"
        }
        STAFF_SETTINGS_READ_LEVEL_NUMBER => {
            "SELECT level_number FROM staff_levels WHERE id=? AND company_id=?"
        }
        STAFF_SETTINGS_READ_DEPARTMENT_BRANCH => {
            "SELECT branch_id FROM organization_nodes WHERE id=? AND company_id=? AND kind='department'"
        }
        STAFF_SETTINGS_GUARD_LEVEL_VERSION => {
            "EXISTS(SELECT 1 FROM staff_levels WHERE id=? AND company_id=? AND version=?)"
        }
        STAFF_SETTINGS_GUARD_LEVEL_ACTIVE => {
            "EXISTS(SELECT 1 FROM staff_levels WHERE id=? AND company_id=? AND active=1)"
        }
        STAFF_SETTINGS_GUARD_DEPARTMENT => {
            "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind='department' AND status='active')"
        }
        STAFF_SETTINGS_GUARD_HEAD_VERSION => {
            "(?=0 AND NOT EXISTS(SELECT 1 FROM department_heads WHERE department_id=?)) OR EXISTS(SELECT 1 FROM department_heads WHERE department_id=? AND version=?)"
        }
        FRONT_COMPANY_BRANCH_SLUG => {
            "SELECT slug FROM organization_nodes WHERE company_id=? AND kind='branch' AND slug=? AND status='active'"
        }
        FRONT_COMPANY_DEPARTMENT_SLUG => {
            "SELECT slug FROM organization_nodes WHERE company_id=? AND kind='department' AND slug=? AND branch_id IS NULL AND status='active'"
        }
        RECORD_DETAILS_COMMERCE_WAREHOUSE => {
            r#"SELECT w.*,b.display_name branch_name FROM (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w JOIN organization_nodes b ON b.id=w.branch_id WHERE w.id=? AND w.company_id=? AND (?::text IS NULL OR w.branch_id=?)"#
        }
        FRONT_COMPANY_ACTOR_SLUG => {
            "SELECT slug FROM organization_nodes WHERE id=? AND company_id=? AND kind='company' AND status='active'"
        }
        PROFILE_MEDIA_UPLOAD_AVATAR => {
            "INSERT INTO member_profiles(user_id,avatar_key,avatar_media_type,version,updated_at) VALUES(?,?,?,?,?)"
        }
        PROFILE_MEDIA_UPLOAD_COVER => {
            "INSERT INTO member_profiles(user_id,cover_key,cover_media_type,version,updated_at) VALUES(?,?,?,?,?)"
        }
        PROFILE_MEDIA_UPDATE_AVATAR => {
            "UPDATE member_profiles SET avatar_key=?,avatar_media_type=?,version=?,updated_at=? WHERE user_id=? AND version=?"
        }
        PROFILE_MEDIA_UPDATE_COVER => {
            "UPDATE member_profiles SET cover_key=?,cover_media_type=?,version=?,updated_at=? WHERE user_id=? AND version=?"
        }
        PROFILE_MEDIA_REMOVE_AVATAR => {
            "UPDATE member_profiles SET avatar_key=NULL,avatar_media_type=NULL,version=?,updated_at=? WHERE user_id=? AND version=?"
        }
        PROFILE_MEDIA_REMOVE_COVER => {
            "UPDATE member_profiles SET cover_key=NULL,cover_media_type=NULL,version=?,updated_at=? WHERE user_id=? AND version=?"
        }
        SPENDING_TEMPLATE_PUBLISH => {
            "INSERT INTO spending_approval_templates(company_id,version,exceptions_json,reason,updated_by,updated_at) VALUES(?,?,CAST(? AS text)::jsonb,?,?,?) ON CONFLICT(company_id) DO UPDATE SET version=excluded.version,exceptions_json=excluded.exceptions_json,reason=excluded.reason,updated_by=excluded.updated_by,updated_at=excluded.updated_at"
        }
        POSITION_PAY_DEFAULT_INSERT => {
            "INSERT INTO position_pay_defaults(id,company_id,position_id,version,pay_group_id,currency,monthly_amount_minor,created_by,created_at) VALUES(?,?,?,?,?,?,?,?,?)"
        }
        LEVEL_LEAVE_DEFAULT_INSERT => {
            "INSERT INTO level_leave_defaults(id,company_id,level_id,version,policy_version_id,created_by,created_at) VALUES(?,?,?,?,?,?,?)"
        }
        STAFF_SETTINGS_LIST_LEVELS => {
            "SELECT * FROM staff_levels WHERE company_id=? ORDER BY level_number ASC NULLS LAST,rank DESC,code"
        }
        STAFF_POLICY_REQUEST_ROUTE_HEAD => {
            "SELECT h.person_id,h.version FROM department_heads h JOIN organization_nodes n ON n.id=h.department_id WHERE h.company_id=? AND h.department_id=? AND n.company_id=h.company_id AND n.status='active' AND n.kind='department'"
        }
        PRESENTATION_DRAFT_COMPANY_NAME => {
            "SELECT display_name FROM organization_nodes WHERE id=? AND company_id=?"
        }
        PRESENTATION_ACTIVE_COMPANY_IDENTITY => {
            "SELECT slug,display_name FROM organization_nodes WHERE id=? AND kind='company' AND status='active'"
        }
        PRESENTATION_ACTIVE_COMPANY_SLUG => {
            "SELECT slug FROM organization_nodes WHERE id=? AND kind='company' AND status='active'"
        }
        PRESENTATION_ACTIVE_COMPANY_NAME => {
            "SELECT display_name FROM organization_nodes WHERE id=? AND kind='company' AND status='active'"
        }
        PRESENTATION_SCOPED_BRANCH_NAMES => {
            "SELECT display_name FROM organization_nodes WHERE company_id=? AND kind='branch' AND status='active' AND (?::text IS NULL OR id=?) ORDER BY display_name"
        }
        PRESENTATION_LEAVE_DEFAULT_LEVELS => {
            "SELECT id,name,level_number FROM staff_levels WHERE company_id=? AND active=1 AND level_number IS NOT NULL ORDER BY level_number"
        }
        ORG_READROSTERPEOPLE => {
            "SELECT p.id person_id,p.user_id,p.legal_name,p.email,p.version person_version,p.status person_status,e.id engagement_id,e.version engagement_version,e.company_id,e.branch_id,e.department_id,e.position_id,e.manager_person_id,e.level_id,l.level_number,l.name level_name,e.status,e.start_date,e.end_date,e.job_title FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id LEFT JOIN (SELECT \"id\",\"company_id\",\"code\",\"name\",\"rank\",\"active\",\"version\",\"created_at\",\"updated_at\",\"level_number\" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id AND l.active=1 WHERE p.company_id=? AND p.merged_into_id IS NULL AND p.status!='archived' AND e.worker_type='employee' AND e.status!='ended' ORDER BY p.legal_name,e.id"
        }
        ORG_READROSTERPOSITIONS => {
            "SELECT p.*,l.level_number FROM organization_positions p JOIN staff_levels l ON l.id=p.level_id AND l.company_id=p.company_id WHERE p.company_id=? ORDER BY l.level_number,p.title,p.id"
        }
        ACCEPTANCE_READ_COMPANY => {
            "SELECT id,display_name,status FROM organization_nodes WHERE id=? AND company_id=? AND kind='company'"
        }
        ACCEPTANCE_READ_BRANCHES => {
            "SELECT count(*) count FROM organization_nodes WHERE company_id=? AND kind='branch' AND status='active'"
        }
        ACCEPTANCE_READ_CEO => {
            "SELECT count(*) count FROM organization_positions WHERE company_id=? AND active=1 AND is_ceo=1"
        }
        ACCEPTANCE_READ_CURRENT => {
            "SELECT * FROM company_business_acceptance WHERE company_id=?"
        }
        ACCEPTANCE_READ_EVENTS => {
            "SELECT id,action,actor_id,version,reason,created_at FROM company_business_acceptance_events WHERE company_id=? ORDER BY version,created_at,id"
        }
        ACCEPTANCE_SUBMIT_VERSION_CHECK => {
            "EXISTS(SELECT 1 FROM company_business_acceptance WHERE company_id=? AND version=? AND status IN ('draft','rejected','revoked'))"
        }
        ACCEPTANCE_REVIEW_VERSION_CHECK => {
            "EXISTS(SELECT 1 FROM company_business_acceptance WHERE company_id=? AND version=? AND status='submitted')"
        }
        ACCEPTANCE_REVOKE_VERSION_CHECK => {
            "EXISTS(SELECT 1 FROM company_business_acceptance WHERE company_id=? AND version=? AND status='accepted')"
        }
        COMPANY_ACCEPTANCE_RESULT_PROJECTION => {
            "SELECT 'company-acceptance-result-'||?||'-'||requested_by,company_id,requested_by,'company_business_acceptance',company_id,version,?,? FROM company_business_acceptance WHERE company_id=?"
        }
        PROFILE_ACTIVE_DEPARTMENT => {
            "SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind='department' AND status='active'"
        }
        WORKSPACE_ROUTE_COMPANY => {
            "SELECT c.id,c.slug FROM organization_nodes c WHERE c.kind='company' AND c.status='active' AND (?::text IS NULL OR EXISTS(SELECT 1 FROM organization_nodes b WHERE b.company_id=c.id AND b.parent_id=c.id AND b.kind='branch' AND b.status='active' AND b.slug=?)) AND (?::text IS NULL OR EXISTS(SELECT 1 FROM organization_nodes d WHERE d.company_id=c.id AND d.kind='department' AND d.status='active' AND d.slug=? AND ((?::text IS NULL AND d.branch_id IS NULL AND d.parent_id=c.id) OR (?::text IS NOT NULL AND EXISTS(SELECT 1 FROM organization_nodes b2 WHERE b2.company_id=c.id AND b2.parent_id=c.id AND b2.kind='branch' AND b2.status='active' AND b2.slug=? AND d.branch_id=b2.id AND d.parent_id=b2.id))))) AND (?::text IS NULL OR c.slug=? OR c.id=?) LIMIT 1"
        }
        PUBLIC_MARKETING_RECEIVING_BRANCH => {
            "SELECT id FROM organization_nodes WHERE company_id=? AND kind IN ('branch','headquarters') AND status='active' ORDER BY id LIMIT 1"
        }
        WORK_REPORT_ORGANIZATION_NODES => {
            "SELECT id,display_name FROM organization_nodes WHERE company_id=?"
        }
        SPENDING_ACTIVE_POSITION => {
            "SELECT 1 FROM organization_positions WHERE id=? AND company_id=? AND active=1"
        }
        PMS_ROLLOUT_ACTIVE_BRANCH => {
            "SELECT 1 FROM organization_nodes WHERE company_id=? AND kind='branch' AND status='active' LIMIT 1"
        }
        CALENDAR_ACCESS_ORGANIZATION_NODES => {
            "SELECT id,parent_id \"parentId\",display_name name,kind,branch_id \"branchId\" FROM organization_nodes WHERE company_id=? ORDER BY id LIMIT 5001"
        }
        FINANCE_STARTER_ORGANIZATION_NODES => {
            "SELECT id,kind,display_name FROM organization_nodes WHERE company_id=? AND kind IN ('branch','department') AND status='active' ORDER BY kind,id"
        }
        ORG_READ_NODE_ACTIVE_SCOPE => {
            "SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind=? AND status='active'"
        }
        ORG_READ_NODE_ACTIVE_BRANCH => {
            "SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND branch_id=? AND status='active'"
        }
        ORG_GUARD_NODE_ACTIVE_SCOPE => {
            "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind=? AND status='active')"
        }
        ORG_READ_BRANCH_NODES_OPTIONAL => {
            "SELECT id,display_name FROM organization_nodes WHERE company_id=? AND kind='branch' AND status='active' AND (?::text IS NULL OR id=?)"
        }
        ORG_READ_ACTIVE_BRANCHES => {
            "SELECT id,display_name FROM organization_nodes WHERE kind='branch' AND company_id=? AND status='active' AND (?::text IS NULL OR id=?)"
        }
        ORG_READ_PMS_HOSPITALITY_BRANCHES => {
            "SELECT id,display_name name FROM organization_nodes WHERE company_id=? AND kind='branch' AND status='active' AND (?::text IS NULL OR id=?) ORDER BY display_name"
        }
        ORG_READ_BRANCH_BY_ID_COMPANY => {
            "SELECT id FROM organization_nodes WHERE id=? AND company_id=? AND kind='branch'"
        }
        ORG_READ_HR_TRANSITION_DEADLINE => {
            "SELECT min(effective_at) AS deadline FROM authority_seats WHERE company_id=? AND kind='hr' AND scope_id=? AND effective_at>?"
        }
        ORG_READ_COMPANY_EXISTS => {
            "SELECT 1 FROM organization_nodes WHERE id=? AND kind='company'"
        }
        ORG_READ_ACTIVE_COMPANY_BY_ID => {
            "SELECT id FROM organization_nodes WHERE id=? AND kind='company' AND status='active'"
        }
        ORG_READ_COMPANY_DISPLAY_NAME => {
            "SELECT display_name FROM organization_nodes WHERE id=? AND kind='company'"
        }
        ORG_READ_NODE_DISPLAY_NAME => {
            "SELECT display_name FROM organization_nodes WHERE id=?"
        }
        ORG_READ_APPOINTED_AUTHORITY => {
            "SELECT 1 FROM authority_seats WHERE company_id=? AND person_id=? AND kind IN ('ceo','hr') AND effective_at<=? LIMIT 1"
        }
        ORG_READ_DEPARTMENT_FLOW_HISTORY => {
            "SELECT department_id,version,published_by,reason,created_at FROM department_flow_versions WHERE company_id=? AND department_id IN (SELECT jsonb_array_elements_text(?::jsonb)) ORDER BY created_at DESC,department_id,version DESC"
        }
        PEOPLE_HIRE_PLACEMENT_GUARD => {
            "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND status='active') AND (?::text IS NULL OR EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND branch_id=? AND status='active'))"
        }
        PLANNING_RESOURCE_BRANCH_GUARD => {
            "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind IN ('branch','headquarters') AND status='active')"
        }
        SPENDING_TEMPLATE_READ => {
            "SELECT version,exceptions_json,reason FROM spending_approval_templates WHERE company_id=?"
        }
        SPENDING_TEMPLATE_GUARD => {
            "COALESCE((SELECT version FROM spending_approval_templates WHERE company_id=?),1)=?"
        }
        FRONT_COMPANY_BRANCH_DEPARTMENT_SLUG => {
            "SELECT d.slug,b.slug AS branch_slug FROM organization_nodes d JOIN organization_nodes b ON b.id=d.branch_id AND b.company_id=d.company_id AND b.kind='branch' AND b.status='active' WHERE d.company_id=? AND d.kind='department' AND d.slug=? AND b.slug=? AND d.status='active'"
        }
        PRODUCT_COMPANY_READ => {
            "SELECT id,display_name AS name FROM organization_nodes WHERE id=? AND kind='company' AND status='active'"
        }
        MEMBER_PROFILE_LEVEL_HISTORY => {
            "SELECT h.*,l.name level_name FROM staff_level_history h JOIN staff_levels l ON l.id=h.level_id WHERE h.engagement_id=? ORDER BY h.created_at DESC"
        }
        MEMBER_PROFILE => {
            "SELECT user_id,bio,links_json,avatar_key,cover_key,avatar_media_type,cover_media_type,version FROM member_profiles WHERE user_id=?"
        }
        MEMBER_PROFILE_MEDIA_AVATAR => SQL_MEMBER_PROFILE_MEDIA_AVATAR,
        MEMBER_PROFILE_MEDIA_COVER => SQL_MEMBER_PROFILE_MEDIA_COVER,
        PROFILE_MEDIA_IMAGE_AVATAR => {
            "SELECT avatar_key AS key FROM member_profiles WHERE user_id=? AND version=?"
        }
        PROFILE_MEDIA_IMAGE_COVER => {
            "SELECT cover_key AS key FROM member_profiles WHERE user_id=? AND version=?"
        }
        PROFILE_MEDIA_VERSION_ABSENT => {
            "NOT EXISTS(SELECT 1 FROM member_profiles WHERE user_id=?)"
        }
        PROFILE_MEDIA_VERSION => {
            "EXISTS(SELECT 1 FROM member_profiles WHERE user_id=? AND version=?)"
        }
        PROFILE_MEDIA_VERSION_AVATAR => {
            "EXISTS(SELECT 1 FROM member_profiles WHERE user_id=? AND version=? AND avatar_key=?)"
        }
        PROFILE_MEDIA_VERSION_COVER => {
            "EXISTS(SELECT 1 FROM member_profiles WHERE user_id=? AND version=? AND cover_key=?)"
        }
        PEOPLE_PLACEMENT_ACTIVE_POSITIONS => {
            "SELECT id FROM organization_positions WHERE company_id=? AND active=1"
        }
        RECORDS_REQUEST_PAGE_NODES => {
            "SELECT id,kind,display_name,branch_id FROM organization_nodes WHERE company_id=? AND status='active' AND kind IN ('company','branch','department') AND (?::text IS NULL OR id=? OR branch_id=?) AND (?::text IS NULL OR kind='branch' OR id=?) ORDER BY display_name"
        }
        AI_GATEWAY_COMPANY_SCOPE => {
            "SELECT 1 FROM organization_nodes n WHERE n.id=? AND n.kind='company' AND n.company_id=? AND n.status='active'"
        }
        ATTACHMENT_FINANCE_CHANGE_IMAGE => {
            "SELECT company_id,NULL::text branch_id,NULL::text department_id,version,requested_by,state FROM organization_node_changes WHERE id=? AND company_id=?"
        }
        ATTACHMENT_NODE_VERSION_GUARD => {
            "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND hierarchy_revision=?)"
        }
        ATTACHMENT_HOLDING_BRAND_GUARD => {
            "?=1 AND EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND kind='company' AND status='active')"
        }
        ATTACHMENT_BRANCH_BRAND_GUARD => {
            "?=1 AND EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind='branch' AND status='active')"
        }
        ATTACHMENT_COMPANY_STOREFRONT_BRAND_GUARD => {
            "?=1 AND EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND id=? AND kind='company' AND status='active')"
        }
        LEGACY_COMPANY_BRAND_SCOPE => {
            "SELECT company_id FROM organization_nodes WHERE id=? AND kind='company' AND status='active'"
        }
        ORG_READ_RELOCATION_ENGAGEMENTS => {
            "SELECT id,version,status FROM (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) hr_engagements WHERE company_id=? AND department_id=? AND status IN ('draft','onboarding','active','suspended') ORDER BY id"
        }
        ORG_READ_RELOCATION_ASSIGNMENT_VERSIONS => {
            "SELECT id,version FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) assignments WHERE company_id=? AND scope_kind='department' AND scope_node_id=? AND revoked_at IS NULL ORDER BY id"
        }
        ORG_READ_RELOCATION_GPO_VERSIONS => {
            "SELECT id,version FROM (SELECT \"id\",\"company_id\",\"target_kind\",\"target_id\",\"version\",\"revision\",\"connection_id\",\"gpo_id\",\"user_filter_group_id\",\"computer_target_ou_id\",\"active\",\"directory_config_status\",\"directory_config_error\",\"legacy_position_id\",\"last_actor_id\",\"last_reason\",\"updated_at\" FROM organization_gpo_rules) organization_gpo_rules WHERE company_id=? AND target_kind='department' AND target_id=? ORDER BY id"
        }
        ORG_READ_SPENDING_MANAGER_GRANTS => {
            "SELECT user_id,scope_kind,scope_node_id FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) assignments WHERE company_id=? AND iam_role_allows(role,company_id,'spending.approve') AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?"
        }
        STAFF_DEFAULT_PAY_GROUP => {
            "SELECT id FROM (SELECT \"id\",\"company_id\",\"name\",\"country_code\",\"currency\",\"frequency\",\"timezone\",\"calendar_json\",\"status\",\"created_by\",\"created_at\",\"updated_at\",\"overtime_multiplier_bps\",\"proration_method\",\"schedule_enabled\",\"pay_delay_days\",\"schedule_anchor_date\",\"schedule_version\" FROM hr_pay_groups) hr_pay_groups WHERE id=? AND company_id=? AND status='active' AND frequency='monthly' AND currency=?"
        }
        STAFF_DEFAULT_LEAVE_TYPES => {
            "SELECT id,code FROM (SELECT \"id\",\"company_id\",\"code\",\"name\",\"description\",\"tracked\",\"evidence_after_units\",\"evidence_note\",\"private_evidence\",\"active\",\"effective_from\",\"effective_to\",\"created_by\",\"created_at\",\"updated_at\" FROM leave_types) leave_types WHERE company_id=? AND code IN ('annual','sick') AND active=true AND tracked=true"
        }
        STAFF_DEFAULT_PRIOR_COMPENSATION => {
            "SELECT 1 FROM (SELECT \"id\",\"engagement_id\",\"effective_from\",\"effective_to\",\"pay_frequency\",\"base_amount_minor\",\"hourly_rate_minor\",\"expected_hours\",\"currency\",\"components_json\",\"status\",\"version\",\"approved_by\",\"created_by\",\"created_at\",\"updated_at\",\"daily_rate_minor\",\"standard_daily_hours\" FROM hr_compensation_revisions) hr_compensation_revisions WHERE engagement_id=? LIMIT 1"
        }
        ROSTER_READ_DEPARTMENTS => {
            "WITH RECURSIVE subtree AS (\n    SELECT id FROM organization_nodes WHERE id=? AND company_id=?\n    UNION ALL SELECT n.id FROM organization_nodes n JOIN subtree p ON n.parent_id=p.id WHERE n.company_id=? AND n.status='active')\n    SELECT d.id,d.display_name name,d.branch_id,b.display_name branch_name FROM organization_nodes d\n    LEFT JOIN organization_nodes b ON b.id=d.branch_id\n    WHERE d.company_id=? AND d.kind='department' AND d.status='active'\n    AND (?::text IS NULL OR d.branch_id=?) AND (?::text IS NULL OR d.id IN (SELECT id FROM subtree))\n    AND (? OR d.id=?) ORDER BY b.display_name,d.display_name"
        }
        ROSTER_READ_GAPS => {
            r#"SELECT p.id person_id,p.legal_name,e.id engagement_id,?::date::text week_start
    FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id
    JOIN organization_positions pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1 AND pos.roster_required=1
    WHERE p.company_id=? AND e.department_id=? AND p.status='active' AND p.merged_into_id IS NULL
      AND e.status='active' AND e.start_date::date<=(?::date+6) AND (e.end_date IS NULL OR e.end_date::date>=?::date)
      AND EXISTS (SELECT 1 FROM generate_series(0,6) AS day_offset(offset_days)
        CROSS JOIN LATERAL (SELECT ?::date + day_offset.offset_days AS calendar_day) day
        WHERE (extract(isodow FROM day.calendar_day)<=5 OR NOT EXISTS (
          SELECT 1 FROM generate_series(0,6) AS weekday_offset(offset_days)
          CROSS JOIN LATERAL (SELECT ?::date + weekday_offset.offset_days AS calendar_day) weekday
          WHERE extract(isodow FROM weekday.calendar_day)<=5 AND weekday.calendar_day>=e.start_date::date
            AND (e.end_date IS NULL OR weekday.calendar_day<=e.end_date::date)))
        AND day.calendar_day>=e.start_date::date AND (e.end_date IS NULL OR day.calendar_day<=e.end_date::date)
        AND NOT EXISTS (SELECT 1 FROM (SELECT "id","number","employee_id","company_id","branch_id","start_date","days","handover_note","state","version","created_by","prepared_by","decided_by","decision_note","last_command_id","created_at","updated_at","department_id","person_id","engagement_id","leave_type_id","end_date","start_segment","end_segment","policy_version_id","calculated_units","calculation_snapshot","cancellation_state","evidence_policy_snapshot","evidence_due_at","evidence_version","submitted_at" FROM leave_requests) l LEFT JOIN (SELECT "id","user_id","company_id","branch_id","display_name","status","created_at","department_id","person_id" FROM employees) emp ON emp.id=l.employee_id AND emp.company_id=l.company_id
          WHERE l.company_id=e.company_id AND l.state='approved' AND coalesce(l.person_id,emp.person_id)=p.id
          AND (EXISTS (SELECT 1 FROM (SELECT "id","request_id","company_id","leave_date","segment","units","source" FROM leave_day_segments) ds WHERE ds.request_id=l.id AND ds.company_id=l.company_id AND ds.leave_date::date=day.calendar_day AND ds.segment='full')
            OR NOT EXISTS (SELECT 1 FROM (SELECT "id","request_id","company_id","leave_date","segment","units","source" FROM leave_day_segments) ds WHERE ds.request_id=l.id) AND day.calendar_day BETWEEN l.start_date::date AND coalesce(l.end_date::date,l.start_date::date+l.days::int-1)
              AND (day.calendar_day<>l.start_date::date OR l.start_segment='full') AND (l.end_date IS NULL OR day.calendar_day<>l.end_date::date OR l.end_segment='full'))))
      AND NOT EXISTS (SELECT 1 FROM (SELECT "id","shift_id","person_id","engagement_id","state","version" FROM people_roster_assignments) a JOIN (SELECT "id","week_id","template_id","name","local_date","start_time","end_time","starts_at","ends_at","capacity","state","version" FROM people_roster_shifts) s ON s.id=a.shift_id AND s.state='active'
        JOIN (SELECT "id","company_id","branch_id","department_id","week_start","timezone","state","version","created_by","published_by","created_at","updated_at" FROM people_roster_weeks) w ON w.id=s.week_id WHERE w.company_id=e.company_id AND w.department_id=e.department_id AND w.week_start=?::date
        AND a.engagement_id=e.id AND a.state='assigned') ORDER BY p.legal_name,p.id"#
        }
        PROJECT_WORKER_SOURCE_IMAGE => {
            "SELECT jsonb_build_object('nodes',(SELECT jsonb_agg(to_jsonb(n) ORDER BY n.id) FROM organization_nodes n WHERE n.company_id=?),'positions',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM organization_positions p WHERE p.company_id=?),'levels',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM staff_levels l WHERE l.company_id=?),'seats',(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.kind,s.scope_id) FROM authority_seats s WHERE s.company_id=?))::text image"
        }
        DEPT_AUTH_GUARD_APPOINTMENT_VERSION => {
            "(?=0 AND NOT EXISTS(SELECT 1 FROM authority_seats WHERE company_id=? AND kind=? AND scope_id=?)) OR EXISTS(SELECT 1 FROM authority_seats WHERE company_id=? AND kind=? AND scope_id=? AND version=?)"
        }
        DEPT_AUTH_GUARD_FLOW_VERSION => {
            "(SELECT COALESCE(MAX(version),0) FROM department_flow_versions WHERE company_id=? AND department_id=?)=?"
        }
        ATTACHMENT_CHANGE_VERSION_GUARD => {
            "EXISTS(SELECT 1 FROM organization_node_changes WHERE id=? AND company_id=? AND version=?)"
        }
        ORG_READ_SYSTEM_BRAND_COMPANIES => {
            "SELECT DISTINCT company_id FROM organization_nodes WHERE kind='company' AND status='active' ORDER BY company_id LIMIT 2"
        }
        ORG_READ_SYSTEM_BRAND_BRANCH => {
            "SELECT company_id,id branch_id FROM organization_nodes WHERE id=? AND kind='branch' AND status='active'"
        }
        ORG_READ_SYSTEM_COMMERCIAL_COMPANIES => {
            "SELECT id,slug,display_name AS name FROM organization_nodes WHERE kind='company' AND status='active' ORDER BY display_name,id"
        }
        ORG_READ_SYSTEM_COMMERCIAL_USAGE_NODES => {
            "SELECT id,kind,display_name,company_id FROM organization_nodes WHERE kind IN ('company','branch')"
        }
        ORG_READ_SYSTEM_SCHEDULED_DRAFTS => {
            "SELECT id,company_id FROM organization_draft_requests WHERE state IN ('scheduled','waiting_dependency','waiting_approval') ORDER BY effective_at,id LIMIT 100"
        }
        ORG_READ_SYSTEM_DIRECTORY_COMPANY_NODE => {
            "SELECT id AS \"companyId\" FROM organization_nodes\n      WHERE id=? AND kind='company' AND status='active'"
        }
        ORG_READ_SYSTEM_DIRECTORY_POSITION_COMPANY => {
            "SELECT p.company_id AS \"companyId\" FROM organization_positions p\n      JOIN organization_nodes c ON c.id=p.company_id AND c.kind='company' AND c.status='active'\n      WHERE p.id=? AND p.active=1"
        }
        ORG_READ_SYSTEM_DIRECTORY_LEVEL_COMPANY => {
            "SELECT l.company_id AS \"companyId\" FROM staff_levels l\n      JOIN organization_nodes c ON c.id=l.company_id AND c.kind='company' AND c.status='active'\n      WHERE l.id=? AND l.active=1"
        }
        ORG_READ_SYSTEM_DIRECTORY_NODE_COMPANY => {
            "SELECT n.company_id AS \"companyId\" FROM organization_nodes n\n    JOIN organization_nodes c ON c.id=n.company_id AND c.kind='company' AND c.status='active'\n    WHERE n.id=? AND n.status='active' AND (n.kind=? OR (?='branch' AND n.kind='headquarters'))"
        }
        ORG_READ_SYSTEM_BRANCH_COMPANY => {
            "SELECT company_id FROM organization_nodes WHERE id=? AND kind='branch' AND status='active'"
        }
        ORG_READ_SYSTEM_PERSON_LEVEL_HISTORY => {
            "SELECT h.*,l.name level_name,old.name previous_level_name FROM staff_level_history h JOIN staff_levels l ON l.id=h.level_id LEFT JOIN staff_levels old ON old.id=h.previous_level_id WHERE h.engagement_id=? ORDER BY h.created_at DESC"
        }
        LIFECYCLE_GUARD_NODE_ACTIVE => {
            "SELECT 1 FROM organization_nodes WHERE company_id=? AND id=? AND kind=? AND status='active'"
        }
        LIFECYCLE_READ_POSITION_PAY => {
            "SELECT pay_group_id,currency,monthly_amount_minor FROM position_pay_defaults WHERE company_id=? AND position_id=? ORDER BY version DESC LIMIT 1"
        }
        ORG_READ_ORGANIZATION_GRAPH => {
            r#"SELECT jsonb_build_object(
 'people',(SELECT jsonb_agg(p.snapshot ORDER BY p.id) FROM (SELECT person.id,person.company_id,to_jsonb(person) snapshot FROM hr_people person) p WHERE p.company_id=?),
 'engagements',(SELECT jsonb_agg(e.snapshot ORDER BY e.id) FROM (SELECT engagement.id,engagement.company_id,to_jsonb(engagement) snapshot FROM hr_engagements engagement) e WHERE e.company_id=?),
 'positions',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM organization_positions p WHERE p.company_id=?),
 'levels',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM staff_levels l WHERE l.company_id=?),
 'nodes',(SELECT jsonb_agg(to_jsonb(n) ORDER BY n.id) FROM organization_nodes n WHERE n.company_id=?)
)::text snapshot"#
        }
        ORG_GUARD_ORGANIZATION_GRAPH => {
            r#"((SELECT jsonb_build_object(
 'people',(SELECT jsonb_agg(p.snapshot ORDER BY p.id) FROM (SELECT person.id,person.company_id,to_jsonb(person) snapshot FROM hr_people person) p WHERE p.company_id=?),
 'engagements',(SELECT jsonb_agg(e.snapshot ORDER BY e.id) FROM (SELECT engagement.id,engagement.company_id,to_jsonb(engagement) snapshot FROM hr_engagements engagement) e WHERE e.company_id=?),
 'positions',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM organization_positions p WHERE p.company_id=?),
 'levels',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM staff_levels l WHERE l.company_id=?),
 'nodes',(SELECT jsonb_agg(to_jsonb(n) ORDER BY n.id) FROM organization_nodes n WHERE n.company_id=?)
)::text snapshot)::jsonb = ?::jsonb)"#
        }
        LIFECYCLE_READ_REHIRE_ENGAGEMENT => {
            r#"SELECT 1 FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id JOIN staff_levels l ON l.id=e.level_id JOIN staff_levels target ON target.id=? WHERE p.id=? AND p.company_id=? AND p.status='active' AND e.status='active' AND l.level_number<target.level_number"#
        }
        LIFECYCLE_READ_LEAVE_DEFAULT => {
            r#"SELECT d.policy_version_id,p.effective_from FROM level_leave_defaults d JOIN (SELECT "id","company_id","policy_key","version","name","status","effective_from","effective_to","timezone","workweek_json","allow_negative","created_by","created_at" FROM leave_policy_versions) p ON p.id=d.policy_version_id WHERE d.company_id=? AND d.level_id=? ORDER BY d.version DESC LIMIT 1"#
        }
        STAFF_DEFAULT_CATALOG_PAY => {
            "SELECT d.position_id,d.version,d.pay_group_id,d.currency,d.monthly_amount_minor FROM position_pay_defaults d JOIN organization_positions p ON p.id=d.position_id WHERE d.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?) AND d.version=(SELECT max(x.version) FROM position_pay_defaults x WHERE x.company_id=d.company_id AND x.position_id=d.position_id)"
        }
        DRAFT_READ_GPO_POLICIES => {
            "SELECT id,target_kind,target_id,version,revision,active FROM (SELECT \"id\",\"company_id\",\"target_kind\",\"target_id\",\"version\",\"revision\",\"connection_id\",\"gpo_id\",\"user_filter_group_id\",\"computer_target_ou_id\",\"active\",\"directory_config_status\",\"directory_config_error\",\"legacy_position_id\",\"last_actor_id\",\"last_reason\",\"updated_at\" FROM organization_gpo_rules) organization_gpo_rules WHERE company_id=? ORDER BY id"
        }
        DRAFT_READ_ASSIGNMENT_VALID => {
            "SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a WHERE a.id=? AND a.company_id=? AND a.user_id=? AND a.scope_kind='holding' AND iam_assignment_active(a.id,?) AND iam_principal_active(a.user_id,a.company_id,?) AND iam_role_allows(a.role,a.company_id,'people.manage') AND iam_role_allows(a.role,a.company_id,'organization.manage')"
        }
        DEPT_AUTH_GUARD_OWNER_POWER => {
            "EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) assignments WHERE id=? AND user_id=? AND company_id=? AND role='holding_owner' AND scope_kind='holding' AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint))"
        }
        ORG_GUARD_APPOINTED_POLICY_PERSON => {
            r#"EXISTS(SELECT 1 FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.id=? AND p.company_id=? AND iam_same_person(p.user_id,?,p.company_id) AND p.status='active' AND e.status='active' AND (?::text IS NULL OR e.position_id=?))"#
        }
        ORG_GUARD_APPOINTED_POLICY_AUTHORITY => {
            r#"EXISTS(SELECT 1 FROM authority_seats s JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=s.company_id AND s.person_id=? AND iam_same_person(p.user_id,?,p.company_id) AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#
        }
        WORKSPACE_CHOICE_ASSIGNMENTS => {
            r#"SELECT a.role,a.company_id,c.display_name AS company_name,a.scope_kind,a.scope_node_id
         FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a
         JOIN organization_nodes c ON c.id=a.company_id AND c.kind='company' AND c.status='active'
         LEFT JOIN organization_nodes n ON n.id=a.scope_node_id
         WHERE a.user_id=? AND a.revoked_at IS NULL
           
           AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
           AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
           AND a.valid_from<=? AND a.valid_until>?
           AND (
             a.scope_kind='holding'
             OR (
               n.company_id=a.company_id AND n.status='active'
               AND n.kind=a.scope_kind
               AND (
                 n.branch_id IS NULL
                 OR n.kind='branch'
                 OR EXISTS(
                   SELECT 1 FROM organization_nodes b
                   WHERE b.id=n.branch_id AND b.kind='branch'
                     AND b.company_id=a.company_id AND b.status='active'
                 )
               )
             )
           )
         ORDER BY c.display_name,c.id,a.scope_kind,a.scope_node_id,a.id"#
        }
        WORKSPACE_CHOICE_ASSIGNMENT_BY_ID => {
            r#"SELECT a.role,a.company_id,c.display_name AS company_name,a.scope_kind,a.scope_node_id
         FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a
         JOIN organization_nodes c ON c.id=a.company_id AND c.kind='company' AND c.status='active'
         LEFT JOIN organization_nodes n ON n.id=a.scope_node_id
         WHERE a.user_id=? AND a.revoked_at IS NULL
           AND a.id=?
           AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
           AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
           AND a.valid_from<=? AND a.valid_until>?
           AND (
             a.scope_kind='holding'
             OR (
               n.company_id=a.company_id AND n.status='active'
               AND n.kind=a.scope_kind
               AND (
                 n.branch_id IS NULL
                 OR n.kind='branch'
                 OR EXISTS(
                   SELECT 1 FROM organization_nodes b
                   WHERE b.id=n.branch_id AND b.kind='branch'
                     AND b.company_id=a.company_id AND b.status='active'
                 )
               )
             )
           )
         ORDER BY c.display_name,c.id,a.scope_kind,a.scope_node_id,a.id"#
        }
        ORG_GUARD_APPOINTED_HR_SEAT => {
            r#"EXISTS(SELECT 1 FROM authority_seats seat JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) person ON person.id=seat.person_id AND person.company_id=seat.company_id WHERE seat.company_id=? AND seat.kind='hr' AND seat.scope_id=seat.company_id AND seat.person_id=? AND iam_same_person(person.user_id,?,person.company_id) AND person.status='active' AND seat.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#
        }
        ROSTER_READ_NOTIFY_MANAGERS => {
            r#"WITH RECURSIVE ancestors AS (
    SELECT id,parent_id FROM organization_nodes WHERE id=? AND company_id=?
    UNION ALL SELECT n.id,n.parent_id FROM organization_nodes n JOIN ancestors c ON n.id=c.parent_id WHERE n.company_id=? AND n.status='active')
    SELECT DISTINCT a.user_id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.company_id=? AND iam_assignment_active(a.id,?) AND iam_principal_active(a.user_id,a.company_id,?) AND iam_role_allows(a.role,a.company_id,'roster.approve')
    AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=? OR a.scope_kind='department' AND a.scope_node_id IN (SELECT id FROM ancestors))
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p WHERE p.id=ANY(?::text[]) AND iam_same_person(p.user_id,a.user_id,p.company_id))"#
        }
        FRONT_COMPANY_BRAND_BY_SLUG => {
            r#"SELECT c.id,c.slug,c.display_name,b.short_name,b.accent_color,b.logo_attachment_id,b.logo_publication_id FROM organization_nodes c LEFT JOIN storefront_app_brands b ON b.company_id=c.id WHERE c.kind='company' AND c.slug=? AND c.status='active'"#
        }
        EXEC_METRIC_ACTIVE_ORGANIZATION_NODES_KIND => {
            r#"SELECT n.kind label,count(*)::text value FROM organization_nodes n WHERE n.company_id=? AND n.kind IN ('branch','department') AND n.status='active' AND (?::text IS NULL OR n.id=? OR n.branch_id=?) AND (?::text IS NULL OR n.id=?) GROUP BY 1 ORDER BY 1"#
        }
        EXEC_METRIC_ACTIVE_ORGANIZATION_NODES_BRANCH => {
            r#"SELECT COALESCE((SELECT b.display_name FROM organization_nodes b WHERE b.id=CASE WHEN n.kind='branch' THEN n.id ELSE n.branch_id END AND b.company_id=n.company_id),'Branch') label,count(*)::text value FROM organization_nodes n WHERE n.company_id=? AND n.kind IN ('branch','department') AND n.status='active' AND (?::text IS NULL OR n.id=? OR n.branch_id=?) AND (?::text IS NULL OR n.id=?) GROUP BY 1 ORDER BY 1"#
        }
        EXEC_METRIC_PENDING_STRUCTURE_CHANGES_KIND => {
            r#"SELECT c.node_kind label,count(*)::text value FROM organization_node_changes c WHERE c.company_id=? AND c.state='submitted' AND (?::text IS NULL OR c.branch_id=?) GROUP BY 1 ORDER BY 1"#
        }
        EXEC_METRIC_PENDING_STRUCTURE_CHANGES_BRANCH => {
            r#"SELECT COALESCE((SELECT display_name FROM organization_nodes WHERE id=c.branch_id AND company_id=c.company_id),'Company-wide') label,count(*)::text value FROM organization_node_changes c WHERE c.company_id=? AND c.state='submitted' AND (?::text IS NULL OR c.branch_id=?) GROUP BY 1 ORDER BY 1"#
        }
        ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_OPEN => {
            r#"EXISTS(SELECT 1 FROM organization_nodes worker_company WHERE worker_company.id=? AND (TRUE AND TRUE))"#
        }
        ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_PROD => {
            r#"EXISTS(SELECT 1 FROM organization_nodes worker_company WHERE worker_company.id=? AND (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=worker_company.id AND f.module_id='operations' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND FALSE))"#
        }
        ORG_GUARD_CONVERSATION_ROLLOUT_OPEN => {
            r#"EXISTS(SELECT 1 FROM organization_nodes worker_company WHERE worker_company.id=? AND (TRUE AND TRUE))"#
        }
        ORG_GUARD_CONVERSATION_ROLLOUT_PROD => {
            r#"EXISTS(SELECT 1 FROM organization_nodes worker_company WHERE worker_company.id=? AND (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=worker_company.id AND f.module_id='collaboration' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND FALSE))"#
        }
        ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_BUILT
        | ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_ENG
        | ORG_GUARD_CONVERSATION_ROLLOUT_BUILT
        | ORG_GUARD_CONVERSATION_ROLLOUT_ENG => "", // dynamic in sql_for
        ATTACHMENT_ACTOR_SCOPE_PLAIN => {
            r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#
        }
        ATTACHMENT_ACTOR_SCOPE_HR => {
            r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#
        }
        ATTACHMENT_ACTOR_SCOPE_AUTHORITY => {
            r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#
        }
        ATTACHMENT_ACTOR_SCOPE_AUTHORITY_HR => {
            r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#
        }
        _ => return None,
    })
}


/// Compiled release artifact version, substituted into the built guard
/// templates by the planner (same artifact the TypeScript renderer reads).
fn artifact_version() -> &'static str {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION
        .get_or_init(|| {
            serde_json::from_str::<Value>(include_str!(
                "../../../../../platform/catalogue/src/release-artifact.json"
            ))
            .ok()
            .and_then(|value| value.get("softwareVersion")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unbuilt".to_owned())
        })
        .as_str()
}
/// Built active-rollout segment (`activeRolloutPredicate('f')` with the
/// release accepted-release rendering); `__ORG_RELEASE__` is replaced from
/// the compiled artifact at plan time and fails closed while unbuilt.
const SQL_ORG_ROLLOUT_ACTIVE_BUILT_TEMPLATE: &str = r#"(CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__ORG_RELEASE__'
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
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__ORG_RELEASE__'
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
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)"#;

fn is_lower_hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn extract_literal<'a>(s: &'a str, marker: &str) -> Option<&'a str> {
    let start = s.find(marker)? + marker.len();
    let rest = &s[start..];
    let stop = rest.find('\'')?;
    Some(&rest[..stop])
}
fn validate_roster_identity(identity: &str) -> bool {
    let Some(rest) = identity.strip_prefix(
        "/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=",
    ) else {
        return false;
    };
    const MS_END: &str = " AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND (";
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
        if !is_lower_hex(token, 32) || tokens.contains(&token) {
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
/// Plan one eng rollout guard from the parameterized engineering fragment
/// `engineeringVerificationPredicate('engineering_subject.company_id')`
/// for `module`, mirroring the PMS eng-kind validation: bans, 12/64-hex
/// literals, version == release-fingerprint == compiled artifact, db-list
/// XOR roster identity, and full byte reconstruction of the fragment. The
/// scheduled pair is then rebuilt identity-exact here: the accepted
/// segment from the compiled-artifact rollout template, and the agent
/// segment's accepted arm as the literal FALSE. Fails closed (None) on any
/// mismatch, including an unbuilt artifact.
fn eng_guard_sql(module: &str, fragment: &str, artifact: &str) -> Option<String> {
    if fragment.is_empty() || fragment.chars().count() > 32768 || artifact == "unbuilt" {
        return None;
    }
    const FENCE: &str = "/*erpx-native-engineering-fence*/";
    if fragment.matches(FENCE).count() > 1 {
        return None;
    }
    let ban_checked = fragment.replace(FENCE, "");
    if ban_checked.contains(';')
        || ban_checked.contains("--")
        || ban_checked.contains("/*")
        || ban_checked.contains("*/")
    {
        return None;
    }
    let (Some(run), Some(fingerprint), Some(version), Some(manifest)) = (
        extract_literal(fragment, "engineering.run_id='"),
        extract_literal(fragment, "engineering.source_fingerprint='"),
        extract_literal(fragment, "engineering.software_version='"),
        extract_literal(fragment, "engineering.release_manifest_sha256='"),
    ) else {
        return None;
    };
    if !is_lower_hex(run, 12) || !is_lower_hex(fingerprint, 64) || !is_lower_hex(manifest, 64) {
        return None;
    }
    if version != format!("release-{fingerprint}") || version != artifact {
        return None;
    }
    let rest = fragment.strip_prefix('(')?;
    const ENG_MARKER: &str =
        " AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE ";
    let eng_idx = fragment.find(ENG_MARKER)?;
    if eng_idx == 0 {
        return None;
    }
    let identity = &rest[..rest.len().min(eng_idx - 1)];
    if identity.starts_with("current_database() IN (") {
        let expected_identity = format!(
            "current_database() IN ('erpx_browser_{run}_h001_db','erpx_browser_{run}_h002_db','erpx_browser_{run}_h003_db')"
        );
        if identity != expected_identity {
            return None;
        }
    } else if !validate_roster_identity(identity) {
        return None;
    }
    let expected = format!("({identity} AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='{run}' AND engineering.source_fingerprint='{fingerprint}' AND engineering.software_version='{version}' AND engineering.release_manifest_sha256='{manifest}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))");
    if expected != fragment {
        return None;
    }
    let active = SQL_ORG_ROLLOUT_ACTIVE_BUILT_TEMPLATE.replace("__ORG_RELEASE__", artifact);
    let accepted = format!("EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='{module}' AND {active})");
    let pair = format!("((SELECT ({accepted} OR {fragment}) FROM (SELECT worker_company.id::text company_id) engineering_subject) AND (SELECT (FALSE OR {fragment}) FROM (SELECT worker_company.id::text company_id) engineering_subject))");
    Some(format!(
        "EXISTS(SELECT 1 FROM organization_nodes worker_company WHERE worker_company.id=? AND {pair})"
    ))
}

pub(crate) fn eng_guard_module(kind: &str) -> Option<&'static str> {
    match kind {
        ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_ENG => Some("operations"),
        ORG_GUARD_CONVERSATION_ROLLOUT_ENG => Some("collaboration"),
        _ => None,
    }
}

fn built_guard_sql(kind: &str, artifact: &str) -> Option<String> {
    if artifact == "unbuilt" {
        return None;
    }
    let module = match kind {
        ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_BUILT => "operations",
        ORG_GUARD_CONVERSATION_ROLLOUT_BUILT => "collaboration",
        _ => return None,
    };
    let active = SQL_ORG_ROLLOUT_ACTIVE_BUILT_TEMPLATE.replace("__ORG_RELEASE__", artifact);
    Some(format!(
        "EXISTS(SELECT 1 FROM organization_nodes worker_company WHERE worker_company.id=? AND (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=worker_company.id AND f.module_id='{module}' AND {active}) AND FALSE))"
    ))
}

pub fn sql_for(kind: &str, values: &[Value]) -> Option<String> {
    if let Some(lock) = lock_statement(kind) {
        return Some(lock.sql.to_owned());
    }
    if kind == FRONT_ACTIVE_COMPANIES || kind == WORKSPACE_CHOICE_NODES {
        if values.is_empty() || values.len() > 64 || values.iter().any(|value| value.as_str().is_none()) {
            return None;
        }
        let placeholders = std::iter::repeat_n("?", values.len()).collect::<Vec<_>>().join(",");
        return Some(match kind {
            FRONT_ACTIVE_COMPANIES => format!(
                "SELECT id,slug FROM organization_nodes WHERE kind='company' AND status='active' AND id IN ({placeholders})"
            ),
            _ => format!(
                "SELECT n.id,n.kind,n.slug,n.display_name,n.company_id,n.branch_id,b.slug AS branch_slug\n         FROM organization_nodes n\n         LEFT JOIN organization_nodes b\n           ON b.id=n.branch_id AND b.kind='branch' AND b.status='active'\n         WHERE n.company_id IN ({placeholders})\n           AND n.kind IN ('branch','department') AND n.status='active'\n         ORDER BY n.display_name,n.id"
            ),
        });
    }
    if kind == ATTACHMENT_OWNER_VERSION_STEP {
        let table = values.first()?.as_str()?;
        if !ATTACHMENT_VERSION_TABLES.contains(&table) {
            return None;
        }
        // Table is an allow-listed identifier, never caller SQL text. The
        // leading table value is consumed by the executor below.
        return Some(format!(
            "UPDATE {table} SET version=version+1,updated_at=? WHERE id=? AND version=?"
        ));
    }
    if let Some(module) = eng_guard_module(kind) {
        // Values are [company, engineeringFragment]; the fragment is
        // validated identity-exact and the scheduled pair rebuilt from the
        // compiled-artifact template. It is consumed here and never bound
        // (see owner_statement, which strips the trailing value).
        if values.len() != 2 {
            return None;
        }
        let company = values[0].as_str()?;
        if company.is_empty() || company.chars().count() > 200 {
            return None;
        }
        let fragment = values[1].as_str()?;
        return eng_guard_sql(module, fragment, artifact_version());
    }
    if kind == ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_BUILT
        || kind == ORG_GUARD_CONVERSATION_ROLLOUT_BUILT
    {
        if values.len() != 1 {
            return None;
        }
        let company = values[0].as_str()?;
        if company.is_empty() || company.chars().count() > 200 {
            return None;
        }
        return built_guard_sql(kind, artifact_version());
    }
    sql(kind).map(str::to_owned)
}

/// Actor snapshot supplied by composition for receipt/audit/outbox writes.
#[derive(Clone, Debug)]
pub struct OwnerWriteActor {
    pub user_id: String,
    pub assignment_id: String,
    pub company_id: CompanyId,
    pub authority_json: String,
}

/// Optional caller-ledger envelope carried by [`COMMAND_RECEIPT`]. Every field
/// is required when the envelope is present; the HTTP ingress validates it
/// before any owner I/O and flattens it into five bounded positional values.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CallerReceiptEnvelope {
    pub operation: String,
    pub record_id: String,
    pub request_hash: String,
    pub result: Value,
    pub authority: Value,
}

/// Validate the caller envelope before any business or ledger I/O.
pub fn admit_caller_receipt(envelope: &CallerReceiptEnvelope) -> Result<(), BusinessError> {
    if envelope.operation.is_empty()
        || envelope.operation.chars().count() > 180
        || !envelope
            .operation
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        || envelope.record_id.is_empty()
        || envelope.record_id.chars().count() > 200
        || envelope.record_id.bytes().any(|byte| byte.is_ascii_control())
        || envelope.request_hash.chars().count() != 64
        || !envelope.request_hash.bytes().all(|byte| byte.is_ascii_hexdigit())
        || !envelope.authority.is_object()
        || envelope.result.to_string().chars().count() > 64 * 1024
        || envelope.authority.to_string().chars().count() > 16 * 1024
    {
        return Err(invalid());
    }
    Ok(())
}

/// Result of one owner write. `statement` mode returns the authoritative owner
/// SQL for a caller that must execute it inside its own cross-owner unit; no
/// ledger is written in that mode because the caller's command owns it.
#[derive(Clone, Debug, serde::Serialize)]
pub struct OwnerWriteResult {
    pub kind: String,
    pub rows: u64,
    pub version: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sql: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<Value>,
}

/// Resolve the authoritative statement without executing it. Used only by the
/// fail-closed `statement` mode for cross-owner transactional effects and
/// caller-unit lock plans. Zero-bind kinds are admitted; the placeholder check
/// below is the fail-closed arity gate.
pub fn owner_statement(kind: &str, values: &[Value]) -> Result<(String, Vec<Value>), Error> {
    if !statement_supported(kind) || values.len() > 64 {
        return Err(invalid().into());
    }
    let statement = sql_for(kind, values).ok_or_else(invalid)?;
    let mut bound = values.to_vec();
    if kind == ATTACHMENT_OWNER_VERSION_STEP {
        bound.remove(0);
    }
    if eng_guard_module(kind).is_some() {
        bound.pop();
    }
    if bound.len() != statement.matches('?').count() {
        return Err(invalid().into());
    }
    Ok((statement, bound))
}

pub fn is_dynamic_guard(kind: &str) -> bool {
    matches!(
        kind,
        ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_BUILT
            | ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_ENG
            | ORG_GUARD_CONVERSATION_ROLLOUT_BUILT
            | ORG_GUARD_CONVERSATION_ROLLOUT_ENG
    )
}

fn dynamic_assertion_insert(
    key: &str,
    step: &str,
    condition: &str,
    bound: &[Value],
) -> Option<(String, Vec<Value>)> {
    if key.is_empty()
        || key.chars().count() > 200
        || step.is_empty()
        || step.chars().count() > 120
        || bound.len() != 1
    {
        return None;
    }
    let sql = format!(
        "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({condition}) THEN 1 ELSE 0 END)"
    );
    if sql.matches('?').count() != bound.len() + 2 {
        return None;
    }
    let mut values = vec![Value::String(key.to_owned()), Value::String(step.to_owned())];
    values.extend(bound.iter().cloned());
    Some((sql, values))
}

pub fn plan_dynamic_guard(
    kind: &str,
    key: &str,
    step: &str,
    values: &[Value],
) -> Option<(String, Vec<Value>)> {
    if !is_dynamic_guard(kind) {
        return None;
    }
    let (condition, bound) = owner_statement(kind, values).ok()?;
    dynamic_assertion_insert(key, step, &condition, &bound)
}

async fn ready(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("ORGANIZATION_OWNER_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("ORGANIZATION_OWNER_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Translate `?` placeholders to positional `$N` parameters.
fn positional(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Bind caller values in order. JSON objects/arrays are bound as JSON text;
/// the owner SQL casts them where a jsonb column is expected.
fn arguments(values: &[Value]) -> Result<sqlx::postgres::PgArguments, Error> {
    let mut args = sqlx::postgres::PgArguments::default();
    for value in values {
        match value {
            Value::Null => args.add(Option::<String>::None).map_err(|_| invalid())?,
            Value::Bool(flag) => args.add(*flag).map_err(|_| invalid())?,
            Value::Number(number) => {
                if let Some(integer) = number.as_i64() {
                    args.add(integer).map_err(|_| invalid())?;
                } else if let Some(unsigned) = number.as_u64() {
                    args.add(unsigned as i64).map_err(|_| invalid())?;
                } else if let Some(float) = number.as_f64() {
                    args.add(float).map_err(|_| invalid())?;
                } else {
                    return Err(invalid().into());
                }
            }
            Value::String(text) => args.add(text.clone()).map_err(|_| invalid())?,
            Value::Array(_) | Value::Object(_) => {
                args.add(serde_json::to_string(value).map_err(|_| invalid())?)
                    .map_err(|_| invalid())?;
            }
        }
    }
    Ok(args)
}

async fn ledger(
    connection: &mut PgConnection,
    actor: &OwnerWriteActor,
    kind: &str,
    key: &str,
    rows: u64,
    now: i64,
) -> Result<(), Error> {
    let result = serde_json::json!({"kind": kind, "rows": rows}).to_string();
    let changed = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,\
         result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
         ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind(format!("organization.owner-write.{kind}"))
    .bind(&actor.user_id)
    .bind(key)
    .bind(actor.company_id.as_str())
    .bind(result)
    .bind(now)
    .bind(&actor.authority_json)
    .execute(&mut *connection)
    .await?
    .rows_affected();
    if changed != 1 {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This command was used for a different organization change.",
        )
        .into());
    }
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,\
         record_id,record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,$10) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("organization-owner-audit-{key}"))
    .bind(key)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(format!("organization.owner-write.{kind}"))
    .bind("organization_owner_write")
    .bind(actor.company_id.as_str())
    .bind(1_i64)
    .bind(now)
    .bind(&actor.authority_json)
    .execute(&mut *connection)
    .await?;
    let authority: Value = serde_json::from_str(&actor.authority_json).unwrap_or(Value::Null);
    let payload = serde_json::json!({
        "authority": authority,
        "kind": kind,
        "companyId": actor.company_id.as_str(),
        "rows": rows,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,\
         aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("organization-owner-outbox-{key}"))
    .bind(key)
    .bind(format!("organization.owner-write.{kind}"))
    .bind("organization_owner_write")
    .bind(actor.company_id.as_str())
    .bind(1_i64)
    .bind(payload)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

/// Write the caller's workflow receipt/audit/outbox on the caller-owned unit.
/// The five values are the validated envelope flattened by HTTP ingress:
/// operation, recordId, requestHash, result JSON text, authority JSON text.
/// Actor id, assignment and Company come from the composition-resolved actor;
/// no business SQL runs for this kind.
async fn ledger_caller(
    connection: &mut PgConnection,
    actor: &OwnerWriteActor,
    values: &[Value],
    key: &str,
    now: i64,
) -> Result<(), Error> {
    let text = |index: usize, max: usize| -> Result<String, Error> {
        values
            .get(index)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty() && value.chars().count() <= max)
            .map(str::to_owned)
            .ok_or_else(|| invalid().into())
    };
    let operation = text(0, 180)?;
    if !operation
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
    {
        return Err(invalid().into());
    }
    let record_id = text(1, 200)?;
    if record_id.bytes().any(|byte| byte.is_ascii_control()) {
        return Err(invalid().into());
    }
    let request_hash = text(2, 64)?;
    if request_hash.chars().count() != 64 || !request_hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(invalid().into());
    }
    let result_json = text(3, 64 * 1024)?;
    let result: Value = serde_json::from_str(&result_json).map_err(|_| invalid())?;
    let authority_json = text(4, 16 * 1024)?;
    let authority: Value =
        serde_json::from_str(&authority_json).map_err(|_| invalid())?;
    if !authority.is_object() {
        return Err(invalid().into());
    }
    let stored = sqlx::query_scalar::<_, String>(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,\
         result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
         ON CONFLICT(command_id) DO UPDATE SET command_id=excluded.command_id \
         RETURNING request_hash",
    )
    .bind(key)
    .bind(&operation)
    .bind(&actor.user_id)
    .bind(&request_hash)
    .bind(&record_id)
    .bind(&result_json)
    .bind(now)
    .bind(&authority_json)
    .fetch_one(&mut *connection)
    .await?;
    if stored != request_hash {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This command was used for a different request.",
        )
        .into());
    }
    let record_version = result
        .get("version")
        .and_then(Value::as_i64)
        .filter(|value| *value >= 1)
        .unwrap_or(1);
    let record_type = operation.split('.').take(2).collect::<Vec<_>>().join("_");
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,\
         record_id,record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,$10) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("organization-owner-audit-{key}"))
    .bind(key)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(&operation)
    .bind(&record_type)
    .bind(&record_id)
    .bind(record_version)
    .bind(now)
    .bind(&authority_json)
    .execute(&mut *connection)
    .await?;
    let payload = serde_json::json!({
        "authority": authority,
        "companyId": actor.company_id.as_str(),
        "operation": operation,
        "recordId": record_id,
        "result": result,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,\
         aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("organization-owner-outbox-{key}"))
    .bind(key)
    .bind(&operation)
    .bind(&record_type)
    .bind(&record_id)
    .bind(record_version)
    .bind(payload)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

/// Execute one allow-listed owner write on the caller-owned serializable unit.
/// Only `values` are caller supplied; the SQL is always selected here.
pub async fn execute_owner_write(
    connection: &mut PgConnection,
    _company: &CompanyId,
    actor: &OwnerWriteActor,
    kind: &str,
    values: &[Value],
    key: &str,
    now: i64,
) -> Result<OwnerWriteResult, Error> {
    ready(connection).await?;
    if kind == COMMAND_RECEIPT {
        ledger_caller(connection, actor, values, key, now).await?;
        return Ok(OwnerWriteResult {
            kind: kind.to_owned(),
            rows: 0,
            version: 1,
            sql: None,
            values: Vec::new(),
        });
    }
    if !supported(kind) || values.is_empty() || values.len() > 64 {
        return Err(invalid().into());
    }
    let statement = sql_for(kind, values).ok_or_else(invalid)?;
    let mut bound = values.to_vec();
    if kind == ATTACHMENT_OWNER_VERSION_STEP {
        bound.remove(0); // allow-listed table identifier is consumed here
    }
    if eng_guard_module(kind).is_some() {
        bound.pop();
    }
    let expected = statement.matches('?').count();
    if bound.len() != expected {
        return Err(invalid().into());
    }
    let args = arguments(&bound)?;
    let sql = positional(&statement);
    let rows = sqlx::query_with(sqlx::AssertSqlSafe(sql), args)
        .execute(&mut *connection)
        .await?
        .rows_affected();
    ledger(connection, actor, kind, key, rows, now).await?;
    Ok(OwnerWriteResult {
        kind: kind.to_owned(),
        rows,
        version: 1,
        sql: None,
        values: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_parameterized_sql_and_is_allow_listed() {
        for kind in KINDS {
            assert!(supported(kind), "kind must be allow listed: {kind}");
            if *kind == ATTACHMENT_OWNER_VERSION_STEP
                || *kind == ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_BUILT
                || *kind == ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_ENG
                || *kind == ORG_GUARD_CONVERSATION_ROLLOUT_BUILT
                || *kind == ORG_GUARD_CONVERSATION_ROLLOUT_ENG
                || *kind == COMMAND_RECEIPT
                || *kind == FRONT_ACTIVE_COMPANIES
                || *kind == WORKSPACE_CHOICE_NODES
            {
                continue; // ledger-only, allow-listed-table and closed dynamic IN kinds
            }
            let statement = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(
                statement.contains('?') || unbound_read_supported(kind),
                "write must be parameterized: {kind}"
            );
        }
    }

    #[test]
    fn unknown_kinds_are_not_supported() {
        assert!(!supported("not_an_owner_write"));
        assert!(sql("not_an_owner_write").is_none());
    }

    #[test]
    fn caller_receipt_kind_is_ledger_only_and_bounded() {
        assert!(supported(COMMAND_RECEIPT));
        assert!(sql(COMMAND_RECEIPT).is_none(), "receipt kind must not run business SQL");
        let good = CallerReceiptEnvelope {
            operation: "organization.draft.submit".to_owned(),
            record_id: "draft-1".to_owned(),
            request_hash: "a".repeat(64),
            result: serde_json::json!({"id":"draft-1","version":2}),
            authority: serde_json::json!({"companyId":"acme","assignmentId":"assignment"}),
        };
        assert!(admit_caller_receipt(&good).is_ok());
        for bad in [
            CallerReceiptEnvelope { operation: "bad operation".to_owned(), ..good.clone() },
            CallerReceiptEnvelope { record_id: "bad\nid".to_owned(), ..good.clone() },
            CallerReceiptEnvelope { request_hash: "xyz".to_owned(), ..good.clone() },
            CallerReceiptEnvelope { authority: serde_json::json!(["array"]), ..good.clone() },
            CallerReceiptEnvelope { result: serde_json::json!("x".repeat(64 * 1024 + 1)), ..good.clone() },
            CallerReceiptEnvelope { authority: serde_json::json!({"x":"y".repeat(16 * 1024 + 1)}), ..good.clone() },
        ] {
            assert!(admit_caller_receipt(&bad).is_err());
        }
    }

    #[test]
    fn caller_receipt_text_bounds_count_unicode_scalars_not_bytes() {
        let good = CallerReceiptEnvelope {
            operation: "organization.draft.submit".to_owned(),
            record_id: "ก".repeat(200),
            request_hash: "a".repeat(64),
            result: serde_json::json!({"x": "ก".repeat(30_000)}),
            authority: serde_json::json!({"companyId": "acme"}),
        };
        assert!(good.record_id.len() > 200);
        assert!(admit_caller_receipt(&good).is_ok());
        let too_long = CallerReceiptEnvelope {
            record_id: "ก".repeat(201),
            ..good.clone()
        };
        assert!(admit_caller_receipt(&too_long).is_err());
    }

    #[test]
    fn positional_translation_preserves_casts() {
        assert_eq!(
            positional("UPDATE t SET j=?::jsonb WHERE id=?"),
            "UPDATE t SET j=$1::jsonb WHERE id=$2"
        );
    }

    #[test]
    fn attachment_table_is_allow_listed() {
        assert!(sql_for(ATTACHMENT_OWNER_VERSION_STEP, &[Value::from("organization_node_changes")]).is_some());
        assert!(sql_for(ATTACHMENT_OWNER_VERSION_STEP, &[Value::from("secret_table")]).is_none());
    }

    /// Draft/presentation company-identity reads are native-owned, read-only
    /// and Company scoped. Permission checks stay in the caller; transport only
    /// selects the statement text and binds caller-supplied positional values.
    #[test]
    fn presentation_read_kinds_are_select_only_and_company_scoped() {
        let kinds = [
            (PRESENTATION_DRAFT_COMPANY_NAME, 2usize),
            (PRESENTATION_ACTIVE_COMPANY_IDENTITY, 1),
            (PRESENTATION_ACTIVE_COMPANY_SLUG, 1),
            (PRESENTATION_ACTIVE_COMPANY_NAME, 1),
            (PRESENTATION_SCOPED_BRANCH_NAMES, 3),
            (PRESENTATION_LEAVE_DEFAULT_LEVELS, 1),
        ];
        for (kind, expected) in kinds {
            assert!(supported(kind), "read kind must be allow listed: {kind}");
            let statement = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(
                statement.starts_with("SELECT "),
                "read kind must be SELECT-only: {kind}"
            );
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
                assert!(
                    !statement.contains(forbidden),
                    "read kind must not mutate: {kind} contains {forbidden}"
                );
            }
            assert!(
                statement.contains("company_id=?") || statement.contains("WHERE id=?"),
                "read kind must be Company scoped: {kind}"
            );
            assert_eq!(
                statement.matches('?').count(),
                expected,
                "read kind parameter count: {kind}"
            );
        }
        // The Company key is always the first bound value, so the statement
        // remains a Company-keyed native read even when the SQL uses `id`.
        let (sql, values) = owner_statement(
            PRESENTATION_DRAFT_COMPANY_NAME,
            &[Value::from("company-a"), Value::from("company-b")],
        )
        .expect("draft company name statement");
        assert_eq!(values.len(), 2);
        assert!(sql.contains("company_id=?"));
        assert!(owner_statement(PRESENTATION_DRAFT_COMPANY_NAME, &[Value::from("company-a")]).is_err());
    }

    /// The retired roster read port is read-only: fixed `SELECT` statements
    /// with Company scope, never a mutation. The retained `organizationRoster`
    /// permission checks stay in the TypeScript application; transport only
    /// selects the statement text.
    #[test]
    fn roster_read_kinds_are_select_only() {
        for kind in [ORG_READROSTERPEOPLE, ORG_READROSTERPOSITIONS] {
            assert!(supported(kind), "read kind must be allow listed: {kind}");
            let statement =
                sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(
                statement.starts_with("SELECT "),
                "read kind must be SELECT-only: {kind}"
            );
            for forbidden in ["INSERT", "UPDATE", "DELETE", "RETURNING", ";"] {
                assert!(
                    !statement.contains(forbidden),
                    "read kind must not mutate: {kind} contains {forbidden}"
                );
            }
            assert_eq!(
                statement.matches('?').count(),
                1,
                "roster read binds exactly the Company: {kind}"
            );
        }
    }

    /// The fixed node, change, relocation and staff-default reads retired from
    /// `organization.ts` and `staff-defaults.ts` are native-owned, SELECT-only
    /// and parameterized. The TypeScript application keeps every permission
    /// and scope check; transport only selects the statement text.
    #[test]
    fn organization_and_staff_default_read_kinds_are_select_only() {
        let kinds = [
            (ORG_READ_SAME_PERSON, "SELECT iam_same_person(?,?,?) same_person"),
            (ORG_READ_BRANCH_ACTIVE, "SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind='branch' AND status='active'"),
            (ORG_READ_DEPARTMENT_ACTIVE, "SELECT 1 FROM organization_nodes WHERE company_id=? AND id=? AND kind='department' AND status='active' AND branch_id IS NOT DISTINCT FROM ?"),
            (ORG_ACCESS_READ_NODE, "SELECT id,kind,slug,display_name,branch_id,status,hierarchy_revision FROM organization_nodes WHERE id=? AND company_id=? AND kind IN ('branch','department')"),
            (ORG_READ_NODE_CHILD_EXISTS, "SELECT 1 FROM organization_nodes WHERE company_id=? AND parent_id=? AND status<>'archived' LIMIT 1"),
            (ORG_READ_NODE_CHILD_SLUG, "SELECT 1 FROM organization_nodes WHERE company_id=? AND parent_id=? AND slug=? LIMIT 1"),
            (ORG_READ_CHANGE_BY_ID, "SELECT * FROM organization_node_changes WHERE id=? AND company_id=?"),
            (ORG_READ_NODE_TARGET, "SELECT branch_id,slug FROM organization_nodes WHERE id=? AND company_id=?"),
            (ORG_READ_RELOCATION_HEAD, "SELECT version,position_id,person_id,effective_at FROM authority_seats WHERE company_id=? AND kind='head' AND scope_id=?"),
            (ORG_READ_RELOCATION_LEGACY_HEAD, "SELECT version,person_id FROM department_heads WHERE company_id=? AND department_id=?"),
            (ORG_READ_RELOCATION_FLOW, "SELECT id,version,steps_json FROM department_flow_versions WHERE company_id=? AND department_id=? ORDER BY version DESC LIMIT 1"),
            (ORG_GUARD_CHANGE_VERSION_EDITABLE, "EXISTS(SELECT 1 FROM organization_node_changes WHERE id=? AND company_id=? AND version=? AND state IN ('draft','rejected'))"),
            (STAFF_DEFAULT_POSITION_ACTIVE, "SELECT id FROM organization_positions WHERE id=? AND company_id=? AND active=1 AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?)"),
            (STAFF_DEFAULT_PAY_VERSION, "SELECT coalesce(max(version),0) version FROM position_pay_defaults WHERE company_id=? AND position_id=?"),
            (STAFF_DEFAULT_LEVEL, "SELECT level_number FROM staff_levels WHERE id=? AND company_id=? AND active=1"),
            (STAFF_DEFAULT_LEAVE_DEFAULT, r#"SELECT d.policy_version_id,p.effective_from FROM level_leave_defaults d JOIN (SELECT "id","company_id","policy_key","version","name","status","effective_from","effective_to","timezone","workweek_json","allow_negative","created_by","created_at" FROM leave_policy_versions) p ON p.id=d.policy_version_id WHERE d.company_id=? AND d.level_id=? ORDER BY d.version DESC LIMIT 1"#),
            (ORG_READ_ORGANIZATION_GRAPH, r#"SELECT jsonb_build_object(
 'people',(SELECT jsonb_agg(p.snapshot ORDER BY p.id) FROM (SELECT person.id,person.company_id,to_jsonb(person) snapshot FROM hr_people person) p WHERE p.company_id=?),
 'engagements',(SELECT jsonb_agg(e.snapshot ORDER BY e.id) FROM (SELECT engagement.id,engagement.company_id,to_jsonb(engagement) snapshot FROM hr_engagements engagement) e WHERE e.company_id=?),
 'positions',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM organization_positions p WHERE p.company_id=?),
 'levels',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM staff_levels l WHERE l.company_id=?),
 'nodes',(SELECT jsonb_agg(to_jsonb(n) ORDER BY n.id) FROM organization_nodes n WHERE n.company_id=?)
)::text snapshot"#),
            (LIFECYCLE_READ_REHIRE_ENGAGEMENT, r#"SELECT 1 FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id JOIN staff_levels l ON l.id=e.level_id JOIN staff_levels target ON target.id=? WHERE p.id=? AND p.company_id=? AND p.status='active' AND e.status='active' AND l.level_number<target.level_number"#),
            (LIFECYCLE_READ_LEAVE_DEFAULT, r#"SELECT d.policy_version_id,p.effective_from FROM level_leave_defaults d JOIN (SELECT "id","company_id","policy_key","version","name","status","effective_from","effective_to","timezone","workweek_json","allow_negative","created_by","created_at" FROM leave_policy_versions) p ON p.id=d.policy_version_id WHERE d.company_id=? AND d.level_id=? ORDER BY d.version DESC LIMIT 1"#),
            (STAFF_DEFAULT_EXISTING_LEAVE, r#"SELECT a.id,a.effective_from,a.effective_to,p.policy_key FROM (SELECT "id","company_id","engagement_id","policy_version_id","holiday_calendar_id","effective_from","effective_to","created_by","created_at","version" FROM leave_policy_assignments) a JOIN (SELECT "id","company_id","policy_key","version","name","status","effective_from","effective_to","timezone","workweek_json","allow_negative","created_by","created_at" FROM leave_policy_versions) p ON p.id=a.policy_version_id WHERE a.company_id=? AND a.engagement_id=? AND (a.effective_to IS NULL OR a.effective_to>=?) ORDER BY a.effective_from DESC LIMIT 1"#),
            (STAFF_DEFAULT_PAY_DEFAULT, "SELECT d.* FROM position_pay_defaults d JOIN organization_positions p ON p.id=d.position_id WHERE d.company_id=? AND d.position_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?) ORDER BY d.version DESC LIMIT 1"),
        ];
        for (kind, expected) in kinds {
            assert!(supported(kind), "read kind must be allow listed: {kind}");
            let statement = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert_eq!(
                statement, expected,
                "read SQL must match the retired literal byte for byte: {kind}"
            );
            assert!(
                statement.starts_with("SELECT ") || statement.starts_with("EXISTS(SELECT "),
                "read kind must be SELECT-only: {kind}"
            );
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE"] {
                assert!(
                    !statement.contains(forbidden),
                    "read kind must not mutate or lock: {kind} contains {forbidden}"
                );
            }
            assert!(
                kind == ORG_READ_SAME_PERSON || statement.contains("company_id=?"),
                "read kind must be Company scoped: {kind}"
            );
            let binds = statement.matches('?').count();
            assert_eq!(
                binds,
                expected.matches('?').count(),
                "read kind parameter count: {kind}"
            );
            let values = vec![Value::from("company"); binds];
            assert!(
                owner_statement(kind, &values).is_ok(),
                "owner statement must bind every placeholder: {kind}"
            );
            assert!(
                owner_statement(kind, &values[..binds - 1]).is_err(),
                "owner statement must reject a partial bind: {kind}"
            );
        }
    }

    /// Owner read kinds retired from the Organization fact adapters. Each is a
    /// fixed `SELECT` (or caller-unit guard predicate) over owner tables; the
    /// TypeScript application keeps every permission, scope and bind decision.
    #[test]
    fn organization_fact_read_kinds_are_select_only_and_parameterized() {
        let kinds = [
            (ORG_READ_VISIBLE_NODES, 6usize),
            (ORG_READ_RELOCATION_POSITIONS, 2),
            (ORG_READ_LEVEL_NUMBER, 2),
            (ORG_GUARD_BRANCH_ACTIVE, 2),
            (STAFF_DEFAULT_LEAVE_VERSION, 2),
            (PEOPLE_DIRECTORY_NODES, 5),
            (PEOPLE_DIRECTORY_ROSTER_REQUIRED, 2),
            (PROJECT_WORKER_NODES, 1),
            (PROJECT_WORKER_POSITIONS, 1),
            (PROJECT_WORKER_LEVELS, 1),
            (STAFF_SETTINGS_READ_LEVEL_NUMBER, 2),
            (STAFF_SETTINGS_READ_DEPARTMENT_BRANCH, 2),
            (FRONT_COMPANY_BRANCH_SLUG, 2),
            (FRONT_COMPANY_DEPARTMENT_SLUG, 2),
            (FRONT_COMPANY_ACTOR_SLUG, 2),
            (RECORD_DETAILS_COMMERCE_WAREHOUSE, 4),
        ];
        for (kind, expected) in kinds {
            assert!(supported(kind), "read kind must be allow listed: {kind}");
            let statement = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(
                statement.starts_with("SELECT ") || statement.starts_with("EXISTS(SELECT "),
                "read kind must be SELECT-only: {kind}"
            );
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE"] {
                assert!(
                    !statement.contains(forbidden),
                    "read kind must not mutate or lock: {kind} contains {forbidden}"
                );
            }
            assert!(
                statement.contains("company_id=?"),
                "read kind must be Company scoped: {kind}"
            );
            assert_eq!(
                statement.matches('?').count(),
                expected,
                "read kind parameter count: {kind}"
            );
            let values = vec![Value::from("company"); expected];
            assert!(owner_statement(kind, &values).is_ok());
            assert!(owner_statement(kind, &values[..expected - 1]).is_err());
        }
    }

    /// Caller-unit guards retired from the Organization node-change,
    /// relocation, directory and staff-settings adapters. Each is a fixed
    /// SELECT/EXISTS predicate over owner-local tables; the assertion writer
    /// records the audit row and evaluates it on the caller's open unit. The
    /// lifecycle recommended-pay read is owner-local too (no people_payroll
    /// source). Permission checks stay in the TypeScript caller.
    #[test]
    fn retired_guard_and_lifecycle_pay_kinds_are_select_only_and_parameterized() {
        let kinds = [
            (
                ORG_GUARD_CHANGE_VERSION_SUBMITTED,
                3usize,
                "EXISTS(SELECT 1 FROM organization_node_changes WHERE id=? AND company_id=? AND version=? AND state='submitted')",
            ),
            (
                ORG_GUARD_NODE_VERSION,
                5,
                "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND hierarchy_revision=? AND kind=? AND branch_id IS NOT DISTINCT FROM ?)",
            ),
            (
                ORG_GUARD_NODE_NO_CHILDREN,
                2,
                "NOT EXISTS(SELECT 1 FROM organization_nodes WHERE company_id=? AND parent_id=? AND status<>'archived')",
            ),
            (
                ORG_GUARD_NODE_SLUG_AVAILABLE,
                3,
                "NOT EXISTS(SELECT 1 FROM organization_nodes destination JOIN organization_nodes source ON source.id=? AND source.company_id=destination.company_id WHERE destination.company_id=? AND destination.parent_id=? AND destination.slug=source.slug)",
            ),
            (
                ORG_GUARD_RELOCATION_HEAD,
                6,
                "EXISTS(SELECT 1 FROM authority_seats WHERE company_id=? AND kind='head' AND scope_id=? AND version=? AND position_id IS NOT DISTINCT FROM ? AND person_id IS NOT DISTINCT FROM ? AND effective_at IS NOT DISTINCT FROM ?)",
            ),
            (
                ORG_GUARD_RELOCATION_HEAD_ABSENT,
                2,
                "NOT EXISTS(SELECT 1 FROM authority_seats WHERE company_id=? AND kind='head' AND scope_id=?)",
            ),
            (
                ORG_GUARD_RELOCATION_LEGACY_HEAD,
                4,
                "EXISTS(SELECT 1 FROM department_heads WHERE company_id=? AND department_id=? AND version=? AND person_id=?)",
            ),
            (
                ORG_GUARD_RELOCATION_LEGACY_HEAD_ABSENT,
                2,
                "NOT EXISTS(SELECT 1 FROM department_heads WHERE company_id=? AND department_id=?)",
            ),
            (
                ORG_GUARD_RELOCATION_FLOW,
                8,
                "(SELECT id FROM department_flow_versions WHERE company_id=? AND department_id=? ORDER BY version DESC LIMIT 1)=? AND EXISTS(SELECT 1 FROM department_flow_versions WHERE id=? AND company_id=? AND department_id=? AND version=? AND steps_json=?::jsonb)",
            ),
            (
                ORG_GUARD_RELOCATION_FLOW_ABSENT,
                2,
                "NOT EXISTS(SELECT 1 FROM department_flow_versions WHERE company_id=? AND department_id=?)",
            ),
            (
                LIFECYCLE_READ_RECOMMENDED_PAY,
                6,
                "SELECT d.currency,d.monthly_amount_minor FROM position_pay_defaults d JOIN organization_positions p ON p.id=d.position_id WHERE d.company_id=? AND d.position_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?) ORDER BY d.version DESC LIMIT 1",
            ),
            (
                PEOPLE_DIRECTORY_GUARD_DEPARTMENT,
                4,
                "?::text IS NULL OR EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND branch_id=? AND kind='department' AND status='active')",
            ),
            (
                STAFF_SETTINGS_GUARD_LEVEL_VERSION,
                3,
                "EXISTS(SELECT 1 FROM staff_levels WHERE id=? AND company_id=? AND version=?)",
            ),
            (
                STAFF_SETTINGS_GUARD_LEVEL_ACTIVE,
                2,
                "EXISTS(SELECT 1 FROM staff_levels WHERE id=? AND company_id=? AND active=1)",
            ),
            (
                STAFF_SETTINGS_GUARD_DEPARTMENT,
                2,
                "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind='department' AND status='active')",
            ),
            (
                STAFF_SETTINGS_GUARD_HEAD_VERSION,
                4,
                "(?=0 AND NOT EXISTS(SELECT 1 FROM department_heads WHERE department_id=?)) OR EXISTS(SELECT 1 FROM department_heads WHERE department_id=? AND version=?)",
            ),
        ];
        assert_eq!(kinds.len(), 16);
        for (kind, expected, statement) in kinds {
            assert!(supported(kind), "guard kind must be allow listed: {kind}");
            let actual = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert_eq!(actual, statement, "guard SQL must match the retired literal: {kind}");
            assert!(
                statement.starts_with("SELECT ")
                    || statement.starts_with("EXISTS(SELECT ")
                    || statement.starts_with("NOT EXISTS(SELECT ")
                    || statement.starts_with("(SELECT ")
                    || statement.starts_with("?::text IS NULL OR EXISTS(SELECT ")
                    || statement.starts_with("(?=0 AND NOT EXISTS(SELECT "),
                "guard kind must be a read-only predicate: {kind}"
            );
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE", "LOCK TABLE"] {
                assert!(
                    !statement.contains(forbidden),
                    "guard kind must not mutate or lock: {kind} contains {forbidden}"
                );
            }
            assert!(
                kind == STAFF_SETTINGS_GUARD_HEAD_VERSION || statement.contains("company_id=?"),
                "guard kind must be Company scoped: {kind}"
            );
            assert_eq!(
                statement.matches('?').count(),
                expected,
                "guard kind parameter count: {kind}"
            );
            let values = vec![Value::from("company"); expected];
            assert!(owner_statement(kind, &values).is_ok());
            assert!(owner_statement(kind, &values[..expected - 1]).is_err());
        }
    }

    /// Draft orchestration reads are native-owned, SELECT-only and Company
    /// keyed. The TypeScript application keeps every permission check; the
    /// transport only selects the statement text and binds caller values.
    #[test]
    fn draft_orchestration_read_kinds_are_select_only_and_company_scoped() {
        let kinds = [
            (DRAFT_READ_ACTIVE, 2usize),
            (DRAFT_READ_BY_ID, 3),
            (DRAFT_READ_RECENT, 2),
            (DRAFT_READ_PENDING_POSITIONS, 1),
            (DRAFT_READ_RESERVATIONS, 1),
            (DRAFT_READ_LEVEL_LEAVE_DEFAULT, 2),
            (DRAFT_READ_LEAVE_DEFAULTS, 1),
            (DRAFT_READ_NODE_CHANGE_STATE, 2),
        ];
        for (kind, expected) in kinds {
            assert!(supported(kind), "draft read kind must be allow listed: {kind}");
            let statement = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(
                statement.starts_with("SELECT "),
                "draft read must be SELECT-only: {kind}"
            );
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE"] {
                assert!(
                    !statement.contains(forbidden),
                    "draft read must not mutate or lock: {kind} contains {forbidden}"
                );
            }
            assert!(
                statement.contains("company_id=?"),
                "draft read must be Company scoped: {kind}"
            );
            assert_eq!(
                statement.matches('?').count(),
                expected,
                "draft read parameter count: {kind}"
            );
        }
        let (statement, values) = owner_statement(
            DRAFT_READ_BY_ID,
            &[Value::from("company"), Value::from("owner"), Value::from("draft")],
        )
        .expect("draft read by id statement");
        assert_eq!(values.len(), 3);
        assert!(statement.contains("company_id=?"));
        assert!(owner_statement(DRAFT_READ_ACTIVE, &[Value::from("company")]).is_err());
    }

    /// Company setup acceptance reads are native-owned, SELECT-only and
    /// Company keyed. The TypeScript application keeps every authority and
    /// scope check; transport only selects the statement text and binds the
    /// caller's Company values.
    #[test]
    fn acceptance_read_kinds_are_select_only_and_company_scoped() {
        let kinds = [
            (ACCEPTANCE_READ_COMPANY, 2usize),
            (ACCEPTANCE_READ_BRANCHES, 1),
            (ACCEPTANCE_READ_CEO, 1),
            (ACCEPTANCE_READ_CURRENT, 1),
            (ACCEPTANCE_READ_EVENTS, 1),
        ];
        for (kind, expected) in kinds {
            assert!(supported(kind), "acceptance read kind must be allow listed: {kind}");
            let statement =
                sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(
                statement.starts_with("SELECT "),
                "acceptance read must be SELECT-only: {kind}"
            );
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE"] {
                assert!(
                    !statement.contains(forbidden),
                    "acceptance read must not mutate or lock: {kind} contains {forbidden}"
                );
            }
            assert!(
                statement.contains("company_id=?"),
                "acceptance read must be Company scoped: {kind}"
            );
            assert_eq!(
                statement.matches('?').count(),
                expected,
                "acceptance read parameter count: {kind}"
            );
        }
        let (statement, values) = owner_statement(
            ACCEPTANCE_READ_COMPANY,
            &[Value::from("company"), Value::from("company")],
        )
        .expect("acceptance company statement");
        assert_eq!(values.len(), 2);
        assert!(statement.contains("company_id=?"));
        assert!(owner_statement(ACCEPTANCE_READ_CURRENT, &[Value::from("company")]).is_ok());
        assert!(owner_statement(ACCEPTANCE_READ_CURRENT, &[]).is_err());
    }

    /// The three version assertion predicates retired from
    /// `company-business-acceptance.ts` are native-owned, SELECT-only,
    /// Company-keyed and carry the exact `EXISTS(SELECT ...)` text the workflow
    /// command-assertion layer stores verbatim. They must not mutate, lock, or
    /// duplicate any cross-owner source.
    #[test]
    fn acceptance_version_check_kinds_are_select_only_company_scoped_and_cast_safe() {
        let kinds = [
            (
                ACCEPTANCE_SUBMIT_VERSION_CHECK,
                "EXISTS(SELECT 1 FROM company_business_acceptance WHERE company_id=? AND version=? AND status IN ('draft','rejected','revoked'))",
            ),
            (
                ACCEPTANCE_REVIEW_VERSION_CHECK,
                "EXISTS(SELECT 1 FROM company_business_acceptance WHERE company_id=? AND version=? AND status='submitted')",
            ),
            (
                ACCEPTANCE_REVOKE_VERSION_CHECK,
                "EXISTS(SELECT 1 FROM company_business_acceptance WHERE company_id=? AND version=? AND status='accepted')",
            ),
        ];
        assert_eq!(kinds.len(), 3);
        for (kind, expected) in kinds {
            assert!(supported(kind), "version check kind must be allow listed: {kind}");
            let statement = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert_eq!(statement, expected, "version check SQL must match the retired literal: {kind}");
            assert!(statement.starts_with("EXISTS(SELECT "), "version check must be SELECT-only: {kind}");
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE"] {
                assert!(!statement.contains(forbidden), "version check must not mutate: {kind} contains {forbidden}");
            }
            assert!(statement.contains("company_id=?"), "version check must be Company scoped: {kind}");
            assert_eq!(statement.matches('?').count(), 2, "version check parameter count: {kind}");
            assert!(owner_statement(kind, &[Value::from("company"), Value::from(1_i64)]).is_ok());
            assert!(owner_statement(kind, &[Value::from("company")]).is_err());
            assert!(owner_statement(kind, &[]).is_err());
        }
    }

    /// The independent-review predicate retired from `organization.ts`
    /// (`reviewGuards`) is native-owned and byte-identical to the retired
    /// literal. The third bind is the Company argument of the scalar
    /// `iam_same_person(reviewer, requester, company)` function, bound in
    /// the same order the TypeScript literal bound it.
    #[test]
    fn independent_review_guard_kind_is_byte_identical_and_parameterized() {
        let expected = "NOT iam_same_person(?,?,?)";
        assert!(supported(ORG_GUARD_INDEPENDENT_REVIEW), "guard kind must be allow listed");
        assert_eq!(
            sql(ORG_GUARD_INDEPENDENT_REVIEW).unwrap(),
            expected,
            "independent-review SQL must match the retired literal byte for byte"
        );
        assert_eq!(expected.matches('?').count(), 3, "independent-review parameter count");
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE"] {
            assert!(!expected.contains(forbidden), "independent-review guard must not mutate: {forbidden}");
        }
        assert!(
            owner_statement(
                ORG_GUARD_INDEPENDENT_REVIEW,
                &[Value::from("reviewer"), Value::from("requester"), Value::from("company")],
            )
            .is_ok()
        );
        assert!(
            owner_statement(ORG_GUARD_INDEPENDENT_REVIEW, &[Value::from("reviewer"), Value::from("requester")])
                .is_err()
        );
        assert!(owner_statement(ORG_GUARD_INDEPENDENT_REVIEW, &[]).is_err());
    }

    /// The projection retired from `company-acceptance-result-projection.ts`
    /// is native-owned, SELECT-only and Company keyed. The TypeScript module
    /// no longer exports SQL text; it sends only the typed kind and the
    /// caller's positional values through `nativeOrgAll`.
    #[test]
    fn company_acceptance_result_projection_kind_is_select_only_and_company_scoped() {
        let expected = "SELECT 'company-acceptance-result-'||?||'-'||requested_by,company_id,requested_by,'company_business_acceptance',company_id,version,?,? FROM company_business_acceptance WHERE company_id=?";
        assert!(supported(COMPANY_ACCEPTANCE_RESULT_PROJECTION));
        assert_eq!(
            sql(COMPANY_ACCEPTANCE_RESULT_PROJECTION).unwrap(),
            expected,
            "projection SQL must match the retired literal"
        );
        assert!(expected.starts_with("SELECT "));
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE"] {
            assert!(!expected.contains(forbidden), "projection must not mutate: {forbidden}");
        }
        assert!(expected.contains("company_id=?"), "projection must be Company scoped");
        assert_eq!(expected.matches('?').count(), 4);
        let (statement, values) = owner_statement(
            COMPANY_ACCEPTANCE_RESULT_PROJECTION,
            &[
                Value::from("key"),
                Value::from(1_i64),
                Value::from(2_i64),
                Value::from("company"),
            ],
        )
        .expect("projection statement");
        assert_eq!(statement, expected);
        assert_eq!(values.len(), 4);
        assert!(positional(expected).contains("company_id=$4"));
        assert!(owner_statement(
            COMPANY_ACCEPTANCE_RESULT_PROJECTION,
            &[Value::from("key")],
        )
        .is_err());
    }

    /// The active-department fact retired from `profile-facts.ts` is a
    /// Company-keyed SELECT; the boolean reduction stays in the caller.
    #[test]
    fn profile_active_department_kind_is_select_only_and_company_scoped() {
        let expected = "SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind='department' AND status='active'";
        assert!(supported(PROFILE_ACTIVE_DEPARTMENT));
        assert_eq!(sql(PROFILE_ACTIVE_DEPARTMENT).unwrap(), expected);
        assert!(expected.starts_with("SELECT "));
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE"] {
            assert!(!expected.contains(forbidden), "fact must not mutate: {forbidden}");
        }
        assert!(expected.contains("company_id=?"), "fact must be Company scoped");
        assert_eq!(expected.matches('?').count(), 2);
        let (statement, values) = owner_statement(
            PROFILE_ACTIVE_DEPARTMENT,
            &[Value::from("department"), Value::from("company")],
        )
        .expect("active department statement");
        assert_eq!(statement, expected);
        assert_eq!(values.len(), 2);
        assert_eq!(positional(expected), "SELECT 1 FROM organization_nodes WHERE id=$1 AND company_id=$2 AND kind='department' AND status='active'");
        assert!(owner_statement(PROFILE_ACTIVE_DEPARTMENT, &[Value::from("department")]).is_err());
    }

    /// The dynamic structural route retired from `workspace-route-company.ts`
    /// is one fixed SELECT-only statement. Optional branch/department/company
    /// slugs are bound as NULL, which disables the matching join window without
    /// changing SQL text; the caller keeps the current access check.
    #[test]
    fn workspace_route_company_kind_is_select_only_company_scoped_and_null_safe() {
        let expected = sql(WORKSPACE_ROUTE_COMPANY)
            .unwrap_or_else(|| panic!("missing SQL for {WORKSPACE_ROUTE_COMPANY}"));
        assert!(supported(WORKSPACE_ROUTE_COMPANY));
        assert!(expected.starts_with("SELECT "));
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE"] {
            assert!(!expected.contains(forbidden), "route read must not mutate: {forbidden}");
        }
        assert!(expected.contains("company_id=c.id"), "route read must scope by Company");
        assert!(!expected.contains("hr_people") && !expected.contains("hr_engagements"));
        assert_eq!(expected.matches('?').count(), 10);
        // Null optional slugs keep the same statement: the `?::text IS NULL`
        // windows short-circuit each join without changing the SQL text.
        let nulls: Vec<Value> = std::iter::repeat_with(|| Value::Null).take(10).collect();
        let (statement, values) =
            owner_statement(WORKSPACE_ROUTE_COMPANY, &nulls).expect("null-slug route statement");
        assert_eq!(statement, expected);
        assert_eq!(values.len(), 10);
        assert!(positional(expected).contains("$1::text IS NULL"));
        assert!(positional(expected).contains("$8::text IS NULL OR c.slug=$9 OR c.id=$10"));
        let full = [
            Value::from("branch"),
            Value::from("branch"),
            Value::from("department"),
            Value::from("department"),
            Value::from("branch"),
            Value::from("branch"),
            Value::from("branch"),
            Value::from("company"),
            Value::from("company"),
            Value::from("company"),
        ];
        assert!(owner_statement(WORKSPACE_ROUTE_COMPANY, &full).is_ok());
        assert!(owner_statement(WORKSPACE_ROUTE_COMPANY, &nulls[..9]).is_err());
    }

    /// The public-form receiving-branch read retired from
    /// `public-marketing-receiving-branch.ts` is native-owned, SELECT-only,
    /// Company keyed and owner-local. Its single marketing consumer keeps the
    /// form authority check; the typed kind sends only the Company value.
    #[test]
    fn public_marketing_receiving_branch_kind_is_select_only_and_company_scoped() {
        let expected = "SELECT id FROM organization_nodes WHERE company_id=? AND kind IN ('branch','headquarters') AND status='active' ORDER BY id LIMIT 1";
        assert!(supported(PUBLIC_MARKETING_RECEIVING_BRANCH));
        assert_eq!(
            sql(PUBLIC_MARKETING_RECEIVING_BRANCH).unwrap(),
            expected,
            "receiving-branch SQL must match the retired literal"
        );
        assert!(expected.starts_with("SELECT "));
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE"] {
            assert!(!expected.contains(forbidden), "receiving-branch read must not mutate: {forbidden}");
        }
        assert!(expected.contains("company_id=?"), "receiving-branch read must be Company scoped");
        assert!(expected.contains("organization_nodes"), "receiving-branch read must stay owner-local");
        assert!(!expected.contains("hr_people") && !expected.contains("hr_engagements"));
        assert_eq!(expected.matches('?').count(), 1);
        let (statement, values) = owner_statement(
            PUBLIC_MARKETING_RECEIVING_BRANCH,
            &[Value::from("company")],
        )
        .expect("receiving-branch statement");
        assert_eq!(statement, expected);
        assert_eq!(values.len(), 1);
        assert_eq!(positional(expected), "SELECT id FROM organization_nodes WHERE company_id=$1 AND kind IN ('branch','headquarters') AND status='active' ORDER BY id LIMIT 1");
        assert!(owner_statement(PUBLIC_MARKETING_RECEIVING_BRANCH, &[]).is_err());
    }

    /// The work-report node list retired from `work-report-facts.ts` is
    /// native-owned, SELECT-only and Company keyed. Its single work_projection
    /// consumer keeps its own report authority checks and receives the same
    /// `{results}` shape through the typed kind.
    #[test]
    fn work_report_organization_nodes_kind_is_select_only_and_company_scoped() {
        let expected = "SELECT id,display_name FROM organization_nodes WHERE company_id=?";
        assert!(supported(WORK_REPORT_ORGANIZATION_NODES));
        assert_eq!(
            sql(WORK_REPORT_ORGANIZATION_NODES).unwrap(),
            expected,
            "work-report nodes SQL must match the retired literal"
        );
        assert!(expected.starts_with("SELECT "));
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE"] {
            assert!(!expected.contains(forbidden), "work-report nodes read must not mutate: {forbidden}");
        }
        assert!(expected.contains("company_id=?"), "work-report nodes read must be Company scoped");
        assert!(expected.contains("organization_nodes"), "work-report nodes read must stay owner-local");
        assert_eq!(expected.matches('?').count(), 1);
        let (statement, values) =
            owner_statement(WORK_REPORT_ORGANIZATION_NODES, &[Value::from("company")])
                .expect("work-report nodes statement");
        assert_eq!(statement, expected);
        assert_eq!(values.len(), 1);
        assert_eq!(positional(expected), "SELECT id,display_name FROM organization_nodes WHERE company_id=$1");
        assert!(owner_statement(WORK_REPORT_ORGANIZATION_NODES, &[]).is_err());
    }

    /// The active-spending-position fact retired from `spending-position.ts`
    /// is native-owned, SELECT-only and Company keyed over the org-owned
    /// `organization_positions` table. The boolean reduction stays in the
    /// TypeScript caller, which sends only the typed kind and positional values.
    #[test]
    fn spending_active_position_kind_is_select_only_and_company_scoped() {
        let expected = "SELECT 1 FROM organization_positions WHERE id=? AND company_id=? AND active=1";
        assert!(supported(SPENDING_ACTIVE_POSITION));
        assert_eq!(
            sql(SPENDING_ACTIVE_POSITION).unwrap(),
            expected,
            "spending position SQL must match the retired literal"
        );
        assert!(expected.starts_with("SELECT "));
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE"] {
            assert!(!expected.contains(forbidden), "spending position read must not mutate: {forbidden}");
        }
        assert!(expected.contains("company_id=?"), "spending position read must be Company scoped");
        assert!(expected.contains("organization_positions"), "spending position read must stay owner-local");
        assert!(!expected.contains("hr_people") && !expected.contains("hr_engagements"));
        assert_eq!(expected.matches('?').count(), 2);
        let (statement, values) = owner_statement(
            SPENDING_ACTIVE_POSITION,
            &[Value::from("position"), Value::from("company")],
        )
        .expect("spending position statement");
        assert_eq!(statement, expected);
        assert_eq!(values.len(), 2);
        assert_eq!(positional(expected), "SELECT 1 FROM organization_positions WHERE id=$1 AND company_id=$2 AND active=1");
        assert!(owner_statement(SPENDING_ACTIVE_POSITION, &[Value::from("position")]).is_err());
        assert!(owner_statement(SPENDING_ACTIVE_POSITION, &[]).is_err());
    }

    /// The PMS rollout active-branch fact retired from `pms-rollout-facts.ts`
    /// is native-owned, SELECT-only and Company keyed over the org-owned
    /// `organization_nodes` table. The boolean reduction stays in the
    /// TypeScript consumer, which sends only the typed kind and Company value.
    #[test]
    fn pms_rollout_active_branch_kind_is_select_only_and_company_scoped() {
        let expected = "SELECT 1 FROM organization_nodes WHERE company_id=? AND kind='branch' AND status='active' LIMIT 1";
        assert!(supported(PMS_ROLLOUT_ACTIVE_BRANCH));
        assert_eq!(
            sql(PMS_ROLLOUT_ACTIVE_BRANCH).unwrap(),
            expected,
            "PMS rollout SQL must match the retired literal"
        );
        assert!(expected.starts_with("SELECT "));
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE"] {
            assert!(!expected.contains(forbidden), "PMS rollout read must not mutate: {forbidden}");
        }
        assert!(expected.contains("company_id=?"), "PMS rollout read must be Company scoped");
        assert!(expected.contains("organization_nodes"), "PMS rollout read must stay owner-local");
        assert_eq!(expected.matches('?').count(), 1);
        let (statement, values) =
            owner_statement(PMS_ROLLOUT_ACTIVE_BRANCH, &[Value::from("company")])
                .expect("PMS rollout statement");
        assert_eq!(statement, expected);
        assert_eq!(values.len(), 1);
        assert_eq!(positional(expected), "SELECT 1 FROM organization_nodes WHERE company_id=$1 AND kind='branch' AND status='active' LIMIT 1");
        assert!(owner_statement(PMS_ROLLOUT_ACTIVE_BRANCH, &[]).is_err());
    }

    /// The calendar-access organization-node list retired from
    /// `calendar-access-facts.ts` is native-owned, SELECT-only and Company
    /// keyed over the org-owned `organization_nodes` table. The work_projection
    /// consumer keeps its own access checks and receives the same `CalendarNode[]`
    /// row-list shape through the typed kind.
    #[test]
    fn calendar_access_organization_nodes_kind_is_select_only_and_company_scoped() {
        let expected = "SELECT id,parent_id \"parentId\",display_name name,kind,branch_id \"branchId\" FROM organization_nodes WHERE company_id=? ORDER BY id LIMIT 5001";
        assert!(supported(CALENDAR_ACCESS_ORGANIZATION_NODES));
        assert_eq!(
            sql(CALENDAR_ACCESS_ORGANIZATION_NODES).unwrap(),
            expected,
            "calendar-access nodes SQL must match the retired literal"
        );
        assert!(expected.starts_with("SELECT "));
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE"] {
            assert!(!expected.contains(forbidden), "calendar-access nodes read must not mutate: {forbidden}");
        }
        assert!(expected.contains("company_id=?"), "calendar-access nodes read must be Company scoped");
        assert!(expected.contains("organization_nodes"), "calendar-access nodes read must stay owner-local");
        assert!(expected.contains("ORDER BY id LIMIT 5001"), "calendar-access nodes read must keep its order and bound");
        assert_eq!(expected.matches('?').count(), 1);
        let (statement, values) =
            owner_statement(CALENDAR_ACCESS_ORGANIZATION_NODES, &[Value::from("company")])
                .expect("calendar-access nodes statement");
        assert_eq!(statement, expected);
        assert_eq!(values.len(), 1);
        assert_eq!(positional(expected), "SELECT id,parent_id \"parentId\",display_name name,kind,branch_id \"branchId\" FROM organization_nodes WHERE company_id=$1 ORDER BY id LIMIT 5001");
        assert!(owner_statement(CALENDAR_ACCESS_ORGANIZATION_NODES, &[]).is_err());
    }

    /// Owner-local reads retired from `department-authority-reads.ts`: ten
    /// fixed, Company-keyed SELECT predicates, never a mutation. The three
    /// cross-owner reads (hr_people/hr_engagements from people_payroll) are
    /// deliberately absent: this owner must not duplicate that source.
    #[test]
    fn department_authority_read_kinds_are_select_only_and_company_scoped() {
        let kinds = [
            (DEPT_AUTH_READ_SEAT, 3usize),
            (DEPT_AUTH_READ_HISTORY, 1),
            (DEPT_AUTH_READ_POLICIES, 1),
            (DEPT_AUTH_READ_DEPARTMENTS, 1),
            (DEPT_AUTH_READ_DEPARTMENT_ACTIVE, 2),
            (DEPT_AUTH_READ_POSITION_VALID, 5),
            (DEPT_AUTH_READ_FLOW_VERSION, 2),
            (DEPT_AUTH_READ_POLICY, 2),
            (DEPT_AUTH_READ_LEGACY_HEAD, 2),
            (DEPT_AUTH_READ_POLICY_CHECK, 3),
        ];
        assert_eq!(kinds.len(), 10);
        for (kind, expected) in kinds {
            assert!(supported(kind), "read kind must be allow listed: {kind}");
            let statement = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(
                statement.starts_with("SELECT ") || statement.starts_with("EXISTS(SELECT "),
                "read kind must be SELECT-only: {kind}"
            );
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE"] {
                assert!(
                    !statement.contains(forbidden),
                    "read kind must not mutate: {kind} contains {forbidden}"
                );
            }
            assert!(
                statement.contains("company_id=?"),
                "read kind must be Company scoped: {kind}"
            );
            assert!(
                !statement.contains("hr_people") && !statement.contains("hr_engagements"),
                "owner-local read must not duplicate cross-owner people sources: {kind}"
            );
            assert_eq!(
                statement.matches('?').count(),
                expected,
                "read kind parameter count: {kind}"
            );
        }
        let (statement, values) = owner_statement(
            DEPT_AUTH_READ_SEAT,
            &[
                Value::from("company"),
                Value::from("head"),
                Value::from("department"),
            ],
        )
        .expect("seat statement");
        assert_eq!(values.len(), 3);
        assert!(statement.contains("company_id=?"));
        assert!(owner_statement(DEPT_AUTH_READ_SEAT, &[Value::from("company")]).is_err());
        // The deferred policy predicate keeps the exact EXISTS form the
        // cross-owner workflow assertion wraps in CASE WHEN (<predicate>).
        assert_eq!(
            sql(DEPT_AUTH_READ_POLICY_CHECK).unwrap(),
            "EXISTS(SELECT 1 FROM department_flow_versions WHERE id=? AND company_id=? AND version=?)"
        );
    }

    /// Deferred staff-engagement predicate retired from
    /// `department-authority-reads.ts`: byte-identical to the TS rendering over
    /// the people-payroll `hr_engagements` owner projection, with binds in
    /// id/Company/version order. The ten owner-local kinds above stay
    /// projection-free; this kind alone carries the cross-owner projection text
    /// the workflow layer stores verbatim.
    #[test]
    fn department_engagement_check_is_byte_identical_deferred_predicate() {
        assert!(supported(DEPT_AUTH_READ_ENGAGEMENT_CHECK));
        let statement = sql(DEPT_AUTH_READ_ENGAGEMENT_CHECK).unwrap();
        assert_eq!(
            statement,
            "EXISTS(SELECT 1 FROM (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) hr_engagements WHERE id=? AND company_id=? AND version=? AND status='active')"
        );
        assert_eq!(statement.matches('?').count(), 3);
        let (planned, values) = owner_statement(
            DEPT_AUTH_READ_ENGAGEMENT_CHECK,
            &[
                Value::from("engagement"),
                Value::from("company"),
                Value::from(2),
            ],
        )
        .expect("engagement check statement");
        assert_eq!(planned, statement);
        assert_eq!(values.len(), 3);
        assert!(owner_statement(
            DEPT_AUTH_READ_ENGAGEMENT_CHECK,
            &[Value::from("engagement")]
        )
        .is_err());
    }

    /// Owner-local reads retired from `organization-work.ts`: two fixed,
    /// Company-keyed SELECT statements over the org-owned
    /// `organization_node_changes` table. `iam_same_person` is a scalar
    /// function, not a cross-owner people source, so no hr_* table is
    /// duplicated here.
    #[test]
    fn organization_work_read_kinds_are_select_only_and_company_scoped() {
        let kinds = [(ORG_WORK_READ_CHANGE_EXISTS, 2usize), (ORG_WORK_READ_CHANGES, 4)];
        assert_eq!(kinds.len(), 2);
        for (kind, expected) in kinds {
            assert!(supported(kind), "read kind must be allow listed: {kind}");
            let statement = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(
                statement.starts_with("SELECT "),
                "read kind must be SELECT-only: {kind}"
            );
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE"] {
                assert!(
                    !statement.contains(forbidden),
                    "read kind must not mutate or lock: {kind} contains {forbidden}"
                );
            }
            assert!(
                statement.contains("company_id=?"),
                "read kind must be Company scoped: {kind}"
            );
            assert!(
                statement.contains("organization_node_changes"),
                "read kind must stay on the org-owned table: {kind}"
            );
            assert!(
                !statement.contains("hr_people") && !statement.contains("hr_engagements"),
                "owner-local read must not duplicate cross-owner people sources: {kind}"
            );
            assert_eq!(
                statement.matches('?').count(),
                expected,
                "read kind parameter count: {kind}"
            );
        }
        let (statement, values) =
            owner_statement(ORG_WORK_READ_CHANGE_EXISTS, &[Value::from("change"), Value::from("company")])
                .expect("change exists statement");
        assert_eq!(values.len(), 2);
        assert!(statement.contains("company_id=?"));
        assert!(owner_statement(ORG_WORK_READ_CHANGE_EXISTS, &[Value::from("change")]).is_err());
    }

    /// Owner-local reads retired from `adapters/access.ts` and the `levels`/
    /// `templates` ports of `adapters/organization.ts`: fixed, Company-keyed
    /// SELECT statements over the org-owned `organization_nodes`, `staff_levels`
    /// and `organization_templates` tables. No people_payroll hr_* source is
    /// duplicated. The `?::text IS NULL` predicates are the retained
    /// branch/department visibility windows; the statement translation keeps
    /// the cast on the numbered parameter so a null scope still means "no
    /// scope filter".
    #[test]
    fn organization_access_read_kinds_are_select_only_company_scoped_and_cast_safe() {
        let kinds = [
            (ORG_ACCESS_READ_NODES, 6usize),
            (ORG_ACCESS_READ_LEVELS, 1),
            (ORG_ACCESS_READ_TEMPLATES, 1),
        ];
        assert_eq!(kinds.len(), 3);
        for (kind, expected) in kinds {
            assert!(supported(kind), "read kind must be allow listed: {kind}");
            let statement = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(
                statement.starts_with("SELECT "),
                "read kind must be SELECT-only: {kind}"
            );
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE"] {
                assert!(
                    !statement.contains(forbidden),
                    "read kind must not mutate or lock: {kind} contains {forbidden}"
                );
            }
            assert!(
                statement.contains("company_id=?"),
                "read kind must be Company scoped: {kind}"
            );
            assert!(
                !statement.contains("hr_people") && !statement.contains("hr_engagements"),
                "owner-local read must not duplicate cross-owner people sources: {kind}"
            );
            assert_eq!(
                statement.matches('?').count(),
                expected,
                "read kind parameter count: {kind}"
            );
        }
        // Exact owner SQL for the scoped node list, including both branch and
        // department `?::text IS NULL` windows and the `!=` department guard.
        let nodes = sql(ORG_ACCESS_READ_NODES).unwrap();
        assert!(nodes.contains("organization_nodes"));
        assert_eq!(nodes.matches("?::text IS NULL").count(), 2);
        assert!(nodes.contains("kind!='department'"));
        // ? placeholders translate to numbered parameters with the cast intact.
        let positional_nodes = positional(nodes);
        assert!(!positional_nodes.contains('?'));
        assert!(positional_nodes.contains("company_id=$1"));
        assert!(positional_nodes.contains("$2::text IS NULL"));
        assert!(positional_nodes.contains("id=$3 OR branch_id=$4"));
        assert!(positional_nodes.contains("$5::text IS NULL"));
        assert!(positional_nodes.contains("id=$6"));
        assert_eq!(
            positional("SELECT 1 FROM organization_nodes WHERE (?::text IS NULL OR id=?)"),
            "SELECT 1 FROM organization_nodes WHERE ($1::text IS NULL OR id=$2)"
        );
        // A null scope is bound as JSON null; the arity gate stays fail-closed.
        let (statement, values) = owner_statement(
            ORG_ACCESS_READ_NODES,
            &[
                Value::from("company"),
                Value::Null,
                Value::Null,
                Value::Null,
                Value::Null,
                Value::Null,
            ],
        )
        .expect("scoped nodes statement");
        assert_eq!(values.len(), 6);
        assert_eq!(values[0], Value::from("company"));
        assert!(values[1..].iter().all(Value::is_null));
        assert!(statement.contains("?::text IS NULL"));
        assert!(owner_statement(
            ORG_ACCESS_READ_NODES,
            &[Value::from("company"), Value::Null],
        )
        .is_err());
        // The two list reads keep the exact retired literal bytes: the levels
        // port reuses the registered access kind, the templates port uses the
        // new kind added for this tail slice. Row shape is unchanged and the
        // arity gate stays fail-closed for both.
        assert_eq!(
            sql(ORG_ACCESS_READ_LEVELS).unwrap(),
            "SELECT id,name,level_number FROM staff_levels WHERE company_id=? AND active=1 AND level_number IS NOT NULL ORDER BY level_number"
        );
        assert_eq!(
            sql(ORG_ACCESS_READ_TEMPLATES).unwrap(),
            "SELECT id,name,version,positions_json FROM organization_templates WHERE company_id=? ORDER BY name"
        );
        let (levels, values) = owner_statement(ORG_ACCESS_READ_LEVELS, &[Value::from("company")])
            .expect("active levels statement");
        assert_eq!(values.len(), 1);
        assert!(levels.contains("active=1"));
        assert!(owner_statement(ORG_ACCESS_READ_LEVELS, &[]).is_err());
        let (templates, values) = owner_statement(ORG_ACCESS_READ_TEMPLATES, &[Value::from("company")])
            .expect("organization templates statement");
        assert_eq!(values.len(), 1);
        assert!(templates.contains("ORDER BY name"));
        assert!(owner_statement(ORG_ACCESS_READ_TEMPLATES, &[]).is_err());
    }

    #[test]
    fn finance_starter_nodes_kind_is_byte_identical_and_read_only() {
        assert!(supported(FINANCE_STARTER_ORGANIZATION_NODES));
        const RETIRED: &str = "SELECT id,kind,display_name FROM organization_nodes WHERE company_id=? AND kind IN ('branch','department') AND status='active' ORDER BY kind,id";
        assert_eq!(sql(FINANCE_STARTER_ORGANIZATION_NODES).unwrap(), RETIRED);
        let digest = {
            use sha2::Digest;
            let mut hasher = sha2::Sha256::new();
            hasher.update(RETIRED.as_bytes());
            format!("{:x}", hasher.finalize())
        };
        assert_eq!(
            digest,
            "884e6239956ea25739936acc37fdee49c341f7dfa062478905c548507826a501"
        );
        let (statement, values) =
            owner_statement(FINANCE_STARTER_ORGANIZATION_NODES, &[Value::from("company")])
                .expect("finance starter nodes statement");
        assert_eq!(statement, RETIRED);
        assert_eq!(values, vec![Value::from("company")]);
        // Wrong arity and non-text Company keys fail closed.
        assert!(owner_statement(FINANCE_STARTER_ORGANIZATION_NODES, &[]).is_err());
        assert!(owner_statement(
            FINANCE_STARTER_ORGANIZATION_NODES,
            &[Value::from("company"), Value::from("company")],
        )
        .is_err());
        let upper = statement.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT "));
        assert!(!upper.contains(" INSERT ") && !upper.contains(" UPDATE ") && !upper.contains(" DELETE "));
        assert!(!upper.contains(" FOR UPDATE ") && !upper.contains(" FOR SHARE ") && !upper.contains(" LOCK TABLE "));
    }

    #[test]
    fn people_lifecycle_data_nodes_kind_is_byte_identical_and_read_only() {
        assert!(supported(PEOPLE_LIFECYCLE_DATA_NODES));
        const RETIRED: &str = "SELECT id,display_name name,kind FROM organization_nodes WHERE company_id=? AND status='active' ORDER BY display_name,id";
        assert_eq!(sql(PEOPLE_LIFECYCLE_DATA_NODES).unwrap(), RETIRED);
        let digest = {
            use sha2::Digest;
            let mut hasher = sha2::Sha256::new();
            hasher.update(RETIRED.as_bytes());
            format!("{:x}", hasher.finalize())
        };
        assert_eq!(
            digest,
            "540b876572f469cd4d0092a855ae17077479bf52f073e39a0f7fb49ef10ca2b8"
        );
        let (statement, values) =
            owner_statement(PEOPLE_LIFECYCLE_DATA_NODES, &[Value::from("company")])
                .expect("people lifecycle data nodes statement");
        assert_eq!(statement, RETIRED);
        assert_eq!(values, vec![Value::from("company")]);
        // Wrong arity and a missing Company key fail closed.
        assert!(owner_statement(PEOPLE_LIFECYCLE_DATA_NODES, &[]).is_err());
        assert!(owner_statement(
            PEOPLE_LIFECYCLE_DATA_NODES,
            &[Value::from("company"), Value::from("company")],
        )
        .is_err());
        let upper = statement.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT "));
        assert!(!upper.contains(" INSERT ") && !upper.contains(" UPDATE ") && !upper.contains(" DELETE "));
        assert!(!upper.contains(" FOR UPDATE ") && !upper.contains(" FOR SHARE ") && !upper.contains(" LOCK TABLE "));
    }

    #[test]
    fn lifecycle_read_save_position_kind_is_byte_identical_and_read_only() {
        assert!(supported(LIFECYCLE_READ_SAVE_POSITION));
        const RETIRED: &str = "SELECT level_id,branch_id,department_id FROM organization_positions WHERE company_id=? AND id=?";
        assert_eq!(sql(LIFECYCLE_READ_SAVE_POSITION).unwrap(), RETIRED);
        let digest = {
            use sha2::Digest;
            let mut hasher = sha2::Sha256::new();
            hasher.update(RETIRED.as_bytes());
            format!("{:x}", hasher.finalize())
        };
        assert_eq!(
            digest,
            "3890b4ecb403e95cc95d4e0a80fb9ca8403a313d6b4b487e0a3247d4fa6c4911"
        );
        let (statement, values) = owner_statement(
            LIFECYCLE_READ_SAVE_POSITION,
            &[Value::from("company"), Value::from("position")],
        )
        .expect("lifecycle save position statement");
        assert_eq!(statement, RETIRED);
        assert_eq!(values, vec![Value::from("company"), Value::from("position")]);
        // Missing either positional value fails closed.
        assert!(owner_statement(LIFECYCLE_READ_SAVE_POSITION, &[Value::from("company")]).is_err());
        assert!(owner_statement(
            LIFECYCLE_READ_SAVE_POSITION,
            &[Value::from("company"), Value::from("position"), Value::from("extra")],
        )
        .is_err());
        let upper = statement.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT "));
        assert!(!upper.contains(" INSERT ") && !upper.contains(" UPDATE ") && !upper.contains(" DELETE "));
        assert!(!upper.contains(" FOR UPDATE ") && !upper.contains(" FOR SHARE ") && !upper.contains(" LOCK TABLE "));
    }

    #[test]
    fn lifecycle_read_rehire_position_kind_is_byte_identical_and_read_only() {
        assert!(supported(LIFECYCLE_READ_REHIRE_POSITION));
        const RETIRED: &str =
            "SELECT * FROM organization_positions WHERE company_id=? AND id=? AND active=1";
        assert_eq!(sql(LIFECYCLE_READ_REHIRE_POSITION).unwrap(), RETIRED);
        let digest = {
            use sha2::Digest;
            let mut hasher = sha2::Sha256::new();
            hasher.update(RETIRED.as_bytes());
            format!("{:x}", hasher.finalize())
        };
        assert_eq!(
            digest,
            "5e19e3c48061ce902c502bdeb5668f2731ef1ce622754de690c0203bbbba87c3"
        );
        let (statement, values) = owner_statement(
            LIFECYCLE_READ_REHIRE_POSITION,
            &[Value::from("company"), Value::from("position")],
        )
        .expect("lifecycle rehire position statement");
        assert_eq!(statement, RETIRED);
        assert_eq!(values, vec![Value::from("company"), Value::from("position")]);
        // Missing either positional value fails closed.
        assert!(owner_statement(LIFECYCLE_READ_REHIRE_POSITION, &[Value::from("company")]).is_err());
        assert!(owner_statement(
            LIFECYCLE_READ_REHIRE_POSITION,
            &[Value::from("company"), Value::from("position"), Value::from("extra")],
        )
        .is_err());
        let upper = statement.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT "));
        assert!(!upper.contains(" INSERT ") && !upper.contains(" UPDATE ") && !upper.contains(" DELETE "));
        assert!(!upper.contains(" FOR UPDATE ") && !upper.contains(" FOR SHARE ") && !upper.contains(" LOCK TABLE "));
    }

    #[test]
    fn draft_read_leave_defaults_kind_is_byte_identical_and_read_only() {
        assert!(supported(DRAFT_READ_LEAVE_DEFAULTS));
        const RETIRED: &str = "SELECT level_id,version,policy_version_id FROM level_leave_defaults WHERE company_id=? ORDER BY level_id,version";
        assert_eq!(sql(DRAFT_READ_LEAVE_DEFAULTS).unwrap(), RETIRED);
        let digest = {
            use sha2::Digest;
            let mut hasher = sha2::Sha256::new();
            hasher.update(RETIRED.as_bytes());
            format!("{:x}", hasher.finalize())
        };
        assert_eq!(
            digest,
            "39766df8411791c865f7e18e2345f03211fd68b13bce02adc1d6b5b54409b7f7"
        );
        let (statement, values) =
            owner_statement(DRAFT_READ_LEAVE_DEFAULTS, &[Value::from("company")])
                .expect("draft leave defaults statement");
        assert_eq!(statement, RETIRED);
        assert_eq!(values, vec![Value::from("company")]);
        // Missing the Company key fails closed.
        assert!(owner_statement(DRAFT_READ_LEAVE_DEFAULTS, &[]).is_err());
        assert!(owner_statement(
            DRAFT_READ_LEAVE_DEFAULTS,
            &[Value::from("company"), Value::from("company")],
        )
        .is_err());
        let upper = statement.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT "));
        assert!(!upper.contains(" INSERT ") && !upper.contains(" UPDATE ") && !upper.contains(" DELETE "));
        assert!(!upper.contains(" FOR UPDATE ") && !upper.contains(" FOR SHARE ") && !upper.contains(" LOCK TABLE "));
    }

    #[test]
    fn change_event_snapshot_kinds_are_byte_identical_and_read_only() {
        const APPLIED: &str = "SELECT snapshot_json FROM organization_node_change_events WHERE change_id=? AND action='applied' ORDER BY created_at DESC LIMIT 1";
        const SUBMITTED: &str = "SELECT snapshot_json FROM organization_node_change_events WHERE change_id=? AND action='submitted' ORDER BY created_at DESC,id DESC LIMIT 1";
        for (kind, retired, digest) in [
            (
                CHANGE_EVENT_SNAPSHOT_APPLIED,
                APPLIED,
                "c2440b239c1bd6e293774e4b15ebc6c9515966a4b787401fd5a3bc995f4cd880",
            ),
            (
                CHANGE_EVENT_SNAPSHOT_SUBMITTED,
                SUBMITTED,
                "cf2d32fbb2e088beaddb7b0ada30f1f82ecfd2a3da5a261594ebcafbf15f3e7c",
            ),
        ] {
            assert!(supported(kind));
            assert_eq!(sql(kind).unwrap(), retired);
            let actual = {
                use sha2::Digest;
                let mut hasher = sha2::Sha256::new();
                hasher.update(retired.as_bytes());
                format!("{:x}", hasher.finalize())
            };
            assert_eq!(actual, digest);
            let (statement, values) =
                owner_statement(kind, &[Value::from("change")]).expect("snapshot statement");
            assert_eq!(statement, retired);
            assert_eq!(values, vec![Value::from("change")]);
            // Missing or extra positional values fail closed.
            assert!(owner_statement(kind, &[]).is_err());
            assert!(owner_statement(kind, &[Value::from("change"), Value::from("extra")]).is_err());
            let upper = statement.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT "));
            assert!(!upper.contains(" INSERT ") && !upper.contains(" UPDATE ") && !upper.contains(" DELETE "));
            assert!(!upper.contains(" FOR UPDATE ") && !upper.contains(" FOR SHARE ") && !upper.contains(" LOCK TABLE "));
        }
    }

    #[test]
    fn attachment_organization_source_image_is_byte_identical_and_read_only() {
        assert!(supported(ATTACHMENT_ORGANIZATION_SOURCE_IMAGE));
        const RETIRED: &str = "SELECT to_jsonb(company)::text image FROM organization_nodes company WHERE company.id=? AND company.kind='company'";
        assert_eq!(sql(ATTACHMENT_ORGANIZATION_SOURCE_IMAGE).unwrap(), RETIRED);
        let digest = {
            use sha2::Digest;
            let mut hasher = sha2::Sha256::new();
            hasher.update(RETIRED.as_bytes());
            format!("{:x}", hasher.finalize())
        };
        assert_eq!(
            digest,
            "17d882597c91fc202c157067d2c6d6ef72fdc077bf010ba1fd4a356aee72aff1"
        );
        let (statement, values) =
            owner_statement(ATTACHMENT_ORGANIZATION_SOURCE_IMAGE, &[Value::from("company")])
                .expect("attachment organization source image statement");
        assert_eq!(statement, RETIRED);
        assert_eq!(values, vec![Value::from("company")]);
        // Missing or extra positional values fail closed.
        assert!(owner_statement(ATTACHMENT_ORGANIZATION_SOURCE_IMAGE, &[]).is_err());
        assert!(owner_statement(
            ATTACHMENT_ORGANIZATION_SOURCE_IMAGE,
            &[Value::from("company"), Value::from("extra")],
        )
        .is_err());
        let upper = statement.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT "));
        assert!(!upper.contains(" INSERT ") && !upper.contains(" UPDATE ") && !upper.contains(" DELETE "));
        assert!(!upper.contains(" FOR UPDATE ") && !upper.contains(" FOR SHARE ") && !upper.contains(" LOCK TABLE "));
    }

    #[test]
    fn attachment_source_image_kinds_are_byte_identical_and_read_only() {
        const NODE: &str = "SELECT jsonb_build_object('node',to_jsonb(node),'company',(SELECT to_jsonb(company) FROM organization_nodes company WHERE company.id=node.company_id AND company.kind='company'),\n 'branch',(SELECT to_jsonb(branch) FROM organization_nodes branch WHERE branch.id=node.branch_id AND branch.company_id=node.company_id))::text image FROM organization_nodes node WHERE node.id=? AND node.company_id=? AND node.kind IN('company','headquarters','branch','department')";
        const CHANGE: &str = "SELECT jsonb_build_object('change',to_jsonb(change),'target',(SELECT to_jsonb(node) FROM organization_nodes node WHERE node.id=change.target_node_id AND node.company_id=change.company_id),\n 'branch',(SELECT to_jsonb(branch) FROM organization_nodes branch WHERE branch.id=change.branch_id AND branch.company_id=change.company_id),\n 'events',(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.version,event.id) FROM organization_node_change_events event WHERE event.change_id=change.id AND event.company_id=change.company_id))::text image FROM organization_node_changes change WHERE change.id=? AND change.company_id=?";
        for (kind, retired, digest) in [
            (
                ATTACHMENT_SOURCE_NODE_IMAGE,
                NODE,
                "4afd53d02e091f8a396967449f970ef417ca6fbef48631927a80ef4862c4869c",
            ),
            (
                ATTACHMENT_SOURCE_CHANGE_IMAGE,
                CHANGE,
                "8bf5a70d64fb60dec0e17c73402665ba99e52b0b9da09ee9d16f4e14070b3769",
            ),
        ] {
            assert!(supported(kind));
            assert_eq!(sql(kind).unwrap(), retired);
            let actual = {
                use sha2::Digest;
                let mut hasher = sha2::Sha256::new();
                hasher.update(retired.as_bytes());
                format!("{:x}", hasher.finalize())
            };
            assert_eq!(actual, digest);
            let (statement, values) = owner_statement(kind, &[Value::from("id"), Value::from("company")])
                .expect("attachment source image statement");
            assert_eq!(statement, retired);
            assert_eq!(values, vec![Value::from("id"), Value::from("company")]);
            // Missing or extra positional values fail closed.
            assert!(owner_statement(kind, &[Value::from("id")]).is_err());
            assert!(owner_statement(
                kind,
                &[Value::from("id"), Value::from("company"), Value::from("extra")],
            )
            .is_err());
            let upper = statement.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT "));
            assert!(!upper.contains(" INSERT ") && !upper.contains(" UPDATE ") && !upper.contains(" DELETE "));
            assert!(!upper.contains(" FOR UPDATE ") && !upper.contains(" FOR SHARE ") && !upper.contains(" LOCK TABLE "));
        }
    }

    #[test]
    fn staff_settings_list_levels_is_byte_identical_and_read_only() {
        assert!(supported(STAFF_SETTINGS_LIST_LEVELS));
        const RETIRED: &str =
            "SELECT * FROM staff_levels WHERE company_id=? ORDER BY level_number ASC NULLS LAST,rank DESC,code";
        assert_eq!(sql(STAFF_SETTINGS_LIST_LEVELS).unwrap(), RETIRED);
        let digest = {
            use sha2::Digest;
            let mut hasher = sha2::Sha256::new();
            hasher.update(RETIRED.as_bytes());
            format!("{:x}", hasher.finalize())
        };
        assert_eq!(
            digest,
            "b1fdab87dcf08acf4996e6279eae4cf67715507f6d61d3d448fbdc4a1453bfdf"
        );
        let (statement, values) =
            owner_statement(STAFF_SETTINGS_LIST_LEVELS, &[Value::from("company")])
                .expect("staff settings list levels statement");
        assert_eq!(statement, RETIRED);
        assert_eq!(values, vec![Value::from("company")]);
        // Missing or extra positional values fail closed.
        assert!(owner_statement(STAFF_SETTINGS_LIST_LEVELS, &[]).is_err());
        assert!(owner_statement(
            STAFF_SETTINGS_LIST_LEVELS,
            &[Value::from("company"), Value::from("extra")],
        )
        .is_err());
        let upper = statement.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT "));
        assert!(!upper.contains(" INSERT ") && !upper.contains(" UPDATE ") && !upper.contains(" DELETE "));
        assert!(!upper.contains(" FOR UPDATE ") && !upper.contains(" FOR SHARE ") && !upper.contains(" LOCK TABLE "));
    }

    #[test]
    fn staff_policy_request_route_head_is_byte_identical_and_read_only() {
        assert!(supported(STAFF_POLICY_REQUEST_ROUTE_HEAD));
        const RETIRED: &str = "SELECT h.person_id,h.version FROM department_heads h JOIN organization_nodes n ON n.id=h.department_id WHERE h.company_id=? AND h.department_id=? AND n.company_id=h.company_id AND n.status='active' AND n.kind='department'";
        assert_eq!(sql(STAFF_POLICY_REQUEST_ROUTE_HEAD).unwrap(), RETIRED);
        let digest = {
            use sha2::Digest;
            let mut hasher = sha2::Sha256::new();
            hasher.update(RETIRED.as_bytes());
            format!("{:x}", hasher.finalize())
        };
        assert_eq!(
            digest,
            "03c113f88d99c3cfaa8ee4f03f8616f8a0a32df2f3efe037b31e5d57f104d250"
        );
        let (statement, values) = owner_statement(
            STAFF_POLICY_REQUEST_ROUTE_HEAD,
            &[Value::from("company"), Value::from("department")],
        )
        .expect("staff policy request route head statement");
        assert_eq!(statement, RETIRED);
        assert_eq!(values, vec![Value::from("company"), Value::from("department")]);
        // Missing or extra positional values fail closed.
        assert!(owner_statement(STAFF_POLICY_REQUEST_ROUTE_HEAD, &[Value::from("company")]).is_err());
        assert!(owner_statement(
            STAFF_POLICY_REQUEST_ROUTE_HEAD,
            &[Value::from("company"), Value::from("department"), Value::from("extra")],
        )
        .is_err());
        let upper = statement.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT "));
        assert!(!upper.contains(" INSERT ") && !upper.contains(" UPDATE ") && !upper.contains(" DELETE "));
        assert!(!upper.contains(" FOR UPDATE ") && !upper.contains(" FOR SHARE ") && !upper.contains(" LOCK TABLE "));
    }

    #[test]
    fn draft_read_requests_is_byte_identical_and_read_only() {
        assert!(supported(DRAFT_READ_REQUESTS));
        const RETIRED: &str = "SELECT id,item_keys,state,last_error,change_id FROM organization_draft_requests WHERE draft_id=? ORDER BY created_at,id";
        assert_eq!(sql(DRAFT_READ_REQUESTS).unwrap(), RETIRED);
        let digest = {
            use sha2::Digest;
            let mut hasher = sha2::Sha256::new();
            hasher.update(RETIRED.as_bytes());
            format!("{:x}", hasher.finalize())
        };
        assert_eq!(
            digest,
            "acd62f94cd510e0d5fc8d05fa9bb9b0b1e53e88c28810a9669f85d479fcb7438"
        );
        let (statement, values) =
            owner_statement(DRAFT_READ_REQUESTS, &[Value::from("draft")])
                .expect("draft read requests statement");
        assert_eq!(statement, RETIRED);
        assert_eq!(values, vec![Value::from("draft")]);
        // Missing or extra positional values fail closed.
        assert!(owner_statement(DRAFT_READ_REQUESTS, &[]).is_err());
        assert!(owner_statement(DRAFT_READ_REQUESTS, &[Value::from("draft"), Value::from("extra")]).is_err());
        let upper = statement.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT "));
        assert!(!upper.contains(" INSERT ") && !upper.contains(" UPDATE ") && !upper.contains(" DELETE "));
        assert!(!upper.contains(" FOR UPDATE ") && !upper.contains(" FOR SHARE ") && !upper.contains(" LOCK TABLE "));
    }

    /// Fixed owner-local reads and caller-unit guards retired from the remaining
    /// Organization TypeScript adapters. Every statement is byte-identical to
    /// the literal it replaced, parameterized, SELECT/EXISTS-only and free of
    /// locks or mutations. Callers keep every permission and scope decision.
    #[test]
    fn remaining_owner_read_and_guard_kinds_are_byte_identical_and_read_only() {
        const KINDS: &[(&str, &str, usize)] = &[
            (
                ORG_READ_NODE_ACTIVE_SCOPE,
                "SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind=? AND status='active'",
                3,
            ),
            (
                ORG_READ_NODE_ACTIVE_BRANCH,
                "SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND branch_id=? AND status='active'",
                3,
            ),
            (
                ORG_GUARD_NODE_ACTIVE_SCOPE,
                "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind=? AND status='active')",
                3,
            ),
            (
                ORG_READ_BRANCH_NODES_OPTIONAL,
                "SELECT id,display_name FROM organization_nodes WHERE company_id=? AND kind='branch' AND status='active' AND (?::text IS NULL OR id=?)",
                3,
            ),
            (
                ORG_READ_ACTIVE_BRANCHES,
                "SELECT id,display_name FROM organization_nodes WHERE kind='branch' AND company_id=? AND status='active' AND (?::text IS NULL OR id=?)",
                3,
            ),
            (
                ORG_READ_PMS_HOSPITALITY_BRANCHES,
                "SELECT id,display_name name FROM organization_nodes WHERE company_id=? AND kind='branch' AND status='active' AND (?::text IS NULL OR id=?) ORDER BY display_name",
                3,
            ),
            (
                ORG_READ_BRANCH_BY_ID_COMPANY,
                "SELECT id FROM organization_nodes WHERE id=? AND company_id=? AND kind='branch'",
                2,
            ),
            (
                ORG_READ_HR_TRANSITION_DEADLINE,
                "SELECT min(effective_at) AS deadline FROM authority_seats WHERE company_id=? AND kind='hr' AND scope_id=? AND effective_at>?",
                3,
            ),
            (
                ORG_READ_COMPANY_EXISTS,
                "SELECT 1 FROM organization_nodes WHERE id=? AND kind='company'",
                1,
            ),
            (
                ORG_READ_ACTIVE_COMPANY_BY_ID,
                "SELECT id FROM organization_nodes WHERE id=? AND kind='company' AND status='active'",
                1,
            ),
            (
                ORG_READ_COMPANY_DISPLAY_NAME,
                "SELECT display_name FROM organization_nodes WHERE id=? AND kind='company'",
                1,
            ),
            (
                ORG_READ_NODE_DISPLAY_NAME,
                "SELECT display_name FROM organization_nodes WHERE id=?",
                1,
            ),
            (
                ORG_READ_APPOINTED_AUTHORITY,
                "SELECT 1 FROM authority_seats WHERE company_id=? AND person_id=? AND kind IN ('ceo','hr') AND effective_at<=? LIMIT 1",
                3,
            ),
            (
                ORG_READ_DEPARTMENT_FLOW_HISTORY,
                "SELECT department_id,version,published_by,reason,created_at FROM department_flow_versions WHERE company_id=? AND department_id IN (SELECT jsonb_array_elements_text(?::jsonb)) ORDER BY created_at DESC,department_id,version DESC",
                2,
            ),
            (
                PEOPLE_HIRE_PLACEMENT_GUARD,
                "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND status='active') AND (?::text IS NULL OR EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND branch_id=? AND status='active'))",
                6,
            ),
            (
                PLANNING_RESOURCE_BRANCH_GUARD,
                "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind IN ('branch','headquarters') AND status='active')",
                2,
            ),
            (
                SPENDING_TEMPLATE_READ,
                "SELECT version,exceptions_json,reason FROM spending_approval_templates WHERE company_id=?",
                1,
            ),
            (
                SPENDING_TEMPLATE_GUARD,
                "COALESCE((SELECT version FROM spending_approval_templates WHERE company_id=?),1)=?",
                2,
            ),
        ];
        assert_eq!(KINDS.len(), 18);
        for (kind, expected, binds) in KINDS {
            assert!(supported(kind), "kind must be allow listed: {kind}");
            let statement = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert_eq!(statement, *expected, "SQL must match the retired literal: {kind}");
            assert!(
                statement.starts_with("SELECT ")
                    || statement.starts_with("EXISTS(SELECT ")
                    || statement.starts_with("COALESCE((SELECT "),
                "kind must be a read-only predicate: {kind}"
            );
            for forbidden in [
                "INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE",
                "LOCK TABLE", "pg_advisory",
            ] {
                assert!(
                    !statement.contains(forbidden),
                    "kind must not mutate or lock: {kind} contains {forbidden}"
                );
            }
            assert!(
                statement.contains("company_id=?") || statement.contains("WHERE id=?"),
                "kind must be Company or id scoped: {kind}"
            );
            assert_eq!(
                statement.matches('?').count(),
                *binds,
                "kind parameter count: {kind}"
            );
            let values = vec![Value::from("value"); *binds];
            let (resolved, bound) = owner_statement(kind, &values)
                .unwrap_or_else(|_| panic!("owner statement must bind every placeholder: {kind}"));
            assert_eq!(resolved, *expected);
            assert_eq!(bound.len(), *binds);
            assert!(owner_statement(kind, &values[..*binds - 1]).is_err(), "{kind}");
            assert!(owner_statement(kind, &[]).is_err(), "{kind}");
        }
    }

    /// Fixed profile, placement, records, AI-gateway and attachment reads and
    /// guards retired from the remaining TypeScript fact adapters. Every
    /// statement is read-only and parameterized; permission and scope checks
    /// stay in the TypeScript caller.
    #[test]
    fn next_read_family_kinds_are_byte_identical_and_read_only() {
        const KINDS: &[(&str, &str, usize)] = &[
            (
                FRONT_COMPANY_BRANCH_DEPARTMENT_SLUG,
                "SELECT d.slug,b.slug AS branch_slug FROM organization_nodes d JOIN organization_nodes b ON b.id=d.branch_id AND b.company_id=d.company_id AND b.kind='branch' AND b.status='active' WHERE d.company_id=? AND d.kind='department' AND d.slug=? AND b.slug=? AND d.status='active'",
                3,
            ),
            (
                PRODUCT_COMPANY_READ,
                "SELECT id,display_name AS name FROM organization_nodes WHERE id=? AND kind='company' AND status='active'",
                1,
            ),
            (
                MEMBER_PROFILE_LEVEL_HISTORY,
                "SELECT h.*,l.name level_name FROM staff_level_history h JOIN staff_levels l ON l.id=h.level_id WHERE h.engagement_id=? ORDER BY h.created_at DESC",
                1,
            ),
            (
                MEMBER_PROFILE,
                "SELECT user_id,bio,links_json,avatar_key,cover_key,avatar_media_type,cover_media_type,version FROM member_profiles WHERE user_id=?",
                1,
            ),
            (
                MEMBER_PROFILE_MEDIA_AVATAR,
                "SELECT avatar_key AS key,avatar_media_type AS media_type FROM member_profiles WHERE user_id=?",
                1,
            ),
            (
                MEMBER_PROFILE_MEDIA_COVER,
                "SELECT cover_key AS key,cover_media_type AS media_type FROM member_profiles WHERE user_id=?",
                1,
            ),
            (
                PROFILE_MEDIA_IMAGE_AVATAR,
                "SELECT avatar_key AS key FROM member_profiles WHERE user_id=? AND version=?",
                2,
            ),
            (
                PROFILE_MEDIA_IMAGE_COVER,
                "SELECT cover_key AS key FROM member_profiles WHERE user_id=? AND version=?",
                2,
            ),
            (
                PROFILE_MEDIA_VERSION_ABSENT,
                "NOT EXISTS(SELECT 1 FROM member_profiles WHERE user_id=?)",
                1,
            ),
            (
                PROFILE_MEDIA_VERSION,
                "EXISTS(SELECT 1 FROM member_profiles WHERE user_id=? AND version=?)",
                2,
            ),
            (
                PROFILE_MEDIA_VERSION_AVATAR,
                "EXISTS(SELECT 1 FROM member_profiles WHERE user_id=? AND version=? AND avatar_key=?)",
                3,
            ),
            (
                PROFILE_MEDIA_VERSION_COVER,
                "EXISTS(SELECT 1 FROM member_profiles WHERE user_id=? AND version=? AND cover_key=?)",
                3,
            ),
            (
                PEOPLE_PLACEMENT_ACTIVE_POSITIONS,
                "SELECT id FROM organization_positions WHERE company_id=? AND active=1",
                1,
            ),
            (
                RECORDS_REQUEST_PAGE_NODES,
                "SELECT id,kind,display_name,branch_id FROM organization_nodes WHERE company_id=? AND status='active' AND kind IN ('company','branch','department') AND (?::text IS NULL OR id=? OR branch_id=?) AND (?::text IS NULL OR kind='branch' OR id=?) ORDER BY display_name",
                6,
            ),
            (
                AI_GATEWAY_COMPANY_SCOPE,
                "SELECT 1 FROM organization_nodes n WHERE n.id=? AND n.kind='company' AND n.company_id=? AND n.status='active'",
                2,
            ),
            (
                ATTACHMENT_FINANCE_CHANGE_IMAGE,
                "SELECT company_id,NULL::text branch_id,NULL::text department_id,version,requested_by,state FROM organization_node_changes WHERE id=? AND company_id=?",
                2,
            ),
            (
                ATTACHMENT_NODE_VERSION_GUARD,
                "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND hierarchy_revision=?)",
                3,
            ),
            (
                ATTACHMENT_HOLDING_BRAND_GUARD,
                "?=1 AND EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND kind='company' AND status='active')",
                2,
            ),
            (
                ATTACHMENT_BRANCH_BRAND_GUARD,
                "?=1 AND EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind='branch' AND status='active')",
                3,
            ),
            (
                ATTACHMENT_COMPANY_STOREFRONT_BRAND_GUARD,
                "?=1 AND EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND id=? AND kind='company' AND status='active')",
                3,
            ),
            (
                LEGACY_COMPANY_BRAND_SCOPE,
                "SELECT company_id FROM organization_nodes WHERE id=? AND kind='company' AND status='active'",
                1,
            ),
        ];
        assert_eq!(KINDS.len(), 21);
        for (kind, expected, binds) in KINDS {
            assert!(supported(kind), "kind must be allow listed: {kind}");
            let statement = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert_eq!(statement, *expected, "SQL must match the retired literal: {kind}");
            assert!(
                statement.starts_with("SELECT ")
                    || statement.starts_with("EXISTS(SELECT ")
                    || statement.starts_with("NOT EXISTS(SELECT ")
                    || statement.starts_with("?=1 AND EXISTS(SELECT "),
                "kind must be a read-only predicate: {kind}"
            );
            for forbidden in [
                "INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE",
                "LOCK TABLE", "pg_advisory",
            ] {
                assert!(
                    !statement.contains(forbidden),
                    "kind must not mutate or lock: {kind} contains {forbidden}"
                );
            }
            assert_eq!(
                statement.matches('?').count(),
                *binds,
                "kind parameter count: {kind}"
            );
            let values = vec![Value::from("value"); *binds];
            let (resolved, bound) = owner_statement(kind, &values)
                .unwrap_or_else(|_| panic!("owner statement must bind every placeholder: {kind}"));
            assert_eq!(resolved, *expected);
            assert_eq!(bound.len(), *binds);
            assert!(owner_statement(kind, &values[..*binds - 1]).is_err(), "{kind}");
            assert!(owner_statement(kind, &[]).is_err(), "{kind}");
        }
    }

    /// Fixed relocation, staff-default, roster, project-worker, department and
    /// attachment reads retired from the Organization read family. The SQL is
    /// pinned byte for byte; the TypeScript callers keep every permission,
    /// scope and transaction decision. Dynamic kinds below keep a closed
    /// placeholder set built from caller values, never caller SQL text.
    #[test]
    fn next_read_family_7_kinds_are_byte_identical_and_read_only() {
        const FIXED: &[(&str, &str, usize)] = &[
            (
                ORG_READ_RELOCATION_ENGAGEMENTS,
                "SELECT id,version,status FROM (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) hr_engagements WHERE company_id=? AND department_id=? AND status IN ('draft','onboarding','active','suspended') ORDER BY id",
                2,
            ),
            (
                ORG_READ_RELOCATION_ASSIGNMENT_VERSIONS,
                "SELECT id,version FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) assignments WHERE company_id=? AND scope_kind='department' AND scope_node_id=? AND revoked_at IS NULL ORDER BY id",
                2,
            ),
            (
                ORG_READ_RELOCATION_GPO_VERSIONS,
                "SELECT id,version FROM (SELECT \"id\",\"company_id\",\"target_kind\",\"target_id\",\"version\",\"revision\",\"connection_id\",\"gpo_id\",\"user_filter_group_id\",\"computer_target_ou_id\",\"active\",\"directory_config_status\",\"directory_config_error\",\"legacy_position_id\",\"last_actor_id\",\"last_reason\",\"updated_at\" FROM organization_gpo_rules) organization_gpo_rules WHERE company_id=? AND target_kind='department' AND target_id=? ORDER BY id",
                2,
            ),
            (
                ORG_READ_SPENDING_MANAGER_GRANTS,
                "SELECT user_id,scope_kind,scope_node_id FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) assignments WHERE company_id=? AND iam_role_allows(role,company_id,'spending.approve') AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?",
                3,
            ),
            (
                STAFF_DEFAULT_PAY_GROUP,
                "SELECT id FROM (SELECT \"id\",\"company_id\",\"name\",\"country_code\",\"currency\",\"frequency\",\"timezone\",\"calendar_json\",\"status\",\"created_by\",\"created_at\",\"updated_at\",\"overtime_multiplier_bps\",\"proration_method\",\"schedule_enabled\",\"pay_delay_days\",\"schedule_anchor_date\",\"schedule_version\" FROM hr_pay_groups) hr_pay_groups WHERE id=? AND company_id=? AND status='active' AND frequency='monthly' AND currency=?",
                3,
            ),
            (
                STAFF_DEFAULT_LEAVE_TYPES,
                "SELECT id,code FROM (SELECT \"id\",\"company_id\",\"code\",\"name\",\"description\",\"tracked\",\"evidence_after_units\",\"evidence_note\",\"private_evidence\",\"active\",\"effective_from\",\"effective_to\",\"created_by\",\"created_at\",\"updated_at\" FROM leave_types) leave_types WHERE company_id=? AND code IN ('annual','sick') AND active=true AND tracked=true",
                1,
            ),
            (
                STAFF_DEFAULT_PRIOR_COMPENSATION,
                "SELECT 1 FROM (SELECT \"id\",\"engagement_id\",\"effective_from\",\"effective_to\",\"pay_frequency\",\"base_amount_minor\",\"hourly_rate_minor\",\"expected_hours\",\"currency\",\"components_json\",\"status\",\"version\",\"approved_by\",\"created_by\",\"created_at\",\"updated_at\",\"daily_rate_minor\",\"standard_daily_hours\" FROM hr_compensation_revisions) hr_compensation_revisions WHERE engagement_id=? LIMIT 1",
                1,
            ),
            (
                ROSTER_READ_DEPARTMENTS,
                "WITH RECURSIVE subtree AS (\n    SELECT id FROM organization_nodes WHERE id=? AND company_id=?\n    UNION ALL SELECT n.id FROM organization_nodes n JOIN subtree p ON n.parent_id=p.id WHERE n.company_id=? AND n.status='active')\n    SELECT d.id,d.display_name name,d.branch_id,b.display_name branch_name FROM organization_nodes d\n    LEFT JOIN organization_nodes b ON b.id=d.branch_id\n    WHERE d.company_id=? AND d.kind='department' AND d.status='active'\n    AND (?::text IS NULL OR d.branch_id=?) AND (?::text IS NULL OR d.id IN (SELECT id FROM subtree))\n    AND (? OR d.id=?) ORDER BY b.display_name,d.display_name",
                9,
            ),
            (
                ROSTER_READ_GAPS,
                r#"SELECT p.id person_id,p.legal_name,e.id engagement_id,?::date::text week_start
    FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id
    JOIN organization_positions pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1 AND pos.roster_required=1
    WHERE p.company_id=? AND e.department_id=? AND p.status='active' AND p.merged_into_id IS NULL
      AND e.status='active' AND e.start_date::date<=(?::date+6) AND (e.end_date IS NULL OR e.end_date::date>=?::date)
      AND EXISTS (SELECT 1 FROM generate_series(0,6) AS day_offset(offset_days)
        CROSS JOIN LATERAL (SELECT ?::date + day_offset.offset_days AS calendar_day) day
        WHERE (extract(isodow FROM day.calendar_day)<=5 OR NOT EXISTS (
          SELECT 1 FROM generate_series(0,6) AS weekday_offset(offset_days)
          CROSS JOIN LATERAL (SELECT ?::date + weekday_offset.offset_days AS calendar_day) weekday
          WHERE extract(isodow FROM weekday.calendar_day)<=5 AND weekday.calendar_day>=e.start_date::date
            AND (e.end_date IS NULL OR weekday.calendar_day<=e.end_date::date)))
        AND day.calendar_day>=e.start_date::date AND (e.end_date IS NULL OR day.calendar_day<=e.end_date::date)
        AND NOT EXISTS (SELECT 1 FROM (SELECT "id","number","employee_id","company_id","branch_id","start_date","days","handover_note","state","version","created_by","prepared_by","decided_by","decision_note","last_command_id","created_at","updated_at","department_id","person_id","engagement_id","leave_type_id","end_date","start_segment","end_segment","policy_version_id","calculated_units","calculation_snapshot","cancellation_state","evidence_policy_snapshot","evidence_due_at","evidence_version","submitted_at" FROM leave_requests) l LEFT JOIN (SELECT "id","user_id","company_id","branch_id","display_name","status","created_at","department_id","person_id" FROM employees) emp ON emp.id=l.employee_id AND emp.company_id=l.company_id
          WHERE l.company_id=e.company_id AND l.state='approved' AND coalesce(l.person_id,emp.person_id)=p.id
          AND (EXISTS (SELECT 1 FROM (SELECT "id","request_id","company_id","leave_date","segment","units","source" FROM leave_day_segments) ds WHERE ds.request_id=l.id AND ds.company_id=l.company_id AND ds.leave_date::date=day.calendar_day AND ds.segment='full')
            OR NOT EXISTS (SELECT 1 FROM (SELECT "id","request_id","company_id","leave_date","segment","units","source" FROM leave_day_segments) ds WHERE ds.request_id=l.id) AND day.calendar_day BETWEEN l.start_date::date AND coalesce(l.end_date::date,l.start_date::date+l.days::int-1)
              AND (day.calendar_day<>l.start_date::date OR l.start_segment='full') AND (l.end_date IS NULL OR day.calendar_day<>l.end_date::date OR l.end_segment='full'))))
      AND NOT EXISTS (SELECT 1 FROM (SELECT "id","shift_id","person_id","engagement_id","state","version" FROM people_roster_assignments) a JOIN (SELECT "id","week_id","template_id","name","local_date","start_time","end_time","starts_at","ends_at","capacity","state","version" FROM people_roster_shifts) s ON s.id=a.shift_id AND s.state='active'
        JOIN (SELECT "id","company_id","branch_id","department_id","week_start","timezone","state","version","created_by","published_by","created_at","updated_at" FROM people_roster_weeks) w ON w.id=s.week_id WHERE w.company_id=e.company_id AND w.department_id=e.department_id AND w.week_start=?::date
        AND a.engagement_id=e.id AND a.state='assigned') ORDER BY p.legal_name,p.id"#,
                8,
            ),
            (
                PROJECT_WORKER_SOURCE_IMAGE,
                "SELECT jsonb_build_object('nodes',(SELECT jsonb_agg(to_jsonb(n) ORDER BY n.id) FROM organization_nodes n WHERE n.company_id=?),'positions',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM organization_positions p WHERE p.company_id=?),'levels',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM staff_levels l WHERE l.company_id=?),'seats',(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.kind,s.scope_id) FROM authority_seats s WHERE s.company_id=?))::text image",
                4,
            ),
            (
                DEPT_AUTH_GUARD_APPOINTMENT_VERSION,
                "(?=0 AND NOT EXISTS(SELECT 1 FROM authority_seats WHERE company_id=? AND kind=? AND scope_id=?)) OR EXISTS(SELECT 1 FROM authority_seats WHERE company_id=? AND kind=? AND scope_id=? AND version=?)",
                8,
            ),
            (
                DEPT_AUTH_GUARD_FLOW_VERSION,
                "(SELECT COALESCE(MAX(version),0) FROM department_flow_versions WHERE company_id=? AND department_id=?)=?",
                3,
            ),
            (
                ATTACHMENT_CHANGE_VERSION_GUARD,
                "EXISTS(SELECT 1 FROM organization_node_changes WHERE id=? AND company_id=? AND version=?)",
                3,
            ),
        ];
        assert_eq!(FIXED.len(), 13);
        for (kind, expected, binds) in FIXED {
            assert!(supported(kind), "kind must be allow listed: {kind}");
            let statement = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert_eq!(statement, *expected, "SQL must match the retired literal: {kind}");
            for forbidden in [
                "INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE",
                "LOCK TABLE", "pg_advisory",
            ] {
                assert!(
                    !statement.contains(forbidden),
                    "kind must not mutate or lock: {kind} contains {forbidden}"
                );
            }
            assert_eq!(
                statement.matches('?').count(),
                *binds,
                "kind parameter count: {kind}"
            );
            let values = vec![Value::from("value"); *binds];
            let (resolved, bound) = owner_statement(kind, &values)
                .unwrap_or_else(|_| panic!("owner statement must bind every placeholder: {kind}"));
            assert_eq!(resolved, *expected);
            assert_eq!(bound.len(), *binds);
            assert!(owner_statement(kind, &values[..*binds - 1]).is_err(), "{kind}");
            assert!(owner_statement(kind, &[]).is_err(), "{kind}");
        }

        // Closed dynamic placeholder sets: two caller Company values become
        // two `?` placeholders and no value is ever interpolated as SQL text.
        let companies = [Value::from("company-a"), Value::from("company-b")];
        let (front, bound) = owner_statement(FRONT_ACTIVE_COMPANIES, &companies).expect("front companies");
        assert_eq!(
            front,
            "SELECT id,slug FROM organization_nodes WHERE kind='company' AND status='active' AND id IN (?,?)"
        );
        assert_eq!(bound.len(), 2);
        let (workspace, bound) = owner_statement(WORKSPACE_CHOICE_NODES, &companies).expect("workspace nodes");
        assert_eq!(
            workspace,
            "SELECT n.id,n.kind,n.slug,n.display_name,n.company_id,n.branch_id,b.slug AS branch_slug\n         FROM organization_nodes n\n         LEFT JOIN organization_nodes b\n           ON b.id=n.branch_id AND b.kind='branch' AND b.status='active'\n         WHERE n.company_id IN (?,?)\n           AND n.kind IN ('branch','department') AND n.status='active'\n         ORDER BY n.display_name,n.id"
        );
        assert_eq!(bound.len(), 2);
        assert!(owner_statement(FRONT_ACTIVE_COMPANIES, &[]).is_err());
        assert!(owner_statement(WORKSPACE_CHOICE_NODES, &[Value::from(1_i64)]).is_err());
    }

    /// Unbound system reads and owner point reads retired from the remaining
    /// Organization adapters. The unbound set is planned without a Company;
    /// the company-bound point reads keep their exact positional values.
    #[test]
    fn unbound_system_and_owner_point_reads_are_byte_identical() {
        const UNBOUND: &[(&str, &str, usize)] = &[
            (
                ORG_READ_SYSTEM_BRAND_COMPANIES,
                "SELECT DISTINCT company_id FROM organization_nodes WHERE kind='company' AND status='active' ORDER BY company_id LIMIT 2",
                0,
            ),
            (
                ORG_READ_SYSTEM_BRAND_BRANCH,
                "SELECT company_id,id branch_id FROM organization_nodes WHERE id=? AND kind='branch' AND status='active'",
                1,
            ),
            (
                ORG_READ_SYSTEM_COMMERCIAL_COMPANIES,
                "SELECT id,slug,display_name AS name FROM organization_nodes WHERE kind='company' AND status='active' ORDER BY display_name,id",
                0,
            ),
            (
                ORG_READ_SYSTEM_COMMERCIAL_USAGE_NODES,
                "SELECT id,kind,display_name,company_id FROM organization_nodes WHERE kind IN ('company','branch')",
                0,
            ),
            (
                ORG_READ_SYSTEM_SCHEDULED_DRAFTS,
                "SELECT id,company_id FROM organization_draft_requests WHERE state IN ('scheduled','waiting_dependency','waiting_approval') ORDER BY effective_at,id LIMIT 100",
                0,
            ),
            (
                ORG_READ_SYSTEM_DIRECTORY_COMPANY_NODE,
                "SELECT id AS \"companyId\" FROM organization_nodes\n      WHERE id=? AND kind='company' AND status='active'",
                1,
            ),
            (
                ORG_READ_SYSTEM_DIRECTORY_POSITION_COMPANY,
                "SELECT p.company_id AS \"companyId\" FROM organization_positions p\n      JOIN organization_nodes c ON c.id=p.company_id AND c.kind='company' AND c.status='active'\n      WHERE p.id=? AND p.active=1",
                1,
            ),
            (
                ORG_READ_SYSTEM_DIRECTORY_LEVEL_COMPANY,
                "SELECT l.company_id AS \"companyId\" FROM staff_levels l\n      JOIN organization_nodes c ON c.id=l.company_id AND c.kind='company' AND c.status='active'\n      WHERE l.id=? AND l.active=1",
                1,
            ),
            (
                ORG_READ_SYSTEM_DIRECTORY_NODE_COMPANY,
                "SELECT n.company_id AS \"companyId\" FROM organization_nodes n\n    JOIN organization_nodes c ON c.id=n.company_id AND c.kind='company' AND c.status='active'\n    WHERE n.id=? AND n.status='active' AND (n.kind=? OR (?='branch' AND n.kind='headquarters'))",
                3,
            ),
            (
                ORG_READ_SYSTEM_BRANCH_COMPANY,
                "SELECT company_id FROM organization_nodes WHERE id=? AND kind='branch' AND status='active'",
                1,
            ),
            (
                ORG_READ_SYSTEM_PERSON_LEVEL_HISTORY,
                "SELECT h.*,l.name level_name,old.name previous_level_name FROM staff_level_history h JOIN staff_levels l ON l.id=h.level_id LEFT JOIN staff_levels old ON old.id=h.previous_level_id WHERE h.engagement_id=? ORDER BY h.created_at DESC",
                1,
            ),
        ];
        assert_eq!(UNBOUND.len(), 11);
        for (kind, expected, binds) in UNBOUND {
            assert!(supported(kind), "kind must be allow listed: {kind}");
            assert!(unbound_read_supported(kind), "kind must be an unbound read: {kind}");
            assert!(unbound_statement_supported(kind), "kind must be unbound planned: {kind}");
            let statement = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert_eq!(statement, *expected, "SQL must match the retired literal: {kind}");
            assert_eq!(statement.matches('?').count(), *binds, "kind parameter count: {kind}");
            let values = vec![Value::from("value"); *binds];
            assert_eq!(owner_statement(kind, &values).expect("unbound plan").0, *expected);
            if *binds > 0 {
                assert!(owner_statement(kind, &values[..*binds - 1]).is_err(), "{kind}");
            }
        }
        assert!(!unbound_read_supported(ORG_READ_COMPANY_DISPLAY_NAME));
        assert!(!unbound_statement_supported(ORG_READ_COMPANY_DISPLAY_NAME));

        const POINTS: &[(&str, &str, usize)] = &[
            (
                LIFECYCLE_GUARD_NODE_ACTIVE,
                "SELECT 1 FROM organization_nodes WHERE company_id=? AND id=? AND kind=? AND status='active'",
                3,
            ),
            (
                LIFECYCLE_READ_POSITION_PAY,
                "SELECT pay_group_id,currency,monthly_amount_minor FROM position_pay_defaults WHERE company_id=? AND position_id=? ORDER BY version DESC LIMIT 1",
                2,
            ),
            (
                ORG_READ_ORGANIZATION_GRAPH,
                r#"SELECT jsonb_build_object(
 'people',(SELECT jsonb_agg(p.snapshot ORDER BY p.id) FROM (SELECT person.id,person.company_id,to_jsonb(person) snapshot FROM hr_people person) p WHERE p.company_id=?),
 'engagements',(SELECT jsonb_agg(e.snapshot ORDER BY e.id) FROM (SELECT engagement.id,engagement.company_id,to_jsonb(engagement) snapshot FROM hr_engagements engagement) e WHERE e.company_id=?),
 'positions',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM organization_positions p WHERE p.company_id=?),
 'levels',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM staff_levels l WHERE l.company_id=?),
 'nodes',(SELECT jsonb_agg(to_jsonb(n) ORDER BY n.id) FROM organization_nodes n WHERE n.company_id=?)
)::text snapshot"#,
                5,
            ),
            (
                ORG_GUARD_ORGANIZATION_GRAPH,
                r#"((SELECT jsonb_build_object(
 'people',(SELECT jsonb_agg(p.snapshot ORDER BY p.id) FROM (SELECT person.id,person.company_id,to_jsonb(person) snapshot FROM hr_people person) p WHERE p.company_id=?),
 'engagements',(SELECT jsonb_agg(e.snapshot ORDER BY e.id) FROM (SELECT engagement.id,engagement.company_id,to_jsonb(engagement) snapshot FROM hr_engagements engagement) e WHERE e.company_id=?),
 'positions',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM organization_positions p WHERE p.company_id=?),
 'levels',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM staff_levels l WHERE l.company_id=?),
 'nodes',(SELECT jsonb_agg(to_jsonb(n) ORDER BY n.id) FROM organization_nodes n WHERE n.company_id=?)
)::text snapshot)::jsonb = ?::jsonb)"#,
                6,
            ),
            (
                LIFECYCLE_READ_REHIRE_ENGAGEMENT,
                r#"SELECT 1 FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id JOIN staff_levels l ON l.id=e.level_id JOIN staff_levels target ON target.id=? WHERE p.id=? AND p.company_id=? AND p.status='active' AND e.status='active' AND l.level_number<target.level_number"#,
                3,
            ),
            (
                LIFECYCLE_READ_LEAVE_DEFAULT,
                r#"SELECT d.policy_version_id,p.effective_from FROM level_leave_defaults d JOIN (SELECT "id","company_id","policy_key","version","name","status","effective_from","effective_to","timezone","workweek_json","allow_negative","created_by","created_at" FROM leave_policy_versions) p ON p.id=d.policy_version_id WHERE d.company_id=? AND d.level_id=? ORDER BY d.version DESC LIMIT 1"#,
                2,
            ),
            (
                STAFF_DEFAULT_CATALOG_PAY,
                "SELECT d.position_id,d.version,d.pay_group_id,d.currency,d.monthly_amount_minor FROM position_pay_defaults d JOIN organization_positions p ON p.id=d.position_id WHERE d.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?) AND d.version=(SELECT max(x.version) FROM position_pay_defaults x WHERE x.company_id=d.company_id AND x.position_id=d.position_id)",
                5,
            ),
            (
                DRAFT_READ_GPO_POLICIES,
                "SELECT id,target_kind,target_id,version,revision,active FROM (SELECT \"id\",\"company_id\",\"target_kind\",\"target_id\",\"version\",\"revision\",\"connection_id\",\"gpo_id\",\"user_filter_group_id\",\"computer_target_ou_id\",\"active\",\"directory_config_status\",\"directory_config_error\",\"legacy_position_id\",\"last_actor_id\",\"last_reason\",\"updated_at\" FROM organization_gpo_rules) organization_gpo_rules WHERE company_id=? ORDER BY id",
                1,
            ),
            (
                DRAFT_READ_ASSIGNMENT_VALID,
                "SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a WHERE a.id=? AND a.company_id=? AND a.user_id=? AND a.scope_kind='holding' AND iam_assignment_active(a.id,?) AND iam_principal_active(a.user_id,a.company_id,?) AND iam_role_allows(a.role,a.company_id,'people.manage') AND iam_role_allows(a.role,a.company_id,'organization.manage')",
                5,
            ),
            (
                DEPT_AUTH_GUARD_OWNER_POWER,
                "EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) assignments WHERE id=? AND user_id=? AND company_id=? AND role='holding_owner' AND scope_kind='holding' AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint))",
                3,
            ),
            (
                ORG_GUARD_APPOINTED_POLICY_PERSON,
                r#"EXISTS(SELECT 1 FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.id=? AND p.company_id=? AND iam_same_person(p.user_id,?,p.company_id) AND p.status='active' AND e.status='active' AND (?::text IS NULL OR e.position_id=?))"#,
                5,
            ),
            (
                ORG_GUARD_APPOINTED_POLICY_AUTHORITY,
                r#"EXISTS(SELECT 1 FROM authority_seats s JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=s.company_id AND s.person_id=? AND iam_same_person(p.user_id,?,p.company_id) AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#,
                3,
            ),
            (
                DRAFT_SET_PAYROLL_DATE,
                "SELECT set_config('erpx.payroll_assignment_date',?,true)",
                1,
            ),
            (
                ORG_READ_CHANGE_EVENTS,
                "SELECT e.change_id,e.action,e.version,e.created_at,e.snapshot_json,e.actor_id FROM organization_node_change_events e WHERE e.company_id=? AND e.change_id IN (SELECT jsonb_array_elements_text(?::jsonb)) ORDER BY e.version,e.created_at,e.id",
                2,
            ),
        ];
        for (kind, expected, binds) in POINTS {
            assert!(supported(kind), "kind must be allow listed: {kind}");
            assert!(!unbound_read_supported(kind), "company point read must stay bound: {kind}");
            let statement = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert_eq!(statement, *expected, "SQL must match the retired literal: {kind}");
            assert_eq!(statement.matches('?').count(), *binds, "kind parameter count: {kind}");
        }
    }

    /// The synchronous TS lock contract is bound byte for byte to this
    /// registry. A missing or drifted contract entry fails the owner build.
    #[test]
    fn synchronous_lock_contract_matches_registry() {
        let plans: std::collections::BTreeMap<String, String> =
            serde_json::from_str(include_str!("organization-lock-plans.json"))
                .expect("organization-lock-plans.json must be valid JSON");
        assert_eq!(plans.len(), LOCKS.len());
        for (kind, sql) in plans {
            let lock = lock_statement(&kind)
                .unwrap_or_else(|| panic!("contract kind must be registered: {kind}"));
            assert_eq!(lock.sql, sql, "contract SQL must match the registry: {kind}");
            assert_eq!(lock.sql.matches('?').count(), lock.bind_count, "{kind}");
        }
    }

    /// Caller-unit lock plans. Each kind is a fixed LOCK TABLE / FOR
    /// UPDATE / FOR SHARE / advisory statement with a closed bind count; the
    /// holder executes it on its own open unit so lock order is unchanged.
    #[test]
    fn lock_plan_kinds_are_bounded_caller_unit_statements() {
        const EXPECTED: &[(&str, &str, usize)] = &[
            (
                ORG_LOCK_ATTACHMENT_READ_SOURCES,
                "LOCK TABLE organization_nodes,organization_node_changes,organization_node_change_events IN SHARE ROW EXCLUSIVE MODE",
                0,
            ),
            (
                ORG_LOCK_FOUNDATION_ATTACHMENT_SOURCE,
                "LOCK TABLE organization_nodes IN SHARE ROW EXCLUSIVE MODE",
                0,
            ),
            (
                ORG_LOCK_TALENT_SETTLEMENT_PLACEMENTS,
                "LOCK TABLE organization_nodes IN SHARE MODE",
                0,
            ),
            (
                ORG_LOCK_LEGACY_AUTHORITY,
                "LOCK TABLE organization_nodes,authority_seats,organization_positions IN SHARE MODE",
                0,
            ),
            (
                ORG_LOCK_PROJECT_WORKER_SOURCES,
                "LOCK TABLE organization_nodes,organization_positions,staff_levels,authority_seats IN SHARE MODE",
                0,
            ),
            (
                ORG_LOCK_STAFF_HISTORY_SHARE,
                "LOCK TABLE staff_organization_history,staff_level_history IN SHARE MODE",
                0,
            ),
            (
                ORG_LOCK_STAFF_HISTORY_WRITE,
                "LOCK TABLE staff_organization_history,staff_level_history IN SHARE ROW EXCLUSIVE MODE",
                0,
            ),
            (
                ORG_LOCK_PMS_BRANCH_ACTIVE,
                "SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind='branch' AND status='active' FOR SHARE",
                2,
            ),
            (
                ORG_LOCK_DRAFT_DRAIN_ADVISORY,
                "SELECT pg_try_advisory_xact_lock(821039320) acquired",
                0,
            ),
            (
                ORG_LOCK_DRAFT_REQUEST,
                "SELECT * FROM organization_draft_requests WHERE id=? AND state IN ('scheduled','waiting_dependency','waiting_approval') FOR UPDATE",
                1,
            ),
            (
                ORG_LOCK_POS_COMPANY,
                "SELECT id FROM organization_nodes WHERE id=? AND kind='company' FOR UPDATE",
                1,
            ),
            (
                ORG_LOCK_FINANCE_STARTER_COMPANY,
                "SELECT id FROM organization_nodes WHERE id=? AND kind='company' AND status='active' FOR UPDATE",
                1,
            ),
            (
                ORG_LOCK_LIFECYCLE_POSITION_ROW,
                "SELECT * FROM organization_positions WHERE company_id=? AND id=? AND active=1 FOR UPDATE",
                2,
            ),
        ];
        assert_eq!(LOCKS.len(), EXPECTED.len());
        for (kind, sql, binds) in EXPECTED {
            let lock = lock_statement(kind).unwrap_or_else(|| panic!("missing lock kind: {kind}"));
            assert_eq!(lock.sql, *sql, "lock SQL must stay byte-identical: {kind}");
            assert_eq!(lock.bind_count, *binds, "lock bind count: {kind}");
            assert_eq!(lock.sql.matches('?').count(), *binds, "lock placeholders: {kind}");
            assert!(lock_supported(kind), "lock kind must be registered: {kind}");
            assert!(statement_supported(kind), "lock kind must be statement reachable: {kind}");
            assert!(!supported(kind), "lock kind must not be an execute kind: {kind}");
            let upper = lock.sql.to_ascii_uppercase();
            assert!(
                upper.starts_with("LOCK TABLE ")
                    || upper.contains(" FOR UPDATE")
                    || upper.contains(" FOR SHARE")
                    || upper.contains("PG_TRY_ADVISORY_XACT_LOCK"),
                "lock kind must plan only a lock: {kind}"
            );
            for forbidden in ["INSERT", "DELETE", "UPDATE ", "RETURNING", ";"] {
                assert!(!upper.contains(forbidden), "lock kind must not mutate: {kind}");
            }
            let values = vec![Value::from("value"); *binds];
            assert_eq!(owner_statement(kind, &values).expect("lock plan").0, *sql);
            if *binds > 0 {
                assert!(owner_statement(kind, &values[..*binds - 1]).is_err(), "{kind}");
            }
            assert!(owner_statement(kind, &[]).is_ok() == (*binds == 0), "{kind}");
        }
        assert!(lock_statement("not_a_lock").is_none());
    }

    #[test]
    fn org8_one_site_kinds_match_census_sha256_and_arity() {
        use sha2::{Digest, Sha256};
        const CASES: &[(&str, &str, usize, bool)] = &[
            (WORKSPACE_CHOICE_ASSIGNMENTS, "370d2d00e6503abdb74576b3a085b70639703aebf471c19929c3c81115df0a51", 3, true),
            (WORKSPACE_CHOICE_ASSIGNMENT_BY_ID, "aecef8f8b54ee9536a005e4e6e4b4bdbdbb5ee946de989c6a4230911372de08a", 4, true),
            (ORG_GUARD_APPOINTED_HR_SEAT, "51bae8de4e340e435e831e877e1404939f507b314582dfac8713a7f3ada4f1c0", 3, false),
            (ROSTER_READ_NOTIFY_MANAGERS, "05e79aed3df9c8fd5dde6f2b878bf0c2ba50b414e63f8253bac49c288a15b79f", 8, false),
            (FRONT_COMPANY_BRAND_BY_SLUG, "f9edff6a987e8c5ce06f0f24aeea04c262ed241db35dcdbd68f443478ebcf550", 1, true),
            (EXEC_METRIC_ACTIVE_ORGANIZATION_NODES_KIND, "7a39305fee290c9e8c66f5ea5b534c6fd40d39652a7c755af662942df84d4ccc", 6, false),
            (EXEC_METRIC_ACTIVE_ORGANIZATION_NODES_BRANCH, "c5d7e64c41e00871bc0383c5003d89181553e22c0712d1db61a760d8ab5d4cfb", 6, false),
            (EXEC_METRIC_PENDING_STRUCTURE_CHANGES_KIND, "3ff317a5d08873dfe87c50066f47b95088a98935206f28b3abf45493286f3601", 3, false),
            (EXEC_METRIC_PENDING_STRUCTURE_CHANGES_BRANCH, "ef64c25c56aadabe82693acc88d1f68df012bfcde8b554f8a445b05cd30246ab", 3, false),
            (ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_OPEN, "303dd57f05978aaeaa3582052dee3b7e4255505601ed2588bc4419804183c530", 1, false),
            (ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_PROD, "2a3cadddc3ecfe77b8e5963541618ace0861b172b2690f7d0813e74354fb3334", 1, false),
            (ORG_GUARD_CONVERSATION_ROLLOUT_OPEN, "303dd57f05978aaeaa3582052dee3b7e4255505601ed2588bc4419804183c530", 1, false),
            (ORG_GUARD_CONVERSATION_ROLLOUT_PROD, "d74293e7a7efff0cb576f31fe08bb898fec1033ca512162ab53642edf6529e5e", 1, false),
            (ATTACHMENT_ACTOR_SCOPE_PLAIN, "c04f56d9ccdfd65708f99f1e1de246208c7972b691e9767e956442b560c525d6", 19, false),
            (ATTACHMENT_ACTOR_SCOPE_HR, "9154112477ccadd77d8b7fd5931258f810f36ebbcefdceef849a2c8c3ad2bc7b", 23, false),
            (ATTACHMENT_ACTOR_SCOPE_AUTHORITY, "9cb46f1888330452c5faf4f3a33f423c172c84658ac40f67ac3e900294fa9c25", 25, false),
            (ATTACHMENT_ACTOR_SCOPE_AUTHORITY_HR, "e9a17b05d89153f6b6b76b0bd27e0cc27467cb56e04681d572a2e6ab877a5147", 29, false),
        ];
        assert_eq!(CASES.len(), 17);
        for (kind, expected_sha, binds, unbound) in CASES {
            assert!(supported(kind), "kind must be allow listed: {kind}");
            assert!(statement_supported(kind), "kind must be statement reachable: {kind}");
            assert_eq!(unbound_read_supported(kind), *unbound, "unbound flag: {kind}");
            let statement = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            let digest = Sha256::digest(statement.as_bytes());
            let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hex, *expected_sha, "SQL must match census: {kind}");
            assert_eq!(statement.matches('?').count(), *binds, "kind parameter count: {kind}");
            let values = vec![Value::from("value"); *binds];
            assert_eq!(owner_statement(kind, &values).expect("org8 plan").0, statement, "{kind}");
            if *binds > 0 {
                assert!(owner_statement(kind, &values[..*binds - 1]).is_err(), "{kind}");
            }
        }
    }

    fn eng_test_pair(module: &str, identity: &str, run: &str, fp: &str, version: &str, manifest: &str) -> String {
        let active = SQL_ORG_ROLLOUT_ACTIVE_BUILT_TEMPLATE.replace("__ORG_RELEASE__", version);
        let tail = format!("EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='{run}' AND engineering.source_fingerprint='{fp}' AND engineering.software_version='{version}' AND engineering.release_manifest_sha256='{manifest}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)");
        format!("((SELECT (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='{module}' AND {active}) OR ({identity} AND {tail})) FROM (SELECT worker_company.id::text company_id) engineering_subject) AND (SELECT (FALSE OR ({identity} AND {tail})) FROM (SELECT worker_company.id::text company_id) engineering_subject))")
    }

    fn eng_test_fragment(identity: &str, run: &str, fp: &str, version: &str, manifest: &str) -> String {
        format!("({identity} AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='{run}' AND engineering.source_fingerprint='{fp}' AND engineering.software_version='{version}' AND engineering.release_manifest_sha256='{manifest}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))")
    }

    fn eng_test_roster_identity() -> String {
        let allowed = [
            ("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", 16384u64),
            ("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", 16385u64),
            ("cccccccccccccccccccccccccccccccc", 16386u64),
        ]
        .iter()
        .map(|(token, oid)| {
            format!("(d.datname='erpx_dev_rust_{token}' AND d.oid={oid}::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:{token}')")
        })
        .collect::<Vec<_>>()
        .join(" OR ");
        format!("/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=1700000000000 AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND ({allowed})))")
    }

    #[test]
    fn eng_guard_fragment_reconstructs_pair_and_fails_closed() {
        let run = "0123456789ab";
        let fp = "f".repeat(64);
        let manifest = "e".repeat(64);
        let artifact = format!("release-{fp}");
        let db_identity = format!(
            "current_database() IN ('erpx_browser_{run}_h001_db','erpx_browser_{run}_h002_db','erpx_browser_{run}_h003_db')"
        );
        for module in ["operations", "collaboration"] {
            for identity in [&db_identity, &eng_test_roster_identity()] {
                let fragment = eng_test_fragment(identity, run, &fp, &artifact, &manifest);
                let pair = eng_test_pair(module, identity, run, &fp, &artifact, &manifest);
                let expected = format!(
                    "EXISTS(SELECT 1 FROM organization_nodes worker_company WHERE worker_company.id=? AND {pair})"
                );
                assert_eq!(expected.matches('?').count(), 1);
                // The fragment plans byte-identically to the census pair substitution.
                assert_eq!(eng_guard_sql(module, &fragment, &artifact), Some(expected), "{module}");
                // Unbuilt artifact, the legacy pair form and appended statements fail closed.
                assert_eq!(eng_guard_sql(module, &fragment, "unbuilt"), None, "{module}");
                assert_eq!(eng_guard_sql(module, &pair, &artifact), None, "{module}");
                assert_eq!(
                    eng_guard_sql(module, &format!("{fragment}; DROP TABLE x"), &artifact),
                    None,
                    "{module}"
                );
            }
        }
        let malformed = eng_test_fragment(&db_identity.replace("h003_db", "h004_db"), run, &fp, &artifact, &manifest);
        assert_eq!(eng_guard_sql("operations", &malformed, &artifact), None);
    }

    #[test]
    fn built_guard_sql_matches_census_and_fails_closed_unbuilt() {
        use sha2::{Digest, Sha256};
        let fp = "f".repeat(64);
        let artifact = format!("release-{fp}");
        let exec = built_guard_sql(ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_BUILT, &artifact).expect("built exec");
        assert_eq!(exec.len(), 6825);
        assert_eq!(format!("{:x}", Sha256::digest(exec.as_bytes())), "1076b153b9e0aad9518a7087c79c80dca40b24c46fb4720cf80f4087e73aa40a");
        let collab = built_guard_sql(ORG_GUARD_CONVERSATION_ROLLOUT_BUILT, &artifact).expect("built collab");
        assert_eq!(collab.len(), 6828);
        assert_eq!(format!("{:x}", Sha256::digest(collab.as_bytes())), "762ed8ef3182615ae34c0305e3c2c37f981c24c666177f2eae5047b70b631808");
        assert!(built_guard_sql(ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_BUILT, "unbuilt").is_none());
        // The repository artifact is unbuilt: statement planning for the new
        // dynamic kinds fails closed instead of substituting "unbuilt".
        assert_eq!(artifact_version(), "unbuilt");
        assert!(owner_statement(ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_BUILT, &[Value::from("co1")]).is_err());
        let fragment = eng_test_fragment(
            "current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db')",
            "0123456789ab",
            &fp,
            &artifact,
            &"e".repeat(64),
        );
        assert!(owner_statement(
            ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_ENG,
            &[Value::from("co1"), Value::from(fragment)],
        )
        .is_err());
        assert!(supported(ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_ENG));
        assert!(supported(ORG_GUARD_CONVERSATION_ROLLOUT_BUILT));
    }

    /// Legacy lease composition plans through the public surface: the lock,
    /// the bound HR-transition deadline read and the unbound commercial
    /// companies read resolve byte-identically to the internal registry.
    #[test]
    fn legacy_lease_kinds_plan_identically_via_public_surface() {
        use crate::public::{
            ORG_LOCK_LEGACY_AUTHORITY as PUBLIC_LOCK,
            ORG_READ_HR_TRANSITION_DEADLINE as PUBLIC_DEADLINE,
            ORG_READ_SYSTEM_COMMERCIAL_COMPANIES as PUBLIC_COMPANIES,
        };
        assert_eq!(PUBLIC_LOCK, ORG_LOCK_LEGACY_AUTHORITY);
        assert_eq!(PUBLIC_DEADLINE, ORG_READ_HR_TRANSITION_DEADLINE);
        assert_eq!(PUBLIC_COMPANIES, ORG_READ_SYSTEM_COMMERCIAL_COMPANIES);

        let lock = lock_statement(ORG_LOCK_LEGACY_AUTHORITY).expect("legacy lock registered");
        assert_eq!(lock.bind_count, 0);
        assert_eq!(
            sql_for(ORG_LOCK_LEGACY_AUTHORITY, &[]).as_deref(),
            Some(lock.sql)
        );
        assert_eq!(
            crate::public::sql_for(ORG_LOCK_LEGACY_AUTHORITY, &[]),
            sql_for(ORG_LOCK_LEGACY_AUTHORITY, &[])
        );
        assert!(lock_supported(ORG_LOCK_LEGACY_AUTHORITY));
        assert!(unbound_statement_supported(ORG_LOCK_LEGACY_AUTHORITY));
        assert!(!unbound_read_supported(ORG_LOCK_LEGACY_AUTHORITY));
        assert!(!crate::public::unbound_read_supported(ORG_LOCK_LEGACY_AUTHORITY));

        let deadline_values = vec![
            Value::from("co-1"),
            Value::from("co-1"),
            Value::from(1_700_000_000_000_i64),
        ];
        let (statement, bound) =
            owner_statement(ORG_READ_HR_TRANSITION_DEADLINE, &deadline_values)
                .expect("deadline read plans");
        assert_eq!(
            statement,
            sql_for(ORG_READ_HR_TRANSITION_DEADLINE, &deadline_values)
                .expect("internal deadline plan")
        );
        assert_eq!(bound, deadline_values);
        assert_eq!(statement.matches('?').count(), 3);
        assert!(statement_supported(ORG_READ_HR_TRANSITION_DEADLINE));

        let (statement, bound) =
            owner_statement(ORG_READ_SYSTEM_COMMERCIAL_COMPANIES, &[])
                .expect("companies read plans");
        assert_eq!(
            statement,
            sql(ORG_READ_SYSTEM_COMMERCIAL_COMPANIES).expect("internal companies sql")
        );
        assert!(bound.is_empty());
        assert!(crate::public::unbound_read_supported(
            ORG_READ_SYSTEM_COMMERCIAL_COMPANIES
        ));
        assert!(crate::public::unbound_statement_supported(
            ORG_READ_SYSTEM_COMMERCIAL_COMPANIES
        ));
    }

    #[test]
    fn dynamic_guard_plans_assertion_insert_and_fails_closed() {
        let fp = "f".repeat(64);
        let artifact = format!("release-{fp}");
        let run = "0123456789ab";
        let manifest = "e".repeat(64);
        let identity = format!(
            "current_database() IN ('erpx_browser_{run}_h001_db','erpx_browser_{run}_h002_db','erpx_browser_{run}_h003_db')"
        );
        let fragment = eng_test_fragment(&identity, run, &fp, &artifact, &manifest);
        let condition =
            eng_guard_sql("collaboration", &fragment, &artifact).expect("eng condition");
        let (sql, values) = dynamic_assertion_insert(
            "cmd-1",
            "conversation-rollout",
            &condition,
            &[Value::from("co1")],
        )
        .expect("dynamic insert");
        assert_eq!(
            sql,
            format!(
                "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({condition}) THEN 1 ELSE 0 END)"
            )
        );
        assert_eq!(
            values,
            vec![
                Value::from("cmd-1"),
                Value::from("conversation-rollout"),
                Value::from("co1")
            ]
        );
        assert_eq!(sql.matches('?').count(), 3);
        let built = built_guard_sql(ORG_GUARD_CONVERSATION_ROLLOUT_BUILT, &artifact)
            .expect("built condition");
        let (bsql, bvalues) = dynamic_assertion_insert(
            "cmd-2",
            "conversation-rollout",
            &built,
            &[Value::from("co1")],
        )
        .expect("built insert");
        assert_eq!(
            bsql,
            format!(
                "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({built}) THEN 1 ELSE 0 END)"
            )
        );
        assert_eq!(bvalues.len(), 3);
        assert!(dynamic_assertion_insert("", "s", &condition, &[Value::from("co1")]).is_none());
        assert!(dynamic_assertion_insert("k", "", &condition, &[Value::from("co1")]).is_none());
        assert!(
            dynamic_assertion_insert(&"k".repeat(201), "s", &condition, &[Value::from("co1")])
                .is_none()
        );
        assert!(
            dynamic_assertion_insert("k", &"s".repeat(121), &condition, &[Value::from("co1")])
                .is_none()
        );
        assert!(dynamic_assertion_insert("k", "s", &condition, &[]).is_none());
        assert_eq!(artifact_version(), "unbuilt");
        for kind in [
            ORG_GUARD_CONVERSATION_ROLLOUT_ENG,
            ORG_GUARD_CONVERSATION_ROLLOUT_BUILT,
            ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_ENG,
            ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_BUILT,
        ] {
            assert!(is_dynamic_guard(kind), "{kind}");
            assert!(
                plan_dynamic_guard(
                    kind,
                    "cmd-1",
                    "conversation-rollout",
                    &[Value::from("co1"), Value::from(fragment.clone())]
                )
                .is_none(),
                "{kind}"
            );
            assert!(
                plan_dynamic_guard(
                    kind,
                    "cmd-1",
                    "conversation-rollout",
                    &[Value::from("co1")]
                )
                .is_none(),
                "{kind}"
            );
        }
        for kind in [
            ORG_GUARD_CONVERSATION_ROLLOUT_OPEN,
            ORG_GUARD_CONVERSATION_ROLLOUT_PROD,
            ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_OPEN,
            ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_PROD,
            ORG_LOCK_LEGACY_AUTHORITY,
        ] {
            assert!(!is_dynamic_guard(kind), "{kind}");
            assert!(
                plan_dynamic_guard(kind, "cmd-1", "conversation-rollout", &[Value::from("co1")])
                    .is_none(),
                "{kind}"
            );
        }
        assert!(
            plan_dynamic_guard(
                ORG_GUARD_CONVERSATION_ROLLOUT_ENG,
                "",
                "conversation-rollout",
                &[Value::from("co1"), Value::from(fragment)]
            )
            .is_none()
        );
    }

}
